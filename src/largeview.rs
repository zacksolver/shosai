//! The read-only view for files too big for the editor (over 8 MB, or binary).
//! The file is never loaded: LineIndex keeps a checkpoint per megabyte and the view reads
//! only the rows on screen. Indexing, search, sort, dedupe and cut run on a worker thread
//! with progress and Cancel.

use crate::editor::Options;
use crate::fileops::{self, OpError, SearchOptions, SearchResult, SortOrder};
use crate::lineindex::LineIndex;
use crate::linetools::Operation;
use crate::theme::{blend, Theme};
use eframe::egui::{self, Align2, CornerRadius, FontId, Key, Pos2, Rect, Sense, Stroke, Vec2};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Instant;

enum JobResult {
    Indexed(std::io::Result<LineIndex>, String),
    Searched(std::io::Result<SearchResult>, bool /* mark all */),
    Changed(Result<fileops::OpStats, OpError>, String),
    Extracted(Result<fileops::OpStats, OpError>, PathBuf),
}

struct Job {
    label: Arc<Mutex<String>>,
    progress: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
    rx: Receiver<JobResult>,
    started: Instant,
}

pub struct LargeTab {
    path: PathBuf,
    index: Option<Arc<LineIndex>>,
    pub current: u64,
    scroll: f64,
    scroll_x: f32,
    marks: BTreeSet<u64>,
    results: Option<SearchResult>,
    pub results_open: bool,
    searching: bool,
    job: Option<Job>,
    pending_msg: Option<Result<String, String>>,
    pending_copy: Option<String>,
    rows_visible: u64,
    /// Go to line asked for while the file was still being read.
    pending_goto: Option<u64>,
}

impl LargeTab {
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut t = LargeTab {
            path: path.to_path_buf(),
            index: None,
            current: 0,
            scroll: 0.0,
            scroll_x: 0.0,
            marks: BTreeSet::new(),
            results: None,
            results_open: false,
            searching: false,
            job: None,
            pending_msg: None,
            pending_copy: None,
            rows_visible: 30,
            pending_goto: None,
        };
        t.reindex("Opened");
        Ok(t)
    }

    fn start(&mut self, label: &str, work: impl FnOnce(&dyn Fn(f64, &str) -> bool) -> JobResult + Send + 'static) {
        let (tx, rx) = channel();
        let lab = Arc::new(Mutex::new(label.to_string()));
        let progress = Arc::new(AtomicU64::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let (l2, p2, c2) = (lab.clone(), progress.clone(), cancel.clone());
        std::thread::spawn(move || {
            let cb = move |f: f64, text: &str| {
                p2.store(f.to_bits(), Ordering::Relaxed);
                if !text.is_empty() {
                    if let Ok(mut l) = l2.lock() {
                        if l.as_str() != text {
                            *l = text.to_string();
                        }
                    }
                }
                !c2.load(Ordering::Relaxed)
            };
            let _ = tx.send(work(&cb));
        });
        self.job = Some(Job { label: lab, progress, cancel, rx, started: Instant::now() });
    }

    fn reindex(&mut self, verb: &str) {
        let path = self.path.clone();
        let verb = verb.to_string();
        self.start("Reading the file", move |p| {
            let r = LineIndex::open(&path, &|f| p(f, "Reading the file"));
            JobResult::Indexed(r, verb)
        });
    }

    /// The file was renamed on disk.
    pub fn set_path(&mut self, path: PathBuf) {
        self.path = path;
    }

    pub fn line_count(&self) -> u64 {
        self.index.as_ref().map(|i| i.line_count()).unwrap_or(0)
    }
    pub fn mark_count(&self) -> usize {
        self.marks.len()
    }
    pub fn details(&self) -> String {
        let size = std::fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
        let enc = match &self.index {
            Some(i) => format!("{} · {}", if i.is_latin1() { "Latin-1" } else { "UTF-8" }, if i.has_crlf() { "CRLF" } else { "LF" }),
            None => String::new(),
        };
        format!("{} · read-only · {}", fileops::human_size(size), enc)
    }
    pub fn match_summary(&self) -> String {
        if self.searching {
            return "Searching…".into();
        }
        match &self.results {
            Some(r) => format!("{} matches", crate::app::group(r.total)),
            None => String::new(),
        }
    }

    pub fn busy(&self) -> Result<(), String> {
        if self.job.is_some() { Err("Wait for the current task to finish, or cancel it.".into()) } else { Ok(()) }
    }

    pub fn search(&mut self, needle: &str, case: bool, whole: bool) {
        self.run_search(needle, case, whole, false);
    }
    pub fn mark_all_matches(&mut self, needle: &str, case: bool, whole: bool) {
        self.run_search(needle, case, whole, true);
    }
    fn run_search(&mut self, needle: &str, case: bool, whole: bool, mark: bool) {
        if let Err(m) = self.busy() {
            self.pending_msg = Some(Err(m));
            return;
        }
        let Some(index) = self.index.clone() else { return };
        let q = needle.to_string();
        self.searching = true;
        self.start("Searching", move |p| {
            let r = fileops::search(&index, &q, SearchOptions { case_sensitive: case, whole_word: whole, collect_lines: mark }, p);
            JobResult::Searched(r, mark)
        });
    }

    pub fn start_line_tool(&mut self, op: Operation) -> Result<(), String> {
        self.busy()?;
        let path = self.path.clone();
        let (label, order) = match op {
            Operation::SortAz => ("Sorted A→Z", Some(SortOrder::Ascending)),
            Operation::SortZa => ("Sorted Z→A", Some(SortOrder::Descending)),
            Operation::ShortestFirst => ("Sorted shortest first", Some(SortOrder::ShortestFirst)),
            Operation::LongestFirst => ("Sorted longest first", Some(SortOrder::LongestFirst)),
            Operation::RemoveDuplicates => ("Removed duplicates (the file is now sorted)", None),
            Operation::Reverse => return Err("Reverse works in the editor only.".into()),
            Operation::Shuffle => return Err("Shuffle works in the editor only.".into()),
        };
        let label = label.to_string();
        self.start("Sorting", move |p| {
            let r = match order {
                Some(o) => fileops::sort_file(&path, o, p),
                None => fileops::dedupe_file(&path, p),
            };
            JobResult::Changed(r, label)
        });
        Ok(())
    }

    pub fn toggle_mark_current(&mut self) -> String {
        if !self.marks.remove(&self.current) {
            self.marks.insert(self.current);
            format!("Marked line {}", crate::app::group(self.current + 1))
        } else {
            format!("Unmarked line {}", crate::app::group(self.current + 1))
        }
    }
    pub fn clear_marks(&mut self) {
        self.marks.clear();
    }

    /// Copies the marked lines; the text comes back only when it is small enough for the clipboard.
    pub fn copy_marked(&mut self) -> Result<(Option<String>, String), String> {
        self.busy()?;
        if self.marks.is_empty() {
            return Err("No marked lines. Ctrl+B marks the current line.".into());
        }
        let Some(index) = self.index.clone() else { return Err("Still reading the file.".into()) };
        let lines: Vec<u64> = self.marks.iter().copied().collect();
        let out = std::env::temp_dir().join(format!("shosai-marked-{}.txt", std::process::id()));
        let o2 = out.clone();
        self.start("Copying", move |p| JobResult::Extracted(fileops::extract_lines(&index, &lines, &o2, p), o2.clone()));
        Ok((None, "Copying the marked lines…".into()))
    }

    pub fn cut_marked(&mut self) -> Result<(), String> {
        self.busy()?;
        if self.marks.is_empty() {
            return Err("No marked lines.".into());
        }
        let lines: Vec<u64> = self.marks.iter().copied().collect();
        let path = self.path.clone();
        let n = lines.len();
        self.start("Cutting lines", move |p| {
            let r = fileops::remove_lines(&path, &lines, p);
            JobResult::Changed(r, format!("Cut {} lines", crate::app::group(n as u64)))
        });
        Ok(())
    }

    pub fn is_busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn go_to_line(&mut self, n: u64) -> Result<(), String> {
        if self.index.is_none() {
            self.pending_goto = Some(n);
            return Ok(());
        }
        let total = self.line_count();
        if n < 1 || n > total {
            return Err(format!("Use a line number from 1 to {}", crate::app::group(total)));
        }
        self.current = n - 1;
        self.center();
        Ok(())
    }

    fn center(&mut self) {
        self.scroll = (self.current as f64 - self.rows_visible as f64 / 3.0).max(0.0);
    }

    fn poll_job(&mut self) {
        let Some(job) = &self.job else { return };
        let Ok(r) = job.rx.try_recv() else { return };
        let secs = job.started.elapsed().as_secs_f64();
        self.job = None;
        match r {
            JobResult::Indexed(Ok(ix), verb) => {
                let n = ix.line_count();
                self.index = Some(Arc::new(ix));
                self.current = self.current.min(n.saturating_sub(1));
                self.pending_msg = Some(Ok(format!("{verb} {} ({} lines) in {secs:.2} s", self.path.display(), crate::app::group(n))));
                if let Some(g) = self.pending_goto.take() {
                    if let Err(m) = self.go_to_line(g) {
                        self.pending_msg = Some(Err(m));
                    }
                }
            }
            JobResult::Indexed(Err(e), _) => {
                self.pending_msg = Some(Err(if e.kind() == std::io::ErrorKind::Interrupted { "Cancelled reading the file.".into() } else { format!("Could not read {}: {e}", self.path.display()) }));
            }
            JobResult::Searched(r, mark) => {
                self.searching = false;
                match r {
                    Ok(res) => {
                        let msg = if mark {
                            let before = self.marks.len();
                            self.marks.extend(res.match_lines.iter().copied());
                            format!("Marked {} more lines", crate::app::group((self.marks.len() - before) as u64))
                        } else {
                            self.results_open = true;
                            if let Some((l, _)) = res.matches.first() {
                                self.current = *l;
                                self.center();
                            }
                            format!("{} matches in {secs:.2} s{}", crate::app::group(res.total), if res.cancelled { " (cancelled)" } else { "" })
                        };
                        self.results = Some(res);
                        self.pending_msg = Some(Ok(msg));
                    }
                    Err(e) => self.pending_msg = Some(Err(format!("Search failed: {e}"))),
                }
            }
            JobResult::Changed(r, label) => match r {
                Ok(_) => {
                    self.marks.clear();
                    self.results = None;
                    self.index = None;
                    let msg = format!("{label}. The original is kept as {}.bak", self.path.file_name().unwrap_or_default().to_string_lossy());
                    self.reindex(&msg);
                }
                Err(OpError::Cancelled) => self.pending_msg = Some(Ok("Cancelled. The file is unchanged.".into())),
                Err(e) => self.pending_msg = Some(Err(e.to_string())),
            },
            JobResult::Extracted(r, out) => match r {
                Ok(stats) if stats.bytes_out <= 4 << 20 => {
                    let text = std::fs::read(&out).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
                    let _ = std::fs::remove_file(&out);
                    self.pending_copy = Some(text);
                    self.pending_msg = Some(Ok(format!("Copied {} marked lines.", crate::app::group(stats.lines_out))));
                }
                Ok(stats) => {
                    self.pending_msg = Some(Ok(format!("{} lines ({}) are too many for the clipboard; they are in {}", crate::app::group(stats.lines_out), fileops::human_size(stats.bytes_out), out.display())));
                }
                Err(e) => self.pending_msg = Some(Err(e.to_string())),
            },
        }
    }

    /// Draws the view. Returns a status message when something finished.
    pub fn ui(&mut self, ui: &mut egui::Ui, theme: &Theme, opts: Options) -> Option<Result<String, String>> {
        self.poll_job();
        if let Some(t) = self.pending_copy.take() {
            ui.ctx().copy_text(t);
        }
        let font = crate::editor::monospace(opts.font_size);
        let (cw, rh) = ui.fonts_mut(|f| (f.glyph_width(&font, 'M'), f.row_height(&font)));
        let row_h = (rh * 1.25).round().max(22.0);
        let full = ui.available_rect_before_wrap();
        let results_w = if self.results_open && self.results.is_some() { 340.0 } else { 0.0 };
        let rect = Rect::from_min_max(full.min, Pos2::new(full.right() - results_w, full.bottom()));
        let id = ui.scope_id().with("large");
        let resp = ui.interact(rect, id, Sense::click());
        let painter = ui.painter_at(full);
        let total = self.line_count();
        self.rows_visible = ((rect.height() / row_h) as u64).max(1);

        if let Some(index) = self.index.clone() {
            // Keys (only when no text field has focus).
            if ui.ctx().memory(|m| m.focused().is_none()) {
                let page = self.rows_visible.saturating_sub(2).max(1);
                let before = self.current;
                ui.input(|i| {
                    if i.key_pressed(Key::ArrowDown) { self.current = (self.current + 1).min(total.saturating_sub(1)); }
                    if i.key_pressed(Key::ArrowUp) { self.current = self.current.saturating_sub(1); }
                    if i.key_pressed(Key::PageDown) { self.current = (self.current + page).min(total.saturating_sub(1)); }
                    if i.key_pressed(Key::PageUp) { self.current = self.current.saturating_sub(page); }
                    if i.key_pressed(Key::Home) { self.current = 0; }
                    if i.key_pressed(Key::End) { self.current = total.saturating_sub(1); }
                });
                let copy = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
                if copy {
                    let raw = index.raw_line(self.current);
                    ui.ctx().copy_text(crate::lineindex::decode(&raw, index.is_latin1()));
                    self.pending_msg = Some(Ok(format!("Copied line {}", crate::app::group(self.current + 1))));
                }
                // Keep the current row on screen after a key moved it (the wheel and scrollbar move freely).
                let cur = self.current as f64;
                if self.current != before && cur < self.scroll { self.scroll = cur; }
                if self.current != before && cur > self.scroll + self.rows_visible as f64 - 2.0 { self.scroll = cur - self.rows_visible as f64 + 2.0; }
            }
            if ui.rect_contains_pointer(rect) {
                let d = ui.input(|i| i.smooth_scroll_delta);
                self.scroll -= (d.y / row_h) as f64;
                self.scroll_x = (self.scroll_x - d.x).max(0.0);
            }
            let max = (total as f64 - self.rows_visible as f64 + 1.0).max(0.0);
            self.scroll = self.scroll.clamp(0.0, max);

            // Numbers are shown with thousands commas, so measure the formatted width.
            let digits = crate::app::group(total.max(1)).len();
            let gutter = (digits.max(3) as f32 + 2.5) * cw;
            painter.rect_filled(Rect::from_min_max(rect.min, Pos2::new(rect.left() + gutter, rect.bottom())), CornerRadius::ZERO, theme.darker_background().gamma_multiply(0.35));
            let first = self.scroll.floor() as u64;
            let off = (self.scroll - first as f64) as f32 * row_h;
            let subtle = theme.subtle();
            for k in 0..=self.rows_visible + 1 {
                let line = first + k;
                if line >= total {
                    break;
                }
                let y = rect.top() + k as f32 * row_h - off;
                if line == self.current {
                    painter.rect_filled(Rect::from_min_size(Pos2::new(rect.left() + gutter, y), Vec2::new(rect.width() - gutter, row_h)), CornerRadius::ZERO, blend(theme.accent(), theme.background(), 0.85));
                }
                let marked = self.marks.contains(&line);
                if marked {
                    painter.circle_filled(Pos2::new(rect.left() + 8.0, y + row_h / 2.0), 3.5, theme.accent());
                }
                painter.text(Pos2::new(rect.left() + gutter - cw * 0.8, y + row_h / 2.0), Align2::RIGHT_CENTER, crate::app::group(line + 1), font.clone(), if marked || line == self.current { theme.accent() } else { subtle });
                let text: String = index.line(line).chars().map(|c| if c == '\t' { ' ' } else if c.is_control() { '\u{FFFD}' } else { c }).collect();
                let skip = (self.scroll_x / cw) as usize;
                let shown: String = text.chars().skip(skip).take((rect.width() / cw) as usize + 2).collect();
                painter.text(Pos2::new(rect.left() + gutter + cw * 0.6, y + row_h / 2.0), Align2::LEFT_CENTER, shown, font.clone(), theme.foreground());
            }
            if resp.clicked() {
                if let Some(p) = resp.interact_pointer_pos() {
                    let line = first + ((p.y - rect.top() + off) / row_h) as u64;
                    if line < total {
                        self.current = line;
                        if p.x < rect.left() + gutter {
                            self.toggle_mark_current();
                        }
                    }
                }
                ui.ctx().memory_mut(|m| m.surrender_focus(ui.ctx().memory(|m| m.focused()).unwrap_or(id)));
            }
            // Scrollbar: wide enough to grab, click the track to jump, thumb follows the pointer.
            if total > self.rows_visible {
                let h = rect.height();
                let th = ((self.rows_visible as f64 / total as f64) as f32 * h).clamp(40.0_f32.min(h), h);
                let y = rect.top() + (self.scroll / max.max(1.0)) as f32 * (h - th);
                let sb = Rect::from_min_max(Pos2::new(rect.right() - 20.0, rect.top()), rect.max);
                let sresp = ui.interact(sb, id.with("sb"), Sense::click_and_drag());
                let hot = sresp.hovered() || sresp.dragged();
                if let Some(p) = sresp.interact_pointer_pos() {
                    if (sresp.clicked() || sresp.drag_started()) && (p.y < y || p.y > y + th) {
                        let t = ((p.y - rect.top() - th / 2.0) / (h - th).max(1.0)).clamp(0.0, 1.0);
                        self.scroll = t as f64 * max;
                    }
                }
                if sresp.dragged() {
                    self.scroll = (self.scroll + (sresp.drag_delta().y / (h - th).max(1.0)) as f64 * max).clamp(0.0, max);
                }
                let y = rect.top() + (self.scroll / max.max(1.0)) as f32 * (h - th);
                if hot {
                    painter.rect_filled(sb.shrink2(Vec2::new(2.0, 0.0)), CornerRadius::same(6), blend(theme.foreground(), theme.background(), 0.92));
                }
                let inset = if hot { 2.0 } else { 4.0 };
                let col = blend(theme.foreground(), theme.background(), if hot { 0.45 } else { 0.68 });
                painter.rect_filled(Rect::from_min_size(Pos2::new(sb.left() + inset, y), Vec2::new(20.0 - inset * 2.0, th)), CornerRadius::same(6), col);
            }
        }

        // Results panel.
        if results_w > 0.0 {
            let r = Rect::from_min_max(Pos2::new(full.right() - results_w, full.top()), full.max);
            painter.rect_filled(r, CornerRadius::ZERO, theme.darker_background().gamma_multiply(0.5));
            painter.vline(r.left(), r.y_range(), Stroke::new(1.0, blend(theme.foreground(), theme.background(), 0.85)));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(8.0)));
            if let Some(res) = &self.results {
                if res.truncated {
                    child.label(egui::RichText::new(format!("First {} of {} matches", crate::app::group(res.matches.len() as u64), crate::app::group(res.total))).color(theme.subtle()));
                }
                let mut jump = None;
                egui::ScrollArea::vertical().auto_shrink(false).show_rows(&mut child, 20.0, res.matches.len(), |ui, range| {
                    for (l, t) in &res.matches[range] {
                        let label = format!("{:>8}  {}", crate::app::group(l + 1), t.trim());
                        if ui.add(egui::Label::new(egui::RichText::new(label).font(FontId::monospace(12.5))).truncate().sense(Sense::click())).clicked() {
                            jump = Some(*l);
                        }
                    }
                });
                if let Some(l) = jump {
                    self.current = l;
                    self.center();
                }
            }
        }

        // Busy overlay with progress and Cancel.
        if let Some(job) = &self.job {
            let frac = f64::from_bits(job.progress.load(Ordering::Relaxed)).clamp(0.0, 1.0) as f32;
            let label = job.label.lock().map(|l| l.clone()).unwrap_or_default();
            let c = full.center();
            let b = Rect::from_center_size(c, Vec2::new(380.0, 110.0));
            painter.rect_filled(b, CornerRadius::same(theme.radius.min(10.0) as u8), theme.background());
            painter.rect_stroke(b, CornerRadius::same(theme.radius.min(10.0) as u8), Stroke::new(1.0, blend(theme.foreground(), theme.background(), 0.8)), egui::StrokeKind::Inside);
            painter.text(b.left_top() + Vec2::new(18.0, 22.0), Align2::LEFT_CENTER, format!("{label}… {:.0}%", frac * 100.0), FontId::proportional(14.0), theme.foreground());
            let bar = Rect::from_min_size(b.left_top() + Vec2::new(18.0, 42.0), Vec2::new(344.0, 6.0));
            painter.rect_filled(bar, CornerRadius::same(3), theme.lighter_background());
            painter.rect_filled(Rect::from_min_size(bar.min, Vec2::new(344.0 * frac, 6.0)), CornerRadius::same(3), theme.accent());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(b.left_top() + Vec2::new(18.0, 62.0), Vec2::new(344.0, 32.0))));
            if child.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                job.cancel.store(true, Ordering::Relaxed);
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
        } else if self.index.is_none() {
            painter.text(full.center(), Align2::CENTER_CENTER, "Drop a text file here", FontId::proportional(15.0), theme.subtle());
        }
        ui.advance_cursor_after_rect(full);
        self.pending_msg.take()
    }
}
