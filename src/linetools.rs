//! Reshaping operations on text held in the editor (port of Shosai's linetools.cpp). The
//! large-file versions in `fileops` stream from disk; these work on a string so the editor can
//! undo them.
#![allow(dead_code)]

use std::cmp::Ordering;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    /// A to Z, natural order ("file2" before "file10"), case-insensitive.
    SortAz,
    /// Z to A.
    SortZa,
    /// By length in characters; ties keep their original order.
    ShortestFirst,
    /// By length in characters; ties keep their original order.
    LongestFirst,
    /// Keeps the first copy of every line, in place.
    RemoveDuplicates,
    /// Last line first.
    Reverse,
    /// Random order (a fresh one every time).
    Shuffle,
}

impl Operation {
    /// The C++ numbering (LineTools::Operation), for settings and menus.
    pub fn from_index(index: i32) -> Option<Operation> {
        Some(match index {
            0 => Operation::SortAz,
            1 => Operation::SortZa,
            2 => Operation::ShortestFirst,
            3 => Operation::LongestFirst,
            4 => Operation::RemoveDuplicates,
            5 => Operation::Reverse,
            6 => Operation::Shuffle,
            _ => return None,
        })
    }
}

/// Length the way a person counts it: characters (code points), not bytes.
pub fn visible_length(line: &str) -> usize {
    line.chars().count()
}

/// Applies the operation to every line of `text` (lines split on `\n`). A trailing newline stays
/// a trailing newline instead of turning into an empty line that sorts to the top.
pub fn transform(text: &str, op: Operation) -> String {
    if text.is_empty() {
        return String::new();
    }
    let (body, trailing_newline) = match text.strip_suffix('\n') {
        Some(body) => (body, true),
        None => (text, false),
    };
    let mut lines: Vec<&str> = body.split('\n').collect();

    match op {
        Operation::SortAz => lines.sort_by(|a, b| natural_cmp(a, b)),
        Operation::SortZa => lines.sort_by(|a, b| natural_cmp(b, a)),
        Operation::ShortestFirst => lines.sort_by_cached_key(|l| visible_length(l)),
        Operation::LongestFirst => {
            lines.sort_by_cached_key(|l| std::cmp::Reverse(visible_length(l)))
        }
        Operation::RemoveDuplicates => {
            let mut seen = HashSet::with_capacity(lines.len());
            lines.retain(|l| seen.insert(*l));
        }
        Operation::Reverse => lines.reverse(),
        Operation::Shuffle => shuffle_lines(&mut lines, time_seed()),
    }

    let mut result = lines.join("\n");
    if trailing_newline {
        result.push('\n');
    }
    result
}

/// A seed that changes on every call (time plus a counter), so each Shuffle gives a new order.
fn time_seed() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering as AO};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    nanos ^ COUNTER.fetch_add(0x9E37_79B9_7F4A_7C15, AO::Relaxed) ^ (std::process::id() as u64) << 32
}

/// Fisher–Yates with a SplitMix64 generator. When the lines are not all equal, a result that
/// matches the input is reshuffled (up to a few times), so the click always visibly changes
/// something on files with more than one distinct line.
pub fn shuffle_lines<T: PartialEq + Clone>(lines: &mut [T], seed: u64) {
    let mut state = seed;
    let mut next = move || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };
    let original: Option<Vec<T>> = if lines.len() < 64 { Some(lines.to_vec()) } else { None };
    for _ in 0..8 {
        for i in (1..lines.len()).rev() {
            let j = (next() % (i as u64 + 1)) as usize;
            lines.swap(i, j);
        }
        match &original {
            Some(o) if o.as_slice() == &*lines && o.iter().any(|l| *l != o[0]) => continue,
            _ => break,
        }
    }
}

/// Natural, case-insensitive order standing in for QCollator (numeric mode, case-insensitive):
/// runs of ASCII digits compare by value, letters compare without case and with common Latin
/// accents folded to their base letter, punctuation and spaces come before digits, digits before
/// letters. Lines equal that way fall back to accents, then to plain code point order, so
/// "apple" and "Apple" still land in a fixed order.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    primary_cmp(a, b)
        .then_with(|| a.chars().map(lower).cmp(b.chars().map(lower)))
        .then_with(|| a.cmp(b))
}

#[derive(Clone, Copy)]
enum Token<'a> {
    /// Digits with leading zeros removed.
    Number(&'a str),
    Char(char),
}

struct Tokens<'a> {
    rest: &'a str,
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;
    fn next(&mut self) -> Option<Token<'a>> {
        let c = self.rest.chars().next()?;
        if c.is_ascii_digit() {
            let end = self
                .rest
                .bytes()
                .position(|b| !b.is_ascii_digit())
                .unwrap_or(self.rest.len());
            let digits = &self.rest[..end];
            self.rest = &self.rest[end..];
            Some(Token::Number(digits.trim_start_matches('0')))
        } else {
            self.rest = &self.rest[c.len_utf8()..];
            Some(Token::Char(c))
        }
    }
}

/// 0: spaces, punctuation and symbols; 1: numbers; 2: letters (and other alphanumerics).
fn class(c: char) -> u8 {
    if c.is_alphanumeric() { 2 } else { 0 }
}

fn token_cmp(a: Token, b: Token) -> Ordering {
    match (a, b) {
        (Token::Number(x), Token::Number(y)) => x.len().cmp(&y.len()).then_with(|| x.cmp(y)),
        (Token::Number(_), Token::Char(c)) => 1.cmp(&class(c)),
        (Token::Char(c), Token::Number(_)) => class(c).cmp(&1),
        (Token::Char(x), Token::Char(y)) => (class(x), base(x)).cmp(&(class(y), base(y))),
    }
}

fn primary_cmp(a: &str, b: &str) -> Ordering {
    let mut x = Tokens { rest: a };
    let mut y = Tokens { rest: b };
    loop {
        match (x.next(), y.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(p), Some(q)) => match token_cmp(p, q) {
                Ordering::Equal => {}
                other => return other,
            },
        }
    }
}

fn lower(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    let mut it = c.to_lowercase();
    match (it.next(), it.next()) {
        (Some(l), None) => l,
        _ => c,
    }
}

// Base letters for U+00E0..=U+00FF and U+0100..=U+017F; '.' keeps the char as it is.
const LATIN1_BASE: &[u8; 32] = b"aaaaaa.ceeeeiiii.nooooo.ouuuuy.y";
const LATIN_EXT_A_BASE: &[u8; 128] = b"aaaaaaccccccccddddeeeeeeeeeegggggggghhhhiiiiiiiiii..jjkkkllllllllllnnnnnnn..oooooo..rrrrrrsssssssstttttt\
uuuuuuuuuuuuwwyyyzzzzzzs";

/// Lowercase, with the accent dropped for Latin letters.
fn base(c: char) -> char {
    let l = lower(c);
    let code = l as u32;
    let mapped = match code {
        0xE0..=0xFF => LATIN1_BASE[(code - 0xE0) as usize],
        0x100..=0x17F => LATIN_EXT_A_BASE[(code - 0x100) as usize],
        _ => b'.',
    };
    if mapped == b'.' { l } else { mapped as char }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_sort() {
        let text = "file10\nfile2\nFile1\nfile02\nb\nA\na\n";
        assert_eq!(
            transform(text, Operation::SortAz),
            "A\na\nb\nFile1\nfile02\nfile2\nfile10\n"
        );
        assert_eq!(
            transform(text, Operation::SortZa),
            "file10\nfile2\nfile02\nFile1\nb\na\nA\n"
        );
        // Digits before letters, punctuation before digits, accents next to their base letter.
        assert_eq!(
            transform("zeta\nécu\neau\n9\n-x\n", Operation::SortAz),
            "-x\n9\neau\nécu\nzeta\n"
        );
        assert_eq!(
            transform("x100\nx99\nx0100\n", Operation::SortAz),
            "x99\nx0100\nx100\n"
        );
    }

    #[test]
    fn trailing_newline_kept() {
        assert_eq!(transform("b\na\n", Operation::SortAz), "a\nb\n");
        assert_eq!(transform("b\na", Operation::SortAz), "a\nb");
        assert_eq!(transform("b\n\na\n", Operation::SortAz), "\na\nb\n");
        assert_eq!(transform("", Operation::Reverse), "");
        assert_eq!(transform("\n", Operation::Reverse), "\n");
        assert_eq!(
            transform("one\ntwo\nthree\n", Operation::Reverse),
            "three\ntwo\none\n"
        );
    }

    #[test]
    fn length_and_duplicates() {
        let text = "ccc\nbb\nééé\na\ndd\n";
        assert_eq!(
            transform(text, Operation::ShortestFirst),
            "a\nbb\ndd\nccc\nééé\n"
        );
        assert_eq!(
            transform(text, Operation::LongestFirst),
            "ccc\nééé\nbb\ndd\na\n"
        );
        assert_eq!(
            transform("b\na\nb\nA\na\n", Operation::RemoveDuplicates),
            "b\na\nA\n"
        );
        assert_eq!(visible_length("héllo👋"), 6);
    }

    #[test]
    fn tables() {
        assert_eq!(base('É'), 'e');
        assert_eq!(base('ž'), 'z');
        assert_eq!(base('Ł'), 'l');
        assert_eq!(base('ſ'), 's');
        assert_eq!(base('ø'), 'o');
        assert_eq!(base('æ'), 'æ');
        assert_eq!(Operation::from_index(5), Some(Operation::Reverse));
    }

    #[test]
    fn shuffle_keeps_every_line_and_changes_the_order() {
        let text: String = (0..200).map(|i| format!("line {i}\n")).collect();
        let out = transform(&text, Operation::Shuffle);
        assert_ne!(out, text, "the order changed");
        assert!(out.ends_with('\n'));
        let mut a: Vec<&str> = text.lines().collect();
        let mut b: Vec<&str> = out.lines().collect();
        a.sort();
        b.sort();
        assert_eq!(a, b, "same lines, same count");
        // Two short lines always swap; identical lines stay as they are.
        assert_eq!(transform("a\nb\n", Operation::Shuffle), "b\na\n");
        assert_eq!(transform("x\nx\n", Operation::Shuffle), "x\nx\n");
        assert_eq!(transform("", Operation::Shuffle), "");
        // Same seed, same order (deterministic generator).
        let mut p: Vec<u32> = (0..50).collect();
        let mut q = p.clone();
        shuffle_lines(&mut p, 7);
        shuffle_lines(&mut q, 7);
        assert_eq!(p, q);
        assert_eq!(Operation::from_index(6), Some(Operation::Shuffle));
    }
}
