//! The text editor widget. It lays out and paints only the rows on screen, so a
//! 400,000-line file costs the same per frame as a 40-line one. Highlight states are
//! propagated incrementally with a time budget; word wrap keeps a per-line row count
//! that is patched from the buffer's change log instead of recomputed.

use crate::buffer::{Buffer, Coalesce};
use crate::editops;
use crate::highlight::{self, Highlighter, Kind, LineState};
use crate::theme::{blend, Theme};
use eframe::egui::{
    self, text::CCursor, text::LayoutJob, Align2, Color32, CornerRadius, Event, EventFilter, FontFamily,
    FontId, Key, Modifiers, Pos2, Rect, Sense, Stroke, TextFormat, Vec2,
};
use std::ops::Range;
use std::time::{Duration, Instant};
use unicode_width::UnicodeWidthChar;

pub const TAB_WIDTH: usize = 4;
/// Lines longer than this are drawn plain (no colours) and sliced to what is on screen.
const LONG_LINE: usize = 20_000;
/// Files above this many chars are not coloured (propagation is incremental, so this is generous).
pub const HIGHLIGHT_LIMIT: usize = 64_000_000;

#[derive(Clone, Copy)]
pub struct Options {
    pub font_size: f32,
    pub wrap: bool,
    pub line_numbers: bool,
    pub highlight_line: bool,
    pub vivid: bool,
}

/// What happened in the widget this frame, for the window to react to.
#[derive(Default)]
pub struct Output {
    pub changed: bool,
    pub status: Option<String>,
    pub error: Option<String>,
    pub context_menu: bool,
}

/// Per-tab view state.
pub struct View {
    /// First visible visual row (fractional rows allowed while scrolling).
    pub scroll_row: f64,
    pub scroll_x: f32,
    pub reveal_cursor: bool,
    /// Ctrl+click line anchor (whole-line selection with Shift+click).
    pub line_anchor: Option<usize>,
    /// The line of the last plain click. Find next/previous and Go to line move the caret
    /// without replacing it, so Shift+click selects from the clicked line to the one found.
    /// Typing or moving the caret with the keyboard drops it.
    pub click_anchor: Option<usize>,
    pub indent_unit: String,
    hl_states: Vec<LineState>,
    hl_valid: usize,
    hl_version: u64,
    hl_language: String,
    pub highlighter: Highlighter,
    wrap: Option<WrapMap>,
    drag: Option<Drag>,
    scrollbar_drag: Option<f32>,
    last_click: Option<(Instant, Pos2, u32)>,
    /// Where the primary button went down and the (char, line) under it at that moment. egui
    /// reports the drag a few frames later; if the text is still gliding from a scroll by then,
    /// a fresh hit test would anchor the selection on a different line.
    press_hit: Option<(Pos2, usize, usize)>,
    /// The rows as last painted (buffer version, editor rect, rows). Clicks and drags are
    /// hit-tested against these: they are what the user saw and pointed at. This frame's rows
    /// may already have moved (a wheel or touchpad scroll, the drag auto-scroll), which put a
    /// selection's ends one or more lines away from the lines under the pointer.
    shown: Option<(u64, Rect, Vec<RowLayout>)>,
    /// The last drag selection: when it ended, where the pointer was, its drag kind (with the
    /// anchor) and the buffer version. A touchpad drag ends when the finger lifts at the edge
    /// of the pad; a new drag from that same spot soon after continues the selection.
    drag_end: Option<(Instant, Pos2, Drag, u64)>,
    /// The scroll row of the last painted frame (what `shown` was laid out at).
    pub painted_row: f64,
    pub cols_visible: usize,
    pub rows_visible: usize,
    pub has_focus: bool,
}

#[derive(Clone)]
enum Drag {
    Chars(usize),
    Words(Range<usize>),
    Lines(usize),
}

struct WrapMap {
    cols: usize,
    rows: Vec<u32>,
    /// prefix[i] = rows before line i.
    prefix: Vec<u64>,
}

impl View {
    /// First and last line with at least half a row showing in the last painted frame.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn shown_lines(&self) -> Option<(usize, usize)> {
        let (_, rect, rows) = self.shown.as_ref()?;
        let h = rows.get(1).map(|r| r.y - rows[0].y).unwrap_or(rect.height());
        let mut seen = rows.iter().filter(|r| r.y + h * 0.5 >= rect.top() && r.y + h * 0.5 <= rect.bottom()).map(|r| r.line);
        let first = seen.next()?;
        Some((first, seen.last().unwrap_or(first)))
    }
    /// Top of the painted row that shows `line`, if it is on screen.
    #[cfg(test)]
    pub fn line_y(&self, line: usize) -> Option<f32> {
        self.shown.as_ref()?.2.iter().find(|r| r.line == line).map(|r| r.y)
    }
    pub fn new(language: &str) -> Self {
        View {
            scroll_row: 0.0,
            scroll_x: 0.0,
            reveal_cursor: true,
            line_anchor: None,
            click_anchor: None,
            indent_unit: "    ".into(),
            hl_states: vec![0],
            hl_valid: 0,
            hl_version: u64::MAX,
            hl_language: language.into(),
            highlighter: Highlighter::new(language),
            wrap: None,
            drag: None,
            scrollbar_drag: None,
            last_click: None,
            press_hit: None,
            shown: None,
            drag_end: None,
            painted_row: 0.0,
            cols_visible: 80,
            rows_visible: 30,
            has_focus: false,
        }
    }

    pub fn set_language(&mut self, language: &str) {
        if self.hl_language != language {
            self.hl_language = language.into();
            self.highlighter = Highlighter::new(language);
            self.hl_valid = 0;
            self.hl_states.truncate(1);
        }
    }
}

/// Display cells of a char at cell `col` (tabs to the next stop).
fn cell_width(c: char, col: usize) -> usize {
    if c == '\t' { TAB_WIDTH - col % TAB_WIDTH } else { c.width().unwrap_or(1).max(1) }
}

/// Row starts (char offsets) of one line wrapped at `cols` cells, preferring to break after spaces.
pub fn wrap_breaks(line: &str, cols: usize) -> Vec<usize> {
    let cols = cols.max(8);
    let mut breaks = vec![0usize];
    let mut col = 0usize;
    let mut row_col_start = 0usize;
    let mut last_space: Option<(usize, usize)> = None; // (char idx after space, col after)
    for (i, c) in line.chars().enumerate() {
        let w = cell_width(c, col);
        if col + w - row_col_start > cols && i > *breaks.last().unwrap() {
            match last_space {
                Some((idx, at_col)) if idx > *breaks.last().unwrap() => {
                    breaks.push(idx);
                    row_col_start = at_col;
                }
                _ => {
                    breaks.push(i);
                    row_col_start = col;
                }
            }
            last_space = None;
        }
        col += w;
        if c == ' ' || c == '\t' {
            last_space = Some((i + 1, col));
        }
    }
    breaks
}

fn wrap_rows(line: &str, cols: usize) -> u32 {
    // Fast path: short ASCII-ish lines need no break computation.
    if line.len() <= cols && !line.contains('\t') {
        return 1;
    }
    wrap_breaks(line, cols).len() as u32
}

impl WrapMap {
    fn build(buf: &Buffer, cols: usize) -> Self {
        let n = buf.len_lines();
        let mut rows = Vec::with_capacity(n);
        let mut line = String::new();
        for l in buf.rope.lines() {
            line.clear();
            for chunk in l.chunks() {
                line.push_str(chunk);
            }
            if line.ends_with('\n') {
                line.pop();
            }
            rows.push(wrap_rows(&line, cols));
        }
        if rows.len() < n {
            rows.resize(n, 1);
        }
        let mut m = WrapMap { cols, rows, prefix: Vec::new() };
        m.rebuild_prefix();
        m
    }
    fn rebuild_prefix(&mut self) {
        self.prefix.clear();
        self.prefix.reserve(self.rows.len() + 1);
        let mut acc = 0u64;
        for &r in &self.rows {
            self.prefix.push(acc);
            acc += r as u64;
        }
        self.prefix.push(acc);
    }
    fn total(&self) -> u64 {
        *self.prefix.last().unwrap_or(&0)
    }
    fn line_of_row(&self, row: u64) -> usize {
        match self.prefix.binary_search(&row) {
            Ok(i) => i.min(self.rows.len().saturating_sub(1)),
            Err(i) => i.saturating_sub(1),
        }
    }
}

/// Visual rows: one per line without wrap.
struct Rows<'a> {
    wrap: Option<&'a WrapMap>,
    lines: usize,
}
impl Rows<'_> {
    fn total(&self) -> u64 {
        self.wrap.map(|w| w.total()).unwrap_or(self.lines as u64)
    }
    fn first_row_of(&self, line: usize) -> u64 {
        self.wrap.map(|w| w.prefix[line.min(w.rows.len())]).unwrap_or(line as u64)
    }
    fn line_of_row(&self, row: u64) -> usize {
        match self.wrap {
            Some(w) => w.line_of_row(row),
            None => (row as usize).min(self.lines.saturating_sub(1)),
        }
    }
}

fn sync_caches(buf: &mut Buffer, view: &mut View, cols: usize, wrap_on: bool) {
    let changes = buf.take_changes();
    if view.hl_version != buf.version {
        view.hl_valid = view.hl_valid.min(buf.dirty_from_line);
        view.hl_states.truncate(view.hl_valid + 1);
        buf.dirty_from_line = usize::MAX;
        view.hl_version = buf.version;
    }
    if !wrap_on {
        view.wrap = None;
        return;
    }
    let rebuild = match (&mut view.wrap, changes) {
        (Some(w), Some(changes)) if w.cols == cols => {
            if !changes.is_empty() {
                for c in changes {
                    let end = (c.first + c.removed + 1).min(w.rows.len());
                    let start = c.first.min(w.rows.len());
                    let new: Vec<u32> = (c.first..=c.first + c.added)
                        .map(|l| if l < buf.len_lines() { wrap_rows(&buf.line_text(l), cols) } else { 1 })
                        .collect();
                    w.rows.splice(start..end, new);
                }
                // Later changes in the log were computed against the final text, so re-measure
                // the lines they touched once more and fix the count to the real number of lines.
                w.rows.resize(buf.len_lines(), 1);
                w.rebuild_prefix();
            }
            false
        }
        _ => true,
    };
    if rebuild {
        view.wrap = Some(WrapMap::build(buf, cols));
    }
}

/// States at the start of each line up to `upto`, within a time budget. True when done.
fn propagate_highlight(buf: &Buffer, view: &mut View, upto: usize, budget: Duration) -> bool {
    let start = Instant::now();
    let upto = upto.min(buf.len_lines());
    let mut out = Vec::new();
    let mut n = 0;
    while view.hl_valid < upto {
        let l = view.hl_valid;
        let text = buf.line_text(l);
        let st = view.hl_states[l];
        let next = if text.len() > LONG_LINE {
            st
        } else {
            out.clear();
            view.highlighter.highlight_line(&text, st, &mut out)
        };
        view.hl_states.push(next);
        view.hl_valid += 1;
        n += 1;
        if n % 256 == 0 && start.elapsed() > budget {
            return false;
        }
    }
    true
}

fn style_format(kind: Option<Kind>, theme: &Theme, vivid: bool, font: &FontId, fg: Color32) -> TextFormat {
    let mut f = TextFormat { font_id: font.clone(), color: fg, ..Default::default() };
    if let Some(k) = kind {
        let s = highlight::style_of(k, theme, vivid);
        f.color = s.color;
        // Real bold / italic faces (same advance width in JetBrainsMono, so columns stay put).
        if s.bold {
            f.font_id = FontId::new(font.size, FontFamily::Name("mono-bold".into()));
        } else if s.italic {
            f.font_id = FontId::new(font.size, FontFamily::Name("mono-italic".into()));
        }
        if s.underline {
            f.underline = Stroke::new(1.0, s.color);
        }
        if s.strike {
            f.strikethrough = Stroke::new(1.0, s.color);
        }
        if let Some(bg) = s.background {
            f.background = bg;
        }
    }
    f
}

/// One visual row ready to paint and hit-test.
#[derive(Clone)]
struct RowLayout {
    line: usize,
    /// Char range of the row within the document.
    chars: Range<usize>,
    galley: std::sync::Arc<egui::Galley>,
    /// Offset in the galley's text of the row start (tabs expanded => galley index != char index).
    /// Maps char index within row -> galley char index.
    map: Vec<usize>,
    x0: f32,
    y: f32,
}

impl RowLayout {
    fn x_of(&self, pos: usize) -> f32 {
        let i = pos.saturating_sub(self.chars.start).min(self.map.len() - 1);
        self.x0 + self.galley.pos_from_cursor(CCursor::new(self.map[i])).min.x
    }
    fn pos_at(&self, x: f32) -> usize {
        let cc = self.galley.cursor_from_pos(Vec2::new(x - self.x0, 1.0));
        let gi = cc.index.0;
        // map is monotonic; find the char whose galley index is closest.
        let i = match self.map.binary_search(&gi) {
            Ok(i) => i,
            // Inside an expanded tab: snap to whichever side is nearer.
            Err(i) if i > 0 && i < self.map.len() => {
                if gi - self.map[i - 1] <= self.map[i] - gi { i - 1 } else { i }
            }
            Err(i) => i.min(self.map.len() - 1),
        };
        (self.chars.start + i).min(self.chars.end)
    }
}

pub fn monospace(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut egui::Ui,
    id: egui::Id,
    buf: &mut Buffer,
    view: &mut View,
    opts: Options,
    theme: &Theme,
    matches: &[Range<usize>],
    current_match: Option<usize>,
    read_only: bool,
    highlight_on: bool,
) -> Output {
    let mut out = Output::default();
    let font = monospace(opts.font_size);
    let (cw, row_h) = ui.fonts_mut(|f| (f.glyph_width(&font, 'M'), f.row_height(&font)));
    let row_h = (row_h * 1.25).round();
    let rect = ui.available_rect_before_wrap();
    let response = ui.interact(rect, id, Sense::click_and_drag());
    ui.advance_cursor_after_rect(rect);
    if response.clicked() || response.drag_started() || response.secondary_clicked() {
        response.request_focus();
    }
    let has_focus = response.has_focus();
    view.has_focus = has_focus;
    if has_focus {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(id, EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: false })
        });
    }

    // Geometry.
    let digits = (buf.len_lines().max(1) as f64).log10().floor() as usize + 1;
    let gutter_w = if opts.line_numbers { (digits.max(3) as f32 + 2.5) * cw } else { cw * 1.2 };
    let scrollbar_w = 20.0;
    let text_rect = Rect::from_min_max(
        Pos2::new(rect.left() + gutter_w + cw * 0.6, rect.top()),
        Pos2::new(rect.right() - scrollbar_w, rect.bottom()),
    );
    let cols = ((text_rect.width() / cw).floor() as usize).max(8);
    view.cols_visible = cols;
    view.rows_visible = ((rect.height() / row_h).floor() as usize).max(1);

    // ---- Input (keys before layout so the frame shows the result) ----
    if has_focus {
        handle_keys(ui, buf, view, &mut out, read_only, opts);
    }
    sync_caches(buf, view, cols, opts.wrap);

    let wrap_map = view.wrap.take();
    let rows = Rows { wrap: wrap_map.as_ref(), lines: buf.len_lines() };
    let total_rows = rows.total();
    let page = (rect.height() / row_h) as f64;
    let max_scroll = (total_rows as f64 - page + 1.0).max(0.0);

    // Wheel.
    if response.hovered() || ui.rect_contains_pointer(rect) {
        // Ctrl+wheel zoom is handled for the whole window in App::raw_input_hook.
        let (delta, zoom_mod) = ui.input(|i| (i.smooth_scroll_delta, i.modifiers.ctrl || i.modifiers.command));
        if !zoom_mod {
            view.scroll_row -= (delta.y / row_h) as f64;
            if !opts.wrap {
                view.scroll_x = (view.scroll_x - delta.x).max(0.0);
            }
        }
    }

    // Keep the caret in view after keyboard moves.
    let cursor_line = buf.line_of(buf.cursor);
    if view.reveal_cursor {
        view.reveal_cursor = false;
        let (row_in_line, x_cells) = caret_row_and_cells(buf, view, opts.wrap, cols);
        let crow = rows.first_row_of(cursor_line) as f64 + row_in_line as f64;
        if crow < view.scroll_row {
            view.scroll_row = crow;
        } else if crow > view.scroll_row + page - 1.5 {
            view.scroll_row = crow - page + 1.5;
        }
        if !opts.wrap {
            let x = x_cells as f32 * cw;
            if x < view.scroll_x {
                view.scroll_x = (x - text_rect.width() * 0.3).max(0.0);
            } else if x > view.scroll_x + text_rect.width() - cw * 2.0 {
                view.scroll_x = x - text_rect.width() * 0.7;
            }
        }
    }
    view.scroll_row = view.scroll_row.clamp(0.0, max_scroll);
    if opts.wrap {
        view.scroll_x = 0.0;
    }

    // ---- Highlight states up to the last visible line ----
    let first_row = view.scroll_row.floor() as u64;
    let last_row = (view.scroll_row + page + 1.0).ceil() as u64;
    let first_line = rows.line_of_row(first_row);
    let last_line = rows.line_of_row(last_row.min(total_rows.saturating_sub(1))).min(buf.len_lines() - 1);
    let colour = highlight_on && buf.len_chars() <= HIGHLIGHT_LIMIT && view.hl_language != "plain";
    let mut states_ready = true;
    if colour {
        states_ready = propagate_highlight(buf, view, last_line + 1, Duration::from_millis(12));
        if !states_ready {
            ui.ctx().request_repaint();
        }
    }

    // ---- Lay out visible rows ----
    let fg = theme.foreground();
    let mut layouts: Vec<RowLayout> = Vec::new();
    let mut spans: Vec<(Range<usize>, Kind)> = Vec::new();
    let y_off = (view.scroll_row - first_row as f64) as f32 * row_h;
    let painted_row = view.scroll_row;
    let mut row_idx = rows.first_row_of(first_line);
    for line in first_line..=last_line {
        let text = buf.line_text(line);
        let line_start = buf.line_start(line);
        let long = text.len() > LONG_LINE;
        spans.clear();
        if colour && !long {
            let st = if line < view.hl_states.len() { view.hl_states[line] } else { 0 };
            view.highlighter.highlight_line(&text, st, &mut spans);
        }
        let breaks = if opts.wrap { wrap_breaks(&text, cols) } else { vec![0] };
        let nchars = text.chars().count();
        // byte offset of every char boundary (for span lookup)
        let char_bytes: Vec<usize> = text.char_indices().map(|(b, _)| b).chain(std::iter::once(text.len())).collect();
        for (bi, &bstart) in breaks.iter().enumerate() {
            let bend = breaks.get(bi + 1).copied().unwrap_or(nchars);
            if row_idx + 1 < first_row || row_idx > last_row {
                row_idx += 1;
                continue;
            }
            // Horizontal slice for very long unwrapped lines.
            let (mut s, mut e) = (bstart, bend);
            let mut x_cells_start = 0usize;
            if !opts.wrap && nchars > 2000 {
                let want = (view.scroll_x / cw) as usize;
                let mut col = 0;
                let mut i = 0;
                let chars: Vec<char> = text.chars().collect();
                while i < chars.len() && col + cell_width(chars[i], col) <= want.saturating_sub(8) {
                    col += cell_width(chars[i], col);
                    i += 1;
                }
                s = i;
                x_cells_start = col;
                let mut c2 = col;
                let mut j = i;
                while j < chars.len() && c2 < want + cols + 16 {
                    c2 += cell_width(chars[j], c2);
                    j += 1;
                }
                e = j;
            }
            // Build the row's galley: tabs expanded, coloured sections.
            let mut job = LayoutJob::default();
            let mut map = Vec::with_capacity(e - s + 1);
            let mut gi = 0usize;
            let mut col = x_cells_start;
            // Columns are counted from the line start so tab stops stay put across rows.
            if opts.wrap && s > 0 {
                col = 0;
                for c in text[..char_bytes[s]].chars() {
                    col += cell_width(c, col);
                }
            }
            let row_col0 = col;
            let mut piece = String::new();
            let mut piece_kind: Option<Kind> = None;
            let mut span_i = 0usize;
            let flush = |job: &mut LayoutJob, piece: &mut String, kind: Option<Kind>| {
                if !piece.is_empty() {
                    job.append(piece, 0.0, style_format(kind, theme, opts.vivid, &font, fg));
                    piece.clear();
                }
            };
            for ci in s..e {
                let b = char_bytes[ci];
                while span_i < spans.len() && spans[span_i].0.end <= b {
                    span_i += 1;
                }
                let kind = spans.get(span_i).filter(|sp| sp.0.start <= b).map(|sp| sp.1);
                if kind != piece_kind {
                    flush(&mut job, &mut piece, piece_kind);
                    piece_kind = kind;
                }
                let c = text[b..].chars().next().unwrap();
                map.push(gi);
                let w = cell_width(c, col);
                if c == '\t' {
                    for _ in 0..w {
                        piece.push(' ');
                    }
                    gi += w;
                } else if c.is_control() {
                    piece.push('\u{FFFD}');
                    gi += 1;
                } else {
                    piece.push(c);
                    gi += 1;
                }
                col += w;
            }
            flush(&mut job, &mut piece, piece_kind);
            map.push(gi);
            if job.sections.is_empty() {
                job.append("", 0.0, TextFormat { font_id: font.clone(), color: fg, ..Default::default() });
            }
            job.wrap.max_width = f32::INFINITY;
            let galley = ui.painter().layout_job(job);
            let y = rect.top() + (row_idx as f32 - first_row as f32) * row_h - y_off;
            let x0 = text_rect.left() - view.scroll_x + row_col0 as f32 * cw
                - if opts.wrap { row_col0 as f32 * cw } else { 0.0 };
            layouts.push(RowLayout { line, chars: line_start + s..line_start + e, galley, map, x0, y });
            row_idx += 1;
        }
    }

    // ---- Mouse ----
    let pointer = ui.input(|i| i.pointer.interact_pos());
    let mods = ui.input(|i| i.modifiers);
    // Rows as the user saw them (last painted frame) when the text has not changed since.
    let shown = view.shown.take().filter(|(v, r, rows)| *v == buf.version && *r == rect && !rows.is_empty()).map(|(_, _, rows)| rows);
    let on_screen: &[RowLayout] = shown.as_deref().unwrap_or(&layouts);
    let hit = |p: Pos2, layouts: &[RowLayout]| -> Option<(usize, usize)> {
        // Past the top or bottom edge (a drag that auto-scrolls): the edge row the user can
        // read (at least half of it shows), not a row laid out beyond the edge.
        let p = if rect.y_range().contains(p.y) { p } else { Pos2::new(p.x, p.y.clamp(rect.top() + row_h * 0.5, rect.bottom() - row_h * 0.5)) };
        let l = layouts
            .iter()
            .min_by(|a, b| {
                let da = if p.y < a.y { a.y - p.y } else if p.y > a.y + row_h { p.y - a.y - row_h } else { 0.0 };
                let db = if p.y < b.y { b.y - p.y } else if p.y > b.y + row_h { p.y - b.y - row_h } else { 0.0 };
                da.partial_cmp(&db).unwrap()
            })?;
        Some((l.pos_at(p.x), l.line))
    };
    let in_gutter = |p: Pos2| p.x < text_rect.left() - cw * 0.3;
    let sb_rect = Rect::from_min_max(Pos2::new(rect.right() - scrollbar_w, rect.top()), rect.max);

    if let Some(p) = ui.input(|i| if i.pointer.primary_pressed() { i.pointer.press_origin() } else { None }) {
        view.press_hit = if rect.contains(p) { hit(p, on_screen).map(|(pos, line)| (p, pos, line)) } else { None };
    }

    if response.drag_started() || response.clicked() || response.secondary_clicked() {
        // egui reports a drag only once the pointer has moved a few pixels, so the current
        // position is already past where the button went down: anchor at the press point.
        let press = ui.input(|i| i.pointer.press_origin());
        if let Some(p) = press.or_else(|| response.interact_pointer_pos()) {
            if sb_rect.contains(p) && total_rows as f64 > page {
                // Clicking the track away from the thumb jumps there (thumb centred on the pointer).
                let (ty, th) = thumb_geom(rect, page, total_rows, view.scroll_row, max_scroll);
                if p.y < ty || p.y > ty + th {
                    let t = ((p.y - rect.top() - th / 2.0) / (rect.height() - th).max(1.0)).clamp(0.0, 1.0);
                    view.scroll_row = t as f64 * max_scroll;
                }
                view.scrollbar_drag = Some(p.y);
            } else if response.secondary_clicked() {
                out.context_menu = true;
                if let Some((pos, _)) = hit(p, on_screen) {
                    let sel = buf.selection();
                    if !(sel.start <= pos && pos <= sel.end && buf.has_selection()) {
                        buf.set_cursor(pos, false);
                    }
                }
            } else if let Some((pos, line)) = view
                .press_hit
                .filter(|(pp, _, _)| *pp == p)
                .map(|(_, pos, line)| (pos, line))
                .or_else(|| hit(p, on_screen))
            {
                let now = Instant::now();
                // A touchpad drag (tap-and-drag) stops when the finger lifts at the edge of the
                // pad; the next drag then starts where the pointer stayed. Continue the same
                // selection instead of starting a new one there.
                let resume = if response.drag_started() { view.drag_end.take() } else { None }.filter(|(t, ep, _, v)| {
                    !mods.ctrl
                        && !mods.shift
                        && *v == buf.version
                        && now.duration_since(*t) < Duration::from_millis(2500)
                        && ep.distance(p) < row_h * 1.5
                });
                if let Some((_, _, d, _)) = resume {
                    match &d {
                        Drag::Chars(a) => buf.select(*a, pos),
                        Drag::Words(w) => {
                            let w2 = editops::word_at(buf, pos);
                            if pos < w.start { buf.select(w.end, w2.start) } else { buf.select(w.start, w2.end.max(w.end)) }
                        }
                        Drag::Lines(a) => select_lines(buf, *a, line),
                    }
                    view.drag = Some(d);
                    view.last_click = None;
                    buf.goal_col = None;
                } else {
                let clicks = match view.last_click {
                    Some((t, lp, n)) if now.duration_since(t) < Duration::from_millis(400) && lp.distance(p) < 6.0 => n % 3 + 1,
                    _ => 1,
                };
                view.last_click = Some((now, p, clicks));
                let gutter = in_gutter(p);
                if gutter && !mods.ctrl && !mods.shift && response.drag_started() {
                    // Dragging down the line numbers selects whole lines.
                    view.line_anchor = None;
                    select_lines(buf, line, line);
                    view.drag = Some(Drag::Lines(line));
                } else if gutter && !mods.ctrl && !mods.shift {
                    let added = buf.toggle_bookmark(line);
                    out.status = Some(if added { format!("Bookmarked line {}", line + 1) } else { format!("Removed the bookmark on line {}", line + 1) });
                    view.drag = None;
                } else if mods.ctrl && mods.shift {
                    let from = view.line_anchor.unwrap_or_else(|| anchor_line(buf));
                    view.line_anchor = Some(from);
                    select_lines(buf, from, line);
                    view.drag = Some(Drag::Lines(from));
                } else if mods.ctrl {
                    view.line_anchor = Some(line);
                    buf.set_cursor(if gutter { buf.line_start(line) } else { pos }, false);
                    out.status = Some(format!("Line {} marked. Shift+click another line to select the lines between.", line + 1));
                    view.drag = None;
                } else if mods.shift {
                    // Shift+click on another line selects whole lines, both ends included: the
                    // line the selection started on through the clicked line. A character range
                    // there would cut the first and last lines (an email split in two, or the
                    // last line left out when the click lands at its start).
                    let from = range_start_line(buf, view);
                    if view.line_anchor.is_some() || from != line {
                        select_lines(buf, from, line);
                        view.drag = Some(Drag::Lines(from));
                    } else {
                        let a = buf.anchor;
                        buf.select(a, pos);
                        view.drag = Some(Drag::Chars(a));
                    }
                } else {
                    view.line_anchor = None;
                    view.click_anchor = if clicks == 1 { Some(line) } else { None };
                    match clicks {
                        2 => {
                            let w = editops::word_at(buf, pos);
                            buf.select(w.start, w.end);
                            view.drag = Some(Drag::Words(w));
                        }
                        3 => {
                            select_lines(buf, line, line);
                            view.drag = Some(Drag::Lines(line));
                        }
                        _ => {
                            buf.set_cursor(pos, false);
                            view.drag = Some(Drag::Chars(pos));
                        }
                    }
                }
                buf.goal_col = None;
                }
            }
        }
    }
    // The release frame counts too: the text may have moved since the last drag frame.
    let dragging = response.dragged();
    if dragging || response.drag_stopped() {
        if let Some(start_y) = view.scrollbar_drag {
            if let (Some(p), true) = (pointer, dragging) {
                // The thumb follows the pointer one-to-one.
                let (_, th) = thumb_geom(rect, page, total_rows, view.scroll_row, max_scroll);
                let frac = (p.y - start_y) / (rect.height() - th).max(1.0);
                view.scroll_row = (view.scroll_row + frac as f64 * max_scroll).clamp(0.0, max_scroll);
                view.scrollbar_drag = Some(p.y);
            }
        } else if let (Some(d), Some(p)) = (view.drag.clone(), pointer) {
            // Auto-scroll when dragging past the edges: the further past, the faster (rows per
            // second, so the speed does not depend on the frame rate).
            let past = if p.y < rect.top() { p.y - rect.top() } else if p.y > rect.bottom() { p.y - rect.bottom() } else { 0.0 };
            if dragging && past != 0.0 {
                let dt = ui.input(|i| i.stable_dt).clamp(0.001, 0.1) as f64;
                let rows_per_sec = (12.0 + (past.abs() / row_h) as f64 * 12.0).min(400.0);
                view.scroll_row = (view.scroll_row + past.signum() as f64 * rows_per_sec * dt).clamp(0.0, max_scroll);
                ui.ctx().request_repaint();
            }
            // Without wrap, dragging past the left or right edge scrolls sideways.
            if dragging && !opts.wrap && !matches!(d, Drag::Lines(_)) {
                let row_end = layouts
                    .iter()
                    .find(|l| p.y >= l.y && p.y < l.y + row_h)
                    .map(|l| l.x_of(l.chars.end))
                    .unwrap_or(f32::INFINITY);
                if p.x > text_rect.right() && row_end > text_rect.right() - cw {
                    view.scroll_x += cw;
                    ui.ctx().request_repaint();
                } else if p.x < text_rect.left() && view.scroll_x > 0.0 {
                    view.scroll_x = (view.scroll_x - cw).max(0.0);
                    ui.ctx().request_repaint();
                }
            }
            if let Some((pos, line)) = hit(p, on_screen) {
                match d {
                    Drag::Chars(a) => buf.select(a, pos),
                    Drag::Words(w) => {
                        let w2 = editops::word_at(buf, pos);
                        if pos < w.start { buf.select(w.end, w2.start) } else { buf.select(w.start, w2.end.max(w.end)) }
                    }
                    Drag::Lines(a) => select_lines(buf, a, line),
                }
            }
        }
    }
    if response.drag_stopped() {
        if let (Some(d), Some(p)) = (view.drag.take(), pointer) {
            view.drag_end = Some((Instant::now(), p, d, buf.version));
        }
        view.drag = None;
        view.scrollbar_drag = None;
    }
    if response.hovered() {
        if let Some(p) = ui.input(|i| i.pointer.hover_pos()) {
            if !in_gutter(p) && !sb_rect.contains(p) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
            }
        }
    }

    // ---- Paint ----
    let painter = ui.painter_at(rect);
    let sel = buf.selection();
    let sel_lines = if buf.has_selection() { buf.selected_lines() } else { usize::MAX..usize::MAX };
    let sel_color = theme.selection();
    let sel_fill = if sel_color == theme.background() { blend(theme.accent(), theme.background(), 0.7) } else { sel_color };
    let cur_line_fill = blend(theme.foreground(), theme.background(), 0.94).gamma_multiply(0.6);
    let match_fill = theme.warning().gamma_multiply(0.28);
    let match_current = theme.warning().gamma_multiply(0.42);
    let subtle = theme.subtle();
    let accent = theme.accent();

    // Gutter background.
    let gutter_rect = Rect::from_min_max(rect.min, Pos2::new(rect.left() + gutter_w, rect.bottom()));
    painter.rect_filled(gutter_rect, CornerRadius::ZERO, theme.darker_background().gamma_multiply(0.35));

    // Visible matches (binary search to the first visible one, at most 400 boxes).
    let vis_start = layouts.first().map(|l| l.chars.start).unwrap_or(0);
    let vis_end = layouts.last().map(|l| l.chars.end).unwrap_or(0);
    let first_m = matches.partition_point(|m| m.end < vis_start);

    let mut last_line_drawn = usize::MAX;
    for l in &layouts {
        let row_rect = Rect::from_min_size(Pos2::new(text_rect.left() - cw * 0.6, l.y), Vec2::new(text_rect.width() + cw * 0.6, row_h));
        if opts.highlight_line && l.line == cursor_line && !buf.has_selection() {
            painter.rect_filled(row_rect, CornerRadius::ZERO, cur_line_fill);
        }
        // Selection.
        if sel.end > sel.start && sel.start <= l.chars.end && sel.end >= l.chars.start {
            let a = sel.start.max(l.chars.start);
            let b = sel.end.min(l.chars.end);
            let x1 = l.x_of(a);
            let mut x2 = l.x_of(b);
            // Show the selected newline as a little extra width.
            if sel.end > l.chars.end && buf.line_end(l.line) == l.chars.end {
                x2 += cw * 0.6;
            }
            if x2 > x1 {
                painter.rect_filled(Rect::from_min_max(Pos2::new(x1, l.y), Pos2::new(x2, l.y + row_h)), CornerRadius::ZERO, sel_fill);
            }
        }
        // Matches.
        let mut drawn = 0;
        for (mi, m) in matches.iter().enumerate().skip(first_m) {
            if m.start > l.chars.end || m.start > vis_end || drawn > 400 {
                break;
            }
            if m.end < l.chars.start {
                continue;
            }
            let a = m.start.max(l.chars.start);
            let b = m.end.min(l.chars.end);
            let x1 = l.x_of(a);
            let x2 = l.x_of(b).max(x1 + 2.0);
            let fill = if Some(mi) == current_match { match_current } else { match_fill };
            painter.rect_filled(Rect::from_min_max(Pos2::new(x1, l.y + 1.0), Pos2::new(x2, l.y + row_h - 1.0)), CornerRadius::same(2), fill);
            drawn += 1;
        }
        // Text, vertically centred in the row.
        let ty = l.y + (row_h - l.galley.size().y) / 2.0;
        painter.galley(Pos2::new(l.x0, ty), l.galley.clone(), fg);

        // Gutter: line number on the line's first row, a bookmark bar.
        if l.line != last_line_drawn {
            last_line_drawn = l.line;
            let marked = buf.bookmarks.contains(&l.line);
            if marked {
                painter.rect_filled(
                    Rect::from_min_size(Pos2::new(rect.left() + 2.0, l.y + 2.0), Vec2::new(4.0, row_h - 4.0)),
                    CornerRadius::same(2),
                    accent,
                );
            }
            if opts.line_numbers {
                let is_cur = l.line == cursor_line;
                let in_sel = sel_lines.contains(&l.line);
                let color = if in_sel || marked { accent } else if is_cur { fg } else { subtle };
                painter.text(
                    Pos2::new(rect.left() + gutter_w - cw * 0.8, l.y + row_h / 2.0),
                    Align2::RIGHT_CENTER,
                    (l.line + 1).to_string(),
                    font.clone(),
                    color,
                );
            }
        }
    }

    // Caret.
    if has_focus {
        if let Some(l) = layouts.iter().find(|l| l.chars.start <= buf.cursor && buf.cursor <= l.chars.end && l.line == cursor_line && {
            // In wrapped lines, the caret at a break belongs to the next row.
            buf.cursor < l.chars.end || l.chars.end == buf.line_end(l.line)
        }) {
            let x = l.x_of(buf.cursor);
            let blink = ui.input(|i| i.time) % 1.0 < 0.6 || ui.input(|i| i.pointer.any_down());
            if blink && !read_only {
                painter.rect_filled(Rect::from_min_size(Pos2::new(x - 0.5, l.y + 2.0), Vec2::new(2.0, row_h - 4.0)), CornerRadius::ZERO, accent);
            }
            ui.ctx().request_repaint_after(Duration::from_millis(300));
            let cursor_rect = Rect::from_min_size(Pos2::new(x, l.y), Vec2::new(1.0, row_h));
            ui.ctx().output_mut(|o| {
                o.ime = Some(egui::output::IMEOutput {
                    purpose: Default::default(),
                    rect,
                    cursor_rect,
                    should_interrupt_composition: false,
                })
            });
        }
    }

    // Scrollbar.
    if total_rows as f64 > page {
        let h = rect.height();
        let (y, thumb_h) = thumb_geom(rect, page, total_rows, view.scroll_row, max_scroll);
        let hovered = ui.rect_contains_pointer(sb_rect) || view.scrollbar_drag.is_some();
        // A faint track so the bar is easy to find, and a thumb that widens under the pointer.
        if hovered {
            painter.rect_filled(sb_rect.shrink2(Vec2::new(2.0, 0.0)), CornerRadius::same(6), blend(fg, theme.background(), 0.92));
        }
        let color = if hovered { blend(fg, theme.background(), 0.45) } else { blend(fg, theme.background(), 0.68) };
        let inset = if hovered { 2.0 } else { 4.0 };
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(sb_rect.left() + inset, y), Vec2::new(scrollbar_w - inset * 2.0, thumb_h)),
            CornerRadius::same(6),
            color,
        );
        // Bookmarks and the caret on the scrollbar track.
        let mark_y = |line: usize| rect.top() + (rows.first_row_of(line) as f64 / total_rows as f64) as f32 * h;
        for &b in buf.bookmarks.iter().take(2000) {
            painter.hline(sb_rect.x_range(), mark_y(b), Stroke::new(2.0, accent.gamma_multiply(0.8)));
        }
    }
    let _ = states_ready;
    view.wrap = wrap_map;
    view.shown = Some((buf.version, rect, layouts));
    view.painted_row = painted_row;
    out
}

/// The line a selection grows from: the caret's line, or for a selection the line at its
/// anchor end (a whole-line selection made upwards is anchored at the next line's start).
fn anchor_line(buf: &Buffer) -> usize {
    if !buf.has_selection() {
        return buf.line_of(buf.cursor);
    }
    let lines = buf.selected_lines();
    if buf.anchor > buf.cursor { lines.end - 1 } else { lines.start }
}

/// The line a Shift+click or Shift+Enter in Go to line selects from: the Ctrl+click mark,
/// else the last plain click, else the selection's anchor end (or the caret's line).
pub fn range_start_line(buf: &Buffer, view: &View) -> usize {
    view.line_anchor.or(view.click_anchor).unwrap_or_else(|| anchor_line(buf))
}

/// Selects whole lines from `range_start_line` through `line` (Go to line, Shift+Enter).
pub fn select_to_line(buf: &mut Buffer, view: &mut View, line: usize) {
    let from = range_start_line(buf, view);
    select_lines(buf, from, line);
}

fn select_lines(buf: &mut Buffer, a: usize, b: usize) {
    let (s, e) = if a <= b { (a, b) } else { (b, a) };
    let span = buf.lines_span(s..e + 1);
    if a <= b { buf.select(span.start, span.end) } else { buf.select(span.end, span.start) }
}

/// Which wrapped row of its line the caret is on, and its cell column (for reveal / goal column).
fn caret_row_and_cells(buf: &Buffer, _view: &View, wrap: bool, cols: usize) -> (usize, usize) {
    let line = buf.line_of(buf.cursor);
    let col_char = buf.cursor - buf.line_start(line);
    let text = buf.line_text(line);
    let mut cells = 0;
    let mut row_start_char = 0;
    let mut row = 0;
    if wrap {
        let breaks = wrap_breaks(&text, cols);
        row = breaks.iter().rposition(|&b| b <= col_char).unwrap_or(0);
        row_start_char = breaks[row];
    }
    let mut col = 0;
    for (i, c) in text.chars().enumerate() {
        if i == col_char {
            break;
        }
        let w = cell_width(c, col);
        col += w;
        if i >= row_start_char {
            cells += w;
        }
    }
    if !wrap {
        cells = col;
    }
    (row, cells)
}

/// Char position in `line` at display cell `cells` (Up/Down keep the column).
fn pos_at_cells(buf: &Buffer, line: usize, row_start: usize, row_end: usize, cells: usize) -> usize {
    let text = buf.line_text(line);
    let start = buf.line_start(line);
    let mut col = 0;
    let mut acc = 0;
    for (i, c) in text.chars().enumerate() {
        let w = cell_width(c, col);
        col += w;
        if i < row_start {
            continue;
        }
        if i >= row_end || acc + w / 2 >= cells && acc >= cells.saturating_sub(w / 2) && acc + w > cells {
            return start + i;
        }
        acc += w;
    }
    start + text.chars().count().min(row_end)
}

fn vertical_move(buf: &mut Buffer, view: &View, wrap: bool, cols: usize, delta: isize, extend: bool) {
    let (row, cells) = caret_row_and_cells(buf, view, wrap, cols);
    let goal = *buf.goal_col.get_or_insert(cells);
    let mut line = buf.line_of(buf.cursor) as isize;
    let mut r = row as isize;
    let mut remaining = delta;
    let breaks_of = |l: usize| if wrap { wrap_breaks(&buf.line_text(l), cols) } else { vec![0] };
    let mut breaks = breaks_of(line as usize);
    while remaining != 0 {
        if remaining > 0 {
            if r + 1 < breaks.len() as isize {
                r += 1;
            } else if (line as usize) + 1 < buf.len_lines() {
                line += 1;
                breaks = breaks_of(line as usize);
                r = 0;
            } else {
                // Past the end: go to the end of the document.
                let n = buf.len_chars();
                buf.cursor = n;
                if !extend { buf.anchor = n; }
                return;
            }
            remaining -= 1;
        } else {
            if r > 0 {
                r -= 1;
            } else if line > 0 {
                line -= 1;
                breaks = breaks_of(line as usize);
                r = breaks.len() as isize - 1;
            } else {
                buf.cursor = 0;
                if !extend { buf.anchor = 0; }
                return;
            }
            remaining += 1;
        }
    }
    let l = line as usize;
    let rs = breaks[r as usize];
    let re = breaks.get(r as usize + 1).copied().unwrap_or(usize::MAX);
    let pos = pos_at_cells(buf, l, rs, re, goal);
    let pos = if re != usize::MAX && pos >= buf.line_start(l) + re { buf.line_start(l) + re - 1 } else { pos };
    buf.cursor = pos;
    if !extend {
        buf.anchor = pos;
    }
}

fn handle_keys(ui: &mut egui::Ui, buf: &mut Buffer, view: &mut View, out: &mut Output, read_only: bool, opts: Options) {
    let events = ui.input(|i| i.events.clone());
    let cols = view.cols_visible;
    let page = view.rows_visible.saturating_sub(2).max(1) as isize;
    let language = view.hl_language.clone();
    let unit = view.indent_unit.clone();
    for ev in events {
        let before = buf.version;
        let cur_before = (buf.cursor, buf.anchor);
        match ev {
            Event::Text(t) if !read_only => {
                if t.chars().all(|c| !c.is_control()) && !t.is_empty() {
                    buf.insert(&t, Coalesce::Typing);
                }
            }
            Event::Ime(egui::ImeEvent::Commit(t)) if !read_only => buf.insert(&t, Coalesce::None),
            Event::Copy => {
                out.status = Some(editops::copy_summary(buf, "Copied"));
                let t = editops::copy_text(buf);
                ui.ctx().copy_text(t);
            }
            Event::Cut if !read_only => {
                out.status = Some(editops::copy_summary(buf, "Cut"));
                let t = editops::cut(buf);
                ui.ctx().copy_text(t);
            }
            Event::Paste(t) if !read_only => {
                let t = t.replace("\r\n", "\n");
                buf.insert(&t, Coalesce::None);
            }
            Event::Key { key, pressed: true, modifiers: m, .. } => {
                let shift = m.shift;
                let ctrl = m.ctrl || m.command;
                let n = buf.len_chars();
                match key {
                    Key::ArrowLeft if !m.alt => {
                        let p = if !shift && buf.has_selection() && !ctrl {
                            buf.selection().start
                        } else if ctrl {
                            editops::word_left(buf, buf.cursor)
                        } else {
                            buf.cursor.saturating_sub(1)
                        };
                        buf.cursor = p;
                        if !shift { buf.anchor = p; }
                        buf.goal_col = None;
                    }
                    Key::ArrowRight if !m.alt => {
                        let p = if !shift && buf.has_selection() && !ctrl {
                            buf.selection().end
                        } else if ctrl {
                            editops::word_right(buf, buf.cursor)
                        } else {
                            (buf.cursor + 1).min(n)
                        };
                        buf.cursor = p;
                        if !shift { buf.anchor = p; }
                        buf.goal_col = None;
                    }
                    Key::ArrowUp if m.alt && !read_only => editops::move_lines(buf, true),
                    Key::ArrowDown if m.alt && !read_only => editops::move_lines(buf, false),
                    Key::ArrowUp if ctrl => view.scroll_row -= 1.0,
                    Key::ArrowDown if ctrl => view.scroll_row += 1.0,
                    Key::ArrowUp => vertical_move(buf, view, opts.wrap, cols, -1, shift),
                    Key::ArrowDown => vertical_move(buf, view, opts.wrap, cols, 1, shift),
                    Key::PageUp if !ctrl => {
                        vertical_move(buf, view, opts.wrap, cols, -page, shift);
                        view.scroll_row -= page as f64;
                    }
                    Key::PageDown if !ctrl => {
                        vertical_move(buf, view, opts.wrap, cols, page, shift);
                        view.scroll_row += page as f64;
                    }
                    Key::Home => {
                        let p = if ctrl {
                            0
                        } else {
                            // Smart home: first non-blank, then column 0.
                            let line = buf.line_of(buf.cursor);
                            let s = buf.line_start(line);
                            let text = buf.line_text(line);
                            let ind = text.chars().take_while(|c| *c == ' ' || *c == '\t').count();
                            if buf.cursor == s + ind { s } else { s + ind }
                        };
                        buf.cursor = p;
                        if !shift { buf.anchor = p; }
                        buf.goal_col = None;
                    }
                    Key::End => {
                        let p = if ctrl { n } else { buf.line_end(buf.line_of(buf.cursor)) };
                        buf.cursor = p;
                        if !shift { buf.anchor = p; }
                        buf.goal_col = None;
                    }
                    Key::A if ctrl && !shift => buf.select(0, n),
                    Key::Z if ctrl && !shift && !read_only => {
                        buf.undo();
                    }
                    Key::Y if ctrl && !read_only => {
                        buf.redo();
                    }
                    Key::Z if ctrl && shift && !read_only => {
                        buf.redo();
                    }
                    Key::Backspace if !read_only => {
                        if buf.has_selection() {
                            buf.insert("", Coalesce::None);
                        } else if buf.cursor > 0 {
                            let p = if ctrl {
                                editops::word_left(buf, buf.cursor)
                            } else {
                                // Remove a whole indent unit inside leading spaces.
                                let line = buf.line_of(buf.cursor);
                                let s = buf.line_start(line);
                                let before = buf.slice(s..buf.cursor);
                                if unit != "\t" && !before.is_empty() && before.chars().all(|c| c == ' ') {
                                    let k = before.len() % unit.len();
                                    buf.cursor - if k == 0 { unit.len() } else { k }
                                } else {
                                    buf.cursor - 1
                                }
                            };
                            buf.replace(p..buf.cursor, "", Coalesce::Deleting);
                        }
                    }
                    Key::Delete if !read_only => {
                        if buf.has_selection() {
                            buf.insert("", Coalesce::None);
                        } else if buf.cursor < n {
                            let e = if ctrl { editops::word_right(buf, buf.cursor) } else { buf.cursor + 1 };
                            let c = buf.cursor;
                            buf.replace(c..e, "", Coalesce::Deleting);
                            buf.cursor = c;
                            buf.anchor = c;
                        }
                    }
                    Key::Enter if !read_only && !ctrl && !m.alt => editops::newline(buf, &unit, &language),
                    Key::Tab if !read_only && !ctrl => editops::indent(buf, &unit, shift),
                    Key::D if ctrl && !shift && !read_only => editops::duplicate_lines(buf),
                    Key::Slash if ctrl && !read_only => {
                        if editops::toggle_comment(buf, highlight::line_comment(&language)).is_err() {
                            out.error = Some(format!("{} has no line comments.", highlight::display_name(&language)));
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        if buf.version != before {
            out.changed = true;
            view.line_anchor = None;
            view.click_anchor = None;
            view.reveal_cursor = true;
        } else if (buf.cursor, buf.anchor) != cur_before {
            view.click_anchor = None;
            view.reveal_cursor = true;
        }
    }
}

/// Scroll so `line` is about a third from the top (go to line, find next).
pub fn center_on_line(buf: &Buffer, view: &mut View, line: usize) {
    let row = match &view.wrap {
        Some(w) => w.prefix[line.min(w.rows.len())] as f64,
        None => line as f64,
    };
    let top = row - view.rows_visible as f64 / 3.0;
    let _ = buf;
    view.scroll_row = top.max(0.0);
}

/// Scroll to the caret only if it is off screen; otherwise leave the view alone.
pub fn reveal(view: &mut View) {
    view.reveal_cursor = true;
}

#[allow(dead_code)]
pub fn modifiers_ctrl(m: Modifiers) -> bool {
    m.command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_breaks_prefer_spaces() {
        let b = wrap_breaks("aaaa bbbb cccc", 10);
        assert_eq!(b, vec![0, 10]);
        let b = wrap_breaks(&"x".repeat(25), 10);
        assert_eq!(b, vec![0, 10, 20]);
        assert_eq!(wrap_breaks("", 10), vec![0]);
    }

    #[test]
    fn wrap_map_follows_edits() {
        let mut text = String::new();
        for i in 0..1000 {
            text.push_str(&if i % 3 == 0 { "word ".repeat(30) } else { "short".to_string() });
            text.push('\n');
        }
        let mut buf = Buffer::new(&text);
        let mut view = View::new("plain");
        sync_caches(&mut buf, &mut view, 40, true);
        for i in 0..50 {
            let p = buf.line_start(i * 7);
            buf.set_cursor(p, false);
            buf.insert(&"long text ".repeat(i % 9), Coalesce::None);
            buf.insert("\n", Coalesce::None);
            if i % 5 == 0 {
                buf.undo();
            }
        }
        sync_caches(&mut buf, &mut view, 40, true);
        let fresh = WrapMap::build(&buf, 40);
        assert_eq!(view.wrap.as_ref().unwrap().rows, fresh.rows);
    }
}

/// Scrollbar thumb top and height for a view `rect`.
fn thumb_geom(rect: Rect, page: f64, total_rows: u64, scroll_row: f64, max_scroll: f64) -> (f32, f32) {
    let h = rect.height();
    let thumb_h = ((page / total_rows.max(1) as f64) as f32 * h).clamp(40.0_f32.min(h), h.max(1.0));
    let t = (scroll_row / max_scroll.max(1.0)) as f32;
    (rect.top() + t * (h - thumb_h), thumb_h)
}
