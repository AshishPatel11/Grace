//! The text of an open file: reading it, its lines, wrapping, finding words, and which
//! lines git says changed. No drawing here (that is fileview.rs).

use std::path::Path;
use std::time::SystemTime;

use unicode_width::UnicodeWidthChar;

use crate::syntax::{self, Piece, St};

/// Text up to this size is shown; more would only waste RAM ("Open with..." is offered).
const MAX_TEXT: u64 = 20 * 1024 * 1024;
/// Text up to this size gets colours.
const MAX_COLOURED: usize = 2 * 1024 * 1024;
/// Longer lines (packed code) are drawn without colours.
const MAX_LINE: usize = 5_000;
const TAB: usize = 4;

/// Tells whether a file on disk changed since we read it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stamp {
    pub time: SystemTime,
    pub len: u64,
}

pub fn stamp(path: &str) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    Some(Stamp { time: m.modified().unwrap_or(SystemTime::UNIX_EPOCH), len: m.len() })
}

pub enum Body {
    Loading,
    Text(Text),
    /// None: Windows cannot show it.
    Image(Option<crate::gfx::Pixels>),
    /// Not text.
    Binary,
    TooBig(u64),
    Error(String),
}

#[derive(Default)]
pub struct Text {
    pub text: String,
    /// Where each line starts.
    starts: Vec<u32>,
    /// What each line starts inside of (empty when there are no colours).
    states: Vec<St>,
    pub lang: Option<u8>,
    pub markdown: bool,
    /// The most bytes in one line (at least as many as its columns, tabs aside).
    pub widest: usize,
    /// The same, of the table rows of a Markdown file (0 = it has none).
    pub tables: usize,
}

impl Text {
    pub fn new(text: String, lang: Option<u8>) -> Text {
        let mut starts = vec![0u32];
        starts.extend(text.bytes().enumerate().filter(|(_, b)| *b == b'\n').map(|(i, _)| i as u32 + 1));
        // The line end at the end of a file starts no new line.
        if starts.len() > 1 && *starts.last().unwrap() as usize == text.len() {
            starts.pop();
        }
        let lang = lang.filter(|_| text.len() <= MAX_COLOURED);
        let mut t = Text { text, starts, states: Vec::new(), lang, markdown: syntax::is_markdown(lang), widest: 0, tables: 0 };
        t.widest = (0..t.lines()).map(|i| t.line(i).len()).max().unwrap_or(0);
        if let Some(id) = lang {
            let mut st = St::default();
            let mut out = Vec::new();
            let mut states = Vec::with_capacity(t.lines());
            for i in 0..t.lines() {
                states.push(st);
                let l = t.line(i);
                if l.len() <= MAX_LINE {
                    st = syntax::lex(id, l, st, &mut out);
                }
            }
            t.states = states;
        }
        if t.markdown {
            t.tables = (0..t.lines()).filter(|i| t.is_table(*i)).map(|i| t.line(i).len()).max().unwrap_or(0);
        }
        t
    }

    pub fn lines(&self) -> usize {
        self.starts.len()
    }

    pub fn start(&self, i: usize) -> usize {
        self.starts.get(i).map_or(self.text.len(), |s| *s as usize)
    }

    pub fn line(&self, i: usize) -> &str {
        let a = self.start(i);
        let e = self.starts.get(i + 1).map_or(self.text.len(), |s| *s as usize);
        let l = &self.text[a..e];
        l.strip_suffix('\n').unwrap_or(l)
    }

    /// The line a byte of the text is on.
    pub fn line_of(&self, byte: usize) -> usize {
        self.starts.partition_point(|s| *s as usize <= byte).saturating_sub(1)
    }

    pub fn pieces(&self, i: usize, out: &mut Vec<Piece>) {
        out.clear();
        if let (Some(id), Some(st)) = (self.lang, self.states.get(i)) {
            let l = self.line(i);
            if l.len() <= MAX_LINE {
                syntax::lex(id, l, *st, out);
            }
        }
    }

    /// A row of a Markdown table. It stays in one piece: broken in two, its columns are lost.
    pub fn is_table(&self, i: usize) -> bool {
        self.markdown && self.line(i).trim_start().starts_with('|') && !self.in_fence(i)
    }

    /// In a ``` block of a Markdown file (its ``` lines too).
    pub fn in_fence(&self, i: usize) -> bool {
        self.markdown && (self.states.get(i).is_some_and(|s| s.in_fence()) || self.states.get(i + 1).is_some_and(|s| s.in_fence()))
    }
}

fn decode(b: Vec<u8>) -> Option<String> {
    let wide = |b: &[u8], le: bool| {
        let u: Vec<u16> = b.chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
        String::from_utf16_lossy(&u)
    };
    if let Some(r) = b.strip_prefix(&[0xFF, 0xFE]) {
        return Some(wide(r, true));
    }
    if let Some(r) = b.strip_prefix(&[0xFE, 0xFF]) {
        return Some(wide(r, false));
    }
    if b.iter().take(8192).any(|x| *x == 0) {
        return None;
    }
    Some(match String::from_utf8(b) {
        Ok(s) => match s.strip_prefix('\u{FEFF}') {
            Some(r) => r.to_string(),
            None => s,
        },
        // An old Windows file: every byte is one letter.
        Err(e) => e.into_bytes().iter().map(|b| *b as char).collect(),
    })
}

/// Pictures are shrunk to this many pixels on their long side.
const MAX_PICTURE: u32 = 2048;

/// Reads a file (slow for big ones: call it on another thread).
pub fn read(path: &str) -> Body {
    let len = match std::fs::metadata(path) {
        Ok(m) if m.is_dir() => return Body::Error("This is a folder.".into()),
        Ok(m) => m.len(),
        Err(e) => return Body::Error(why(&e)),
    };
    if crate::images::is_image_path(path) {
        return Body::Image(crate::gfx::pixels(&crate::gfx::PicSource::File(path.into()), MAX_PICTURE));
    }
    if len > MAX_TEXT {
        return Body::TooBig(len);
    }
    match std::fs::read(path) {
        Ok(b) => match decode(b) {
            Some(s) => Body::Text(Text::new(if s.contains('\r') { s.replace("\r\n", "\n") } else { s }, syntax::lang_of(path))),
            None => Body::Binary,
        },
        Err(e) => Body::Error(why(&e)),
    }
}

fn why(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => "This file does not exist (any more).".into(),
        std::io::ErrorKind::PermissionDenied => "Windows does not let Grace read this file.".into(),
        _ => format!("Could not read this file: {e}"),
    }
}

/// Files Grace can show itself. The rest (PDF, Office, video...) opens in its own app.
pub fn can_show(path: &str) -> bool {
    const OTHER: &[&str] = &[
        "pdf", "doc", "docx", "xls", "xlsx", "xlsm", "ppt", "pptx", "odt", "ods", "odp", "rtf", "mp4", "mkv", "mov", "avi", "webm", "wmv", "m4v",
        "mp3", "wav", "flac", "m4a", "ogg", "aac", "zip", "7z", "rar", "gz", "tar", "iso", "exe", "dll", "msi", "psd", "ai", "fig", "sketch", "lnk", "url",
    ];
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path).to_ascii_lowercase();
    !name.rsplit_once('.').is_some_and(|(_, e)| OTHER.contains(&e))
}

// ---------------- columns ----------------

/// One letter of a line: where it is in the text and on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub byte: usize,
    pub c: char,
    pub col: usize,
    /// Columns it takes: 2 for wide letters, up to 4 for a tab, 0 for a sign on the letter before.
    pub w: usize,
}

/// Signs you cannot see that turn the reading direction around: they can show code in
/// another order than it runs in. They get a column of their own, with a mark in it.
pub fn turns(c: char) -> bool {
    matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

pub fn cells(line: &str) -> impl Iterator<Item = Cell> + '_ {
    cells_from(line, 0, 0)
}

/// The letters from byte `from` on, which is at column `col`.
fn cells_from(line: &str, from: usize, mut col: usize) -> impl Iterator<Item = Cell> + '_ {
    line[from..].char_indices().map(move |(i, c)| {
        let w = if c == '\t' {
            TAB - col % TAB
        } else if c < '\u{7f}' || turns(c) {
            1
        } else {
            c.width().unwrap_or(1)
        };
        let cell = Cell { byte: from + i, c, col, w };
        col += w;
        cell
    })
}

/// One byte is one column here (most lines): no need to count them.
fn plain(b: &[u8]) -> bool {
    b.is_ascii() && !b.contains(&b'\t')
}

/// The column of a byte of a line.
pub fn col_of(line: &str, byte: usize) -> usize {
    let head = &line.as_bytes()[..byte.min(line.len())];
    if plain(head) {
        return head.len();
    }
    let mut end = 0;
    for c in cells(line) {
        if c.byte >= byte {
            return c.col;
        }
        end = c.col + c.w;
    }
    end
}

/// One row on screen: a whole line, or a part of a wrapped one.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Row {
    /// Its part of the line, in bytes.
    pub a: usize,
    pub e: usize,
    /// The column of its first letter in the line.
    pub col: usize,
    /// Columns it is moved right (a wrapped line's later rows line up under its text).
    pub ind: usize,
}

impl Row {
    /// The part of this row that shows when `left` columns are scrolled away and `cols` fit
    /// (one more letter is drawn, cut by the edge). All that is drawn is measured from
    /// there, so a line of a million letters costs no more than a short one.
    pub fn seen(&self, line: &str, left: usize, cols: usize) -> Row {
        let want = self.col + left;
        let (mut a, mut col) = (self.a, self.col);
        if left > 0 {
            let to = (self.a + left).min(self.e);
            (a, col) = if plain(&line.as_bytes()[self.a..to]) {
                (to, self.col + to - self.a)
            } else {
                cells_from(&line[..self.e], self.a, self.col).find(|c| c.col >= want).map_or((self.e, want), |c| (c.byte, c.col))
            };
        }
        let ind = self.ind + col.saturating_sub(want);
        let e = cells_from(&line[..self.e], a, col).find(|c| c.col - col + ind > cols).map_or(self.e, |c| c.byte);
        Row { a, e, col, ind }
    }

    /// Its letters.
    pub fn cells<'a>(&self, line: &'a str) -> impl Iterator<Item = Cell> + 'a {
        cells_from(&line[..self.e], self.a, self.col)
    }

    /// The column on screen of each byte of the row, and of its end.
    pub fn columns(&self, line: &str) -> Vec<u32> {
        let mut out = Vec::with_capacity(self.e - self.a + 1);
        let mut end = self.ind;
        for c in self.cells(line) {
            let col = c.col - self.col + self.ind;
            // Bytes inside a letter count as the next letter.
            out.resize(c.byte - self.a + 1, col as u32);
            end = col + c.w;
        }
        out.resize(self.e - self.a + 1, end as u32);
        out
    }

    /// The byte of `line` at column `col` of the screen: the nearest gap between letters,
    /// or the letter itself when `under`.
    pub fn byte_at(&self, line: &str, col: f32, under: bool) -> usize {
        let at = col - self.ind as f32 + self.col as f32;
        for c in self.cells(line).filter(|c| c.w > 0) {
            let edge = if under { c.col as f32 + c.w as f32 } else { c.col as f32 + c.w as f32 / 2.0 };
            if at < edge {
                return c.byte;
            }
        }
        self.e
    }
}

/// Breaks a line into rows of at most `cols` columns, between words when it can.
pub fn wrap(line: &str, cols: usize, markdown: bool) -> Vec<Row> {
    let cols = cols.max(8);
    if line.len() <= cols && !line.contains('\t') {
        return vec![Row { a: 0, e: line.len(), col: 0, ind: 0 }];
    }
    let t = line.trim_start();
    let mark = if markdown { syntax::list_mark(t).unwrap_or(0) } else { 0 };
    let hang = (col_of(line, line.len() - t.len()) + mark).min(cols / 2);
    let mut rows = Vec::new();
    let mut row = Row::default();
    // The last place a row can end: after a space.
    let mut gap: Option<(usize, usize)> = None;
    for c in cells(line) {
        let used = c.col - row.col + row.ind;
        if used + c.w > cols && c.byte > row.a && c.c != ' ' {
            let (byte, col) = gap.filter(|g| g.0 > row.a).unwrap_or((c.byte, c.col));
            rows.push(Row { e: byte, ..row });
            row = Row { a: byte, e: byte, col, ind: hang };
            gap = None;
        }
        if c.c == ' ' || c.c == '\t' {
            gap = Some((c.byte + 1, c.col + c.w));
        }
    }
    rows.push(Row { e: line.len(), ..row });
    rows
}

/// The word (or run of signs, or spaces) around a byte.
pub fn word_at(line: &str, byte: usize) -> (usize, usize) {
    let kind = |c: char| if c.is_alphanumeric() || c == '_' { 0 } else if c.is_whitespace() { 1 } else { 2 };
    let Some(here) = line[byte.min(line.len())..].chars().next().or(line.chars().next_back()) else { return (0, 0) };
    let byte = byte.min(line.len() - here.len_utf8());
    let a = line[..byte].char_indices().rev().take_while(|(_, c)| kind(*c) == kind(here)).last().map_or(byte, |(i, _)| i);
    let e = line[byte..].char_indices().find(|(_, c)| kind(*c) != kind(here)).map_or(line.len(), |(i, _)| byte + i);
    (a, e)
}

/// Every place `query` is in `text` (big and small letters are the same), at most `max`.
pub fn find_all(text: &str, query: &str, max: usize) -> Vec<u32> {
    if query.is_empty() {
        return Vec::new();
    }
    if !query.is_ascii() {
        return text.match_indices(query).take(max).map(|(i, _)| i as u32).collect();
    }
    let (t, q) = (text.as_bytes(), query.as_bytes());
    let (lo, up) = (q[0].to_ascii_lowercase(), q[0].to_ascii_uppercase());
    let mut out = Vec::new();
    let mut i = 0;
    while i + q.len() <= t.len() && out.len() < max {
        if (t[i] == lo || t[i] == up) && t[i..i + q.len()].eq_ignore_ascii_case(q) {
            out.push(i as u32);
            i += q.len();
        } else {
            i += 1;
        }
    }
    out
}

// ---------------- what changed ----------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Added,
    Changed,
    /// Lines were removed before `line`.
    Removed,
}

/// Lines that are different from the last commit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    /// First line, counted from 0.
    pub line: usize,
    /// How many lines (0 for `Removed`).
    pub n: usize,
    pub kind: Change,
    pub added: u32,
    pub removed: u32,
}

/// The marks in `git diff -U0` output for one file.
pub fn parse_marks(diff: &str) -> Vec<Mark> {
    let mut out = Vec::new();
    for l in diff.lines() {
        // "@@ -10,2 +12,3 @@ ...": 2 lines from 10 became 3 lines from 12.
        let Some(rest) = l.strip_prefix("@@ -") else { continue };
        let mut nums = rest.split_whitespace();
        let pair = |s: &str| {
            let (a, n) = s.split_once(',').unwrap_or((s, "1"));
            Some((a.parse::<u32>().ok()?, n.parse::<u32>().ok()?))
        };
        let (Some((_, removed)), Some((at, added))) = (nums.next().and_then(pair), nums.next().and_then(|s| pair(s.strip_prefix('+')?))) else { continue };
        let kind = if added == 0 { Change::Removed } else if removed == 0 { Change::Added } else { Change::Changed };
        // For a removal git gives the line before it, so counted from 0 that is the line after.
        let line = if added == 0 { at } else { at.saturating_sub(1) } as usize;
        out.push(Mark { line, n: added as usize, kind, added, removed });
    }
    out
}

pub fn git_marks(path: &str) -> Vec<Mark> {
    use std::os::windows::process::CommandExt;
    let p = Path::new(path);
    let (Some(dir), Some(name)) = (p.parent(), p.file_name()) else { return Vec::new() };
    std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["diff", "HEAD", "--no-color", "--no-ext-diff", "-U0", "--"])
        .arg(name)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| parse_marks(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}

/// One changed place: these lines of the old text became these lines of the new one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hunk {
    pub old: (usize, usize),
    pub new: (usize, usize),
}

/// The places that differ between two versions, from top to bottom. It looks for the nearest
/// spot where both go on the same for 3 lines. That is not always the shortest answer, but it
/// is quick; two versions with little in common give one big place.
pub fn hunks(old: &Text, new: &Text) -> Vec<Hunk> {
    let Some((first, oe, ne)) = difference(old, new) else { return Vec::new() };
    let mut out = Vec::new();
    let (mut i, mut j) = (first, first);
    let mut work = 0;
    while i < oe || j < ne {
        if i < oe && j < ne && old.line(i) == new.line(j) {
            (i, j) = (i + 1, j + 1);
            continue;
        }
        let same = |a: usize, b: usize| (0..3).all(|k| if a + k >= oe || b + k >= ne { a + k >= oe && b + k >= ne } else { old.line(a + k) == new.line(b + k) });
        let mut to = (oe, ne);
        // d lines further in total: some in the old text, the others in the new one.
        'far: for d in 1..=(oe - i) + (ne - j) {
            work += d;
            if work > 1_000_000 {
                break;
            }
            for a in d.saturating_sub(ne - j)..=d.min(oe - i) {
                if same(i + a, j + d - a) {
                    to = (i + a, j + d - a);
                    break 'far;
                }
            }
        }
        out.push(Hunk { old: (i, to.0), new: (j, to.1) });
        (i, j) = to;
    }
    out
}

/// Where a line of the old text is in the new one.
pub fn moved(hunks: &[Hunk], line: usize) -> usize {
    match hunks.iter().rev().find(|h| h.old.0 <= line) {
        None => line,
        Some(h) if line >= h.old.1 => line - h.old.1 + h.new.1,
        // Inside a changed place: as far into the new lines.
        Some(h) => (h.new.0 + line - h.old.0).min(h.new.1.max(h.new.0 + 1) - 1),
    }
}

/// The part that differs: (first line, end in the old, end in the new). None = the same.
fn difference(old: &Text, new: &Text) -> Option<(usize, usize, usize)> {
    if old.text == new.text {
        return None;
    }
    let (n, m) = (old.lines(), new.lines());
    let a = (0..n.min(m)).take_while(|&i| old.line(i) == new.line(i)).count();
    let b = (0..n.min(m) - a).take_while(|&i| old.line(n - 1 - i) == new.line(m - 1 - i)).count();
    Some((a, n - b, m - b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_and_bytes() {
        let t = Text::new("one\ntwo\n\nfour".into(), None);
        assert_eq!((0..t.lines()).map(|i| t.line(i)).collect::<Vec<_>>(), ["one", "two", "", "four"]);
        assert_eq!([0, 3, 4, 8, 9, 13].map(|b| t.line_of(b)), [0, 0, 1, 2, 3, 3]);
        assert_eq!(Text::new("a\n".into(), None).lines(), 1);
        assert_eq!(Text::new(String::new(), None).lines(), 1);
    }

    #[test]
    fn reads_old_and_wide_files() {
        assert_eq!(decode(b"\xEF\xBB\xBFhi".to_vec()).unwrap(), "hi");
        assert_eq!(decode(vec![0xFF, 0xFE, b'h', 0, b'i', 0]).unwrap(), "hi");
        assert_eq!(decode(vec![b'c', b'a', b'f', 0xE9]).unwrap(), "café");
        assert!(decode(vec![1, 0, 2]).is_none());
        assert!(can_show("a\\b.rs") && can_show("LICENSE") && !can_show("a.PDF"));
    }

    #[test]
    fn columns_with_tabs_and_wide_letters() {
        let l = "a\tb日c";
        assert_eq!(cells(l).map(|c| (c.col, c.w)).collect::<Vec<_>>(), [(0, 1), (1, 3), (4, 1), (5, 2), (7, 1)]);
        assert_eq!(col_of(l, l.len()), 8);
        let r = Row { a: 0, e: l.len(), col: 0, ind: 0 };
        // Left and right half of the wide letter.
        assert_eq!((r.byte_at(l, 5.4, false), r.byte_at(l, 6.4, false), r.byte_at(l, 6.4, true)), (3, 6, 3));
        assert_eq!(r.byte_at(l, 99.0, false), l.len());
    }

    #[test]
    fn shows_a_part_of_a_long_line() {
        let whole = |l: &str| Row { a: 0, e: l.len(), col: 0, ind: 0 };
        // Plain letters, then a tab, wide letters and a sign on a letter in front.
        for l in ["abcdefghijklmnopqrstuvwxyz", "a\tb日本語cde\u{301}fghijklmnop\tq", "日本日本日本日本日本日本"] {
            let all: Vec<Cell> = cells(l).collect();
            for left in 0..12 {
                let r = whole(l).seen(l, left, 6);
                // The same letters in the same columns as when measured from the line's start.
                let want: Vec<_> = all.iter().filter(|c| c.col >= left && c.col - left <= 6 && c.w > 0).map(|c| (c.byte, c.col - left)).collect();
                let got: Vec<_> = r.cells(l).filter(|c| c.w > 0).map(|c| (c.byte, c.col - r.col + r.ind)).collect();
                assert_eq!(got, want, "{l:?} from {left}");
                let cols = r.columns(l);
                assert_eq!(cols.len(), r.e - r.a + 1);
                assert!(want.iter().all(|(b, c)| cols[b - r.a] as usize == *c), "{l:?} from {left}: {cols:?}");
                for (b, c) in want {
                    assert_eq!(r.byte_at(l, c as f32 + 0.1, false), b);
                }
            }
        }
        // Scrolled past a short line: nothing of it shows.
        let r = whole("ab").seen("ab", 5, 6);
        assert_eq!((r.a, r.e, r.columns("ab")), (2, 2, vec![0]));
        // A row of a wrapped line stays as it is.
        let r = Row { a: 4, e: 9, col: 4, ind: 2 };
        assert_eq!(r.seen("one two three", 0, 40), r);
        assert_eq!((r.columns("one two three")[0], r.byte_at("one two three", 2.0, false)), (2, 4));
    }

    #[test]
    fn table_rows_stay_whole() {
        let t = Text::new("text\n| a | b |\n|---|---|\n```\n| no |\n```".into(), syntax::lang_of("a.md"));
        assert_eq!((0..t.lines()).map(|i| t.is_table(i)).collect::<Vec<_>>(), [false, true, true, false, false, false]);
        assert_eq!(t.tables, 9);
    }

    #[test]
    fn hidden_signs_take_a_column() {
        assert_eq!(cells("a\u{202E}b\u{2066}").map(|c| (c.col, c.w)).collect::<Vec<_>>(), [(0, 1), (1, 1), (2, 1), (3, 1)]);
        assert!(['\u{200E}', '\u{200F}', '\u{202A}', '\u{2069}'].iter().all(|c| turns(*c)));
        assert!(!['a', '\u{200D}', '\u{2065}', '\u{FE0F}', 'א'].iter().any(|c| turns(*c)));
    }

    #[test]
    fn wraps_between_words() {
        let l = "- one two three four";
        let rows = wrap(l, 10, true);
        assert_eq!(rows.iter().map(|r| &l[r.a..r.e]).collect::<Vec<_>>(), ["- one two ", "three ", "four"]);
        assert_eq!((rows[1].ind, rows[1].col), (2, 10));
        // A word longer than the row is cut; every byte is in exactly one row.
        for (l, w) in [("aaaaaaaaaaaaaaaaaaaaaaaa b", 9), ("\t\tx y z 日本日本日本日本", 8), ("", 10), ("            many spaces     ", 8)] {
            let rows = wrap(l, w, false);
            assert_eq!(rows[0].a, 0);
            assert_eq!(rows.last().unwrap().e, l.len());
            assert!(rows.windows(2).all(|p| p[0].e == p[1].a && p[1].a > p[0].a), "{l:?} {rows:?}");
        }
    }

    #[test]
    fn finds_words() {
        assert_eq!(find_all("Foo foo fOO", "foo", 99), [0, 4, 8]);
        assert_eq!(find_all("Foo foo fOO", "foo", 2).len(), 2);
        assert_eq!(find_all("é È é", "é", 99), [0, 6]);
        assert_eq!(word_at("let my_var = 1", 6), (4, 10));
        assert_eq!(word_at("a", 1), (0, 1));
        assert_eq!(word_at("", 0), (0, 0));
        assert_eq!(word_at("日本 x", 3), (0, 6));
    }

    #[test]
    fn reads_what_git_says() {
        let m = parse_marks("--- a\n+++ b\n@@ -3 +3 @@ fn\n-a\n+b\n@@ -10,2 +9,0 @@\n@@ -20,0 +18,3 @@\n");
        let s: Vec<_> = m.iter().map(|m| (m.line, m.n, m.kind)).collect();
        assert_eq!(s, [(2, 1, Change::Changed), (9, 0, Change::Removed), (17, 3, Change::Added)]);
    }

    #[test]
    fn sees_what_a_new_version_changed() {
        let t = |s: &str| Text::new(s.into(), None);
        assert_eq!(difference(&t("a\nb\nc"), &t("a\nb\nc")), None);
        assert_eq!(difference(&t("a\nb\nc"), &t("a\nx\ny\nc")), Some((1, 2, 3)));
        assert_eq!(difference(&t("a\nb\nc"), &t("a\nc")), Some((1, 2, 1)));
        assert_eq!(difference(&t("a\na"), &t("a\na\na")), Some((2, 2, 3)));
        // Two edits far apart are two places, and what is between them only moves.
        let old: Vec<String> = (0..60).map(|i| format!("line {i}")).collect();
        let mut new = old.clone();
        new[40] = "other".into();
        new.splice(10..10, ["x".to_string(), "y".to_string()]);
        new.remove(30);
        let h = hunks(&t(&old.join("\n")), &t(&new.join("\n")));
        let at = |o: (usize, usize), n: (usize, usize)| Hunk { old: o, new: n };
        assert_eq!(h, [at((10, 10), (10, 12)), at((28, 29), (30, 30)), at((40, 41), (41, 42))]);
        assert_eq!([5, 10, 20, 28, 29, 40, 59].map(|l| moved(&h, l)), [5, 12, 22, 30, 30, 41, 60]);
        assert_eq!(hunks(&t("a\nb\nc"), &t("a\nb\nc")), []);
        // Nothing in common: one place, and quick.
        let many = |s: &str| t(&(0..20_000).map(|i| format!("{s}{i}\n")).collect::<String>());
        let begun = std::time::Instant::now();
        assert_eq!(hunks(&many("a"), &many("b")), [at((0, 20_000), (0, 20_000))]);
        assert!(begun.elapsed().as_millis() < 700, "{:?}", begun.elapsed());
    }
}
