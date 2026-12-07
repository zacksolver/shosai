//! Whole-file operations for the large-file view (port of Shosai's fileops.cpp and the search
//! in backend.cpp). Every operation streams the file: it reads a bounded chunk, works on it,
//! writes it out, and moves on. Nothing ever holds a 20 GB file in memory.
//!
//! Each call runs on the caller's thread (meant to be a worker) and reports through
//! `progress(fraction, phase)`; returning false cancels. Rewrites go to a work folder next to
//! the file, then the original becomes `<path>.bak` and the result takes its place.
#![allow(dead_code)]

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use memchr::memmem::Finder;
use memchr::{memchr, memrchr};

use crate::lineindex::{LineIndex, count_newlines, decode, decode_prefix};

/// `(fraction 0..=1, phase label)`; return false to cancel.
pub type Progress<'a> = &'a dyn Fn(f64, &str) -> bool;

pub const MAX_DISPLAY_MATCHES: usize = 5000;
/// Bytes of a matching line kept for the result list.
pub const MATCH_PREVIEW_BYTES: usize = 240;

const WRITE_BUFFER: usize = 1 << 20;
const READ_BUFFER: usize = 64 << 10;
const SCAN_CHUNK: usize = 8 << 20;
const MIN_CHUNK: u64 = 64 << 20;
const SPACE_MARGIN: u64 = 128 << 20;
const MERGE_PROGRESS_EVERY: u64 = 32 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortOrder {
    /// Byte-lexicographic A to Z.
    Ascending,
    /// Z to A.
    Descending,
    /// By length in UTF-8 characters; equal lengths keep file order.
    ShortestFirst,
    LongestFirst,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpStats {
    /// Lines read from the file.
    pub lines_in: u64,
    /// Lines written to the result.
    pub lines_out: u64,
    /// Size of the result file.
    pub bytes_out: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpError {
    Cancelled,
    /// A message for the status line, worded like the C++ app.
    Failed(String),
}

impl std::fmt::Display for OpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpError::Cancelled => f.write_str("Cancelled."),
            OpError::Failed(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for OpError {}

pub type OpResult = Result<OpStats, OpError>;

fn fail<T>(message: impl Into<String>) -> Result<T, OpError> {
    Err(OpError::Failed(message.into()))
}

/// Characters in a UTF-8 line: every byte that does not continue a sequence.
pub fn utf8_length(line: &[u8]) -> u64 {
    line.iter().filter(|&&b| b & 0xC0 != 0x80).count() as u64
}

pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < 4 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Bytes available to this user on the filesystem holding `dir` (statvfs f_bavail * f_frsize).
fn available_space(dir: &Path) -> Option<u64> {
    #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
    {
        use std::os::unix::ffi::OsStrExt;
        unsafe extern "C" {
            fn statvfs(path: *const std::ffi::c_char, buf: *mut u64) -> i32;
        }
        let path = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
        // struct statvfs on 64-bit Linux (glibc and musl): f_bsize, f_frsize, f_blocks, f_bfree,
        // f_bavail, ... 112 bytes in all; the buffer is generously larger.
        let mut buf = [0u64; 32];
        // SAFETY: `path` is NUL-terminated and `buf` is larger than struct statvfs.
        let rc = unsafe { statvfs(path.as_ptr(), buf.as_mut_ptr()) };
        if rc != 0 {
            return None;
        }
        Some(buf[4].saturating_mul(buf[1]))
    }
    #[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
    {
        let _ = dir;
        None
    }
}

fn enough_space(dir: &Path, needed: u64) -> Result<(), OpError> {
    match available_space(dir) {
        Some(free) if free >= needed => Ok(()),
        Some(free) => fail(format!(
            "Not enough free space on this disk: about {} is needed, {} is available.",
            human_size(needed),
            human_size(free)
        )),
        None => fail(format!("Cannot check free space for {}.", dir.display())),
    }
}

/// `<dir>/.shosai-work-<pid>`, removed with everything in it when dropped.
struct WorkDir {
    path: PathBuf,
}

impl WorkDir {
    fn make(dir: &Path) -> Result<WorkDir, OpError> {
        let path = dir.join(format!(".shosai-work-{}", std::process::id()));
        match fs::create_dir_all(&path) {
            Ok(()) => Ok(WorkDir { path }),
            Err(_) => fail("Cannot create a working folder next to the file."),
        }
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn backup_path(path: &Path) -> PathBuf {
    let mut name = OsString::from(path.as_os_str());
    name.push(".bak");
    PathBuf::from(name)
}

/// Swaps the finished file in, keeping the original as `<path>.bak`. The rename is atomic on
/// one filesystem, so a crash leaves either the old or the new file.
fn replace_file(path: &Path, finished: &Path) -> Result<(), OpError> {
    let backup = backup_path(path);
    let _ = fs::remove_file(&backup);
    if fs::rename(path, &backup).is_err() {
        return fail(format!("Cannot move the original to {}.", backup.display()));
    }
    if fs::rename(finished, path).is_err() {
        let _ = fs::rename(&backup, path);
        return fail("Cannot move the new file into place.");
    }
    Ok(())
}

fn parent_dir(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    absolute
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

/// The line ending results are written with: `\r\n` if the file's first line ends that way.
fn line_ending_of(path: &Path) -> &'static [u8] {
    let mut head = vec![0u8; 64 << 10];
    let got = File::open(path)
        .and_then(|mut f| f.read(&mut head))
        .unwrap_or(0);
    match memchr(b'\n', &head[..got]) {
        Some(p) if p > 0 && head[p - 1] == b'\r' => b"\r\n",
        _ => b"\n",
    }
}

/// Buffered line reader: each line without its newline and one carriage return.
struct LineReader {
    inner: BufReader<File>,
}

impl LineReader {
    fn open(path: &Path, capacity: usize) -> io::Result<LineReader> {
        Ok(LineReader {
            inner: BufReader::with_capacity(capacity, File::open(path)?),
        })
    }

    /// Appends the next line to `out`; false at the end of the file.
    fn next_into(&mut self, out: &mut Vec<u8>) -> io::Result<bool> {
        let start = out.len();
        if self.inner.read_until(b'\n', out)? == 0 {
            return Ok(false);
        }
        if out.last() == Some(&b'\n') {
            out.pop();
            if out.len() > start && out.last() == Some(&b'\r') {
                out.pop();
            }
        }
        Ok(true)
    }
}

// ---------------------------------------------------------------------------------------------
// Sort and remove duplicates: external merge sort.

/// External merge sort: sorted runs on disk, then one k-way merge. The length orders are
/// stable: runs are cut in file order and ties merge by run number. Result: `<path>` sorted,
/// the original kept as `<path>.bak`.
pub fn sort_file(path: &Path, order: SortOrder, progress: Progress) -> OpResult {
    sort_impl(path, order, false, None, progress)
}

/// Removes duplicate lines by sorting first, then dropping adjacent equal lines. At this size a
/// hash set of every line is not an option, so the file comes out sorted A to Z.
pub fn dedupe_file(path: &Path, progress: Progress) -> OpResult {
    sort_impl(path, SortOrder::Ascending, true, None, progress)
}

/// One in-memory run: every line's bytes back to back, and where each line sits.
struct Run {
    data: Vec<u8>,
    spans: Vec<(usize, usize)>,
}

impl Run {
    fn line(&self, i: usize) -> &[u8] {
        let (start, len) = self.spans[i];
        &self.data[start..start + len]
    }

    /// Sorts the run and writes it, one line per `\n`.
    fn write_sorted(&mut self, order: SortOrder, file: &Path) -> io::Result<u64> {
        let data = &self.data;
        let bytes = |&(s, l): &(usize, usize)| &data[s..s + l];
        match order {
            SortOrder::Ascending => self.spans.sort_unstable_by(|a, b| bytes(a).cmp(bytes(b))),
            SortOrder::Descending => self.spans.sort_unstable_by(|a, b| bytes(b).cmp(bytes(a))),
            SortOrder::ShortestFirst => self.spans.sort_by_cached_key(|s| utf8_length(bytes(s))),
            SortOrder::LongestFirst => self
                .spans
                .sort_by_cached_key(|s| std::cmp::Reverse(utf8_length(bytes(s)))),
        }
        let mut writer = BufWriter::with_capacity(WRITE_BUFFER, File::create(file)?);
        for i in 0..self.spans.len() {
            writer.write_all(self.line(i))?;
            writer.write_all(b"\n")?;
        }
        writer.flush()?;
        let count = self.spans.len() as u64;
        self.data.clear();
        self.spans.clear();
        Ok(count)
    }
}

/// The head line of one run in the merge heap. `Ord` says which comes out first (greater).
struct Node {
    line: Vec<u8>,
    run: usize,
    length: u64,
    order: SortOrder,
}

impl Ord for Node {
    fn cmp(&self, other: &Self) -> Ordering {
        let key = match self.order {
            SortOrder::Ascending => other.line.cmp(&self.line),
            SortOrder::Descending => self.line.cmp(&other.line),
            SortOrder::ShortestFirst => other.length.cmp(&self.length),
            SortOrder::LongestFirst => self.length.cmp(&other.length),
        };
        key.then(other.run.cmp(&self.run))
    }
}

impl PartialOrd for Node {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Node {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Node {}

/// `chunk_override` forces a run size (tests use it to exercise the k-way merge).
pub(crate) fn sort_impl(
    path: &Path,
    order: SortOrder,
    dedupe: bool,
    chunk_override: Option<u64>,
    progress: Progress,
) -> OpResult {
    let by_length = matches!(order, SortOrder::ShortestFirst | SortOrder::LongestFirst);
    let Ok(meta) = fs::metadata(path) else {
        return fail(format!("Cannot read {}.", path.display()));
    };
    let size = meta.len();
    if size == 0 {
        return Ok(OpStats::default());
    }
    let directory = parent_dir(path);
    enough_space(&directory, size * 2 + SPACE_MARGIN)?;
    let work = WorkDir::make(&directory)?;
    let ending = line_ending_of(path);

    // Roughly two hundred runs, whatever the file size, so the merge keeps a sane number of
    // files open and a sane amount of memory.
    let chunk_bytes = chunk_override.unwrap_or(MIN_CHUNK.max(size / 200)).max(1);

    let mut stats = OpStats::default();
    let mut runs: Vec<PathBuf> = Vec::new();
    {
        let Ok(mut reader) = LineReader::open(path, WRITE_BUFFER) else {
            return fail(format!("Cannot read {}.", path.display()));
        };
        let mut run = Run {
            data: Vec::with_capacity(chunk_bytes.min(size + 1) as usize),
            spans: Vec::new(),
        };
        let mut bytes_read = 0u64;
        let mut buffered = 0u64;
        loop {
            let start = run.data.len();
            match reader.next_into(&mut run.data) {
                Ok(true) => {}
                Ok(false) => break,
                Err(_) => return fail(format!("Cannot read {}.", path.display())),
            }
            let len = run.data.len() - start;
            run.spans.push((start, len));
            bytes_read += len as u64 + 1;
            buffered += len as u64 + 1;

            if buffered >= chunk_bytes {
                let name = work.path.join(format!("c{:05}", runs.len()));
                match run.write_sorted(order, &name) {
                    Ok(n) => stats.lines_in += n,
                    Err(_) => return fail("Cannot write a temporary run next to the file."),
                }
                runs.push(name);
                buffered = 0;
                if !progress(0.5 * bytes_read as f64 / size as f64, "Sorting") {
                    return Err(OpError::Cancelled);
                }
            }
        }
        if !run.spans.is_empty() {
            let name = work.path.join(format!("c{:05}", runs.len()));
            match run.write_sorted(order, &name) {
                Ok(n) => stats.lines_in += n,
                Err(_) => return fail("Cannot write the last temporary run."),
            }
            runs.push(name);
        }
    }

    if runs.is_empty() {
        return Ok(stats);
    }

    // Merge the runs: one buffered reader per run, a heap of their first lines.
    let mut readers = Vec::with_capacity(runs.len());
    for run in &runs {
        match LineReader::open(run, READ_BUFFER) {
            Ok(reader) => readers.push(reader),
            Err(_) => return fail("Cannot reopen a temporary run."),
        }
    }
    let what = if dedupe { "deduplicated" } else { "sorted" };
    let output = work.path.join("out");
    let Ok(out_file) = File::create(&output) else {
        return fail(format!("Cannot write the {what} file."));
    };
    let mut writer = BufWriter::with_capacity(WRITE_BUFFER, out_file);

    let mut heap = BinaryHeap::with_capacity(readers.len());
    for (run, reader) in readers.iter_mut().enumerate() {
        let mut line = Vec::new();
        match reader.next_into(&mut line) {
            Ok(true) => {
                let length = if by_length { utf8_length(&line) } else { 0 };
                heap.push(Node {
                    line,
                    run,
                    length,
                    order,
                });
            }
            Ok(false) => {}
            Err(_) => return fail("Cannot reopen a temporary run."),
        }
    }

    let phase = if dedupe {
        "Removing duplicates"
    } else {
        "Merging"
    };
    let mut last: Option<Vec<u8>> = None;
    let mut consumed = 0u64;
    let mut since_progress = 0u64;
    while let Some(mut top) = heap.peek_mut() {
        let keep = !dedupe || last.as_deref() != Some(&top.line[..]);
        if keep {
            if writer
                .write_all(&top.line)
                .and_then(|_| writer.write_all(ending))
                .is_err()
            {
                return fail(format!("Cannot write the {what} file."));
            }
            stats.lines_out += 1;
            if dedupe {
                let last = last.get_or_insert_with(Vec::new);
                last.clear();
                last.extend_from_slice(&top.line);
            }
        }
        consumed += top.line.len() as u64 + 1;
        since_progress += top.line.len() as u64 + 1;

        let run = top.run;
        top.line.clear();
        match readers[run].next_into(&mut top.line) {
            Ok(true) => {
                if by_length {
                    top.length = utf8_length(&top.line);
                }
                drop(top); // sifts the refilled node down
            }
            Ok(false) => {
                std::collections::binary_heap::PeekMut::pop(top);
            }
            Err(_) => return fail("Cannot reopen a temporary run."),
        }

        if since_progress > MERGE_PROGRESS_EVERY {
            since_progress = 0;
            if !progress(0.5 + 0.5 * consumed as f64 / size as f64, phase) {
                return Err(OpError::Cancelled);
            }
        }
    }

    let finished = writer
        .into_inner()
        .map_err(|_| ())
        .and_then(|f| f.sync_all().map_err(|_| ()));
    if finished.is_err() {
        return fail(format!("Cannot finish the {what} file."));
    }
    drop(readers);

    stats.bytes_out = fs::metadata(&output).map(|m| m.len()).unwrap_or(0);
    replace_file(path, &output)?;
    progress(1.0, "Done");
    Ok(stats)
}

// ---------------------------------------------------------------------------------------------
// Marked lines.

fn sorted_unique(lines: &[u64]) -> Vec<u64> {
    let mut ordered = lines.to_vec();
    ordered.sort_unstable();
    ordered.dedup();
    ordered
}

/// Writes the given lines (0-based), in file order whatever order they come in, to `output`,
/// each ended with the file's line ending. Used for "copy marked". Lines past the end are
/// skipped. `output` is written directly (no .bak).
pub fn extract_lines(
    index: &LineIndex,
    lines: &[u64],
    output: &Path,
    progress: Progress,
) -> OpResult {
    let cannot_write = || fail(format!("Cannot write {}.", output.display()));
    let ordered: Vec<u64> = sorted_unique(lines)
        .into_iter()
        .filter(|&l| index.has_line(l))
        .collect();
    let ending: &[u8] = if index.has_crlf() { b"\r\n" } else { b"\n" };
    let Ok(file) = File::create(output) else {
        return cannot_write();
    };
    let mut writer = BufWriter::with_capacity(WRITE_BUFFER, file);
    let mut stats = OpStats {
        lines_in: index.line_count(),
        ..OpStats::default()
    };
    for (i, &line) in ordered.iter().enumerate() {
        if writer
            .write_all(&index.raw_line(line))
            .and_then(|_| writer.write_all(ending))
            .is_err()
        {
            return cannot_write();
        }
        stats.lines_out += 1;
        if i % 512 == 0
            && !progress(
                i as f64 / ordered.len().max(1) as f64,
                "Copying marked lines",
            )
        {
            return Err(OpError::Cancelled);
        }
    }
    if writer.into_inner().is_err() {
        return cannot_write();
    }
    stats.bytes_out = fs::metadata(output).map(|m| m.len()).unwrap_or(0);
    Ok(stats)
}

/// Rewrites the file without the given lines (0-based), keeping the original as `<path>.bak`.
/// Every kept line is copied byte for byte, line ending included. `lines_out` counts the kept
/// lines.
pub fn remove_lines(path: &Path, lines: &[u64], progress: Progress) -> OpResult {
    let Ok(meta) = fs::metadata(path) else {
        return fail(format!("Cannot read {}.", path.display()));
    };
    let size = meta.len();
    let directory = parent_dir(path);
    enough_space(&directory, size + SPACE_MARGIN)?;
    let marks = sorted_unique(lines);
    let work = WorkDir::make(&directory)?;

    let Ok(mut input) = File::open(path) else {
        return fail(format!("Cannot read {}.", path.display()));
    };
    let output = work.path.join("out");
    let Ok(out_file) = File::create(&output) else {
        return fail("Cannot write the new file.");
    };
    let mut writer = BufWriter::with_capacity(WRITE_BUFFER, out_file);

    let mut buf = vec![0u8; SCAN_CHUNK];
    let mut next_mark = marks.iter().copied().peekable();
    let mut line = 0u64; // the line the next byte belongs to
    let mut skipping = next_mark.next_if_eq(&0).is_some();
    let mut removed = 0u64;
    let mut done = 0u64;
    let mut last_byte = b'\n';
    let mut write_failed = false;
    loop {
        let got = match input.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return fail(format!("Cannot read {}.", path.display())),
        };
        let data = &buf[..got];
        last_byte = data[got - 1];
        let mut pos = 0;
        while pos < got {
            if skipping {
                match memchr(b'\n', &data[pos..]) {
                    Some(p) => {
                        pos += p + 1;
                        line += 1;
                        removed += 1;
                        skipping = next_mark.next_if_eq(&line).is_some();
                    }
                    None => pos = got,
                }
                continue;
            }
            // Copy up to the start of the next marked line (or everything).
            let Some(&target) = next_mark.peek() else {
                line += count_newlines(&data[pos..]);
                write_failed |= writer.write_all(&data[pos..]).is_err();
                pos = got;
                continue;
            };
            let need = (target - line) as usize;
            match memchr::memchr_iter(b'\n', &data[pos..]).nth(need - 1) {
                Some(p) => {
                    write_failed |= writer.write_all(&data[pos..pos + p + 1]).is_err();
                    pos += p + 1;
                    line = target;
                    next_mark.next();
                    skipping = true;
                }
                None => {
                    line += count_newlines(&data[pos..]);
                    write_failed |= writer.write_all(&data[pos..]).is_err();
                    pos = got;
                }
            }
        }
        if write_failed {
            return fail("Cannot write the new file.");
        }
        done += got as u64;
        if !progress(done as f64 / size.max(1) as f64, "Removing marked lines") {
            return Err(OpError::Cancelled);
        }
    }
    // A marked last line without a newline was being skipped when the file ended.
    let total = if done == 0 {
        0
    } else {
        line + u64::from(last_byte != b'\n')
    };
    if skipping && last_byte != b'\n' && done > 0 {
        removed += 1;
    }
    if writer
        .into_inner()
        .map_err(|_| ())
        .and_then(|f| f.sync_all().map_err(|_| ()))
        .is_err()
    {
        return fail("Cannot finish the new file.");
    }
    let stats = OpStats {
        lines_in: total,
        lines_out: total - removed,
        bytes_out: fs::metadata(&output).map(|m| m.len()).unwrap_or(0),
    };
    replace_file(path, &output)?;
    progress(1.0, "Done");
    Ok(stats)
}

// ---------------------------------------------------------------------------------------------
// Search.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    /// Keep every matching line number in `match_lines` (for "mark all matches"), with no cap.
    pub collect_lines: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchResult {
    /// The first `MAX_DISPLAY_MATCHES` matching lines: (line, first 240 bytes as text).
    pub matches: Vec<(u64, String)>,
    /// Every matching line number, when `collect_lines` was asked for.
    pub match_lines: Vec<u64>,
    /// Every matching line, counted.
    pub total: u64,
    /// More than `MAX_DISPLAY_MATCHES` lines matched, so `matches` holds only the first ones.
    pub truncated: bool,
    collect_lines: bool,
    /// The search was cancelled; the fields hold what was found until then.
    pub cancelled: bool,
}

impl SearchResult {
    fn record(&mut self, line: u64, text: &[u8], latin1: bool) {
        self.total += 1;
        if self.matches.len() < MAX_DISPLAY_MATCHES {
            let text = text.strip_suffix(b"\r").unwrap_or(text);
            let cut = text.len().min(MATCH_PREVIEW_BYTES);
            self.matches
                .push((line, decode_prefix(&text[..cut], latin1)));
        } else {
            self.truncated = true;
        }
        if self.collect_lines {
            self.match_lines.push(line);
        }
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Simple case folding of one char (what Qt's case-insensitive compare uses).
fn fold(c: char) -> char {
    match c {
        'ς' => 'σ',
        'ϐ' => 'β',
        'ϑ' => 'θ',
        'ϕ' => 'φ',
        'ϖ' => 'π',
        'ϰ' => 'κ',
        'ϱ' => 'ρ',
        'ϵ' => 'ε',
        'ẛ' => 'ṡ',
        '\u{345}' | '\u{1FBE}' => 'ι',
        _ if c.is_ascii() => c.to_ascii_lowercase(),
        _ => {
            let mut lower = c.to_lowercase();
            match (lower.next(), lower.next()) {
                (Some(l), None) => l,
                _ => c,
            }
        }
    }
}

/// Whether `needle` occurs in `hay`, and with `whole_word`, with no word char on either side.
fn chars_match(hay: &[char], needle: &[char], whole_word: bool) -> bool {
    if needle.len() > hay.len() {
        return false;
    }
    (0..=hay.len() - needle.len()).any(|at| {
        hay[at..at + needle.len()] == *needle
            && (!whole_word
                || ((at == 0 || !is_word_char(hay[at - 1]))
                    && hay.get(at + needle.len()).is_none_or(|&c| !is_word_char(c))))
    })
}

fn bytes_whole_word(hay: &[u8], needle: &[u8]) -> bool {
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80;
    memchr::memmem::find_iter(hay, needle).any(|at| {
        (at == 0 || !word(hay[at - 1])) && hay.get(at + needle.len()).is_none_or(|&b| !word(b))
    })
}

struct Matcher {
    latin1: bool,
    whole_word: bool,
    case_sensitive: bool,
    /// Needle bytes in the file's encoding (case-sensitive) or ASCII-lowercased (ASCII needle).
    finder: Option<Finder<'static>>,
    needle_folded: Vec<char>,
    needle_ascii: bool,
    lowered: Vec<u8>,
    chars: Vec<char>,
}

impl Matcher {
    /// The slow, exact check of one line (without its newline): decode, fold, compare.
    fn line_matches(&mut self, line: &[u8]) -> bool {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        self.chars.clear();
        let text = decode(line, self.latin1);
        if self.case_sensitive {
            self.chars.extend(text.chars());
        } else {
            self.chars.extend(text.chars().map(fold));
        }
        chars_match(&self.chars, &self.needle_folded, self.whole_word)
    }

    /// Runs `finder` over `hay` (a transformed copy of `region`, same length) and checks each
    /// candidate line with `verify`.
    fn scan_candidates(
        finder: &Finder,
        hay: &[u8],
        region: &[u8],
        base_line: u64,
        verify: &mut dyn FnMut(&[u8], &[u8]) -> bool,
        result: &mut SearchResult,
        latin1: bool,
    ) {
        let mut pos = 0;
        let (mut counted_pos, mut counted_line) = (0, base_line);
        while pos < hay.len() {
            let Some(m) = finder.find(&hay[pos..]) else {
                break;
            };
            let at = pos + m;
            let start = memrchr(b'\n', &hay[pos..at]).map_or(pos, |p| pos + p + 1);
            let end = memchr(b'\n', &hay[at..]).map_or(hay.len(), |p| at + p);
            counted_line += count_newlines(&region[counted_pos..start]);
            counted_pos = start;
            if verify(&region[start..end], &hay[start..end]) {
                result.record(counted_line, &region[start..end], latin1);
            }
            pos = end + 1;
        }
    }

    /// Checks every line of `region` (complete lines; the first is `base_line`).
    fn scan(&mut self, region: &[u8], base_line: u64, result: &mut SearchResult) {
        let (latin1, whole_word) = (self.latin1, self.whole_word);
        if self.case_sensitive {
            let finder = self.finder.take().expect("finder");
            if whole_word {
                Self::scan_candidates(
                    &finder,
                    region,
                    region,
                    base_line,
                    &mut |line, _| self.line_matches(line),
                    result,
                    latin1,
                );
            } else {
                Self::scan_candidates(
                    &finder,
                    region,
                    region,
                    base_line,
                    &mut |_, _| true,
                    result,
                    latin1,
                );
            }
            self.finder = Some(finder);
            return;
        }
        if self.needle_ascii && region.is_ascii() {
            // Pure ASCII: lowercase the whole region once and search that.
            let finder = self.finder.take().expect("finder");
            let mut lowered = std::mem::take(&mut self.lowered);
            lowered.clear();
            lowered.extend_from_slice(region);
            lowered.make_ascii_lowercase();
            let mut verify =
                |_: &[u8], low: &[u8]| !whole_word || bytes_whole_word(low, finder.needle());
            Self::scan_candidates(
                &finder,
                &lowered,
                region,
                base_line,
                &mut verify,
                result,
                latin1,
            );
            self.lowered = lowered;
            self.finder = Some(finder);
            return;
        }
        // Mixed text: line by line, ASCII lines still take the fast route.
        let mut pos = 0;
        let mut line_no = base_line;
        while pos < region.len() {
            let end = memchr(b'\n', &region[pos..]).map_or(region.len(), |p| pos + p);
            let line = &region[pos..end];
            let matched = if self.needle_ascii && line.is_ascii() {
                self.lowered.clear();
                self.lowered.extend_from_slice(line);
                self.lowered.make_ascii_lowercase();
                let finder = self.finder.as_ref().expect("finder");
                if whole_word {
                    bytes_whole_word(&self.lowered, finder.needle())
                } else {
                    finder.find(&self.lowered).is_some()
                }
            } else {
                self.line_matches(line)
            };
            if matched {
                result.record(line_no, line, latin1);
            }
            line_no += 1;
            pos = end + 1;
        }
    }
}

/// Finds every line containing `query` (literal), the way the large-file view's Find does:
/// case-sensitive or not (simple case folding), optionally whole words only (letters, digits
/// and `_` are word chars). Reads the file sequentially on the calling thread; `progress` is
/// called about every 8 MiB and may cancel, which returns what was found so far with
/// `cancelled` set. An empty query finds nothing.
pub fn search(
    index: &LineIndex,
    query: &str,
    options: SearchOptions,
    progress: Progress,
) -> io::Result<SearchResult> {
    let mut result = SearchResult { collect_lines: options.collect_lines, ..Default::default() };
    // Lines never contain a newline, so a needle with one cannot match (as in the C++).
    if query.is_empty() || query.contains('\n') {
        return Ok(result);
    }
    let latin1 = index.is_latin1();
    let needle_ascii = query.is_ascii();
    let needle_bytes: Option<Vec<u8>> = if options.case_sensitive {
        if latin1 {
            // Latin-1 files are searched in Latin-1; a char above U+00FF cannot occur.
            query
                .chars()
                .map(|c| u8::try_from(u32::from(c)).ok())
                .collect()
        } else {
            Some(query.as_bytes().to_vec())
        }
    } else if needle_ascii {
        Some(query.to_ascii_lowercase().into_bytes())
    } else {
        Some(Vec::new()) // unused: every line takes the decoded route
    };
    let Some(needle_bytes) = needle_bytes else {
        return Ok(result);
    };
    let mut matcher = Matcher {
        latin1,
        whole_word: options.whole_word,
        case_sensitive: options.case_sensitive,
        finder: Some(Finder::new(&needle_bytes).into_owned()),
        needle_folded: if options.case_sensitive {
            query.chars().collect()
        } else {
            query.chars().map(fold).collect()
        },
        needle_ascii,
        lowered: Vec::new(),
        chars: Vec::new(),
    };

    let file = index.file();
    let size = index.size();
    let mut buf: Vec<u8> = Vec::with_capacity(SCAN_CHUNK + (64 << 10));
    let mut off = 0u64;
    let mut line_no = 0u64;
    while off < size || !buf.is_empty() {
        let want = (size - off).min(SCAN_CHUNK as u64) as usize;
        let carry = buf.len();
        buf.resize(carry + want, 0);
        file.read_exact_at(&mut buf[carry..], off)?;
        off += want as u64;
        let eof = off >= size;
        let region = if eof {
            buf.len()
        } else {
            match memrchr(b'\n', &buf) {
                Some(p) => p + 1,
                None => continue, // one line longer than the chunk: keep reading
            }
        };
        let complete = if region > 0 && buf[region - 1] == b'\n' {
            region - 1
        } else {
            region
        };
        matcher.scan(&buf[..complete], line_no, &mut result);
        line_no += count_newlines(&buf[..region]);
        buf.drain(..region);
        if !progress(off as f64 / size.max(1) as f64, "Searching") {
            result.cancelled = true;
            break;
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lineindex::tests::temp_dir;

    fn go(_: f64, _: &str) -> bool {
        true
    }
    fn go1(_: f64) -> bool {
        true
    }

    fn index_of(path: &Path) -> LineIndex {
        LineIndex::open(path, &go1).unwrap()
    }

    fn find(index: &LineIndex, query: &str, case_sensitive: bool, whole_word: bool) -> Vec<u64> {
        search(
            index,
            query,
            SearchOptions {
                case_sensitive,
                whole_word,
                collect_lines: true,
            },
            &go,
        )
        .unwrap()
        .match_lines
    }

    #[test]
    fn search_options() {
        let dir = temp_dir("search");
        let path = dir.join("a.txt");
        let text = "Hello world\r\nhello_world\r\nsay HELLO\r\nhelloworld\r\nÉcole hello-there\r\nno\r\nécole\r\nlast hello";
        fs::write(&path, text).unwrap();
        let index = index_of(&path);
        assert_eq!(find(&index, "hello", true, false), vec![1, 3, 4, 7]);
        assert_eq!(find(&index, "hello", false, false), vec![0, 1, 2, 3, 4, 7]);
        assert_eq!(find(&index, "hello", false, true), vec![0, 2, 4, 7]);
        assert_eq!(find(&index, "hello", true, true), vec![4, 7]);
        assert_eq!(find(&index, "école", false, false), vec![4, 6]);
        assert_eq!(find(&index, "école", true, false), vec![6]);
        assert_eq!(find(&index, "école", false, true), vec![4, 6]);
        assert!(find(&index, "", false, false).is_empty());
        assert!(find(&index, "a\nb", false, false).is_empty());
        let result = search(&index, "HELLO", SearchOptions::default(), &go).unwrap();
        assert_eq!(result.total, 6);
        assert_eq!(result.matches[0], (0, "Hello world".to_string()));
        assert_eq!(result.matches[4], (4, "École hello-there".to_string()));
        assert!(!result.truncated && !result.cancelled);
        assert!(
            search(&index, "hello", SearchOptions::default(), &|_, _| false)
                .unwrap()
                .cancelled
        );
    }

    #[test]
    fn search_latin1_and_big_file() {
        let dir = temp_dir("search2");
        let path = dir.join("l1.txt");
        fs::write(&path, b"caf\xe9\nCAF\xc9 au lait\nplain\n").unwrap();
        let index = index_of(&path);
        assert!(index.is_latin1());
        assert_eq!(find(&index, "café", true, false), vec![0]);
        assert_eq!(find(&index, "café", false, true), vec![0, 1]);

        // Many chunks, a match per 1000 lines, plus the preview cap.
        let path = dir.join("big.txt");
        let mut text = String::new();
        for i in 0..400_000u64 {
            if i % 1000 == 7 {
                text.push_str(&format!("{i} needle {}\n", "z".repeat(300)));
            } else {
                text.push_str(&format!("{i} hay hay hay\n"));
            }
        }
        fs::write(&path, &text).unwrap();
        let index = index_of(&path);
        for (cs, ww) in [(true, false), (false, false), (true, true), (false, true)] {
            let lines = find(&index, "Needle", cs, ww);
            if cs {
                assert!(lines.is_empty());
            } else {
                assert_eq!(lines, (0..400).map(|k| k * 1000 + 7).collect::<Vec<_>>());
            }
        }
        let result = search(&index, "needle", SearchOptions::default(), &go).unwrap();
        assert_eq!(result.matches[1].0, 1007);
        assert_eq!(result.matches[1].1.len(), MATCH_PREVIEW_BYTES);
    }

    fn sort_with_chunk(path: &Path, order: SortOrder, dedupe: bool) -> OpStats {
        sort_impl(path, order, dedupe, Some(64), &go).unwrap()
    }

    #[test]
    fn sort_orders_with_k_way_merge() {
        let dir = temp_dir("sort");
        let path = dir.join("a.txt");
        let mut lines: Vec<String> = Vec::new();
        let mut seed = 1u32;
        for i in 0..2000 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let len = (seed >> 16) as usize % 12;
            let word: String = (0..len)
                .map(|k| (b'a' + ((seed >> k) % 5) as u8) as char)
                .collect();
            lines.push(if i % 3 == 0 {
                format!("{word}é")
            } else {
                word
            });
        }
        let original = lines.join("\n"); // no final newline
        let check = |order: SortOrder, expect: Vec<String>| {
            fs::write(&path, &original).unwrap();
            let stats = sort_with_chunk(&path, order, false);
            assert_eq!(stats.lines_in, 2000);
            assert_eq!(stats.lines_out, 2000);
            let got = fs::read_to_string(&path).unwrap();
            assert_eq!(got, expect.join("\n") + "\n", "{order:?}");
            assert_eq!(fs::read_to_string(backup_path(&path)).unwrap(), original);
            assert_eq!(stats.bytes_out, got.len() as u64);
        };
        let mut asc = lines.clone();
        asc.sort();
        check(SortOrder::Ascending, asc.clone());
        asc.reverse();
        check(SortOrder::Descending, asc);
        let mut short = lines.clone();
        short.sort_by_key(|l| l.chars().count());
        check(SortOrder::ShortestFirst, short);
        let mut long = lines.clone();
        long.sort_by_key(|l| std::cmp::Reverse(l.chars().count()));
        check(SortOrder::LongestFirst, long);
        // The work folder is gone.
        assert!(fs::read_dir(&*dir).unwrap().all(|e| {
            !e.unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".shosai-work")
        }));
    }

    #[test]
    fn dedupe_and_crlf() {
        let dir = temp_dir("dedupe");
        let path = dir.join("a.txt");
        let mut text = String::new();
        for i in 0..3000 {
            text.push_str(&format!("w{}\r\n", (i * 7) % 101));
        }
        fs::write(&path, &text).unwrap();
        fs::write(backup_path(&path), "stale backup").unwrap();
        let stats = sort_with_chunk(&path, SortOrder::Ascending, true);
        assert_eq!((stats.lines_in, stats.lines_out), (3000, 101));
        let mut expect: Vec<String> = (0..101).map(|i| format!("w{i}")).collect();
        expect.sort();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            expect.join("\r\n") + "\r\n"
        );
        assert_eq!(fs::read_to_string(backup_path(&path)).unwrap(), text);

        // The public entry point, with its real chunk size.
        fs::write(&path, "b\na\nb\n").unwrap();
        let stats = dedupe_file(&path, &go).unwrap();
        assert_eq!((stats.lines_in, stats.lines_out), (3, 2));
        assert_eq!(fs::read_to_string(&path).unwrap(), "a\nb\n");
        let stats = sort_file(&path, SortOrder::Descending, &go).unwrap();
        assert_eq!(stats.lines_out, 2);
        assert_eq!(fs::read_to_string(&path).unwrap(), "b\na\n");
    }

    #[test]
    fn cancelled_sort_leaves_file_alone() {
        let dir = temp_dir("cancel");
        let path = dir.join("a.txt");
        let text = "zz\nyy\nxx\n".repeat(100);
        fs::write(&path, &text).unwrap();
        let err =
            sort_impl(&path, SortOrder::Ascending, false, Some(64), &|_, _| false).unwrap_err();
        assert_eq!(err, OpError::Cancelled);
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert!(!backup_path(&path).exists());
    }

    #[test]
    fn remove_and_extract_lines() {
        let dir = temp_dir("marks");
        let path = dir.join("a.txt");
        let text = "zero\r\none\ntwo\r\nthree\nfour";
        fs::write(&path, text).unwrap();
        let index = index_of(&path);
        assert!(index.has_crlf());
        let out = dir.join("a.txt.marked.txt");
        let stats = extract_lines(&index, &[4, 0, 2, 99, 2], &out, &go).unwrap();
        assert_eq!(stats.lines_out, 3);
        assert_eq!(fs::read_to_string(&out).unwrap(), "zero\r\ntwo\r\nfour\r\n");
        drop(index);

        let stats = remove_lines(&path, &[3, 1, 99], &go).unwrap();
        assert_eq!((stats.lines_in, stats.lines_out), (5, 3));
        assert_eq!(fs::read_to_string(&path).unwrap(), "zero\r\ntwo\r\nfour");
        assert_eq!(fs::read_to_string(backup_path(&path)).unwrap(), text);

        let stats = remove_lines(&path, &[0, 2], &go).unwrap();
        assert_eq!((stats.lines_in, stats.lines_out), (3, 1));
        assert_eq!(fs::read_to_string(&path).unwrap(), "two\r\n");

        // Across read chunks: drop every third line of a 20 MB file.
        let mut big = String::new();
        let mut kept = String::new();
        let mut marks = Vec::new();
        for i in 0..1_000_000u64 {
            let line = format!("line {i:07} ....\n");
            if i % 3 == 0 {
                marks.push(i);
            } else {
                kept.push_str(&line);
            }
            big.push_str(&line);
        }
        let path = dir.join("big.txt");
        fs::write(&path, &big).unwrap();
        let stats = remove_lines(&path, &marks, &go).unwrap();
        assert_eq!(stats.lines_out, 1_000_000 - marks.len() as u64);
        assert!(fs::read(&path).unwrap() == kept.as_bytes());
    }

    #[test]
    fn helpers() {
        assert_eq!(utf8_length("héllo".as_bytes()), 5);
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(3 << 20), "3.0 MB");
        assert!(available_space(Path::new("/")).is_some());
    }
}
