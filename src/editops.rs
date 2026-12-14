//! Editing commands on a Buffer, independent of the window (unit-tested).
//! Each command is one undo step.

use crate::buffer::{Buffer, Coalesce};

/// The file's indent unit: "\t", "  " or "    " (Qt app's detectIndent).
pub fn detect_indent(text: &str, language: &str) -> String {
    if language == "makefile" {
        return "\t".into();
    }
    let (mut tabs, mut two, mut four) = (0usize, 0usize, 0usize);
    for line in text.lines().take(20_000) {
        if line.starts_with('\t') {
            tabs += 1;
            continue;
        }
        let n = line.bytes().take_while(|&b| b == b' ').count();
        if n == 0 || n == line.len() {
            continue;
        }
        if n % 4 == 0 {
            four += 1;
        } else if n % 2 == 0 {
            two += 1;
        }
    }
    if tabs > two + four {
        "\t".into()
    } else if two as f64 > four as f64 * 1.5 && two > 3 {
        "  ".into()
    } else {
        "    ".into()
    }
}

pub fn indent_label(unit: &str) -> String {
    if unit == "\t" { "Tabs".into() } else { format!("Spaces {}", unit.len()) }
}

pub fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Start of the word left of pos (Ctrl+Left / Ctrl+Backspace).
pub fn word_left(b: &Buffer, pos: usize) -> usize {
    let mut p = pos;
    let r = &b.rope;
    while p > 0 && r.char(p - 1).is_whitespace() && r.char(p - 1) != '\n' {
        p -= 1;
    }
    if p > 0 && r.char(p - 1) == '\n' {
        return if p == pos { p - 1 } else { p };
    }
    if p > 0 && is_word_char(r.char(p - 1)) {
        while p > 0 && is_word_char(r.char(p - 1)) {
            p -= 1;
        }
    } else if p > 0 {
        while p > 0 && !is_word_char(r.char(p - 1)) && !r.char(p - 1).is_whitespace() {
            p -= 1;
        }
    }
    p
}

pub fn word_right(b: &Buffer, pos: usize) -> usize {
    let n = b.len_chars();
    let r = &b.rope;
    let mut p = pos;
    if p < n && r.char(p) == '\n' {
        return p + 1;
    }
    if p < n && is_word_char(r.char(p)) {
        while p < n && is_word_char(r.char(p)) {
            p += 1;
        }
    } else if p < n && !r.char(p).is_whitespace() {
        while p < n && !is_word_char(r.char(p)) && !r.char(p).is_whitespace() {
            p += 1;
        }
    }
    while p < n && r.char(p).is_whitespace() && r.char(p) != '\n' {
        p += 1;
    }
    p
}

/// The word under pos (double-click).
pub fn word_at(b: &Buffer, pos: usize) -> std::ops::Range<usize> {
    let n = b.len_chars();
    let r = &b.rope;
    let at = |p: usize| p < n && is_word_char(r.char(p));
    if !at(pos) && !(pos > 0 && at(pos - 1)) {
        return pos..(pos + 1).min(n);
    }
    let mut s = pos;
    while s > 0 && at(s - 1) {
        s -= 1;
    }
    let mut e = pos;
    while at(e) {
        e += 1;
    }
    s..e
}

fn leading_ws(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

/// Enter: newline keeping the indent, one more unit after `{ [ (`, or `:` in python/yaml.
pub fn newline(b: &mut Buffer, unit: &str, language: &str) {
    let pos = b.selection().start;
    let line = b.line_of(pos);
    let text = b.line_text(line);
    let col = pos - b.line_start(line);
    let before: String = text.chars().take(col).collect();
    let mut indent = leading_ws(&before).to_string();
    let t = before.trim_end();
    if t.ends_with(['{', '[', '(']) || (t.ends_with(':') && matches!(language, "python" | "yaml")) {
        indent.push_str(unit);
    }
    b.insert(&format!("\n{indent}"), Coalesce::None);
}

/// Tab / Shift+Tab on the selected lines; Tab with no multi-line selection inserts the unit.
pub fn indent(b: &mut Buffer, unit: &str, outdent: bool) {
    let lines = b.selected_lines();
    let multi = b.has_selection() && lines.len() > 1;
    if !outdent && !multi {
        b.insert(unit, Coalesce::Typing);
        return;
    }
    let span = b.lines_span(lines.clone());
    let old = b.slice(span);
    let mut out = String::with_capacity(old.len() + lines.len() * unit.len());
    for piece in old.split_inclusive('\n') {
        let body = piece.strip_suffix('\n');
        let content = body.unwrap_or(piece);
        if outdent {
            let mut s = content;
            if let Some(r) = s.strip_prefix('\t') {
                s = r;
            } else {
                let n = s.bytes().take_while(|&c| c == b' ').count().min(unit.len().max(1));
                s = &s[n..];
            }
            out.push_str(s);
        } else {
            if !content.trim().is_empty() {
                out.push_str(unit);
            }
            out.push_str(content);
        }
        if body.is_some() {
            out.push('\n');
        }
    }
    if out != old {
        b.replace_lines(lines, &out);
    }
}

/// Ctrl+/: comment or uncomment the selected lines at their smallest indent. Err when the
/// language has no line comment.
pub fn toggle_comment(b: &mut Buffer, prefix: &str) -> Result<(), ()> {
    if prefix.is_empty() {
        return Err(());
    }
    let lines = b.selected_lines();
    let span = b.lines_span(lines.clone());
    let old = b.slice(span);
    let pieces: Vec<&str> = old.split_inclusive('\n').collect();
    let bare = prefix.trim_end();
    let content = |p: &str| p.strip_suffix('\n').unwrap_or(p).to_string();
    let non_blank: Vec<String> = pieces.iter().map(|p| content(p)).filter(|c| !c.trim().is_empty()).collect();
    if non_blank.is_empty() {
        return Ok(());
    }
    let all_commented = non_blank.iter().all(|c| c.trim_start().starts_with(bare));
    let min_indent = non_blank.iter().map(|c| leading_ws(c).len()).min().unwrap_or(0);
    let mut out = String::with_capacity(old.len() + pieces.len() * prefix.len());
    for p in &pieces {
        let c = content(p);
        if c.trim().is_empty() {
            out.push_str(&c);
        } else if all_commented {
            let ws = leading_ws(&c).len();
            let rest = &c[ws..];
            let rest = rest.strip_prefix(prefix).or_else(|| rest.strip_prefix(bare)).unwrap_or(rest);
            out.push_str(&c[..ws]);
            out.push_str(rest);
        } else {
            out.push_str(&c[..min_indent]);
            out.push_str(prefix);
            out.push_str(&c[min_indent..]);
        }
        if p.ends_with('\n') {
            out.push('\n');
        }
    }
    b.replace_lines(lines, &out);
    Ok(())
}

/// Ctrl+D: duplicate the selected lines below themselves.
pub fn duplicate_lines(b: &mut Buffer) {
    let lines = b.selected_lines();
    let span = b.lines_span(lines.clone());
    let mut chunk = b.slice(span.clone());
    let (cur, anc) = (b.cursor, b.anchor);
    if !chunk.ends_with('\n') {
        chunk.insert(0, '\n');
        b.replace(span.end..span.end, &chunk, Coalesce::None);
    } else {
        b.replace(span.end..span.end, &chunk, Coalesce::None);
    }
    let shift = chunk.chars().count();
    b.select(anc + shift, cur + shift);
}

/// Alt+Up / Alt+Down: swap the selected lines with the neighbour line.
pub fn move_lines(b: &mut Buffer, up: bool) {
    let lines = b.selected_lines();
    let last_line = b.len_lines() - 1;
    if (up && lines.start == 0) || (!up && lines.end > last_line) {
        return;
    }
    let block = lines.start..lines.end;
    let (cur, anc) = (b.cursor, b.anchor);
    let (range, neighbour) = if up { (lines.start - 1..lines.end, lines.start - 1) } else { (lines.start..lines.end + 1, lines.end) };
    let mut block_text = b.slice(b.lines_span(block.clone()));
    let mut nb = b.slice(b.lines_span(neighbour..neighbour + 1));
    // The last line has no '\n': move the newline so both pieces keep one.
    if !nb.ends_with('\n') {
        nb.push('\n');
        block_text.pop();
    } else if !block_text.ends_with('\n') {
        block_text.push('\n');
        nb.pop();
    }
    let new = if up { format!("{block_text}{nb}") } else { format!("{nb}{block_text}") };
    b.replace_lines(range, &new);
    let delta = nb.chars().count();
    if up {
        b.select(anc - delta, cur - delta);
    } else {
        b.select(anc + delta, cur + delta);
    }
}

/// Copy of the selected text, or the current line (with '\n') when nothing is selected.
pub fn copy_text(b: &Buffer) -> String {
    if b.has_selection() {
        b.selected_text()
    } else {
        let l = b.line_of(b.cursor);
        b.slice(b.lines_span(l..l + 1))
    }
}

/// What Copy / Cut takes, for the status bar: "Copied 401 lines (100 to 500)".
pub fn copy_summary(b: &Buffer, verb: &str) -> String {
    let lines = if b.has_selection() { b.selected_lines() } else { let l = b.line_of(b.cursor); l..l + 1 };
    let n = lines.end - lines.start;
    if n == 1 {
        let part = if b.has_selection() && b.selection() != b.lines_span(lines.clone()) && b.selection() != (b.line_start(lines.start)..b.line_end(lines.start)) { "part of " } else { "" };
        return format!("{verb} {part}line {}", lines.start + 1);
    }
    // Say so when the first or last line is only partly in: a cut email is easy to miss.
    let sel = b.selection();
    let last = lines.end - 1;
    let first_cut = sel.start != b.line_start(lines.start);
    let last_cut = sel.end != b.lines_span(last..last + 1).end && sel.end != b.line_end(last);
    let note = match (first_cut, last_cut) {
        (true, true) => ", part of the first and last line",
        (true, false) => ", part of the first line",
        (false, true) => ", part of the last line",
        _ => "",
    };
    format!("{verb} {n} lines ({} to {}){note}", lines.start + 1, lines.end)
}

pub fn cut(b: &mut Buffer) -> String {
    let t = copy_text(b);
    if b.has_selection() {
        b.insert("", Coalesce::None);
    } else {
        let l = b.line_of(b.cursor);
        let span = b.lines_span(l..l + 1);
        b.replace(span, "", Coalesce::None);
    }
    t
}

/// Removes (remove_marked=true) or keeps only the bookmarked lines. Returns how many lines went.
pub fn remove_bookmarked(b: &mut Buffer, remove_marked: bool) -> usize {
    if b.bookmarks.is_empty() {
        return 0;
    }
    let text = b.text();
    let mut out = String::with_capacity(text.len());
    let mut removed = 0;
    let mut kept_lines = std::collections::BTreeSet::new();
    let mut new_line = 0;
    for (i, piece) in text.split_inclusive('\n').enumerate() {
        let marked = b.bookmarks.contains(&i);
        if marked == remove_marked {
            removed += 1;
        } else {
            out.push_str(piece);
            if marked {
                kept_lines.insert(new_line);
            }
            new_line += 1;
        }
    }
    if removed == 0 {
        return 0;
    }
    let n = b.len_chars();
    b.replace(0..n, &out, Coalesce::None);
    b.bookmarks = kept_lines;
    b.set_cursor(0, false);
    removed
}

pub fn bookmarked_text(b: &Buffer) -> String {
    let mut out = String::new();
    for &l in &b.bookmarks {
        if l < b.len_lines() {
            out.push_str(&b.line_text(l));
            out.push('\n');
        }
    }
    out
}

/// Bookmarks every line containing a match.
pub fn bookmark_matches(b: &mut Buffer, matches: &[std::ops::Range<usize>]) -> usize {
    let before = b.bookmarks.len();
    for m in matches {
        let l = b.line_of(m.start);
        b.bookmarks.insert(l);
    }
    b.bookmarks.len() - before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comment_toggle() {
        let mut b = Buffer::new("  a\n\n    b\nc");
        b.select(0, b.len_chars());
        toggle_comment(&mut b, "# ").unwrap();
        // The smallest indent is "c"'s (none), so every prefix goes at column 0; blank lines stay.
        assert_eq!(b.text(), "#   a\n\n#     b\n# c");
    }

    #[test]
    fn comment_roundtrip() {
        let mut b = Buffer::new("  a\n    b\n");
        b.select(0, b.len_chars());
        toggle_comment(&mut b, "// ").unwrap();
        assert_eq!(b.text(), "  // a\n  //   b\n");
        toggle_comment(&mut b, "// ").unwrap();
        assert_eq!(b.text(), "  a\n    b\n");
        assert!(toggle_comment(&mut b, "").is_err());
    }

    #[test]
    fn duplicate_and_move() {
        let mut b = Buffer::new("a\nb\nc");
        b.set_cursor(2, false);
        duplicate_lines(&mut b);
        assert_eq!(b.text(), "a\nb\nb\nc");
        assert_eq!(b.line_of(b.cursor), 2);
        move_lines(&mut b, true);
        move_lines(&mut b, true);
        assert_eq!(b.text(), "b\na\nb\nc");
        b.set_cursor(b.len_chars(), false);
        move_lines(&mut b, true);
        assert_eq!(b.text(), "b\na\nc\nb");
        move_lines(&mut b, false);
        assert_eq!(b.text(), "b\na\nc\nb");
        b.undo();
        assert_eq!(b.text(), "b\na\nb\nc");
    }

    #[test]
    fn indent_and_newline() {
        let mut b = Buffer::new("x\ny\n");
        b.select(0, 3);
        indent(&mut b, "    ", false);
        assert_eq!(b.text(), "    x\n    y\n");
        indent(&mut b, "    ", true);
        assert_eq!(b.text(), "x\ny\n");
        let mut b = Buffer::new("  if x {");
        b.set_cursor(b.len_chars(), false);
        newline(&mut b, "  ", "c");
        assert_eq!(b.text(), "  if x {\n    ");
        assert_eq!(detect_indent("a\n  b\n  c\n  d\n  e\n", "c"), "  ");
        assert_eq!(detect_indent("a\n\tb\n", "c"), "\t");
    }

    #[test]
    fn bookmarked_lines() {
        let mut b = Buffer::new("a\nb\nc\nd\n");
        b.toggle_bookmark(1);
        b.toggle_bookmark(3);
        assert_eq!(bookmarked_text(&b), "b\nd\n");
        assert_eq!(remove_bookmarked(&mut b, false), 2);
        assert_eq!(b.text(), "b\nd\n");
        assert_eq!(b.bookmarks.len(), 2);
        b.undo();
        assert_eq!(b.text(), "a\nb\nc\nd\n");
    }

    #[test]
    fn words() {
        let b = Buffer::new("foo.bar  baz");
        assert_eq!(word_right(&b, 0), 3);
        assert_eq!(word_left(&b, 12), 9);
        assert_eq!(word_at(&b, 5), 4..7);
    }
}
