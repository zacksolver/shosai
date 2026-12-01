//! Random access into a file far too large to load (port of Shosai's lineindex.cpp).
//!
//! One sequential pass records a checkpoint at every block (about 1 MiB, cut just after a
//! newline; up to 8 MiB before a very long line is split), then a line is read by seeking to
//! its block and scanning it. A 20 GB file costs a few hundred KB of index, never 20 GB of RAM.
//!
//! The index is immutable after `open`, so it is `Send + Sync`: the UI thread may read lines
//! while a worker searches it. The one cached block sits behind a mutex.
#![allow(dead_code)]

use std::fs::File;
use std::io::{self, Read};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use memchr::{memchr, memchr_iter};

/// A block is at least this long; it ends at the first newline after that.
pub const BLOCK: u64 = 1 << 20;
/// Only a single line longer than this gets split, which real text never does.
pub const MAX_BLOCK: u64 = 8 << 20;
/// Display cap of `line()`, in bytes like the C++ (`maxChars` counted bytes before decoding).
pub const DISPLAY_CAP: usize = 4000;

const READ_CHUNK: usize = 8 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    /// Byte offset of the block.
    pub offset: u64,
    /// Number of newlines before `offset`: the index of the first line that touches the block.
    pub first_line: u64,
    /// False only when an over-long line was split here, so the block starts mid-line.
    pub starts_line: bool,
}

struct Cache {
    block: usize,
    data: Vec<u8>,
    /// Offsets inside `data` where a line begins (index 0 is always 0).
    starts: Vec<usize>,
}

pub struct LineIndex {
    file: File,
    path: PathBuf,
    size: u64,
    line_count: u64,
    latin1: bool,
    crlf: bool,
    blocks: Vec<Block>,
    cache: Mutex<Cache>,
}

/// Newlines in `bytes`. A plain filter-count, which the compiler vectorises.
pub(crate) fn count_newlines(bytes: &[u8]) -> u64 {
    bytes.iter().filter(|&&b| b == b'\n').count() as u64
}

/// UTF-8, or one char per byte for Latin-1, exactly as `QString::fromUtf8/fromLatin1`
/// (invalid UTF-8 becomes U+FFFD).
pub fn decode(bytes: &[u8], latin1: bool) -> String {
    if latin1 {
        bytes.iter().map(|&b| b as char).collect()
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// Like `decode`, but for bytes cut at an arbitrary length: a UTF-8 sequence cut in half at the
/// end is dropped instead of turning into U+FFFD.
pub(crate) fn decode_prefix(bytes: &[u8], latin1: bool) -> String {
    if latin1 {
        return decode(bytes, true);
    }
    let mut end = bytes.len();
    // Back off over at most three continuation bytes plus their lead byte.
    let mut i = end;
    while i > 0 && end - i < 4 {
        i -= 1;
        let b = bytes[i];
        if b & 0xC0 != 0x80 {
            let need = if b >= 0xF0 {
                4
            } else if b >= 0xE0 {
                3
            } else if b >= 0xC0 {
                2
            } else {
                1
            };
            if end - i < need {
                end = i;
            }
            break;
        }
    }
    decode(&bytes[..end], false)
}

fn read_full(file: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut total = 0;
    while total < buf.len() {
        match file.read(&mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(total)
}

fn strip_eol(data: &[u8], start: usize, mut end: usize) -> usize {
    // The last line of a block still holds its newline (and carriage return on Windows files).
    while end > start && (data[end - 1] == b'\n' || data[end - 1] == b'\r') {
        end -= 1;
    }
    end
}

impl LineIndex {
    /// Builds the index in one sequential pass on the calling thread. `progress` gets the done
    /// fraction (0..=1) every 8 MiB; returning false cancels and yields `ErrorKind::Interrupted`.
    pub fn open(path: impl AsRef<Path>, progress: &dyn Fn(f64) -> bool) -> io::Result<LineIndex> {
        Self::build(path.as_ref(), progress, BLOCK, MAX_BLOCK)
    }

    pub(crate) fn build(
        path: &Path,
        progress: &dyn Fn(f64) -> bool,
        block: u64,
        max_block: u64,
    ) -> io::Result<LineIndex> {
        let mut file = File::open(path)?;
        let mut size = file.metadata()?.len();
        let mut blocks = Vec::new();
        let mut newlines = 0u64;
        let mut last_byte = b'\n';

        if size > 0 {
            blocks.push(Block {
                offset: 0,
                first_line: 0,
                starts_line: true,
            });
            let mut buf = vec![0u8; READ_CHUNK.min(size as usize)];
            let mut buf_off = 0u64;
            let mut bs = 0u64; // current block start
            let mut scan = 0u64; // everything before this is counted
            while buf_off < size {
                let want = (size - buf_off).min(buf.len() as u64) as usize;
                let got = read_full(&mut file, &mut buf[..want])?;
                if got == 0 {
                    size = buf_off; // the file shrank under us
                    break;
                }
                let data = &buf[..got];
                let buf_end = buf_off + got as u64;
                let at = |abs: u64| (abs - buf_off) as usize;
                while scan < buf_end {
                    let min_end = bs + block - 1;
                    if scan < min_end {
                        let seg_end = min_end.min(buf_end);
                        newlines += count_newlines(&data[at(scan)..at(seg_end)]);
                        scan = seg_end;
                        continue;
                    }
                    let lim = (bs + max_block).min(buf_end);
                    if let Some(p) = memchr(b'\n', &data[at(scan)..at(lim)]) {
                        newlines += 1;
                        let cut = scan + p as u64 + 1;
                        blocks.push(Block {
                            offset: cut,
                            first_line: newlines,
                            starts_line: true,
                        });
                        bs = cut;
                        scan = cut;
                    } else {
                        scan = lim;
                        if lim == bs + max_block {
                            blocks.push(Block {
                                offset: lim,
                                first_line: newlines,
                                starts_line: false,
                            });
                            bs = lim;
                        }
                    }
                }
                last_byte = data[got - 1];
                buf_off = buf_end;
                if got < want {
                    size = buf_off;
                }
                if !progress(buf_off as f64 / size.max(1) as f64) {
                    return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
                }
            }
            // A cut that landed exactly on the end of the file opens no block.
            while blocks.len() > 1 && blocks.last().is_some_and(|b| b.offset >= size) {
                blocks.pop();
            }
            if size == 0 {
                blocks.clear();
            }
        }

        // A file that does not end with a newline still has one more line.
        let line_count = if size > 0 {
            newlines + u64::from(last_byte != b'\n')
        } else {
            0
        };

        // Encoding and line endings are judged from the first block only, like the C++.
        let (mut latin1, mut crlf) = (false, false);
        if size > 0 {
            let first_end = blocks.get(1).map_or(size, |b| b.offset);
            let mut first = vec![0u8; first_end as usize];
            file.read_exact_at(&mut first, 0)?;
            latin1 = match std::str::from_utf8(&first) {
                Ok(_) => false,
                // A sequence cut by a forced 8 MiB split is not an encoding error.
                Err(e) => e.error_len().is_some() || blocks.get(1).is_none_or(|b| b.starts_line),
            };
            crlf = memchr(b'\n', &first).is_some_and(|p| p > 0 && first[p - 1] == b'\r');
        }

        Ok(LineIndex {
            file,
            path: path.to_path_buf(),
            size,
            line_count,
            latin1,
            crlf,
            blocks,
            cache: Mutex::new(Cache {
                block: usize::MAX,
                data: Vec::new(),
                starts: Vec::new(),
            }),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn size(&self) -> u64 {
        self.size
    }
    pub fn line_count(&self) -> u64 {
        self.line_count
    }
    pub fn is_latin1(&self) -> bool {
        self.latin1
    }
    /// The first line ending of the file is `\r\n`.
    pub fn has_crlf(&self) -> bool {
        self.crlf
    }
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }
    pub fn has_line(&self, line: u64) -> bool {
        line < self.line_count
    }
    pub(crate) fn file(&self) -> &File {
        &self.file
    }

    /// The line as text, capped at `DISPLAY_CAP` bytes (then "…") so one 200 MB line cannot
    /// stall the view. Empty for a line that does not exist.
    pub fn line(&self, line: u64) -> String {
        self.line_capped(line, DISPLAY_CAP)
    }

    pub fn line_capped(&self, line: u64, max_bytes: usize) -> String {
        match self.fetch(line, Some(max_bytes)) {
            Some((bytes, truncated)) => {
                if truncated {
                    let mut text = decode_prefix(&bytes, self.latin1);
                    text.push('\u{2026}');
                    text
                } else {
                    decode(&bytes, self.latin1)
                }
            }
            None => String::new(),
        }
    }

    /// The line's bytes without its line ending and without any cap: what copying uses.
    pub fn raw_line(&self, line: u64) -> Vec<u8> {
        self.fetch(line, None)
            .map(|(bytes, _)| bytes)
            .unwrap_or_default()
    }

    /// Block holding the start of `line`, and the line's position among the block's lines.
    fn locate(&self, line: u64) -> (usize, usize) {
        let j = self.blocks.partition_point(|b| b.first_line < line);
        if j < self.blocks.len() && self.blocks[j].first_line == line && self.blocks[j].starts_line
        {
            (j, 0)
        } else {
            (j - 1, (line - self.blocks[j - 1].first_line) as usize)
        }
    }

    fn block_end(&self, block: usize) -> u64 {
        self.blocks.get(block + 1).map_or(self.size, |b| b.offset)
    }

    fn load(&self, cache: &mut Cache, block: usize) -> io::Result<()> {
        if cache.block == block {
            return Ok(());
        }
        cache.block = usize::MAX;
        let start = self.blocks[block].offset;
        let length = (self.block_end(block) - start) as usize;
        cache.data.resize(length, 0);
        self.file.read_exact_at(&mut cache.data, start)?;
        cache.starts.clear();
        cache.starts.reserve(length / 32 + 16);
        cache.starts.push(0);
        cache.starts.extend(
            memchr_iter(b'\n', &cache.data)
                .map(|p| p + 1)
                .filter(|&p| p < length),
        );
        cache.block = block;
        Ok(())
    }

    /// The line's bytes with the line ending stripped, cut at `cap` bytes if given; the flag
    /// says whether it was cut.
    fn fetch(&self, line: u64, cap: Option<usize>) -> Option<(Vec<u8>, bool)> {
        if !self.has_line(line) {
            return None;
        }
        let (block, local) = self.locate(line);
        let abs_start = {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            self.load(&mut cache, block).ok()?;
            let Cache { data, starts, .. } = &*cache;
            let start = *starts.get(local)?;
            let end = if local + 1 < starts.len() {
                Some(starts[local + 1] - 1)
            } else if data.last() == Some(&b'\n') || self.block_end(block) == self.size {
                Some(data.len())
            } else {
                None // the line runs on into the next block
            };
            if let Some(end) = end {
                let mut end = strip_eol(data, start, end);
                let truncated = cap.is_some_and(|c| end - start > c);
                if let Some(c) = cap.filter(|_| truncated) {
                    end = start + c;
                }
                return Some((data[start..end].to_vec(), truncated));
            }
            self.blocks[block].offset + start as u64
        };
        self.fetch_long(abs_start, cap).ok()
    }

    /// A line that crosses a forced block split: read it straight from the file.
    fn fetch_long(&self, abs_start: u64, cap: Option<usize>) -> io::Result<(Vec<u8>, bool)> {
        let mut out = Vec::new();
        let mut pos = abs_start;
        let limit = cap.map(|c| c + 64);
        loop {
            let piece = limit
                .map_or(1 << 20, |l| l.saturating_sub(out.len()))
                .min(1 << 20) as u64;
            let piece = piece.min(self.size - pos) as usize;
            if piece == 0 {
                break;
            }
            let old = out.len();
            out.resize(old + piece, 0);
            self.file.read_exact_at(&mut out[old..], pos)?;
            pos += piece as u64;
            if let Some(p) = memchr(b'\n', &out[old..]) {
                out.truncate(old + p);
                break;
            }
            if limit.is_some_and(|l| out.len() >= l) {
                // Still no newline: far longer than the cap.
                let c = cap.unwrap_or(0);
                out.truncate(c);
                return Ok((out, true));
            }
        }
        let end = strip_eol(&out, 0, out.len());
        out.truncate(end);
        if let Some(c) = cap.filter(|&c| out.len() > c) {
            out.truncate(c);
            return Ok((out, true));
        }
        Ok((out, false))
    }

    /// Streams every line in order (without its ending) without holding the file in memory.
    /// `visit` returns false to stop; the result is false if stopped or unreadable.
    pub fn for_each_line(&self, visit: &mut dyn FnMut(&[u8], u64) -> bool) -> bool {
        let mut buf: Vec<u8> = Vec::new();
        let mut off = 0u64;
        let mut index = 0u64;
        while off < self.size || !buf.is_empty() {
            let want = (self.size - off).min(READ_CHUNK as u64) as usize;
            let carry = buf.len();
            buf.resize(carry + want, 0);
            if self.file.read_exact_at(&mut buf[carry..], off).is_err() {
                return false;
            }
            off += want as u64;
            let eof = off >= self.size;
            let region = if eof {
                buf.len()
            } else {
                match memchr::memrchr(b'\n', &buf) {
                    Some(p) => p + 1,
                    None => continue,
                }
            };
            let mut pos = 0;
            while pos < region {
                let end = memchr(b'\n', &buf[pos..region]).map_or(region, |p| pos + p);
                let stripped = strip_eol(&buf, pos, end);
                if !visit(&buf[pos..stripped], index) {
                    return false;
                }
                index += 1;
                pos = end + 1;
            }
            buf.drain(..region);
        }
        true
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A fresh empty directory for one test, removed when dropped.
    pub(crate) struct TestDir(PathBuf);

    impl std::ops::Deref for TestDir {
        type Target = Path;
        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    pub(crate) fn temp_dir(name: &str) -> TestDir {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("shosai-test-{}-{name}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TestDir(dir)
    }

    fn no_progress(_: f64) -> bool {
        true
    }

    /// What the index must return: split on '\n', drop the empty piece after a final newline,
    /// strip trailing '\r'/'\n'.
    fn naive_lines(bytes: &[u8]) -> Vec<Vec<u8>> {
        if bytes.is_empty() {
            return Vec::new();
        }
        let body = bytes.strip_suffix(b"\n").unwrap_or(bytes);
        body.split(|&b| b == b'\n')
            .map(|l| {
                let mut e = l.len();
                while e > 0 && (l[e - 1] == b'\r' || l[e - 1] == b'\n') {
                    e -= 1;
                }
                l[..e].to_vec()
            })
            .collect()
    }

    fn check_all(path: &Path, bytes: &[u8], block: u64, max_block: u64) {
        let index = LineIndex::build(path, &no_progress, block, max_block).unwrap();
        let expect = naive_lines(bytes);
        assert_eq!(
            index.line_count(),
            expect.len() as u64,
            "block {block}/{max_block}"
        );
        for (i, line) in expect.iter().enumerate() {
            assert_eq!(
                &index.raw_line(i as u64),
                line,
                "line {i} block {block}/{max_block}"
            );
        }
        // Backwards too, so the cache is reloaded in the other direction.
        for (i, line) in expect.iter().enumerate().rev() {
            assert_eq!(&index.raw_line(i as u64), line);
        }
        assert!(index.raw_line(expect.len() as u64).is_empty());
        let mut seen = Vec::new();
        assert!(index.for_each_line(&mut |l, n| {
            assert_eq!(n as usize, seen.len());
            seen.push(l.to_vec());
            true
        }));
        assert_eq!(seen, expect);
    }

    #[test]
    fn crlf_file() {
        let dir = temp_dir("crlf");
        let path = dir.join("a.txt");
        std::fs::write(&path, b"one\r\ntwo\r\n\r\nfour").unwrap();
        let index = LineIndex::open(&path, &no_progress).unwrap();
        assert!(index.has_crlf());
        assert!(!index.is_latin1());
        assert_eq!(index.line_count(), 4);
        assert_eq!(index.line(0), "one");
        assert_eq!(index.line(1), "two");
        assert_eq!(index.line(2), "");
        assert_eq!(index.line(3), "four");
        assert_eq!(index.line(4), "");
        assert_eq!(index.size(), 16);
    }

    #[test]
    fn latin1_file() {
        let dir = temp_dir("latin1");
        let path = dir.join("a.txt");
        std::fs::write(&path, b"caf\xe9\nna\xefve\n").unwrap();
        let index = LineIndex::open(&path, &no_progress).unwrap();
        assert!(index.is_latin1());
        assert!(!index.has_crlf());
        assert_eq!(index.line_count(), 2);
        assert_eq!(index.line(0), "café");
        assert_eq!(index.line(1), "naïve");
        assert_eq!(index.raw_line(0), b"caf\xe9");

        let utf8 = dir.join("b.txt");
        std::fs::write(&utf8, "café\n".as_bytes()).unwrap();
        let index = LineIndex::open(&utf8, &no_progress).unwrap();
        assert!(!index.is_latin1());
        assert_eq!(index.line(0), "café");
    }

    #[test]
    fn empty_and_tiny_files() {
        let dir = temp_dir("tiny");
        for (name, bytes) in [
            ("e", &b""[..]),
            ("n", b"\n"),
            ("nn", b"\n\n"),
            ("x", b"x"),
            ("r", b"\r\n"),
        ] {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            check_all(&path, bytes, BLOCK, MAX_BLOCK);
        }
    }

    #[test]
    fn small_blocks_match_naive_split() {
        let dir = temp_dir("small");
        let path = dir.join("a.txt");
        // Mixed line lengths, including lines far longer than the max block and CRLF endings.
        let mut bytes = Vec::new();
        let mut seed = 7u32;
        for i in 0..400 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let len = if i % 37 == 0 {
                300
            } else {
                (seed >> 16) as usize % 40
            };
            bytes.extend((0..len).map(|k| b'a' + ((k + i) % 26) as u8));
            bytes.extend_from_slice(if i % 5 == 0 { b"\r\n" } else { b"\n" });
        }
        bytes.extend_from_slice(b"tail without newline");
        std::fs::write(&path, &bytes).unwrap();
        for (block, max) in [
            (1, 1),
            (1, 7),
            (16, 64),
            (64, 64),
            (100, 1000),
            (BLOCK, MAX_BLOCK),
        ] {
            check_all(&path, &bytes, block, max);
        }
    }

    #[test]
    fn display_cap() {
        let dir = temp_dir("cap");
        let path = dir.join("a.txt");
        let long = "é".repeat(3000); // 6000 bytes
        std::fs::write(&path, format!("{long}\nshort\n")).unwrap();
        let index = LineIndex::open(&path, &no_progress).unwrap();
        let shown = index.line(0);
        assert!(shown.ends_with('\u{2026}'));
        assert_eq!(shown.chars().count(), 2001); // 4000 bytes of "é", then "…"
        assert_eq!(index.raw_line(0).len(), 6000);
        // A split-up long line through the slow path is capped the same way.
        let index = LineIndex::build(&path, &no_progress, 16, 64).unwrap();
        assert_eq!(index.line(0), shown);
        assert_eq!(index.raw_line(0).len(), 6000);
        assert_eq!(index.line(1), "short");
    }

    #[test]
    fn block_boundaries_in_a_3mib_file() {
        let dir = temp_dir("big");
        let path = dir.join("big.txt");
        let mut bytes = Vec::new();
        let mut n = 0u64;
        while bytes.len() < (3 << 20) + 12345 {
            bytes.extend_from_slice(
                format!("line {n} {}\n", "x".repeat((n % 97) as usize)).as_bytes(),
            );
            n += 1;
        }
        std::fs::write(&path, &bytes).unwrap();
        let index = LineIndex::open(&path, &no_progress).unwrap();
        assert_eq!(index.line_count(), n);
        assert!(index.blocks().len() >= 3);
        for b in &index.blocks()[1..] {
            assert!(b.starts_line);
            assert_eq!(bytes[b.offset as usize - 1], b'\n');
            for line in [b.first_line - 1, b.first_line, b.first_line + 1] {
                let want = format!("line {line} {}", "x".repeat((line % 97) as usize));
                assert_eq!(index.line(line), want);
            }
        }
        assert_eq!(
            index.line(n - 1),
            format!("line {} {}", n - 1, "x".repeat(((n - 1) % 97) as usize))
        );
        check_all(&path, &bytes, BLOCK, MAX_BLOCK);
    }

    #[test]
    fn cancel_and_progress() {
        let dir = temp_dir("cancel");
        let path = dir.join("a.txt");
        std::fs::write(&path, "abc\n".repeat(1 << 20)).unwrap(); // 4 MiB
        let err = LineIndex::open(&path, &|_| false).err().unwrap();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        let last = std::cell::Cell::new(0.0);
        LineIndex::open(&path, &|f| {
            last.set(f);
            true
        })
        .unwrap();
        assert_eq!(last.get(), 1.0);
    }

    #[test]
    fn shared_between_threads() {
        fn assert_sync<T: Send + Sync>() {}
        assert_sync::<LineIndex>();
    }
}
