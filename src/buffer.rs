//! One tab's text: a rope (O(log n) edits and line lookups at any size), a selection,
//! undo/redo as groups of edits, and bookmarks that move with their lines.
//! Positions are char indices into the rope. Lines end at '\n' only (CRLF is normalised on load).

use ropey::Rope;
use std::collections::BTreeSet;
use std::ops::Range;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
struct Edit {
    at: usize,
    removed: String,
    inserted: String,
}

#[derive(Clone, Debug)]
struct Group {
    id: u64,
    edits: Vec<Edit>,
    sel_before: (usize, usize),
    sel_after: (usize, usize),
    kind: Coalesce,
    time: Instant,
}

/// How an edit joins the previous undo step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coalesce {
    /// Its own undo step (paste, sort, replace all…).
    None,
    /// Typing: consecutive characters are one step until a pause, a newline or a cursor jump.
    Typing,
    /// Backspace/Delete runs.
    Deleting,
}

pub struct Buffer {
    pub rope: Rope,
    /// Selection: `anchor` is where it started, `cursor` where the caret is.
    pub cursor: usize,
    pub anchor: usize,
    /// Preferred visual column for Up/Down.
    pub goal_col: Option<usize>,
    pub bookmarks: BTreeSet<usize>,
    undo: Vec<Group>,
    redo: Vec<Group>,
    next_id: u64,
    saved_id: u64,
    /// Bumped on every change to the text (highlight caches, find, preview key on it).
    pub version: u64,
    /// The first line whose content changed since the caches last caught up.
    pub dirty_from_line: usize,
    /// Line-level changes since the view last drained them (None = too many: rebuild).
    changes: Option<Vec<LineChange>>,
}

/// Lines `first..=first+removed` were replaced by lines `first..=first+added`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineChange {
    pub first: usize,
    pub removed: usize,
    pub added: usize,
}

impl Default for Buffer {
    fn default() -> Self {
        Self::new("")
    }
}

impl Buffer {
    pub fn new(text: &str) -> Self {
        Buffer {
            rope: Rope::from_str(text),
            cursor: 0,
            anchor: 0,
            goal_col: None,
            bookmarks: BTreeSet::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            next_id: 1,
            saved_id: 0,
            version: 0,
            dirty_from_line: 0,
            changes: Some(Vec::new()),
        }
    }

    /// Line changes since the last call; None when the caller must rebuild everything.
    pub fn take_changes(&mut self) -> Option<Vec<LineChange>> {
        self.changes.replace(Vec::new())
    }

    pub fn len_chars(&self) -> usize {
        self.rope.len_chars()
    }
    pub fn len_lines(&self) -> usize {
        self.rope.len_lines()
    }
    pub fn line_of(&self, pos: usize) -> usize {
        self.rope.char_to_line(pos.min(self.len_chars()))
    }
    pub fn line_start(&self, line: usize) -> usize {
        self.rope.line_to_char(line.min(self.len_lines()))
    }
    /// Chars in the line, without its '\n'.
    pub fn line_len(&self, line: usize) -> usize {
        let l = self.rope.line(line);
        let n = l.len_chars();
        if n > 0 && l.char(n - 1) == '\n' { n - 1 } else { n }
    }
    pub fn line_end(&self, line: usize) -> usize {
        self.line_start(line) + self.line_len(line)
    }
    /// The line's text without its '\n'.
    pub fn line_text(&self, line: usize) -> String {
        let s = self.line_start(line);
        self.rope.slice(s..s + self.line_len(line)).to_string()
    }
    pub fn text(&self) -> String {
        self.rope.to_string()
    }
    pub fn slice(&self, r: Range<usize>) -> String {
        self.rope.slice(r).to_string()
    }

    pub fn selection(&self) -> Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }
    pub fn has_selection(&self) -> bool {
        self.cursor != self.anchor
    }
    pub fn selected_text(&self) -> String {
        self.slice(self.selection())
    }
    pub fn set_cursor(&mut self, pos: usize, extend: bool) {
        self.cursor = pos.min(self.len_chars());
        if !extend {
            self.anchor = self.cursor;
        }
        self.break_coalescing();
    }
    pub fn select(&mut self, anchor: usize, cursor: usize) {
        let n = self.len_chars();
        self.anchor = anchor.min(n);
        self.cursor = cursor.min(n);
        self.break_coalescing();
    }
    /// Lines touched by the selection (a selection ending at a line start excludes that line).
    pub fn selected_lines(&self) -> Range<usize> {
        let r = self.selection();
        let first = self.line_of(r.start);
        let mut last = self.line_of(r.end);
        if r.end > r.start && last > first && r.end == self.line_start(last) {
            last -= 1;
        }
        first..last + 1
    }
    /// Char span of lines [first, last] including the last line's '\n' when there is one.
    pub fn lines_span(&self, lines: Range<usize>) -> Range<usize> {
        let s = self.line_start(lines.start);
        let e = if lines.end >= self.len_lines() { self.len_chars() } else { self.line_start(lines.end) };
        s..e
    }

    pub fn is_modified(&self) -> bool {
        self.undo.last().map(|g| g.id).unwrap_or(0) != self.saved_id
    }
    pub fn mark_saved(&mut self) {
        self.saved_id = self.undo.last().map(|g| g.id).unwrap_or(0);
    }
    fn break_coalescing(&mut self) {
        if let Some(g) = self.undo.last_mut() {
            g.kind = Coalesce::None;
        }
    }

    /// Low-level: change the rope and keep bookmarks on their lines. No undo record.
    fn apply_raw(&mut self, at: usize, remove_len: usize, insert: &str) {
        let first_line = self.line_of(at);
        let removed_lines = if remove_len > 0 {
            self.line_of(at + remove_len) - first_line
        } else {
            0
        };
        if remove_len > 0 {
            self.rope.remove(at..at + remove_len);
        }
        if !insert.is_empty() {
            self.rope.insert(at, insert);
        }
        let added_lines = insert.bytes().filter(|&b| b == b'\n').count();
        if removed_lines != 0 || added_lines != 0 {
            // Later bookmarks shift. Inside the replaced block a mark stays on the same line
            // offset while the new text still has that line (replace all, sort a selection);
            // lines that were joined away lose theirs.
            let delta = added_lines as isize - removed_lines as isize;
            let old: Vec<usize> = self.bookmarks.iter().copied().collect();
            self.bookmarks.clear();
            for b in old {
                if b <= first_line {
                    self.bookmarks.insert(b);
                } else if b > first_line + removed_lines {
                    self.bookmarks.insert((b as isize + delta) as usize);
                } else if b - first_line <= added_lines {
                    self.bookmarks.insert(b);
                }
            }
        }
        if let Some(c) = &mut self.changes {
            if c.len() > 4096 {
                self.changes = None;
            } else {
                c.push(LineChange { first: first_line, removed: removed_lines, added: added_lines });
            }
        }
        self.version += 1;
        self.dirty_from_line = self.dirty_from_line.min(first_line);
    }

    /// Replaces `range` with `text` as an undoable edit; the caret lands after the inserted text.
    pub fn replace(&mut self, range: Range<usize>, text: &str, coalesce: Coalesce) {
        let n = self.len_chars();
        let range = range.start.min(n)..range.end.min(n);
        if range.is_empty() && text.is_empty() {
            return;
        }
        let removed = self.slice(range.clone());
        let sel_before = (self.anchor, self.cursor);
        self.apply_raw(range.start, range.len(), text);
        let caret = range.start + text.chars().count();
        self.anchor = caret;
        self.cursor = caret;
        self.goal_col = None;
        let edit = Edit { at: range.start, removed, inserted: text.to_string() };
        self.redo.clear();
        let now = Instant::now();
        if coalesce != Coalesce::None && !text.contains('\n') {
            if let Some(g) = self.undo.last_mut() {
                let recent = now.duration_since(g.time) < Duration::from_millis(1200);
                let adjacent = g.edits.last().is_some_and(|e| match coalesce {
                    Coalesce::Typing => e.removed.is_empty() && e.at + e.inserted.chars().count() == edit.at,
                    Coalesce::Deleting => e.inserted.is_empty() && edit.inserted.is_empty()
                        && (edit.at + edit.removed.chars().count() == e.at || edit.at == e.at),
                    Coalesce::None => false,
                });
                if g.kind == coalesce && recent && adjacent && g.id != self.saved_id {
                    g.edits.push(edit);
                    g.sel_after = (self.anchor, self.cursor);
                    g.time = now;
                    return;
                }
            }
        }
        let id = self.next_id;
        self.next_id += 1;
        self.undo.push(Group {
            id,
            edits: vec![edit],
            sel_before,
            sel_after: (self.anchor, self.cursor),
            kind: coalesce,
            time: now,
        });
    }

    /// Replaces the selection (typing, paste).
    pub fn insert(&mut self, text: &str, coalesce: Coalesce) {
        let r = self.selection();
        let c = if r.is_empty() { coalesce } else { Coalesce::None };
        self.replace(r, text, c);
    }

    pub fn undo(&mut self) -> bool {
        let Some(mut g) = self.undo.pop() else { return false };
        for e in g.edits.iter().rev() {
            self.apply_raw(e.at, e.inserted.chars().count(), &e.removed);
        }
        (self.anchor, self.cursor) = g.sel_before;
        g.kind = Coalesce::None;
        self.redo.push(g);
        self.goal_col = None;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(g) = self.redo.pop() else { return false };
        for e in &g.edits {
            self.apply_raw(e.at, e.removed.chars().count(), &e.inserted);
        }
        (self.anchor, self.cursor) = g.sel_after;
        self.undo.push(g);
        self.goal_col = None;
        true
    }

    pub fn toggle_bookmark(&mut self, line: usize) -> bool {
        if !self.bookmarks.remove(&line) {
            self.bookmarks.insert(line);
            true
        } else {
            false
        }
    }
    pub fn next_bookmark(&self, line: usize, forward: bool) -> Option<usize> {
        if forward {
            self.bookmarks.range(line + 1..).next().or_else(|| self.bookmarks.iter().next()).copied()
        } else {
            self.bookmarks.range(..line).next_back().or_else(|| self.bookmarks.iter().next_back()).copied()
        }
    }

    /// Replaces whole lines `lines` with `new_text` (which must end with '\n' when the span did),
    /// as one undo step, and selects the new lines.
    pub fn replace_lines(&mut self, lines: Range<usize>, new_text: &str) {
        let span = self.lines_span(lines);
        let start = span.start;
        self.replace(span, new_text, Coalesce::None);
        let end = start + new_text.chars().count();
        self.anchor = start;
        self.cursor = end;
        if let Some(g) = self.undo.last_mut() {
            g.sel_after = (start, end);
        }
    }
}

/// Literal search over the document text. Returns char ranges, at most `limit`.
pub fn find_all(text: &str, needle: &str, case_sensitive: bool, whole_word: bool, limit: usize) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    if needle.is_empty() {
        return out;
    }
    let pattern = format!("{}{}", if case_sensitive { "" } else { "(?i)" }, regex::escape(needle));
    let Ok(re) = regex::Regex::new(&pattern) else { return out };
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    // Byte → char conversion by walking forward incrementally.
    let mut last_byte = 0usize;
    let mut last_char = 0usize;
    for m in re.find_iter(text) {
        if whole_word {
            let before = text[..m.start()].chars().next_back();
            let after = text[m.end()..].chars().next();
            if before.is_some_and(is_word) || after.is_some_and(is_word) {
                continue;
            }
        }
        last_char += text[last_byte..m.start()].chars().count();
        last_byte = m.start();
        let len = m.as_str().chars().count();
        out.push(last_char..last_char + len);
        if out.len() >= limit {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_undo_redo_and_modified() {
        let mut b = Buffer::new("hello\nworld\n");
        assert!(!b.is_modified());
        b.set_cursor(5, false);
        b.insert("!", Coalesce::Typing);
        b.insert("!", Coalesce::Typing);
        assert_eq!(b.text(), "hello!!\nworld\n");
        assert!(b.is_modified());
        b.undo();
        assert_eq!(b.text(), "hello\nworld\n");
        assert!(!b.is_modified());
        b.redo();
        assert_eq!(b.text(), "hello!!\nworld\n");
        b.mark_saved();
        assert!(!b.is_modified());
        b.undo();
        assert!(b.is_modified());
    }

    #[test]
    fn typing_after_save_is_a_new_step() {
        let mut b = Buffer::new("");
        b.insert("a", Coalesce::Typing);
        b.mark_saved();
        b.insert("b", Coalesce::Typing);
        b.undo();
        assert_eq!(b.text(), "a");
        assert!(!b.is_modified());
    }

    #[test]
    fn bookmarks_follow_lines() {
        let mut b = Buffer::new("a\nb\nc\nd\n");
        b.toggle_bookmark(2); // "c"
        b.toggle_bookmark(1); // "b"
        b.set_cursor(0, false);
        b.insert("x\ny\n", Coalesce::None);
        assert_eq!(b.bookmarks.iter().copied().collect::<Vec<_>>(), vec![3, 4]);
        // Join "b" into the previous line: its mark vanishes, "c" shifts up.
        let s = b.line_start(3);
        b.replace(s - 1..s, "", Coalesce::None);
        assert_eq!(b.bookmarks.iter().copied().collect::<Vec<_>>(), vec![3]);
        assert_eq!(b.line_text(3), "c");
    }

    #[test]
    fn replacing_a_block_keeps_its_marks() {
        let mut b = Buffer::new("a\nb\nc\nd\n");
        b.toggle_bookmark(1);
        b.toggle_bookmark(2);
        let n = b.len_chars();
        b.replace(0..n, "A\nB\nC\nD\n", Coalesce::None);
        assert_eq!(b.bookmarks.iter().copied().collect::<Vec<_>>(), vec![1, 2]);
    }

    #[test]
    fn line_helpers() {
        let b = Buffer::new("ab\r\ncd");
        // '\r' is not a line break: CRLF is normalised before text gets here.
        assert_eq!(b.len_lines(), 2);
        assert_eq!(b.line_len(0), 3);
        assert_eq!(b.line_text(1), "cd");
        let mut b = Buffer::new("one\ntwo\nthree\n");
        b.select(1, 9);
        assert_eq!(b.selected_lines(), 0..3);
        b.select(0, 8);
        assert_eq!(b.selected_lines(), 0..2);
        assert_eq!(b.lines_span(0..2), 0..8);
    }

    #[test]
    fn find_options() {
        let t = "Foo foo food_x ünï foo";
        assert_eq!(find_all(t, "foo", false, false, 100).len(), 4);
        assert_eq!(find_all(t, "foo", true, false, 100).len(), 3);
        assert_eq!(find_all(t, "foo", false, true, 100).len(), 3);
        let r = find_all(t, "foo", true, true, 100);
        assert_eq!(r.last().unwrap().clone(), 19..22);
    }

    #[test]
    fn big_document_edits_are_fast() {
        let mut s = String::new();
        for i in 0..400_000 {
            s.push_str(&format!("line {i} with some text to make it realistic\n"));
        }
        let mut b = Buffer::new(&s);
        b.toggle_bookmark(399_000);
        let t = Instant::now();
        for i in 0..1000 {
            let p = b.line_start(200_000 + i);
            b.set_cursor(p, false);
            b.insert("x", Coalesce::Typing);
            b.insert("\n", Coalesce::Typing);
        }
        let dt = t.elapsed();
        assert!(dt < Duration::from_millis(500), "2000 edits took {dt:?}");
        assert!(b.bookmarks.contains(&400_000));
    }
}
