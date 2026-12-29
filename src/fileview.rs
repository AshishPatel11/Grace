//! Files opened inside Grace, in a pane next to the chat.
//!
//! A file pane is a normal pane (it splits, zooms and is saved with its tab), but it has no
//! program. One pane holds several files, each a small tab in its header. It only shows
//! files; changing them is Claude's job, or your editor's.
//!
//! It keeps up with the disk: once a second (only for the file you see) a background thread
//! looks at the file's time. When Claude changed it, the new text comes in, the same lines
//! stay under your eyes, the new ones glow for a moment, and the marks next to the line
//! numbers (what changed since the last commit) are read again. That thread starts with the
//! first file and ends with the last one.
//!
//! The text itself (lines, wrapping, finding) is in filetext.rs, the colours in syntax.rs.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime};

use serde_json::json;

use crate::app::{App, Deferred, Drag, MenuCtx, SUB_START, TIMER_ANIM, TIMER_DRAG};
use crate::filetext::{self, col_of, Body, Change, Mark, Row, Stamp, Text};
use crate::gfx::{Gfx, Rgb};
use crate::input::*;
use crate::layout::Rect;
use crate::pane::{wake, AppEvent};
use crate::syntax::{self, Piece, K};
use crate::theme::*;
use crate::win::{self, wstr};

const HEAD_H: f32 = 38.0;
const FOOT_H: f32 = 30.0;
/// How long the text glides after the wheel, and after a jump (a found word, PgDn).
const GLIDE_WHEEL: f32 = 170.0;
const GLIDE_JUMP: f32 = 280.0;
/// The text makes room for the find box: how much, and how long that takes.
const FIND_H: f32 = 40.0;
const FIND_MS: f32 = 240.0;
/// How long lines that just changed on disk stay tinted.
const FRESH_MS: f32 = 1800.0;
/// Files open in one pane; the one not looked at for longest goes first.
const MAX_FILES: usize = 10;
/// A hidden file's text is dropped after this long (it is read again when you go back).
const FORGET_SECS: u64 = 600;
const MAX_HITS: usize = 20_000;

/// Selected text, and the quiet colours (comments) on it.
const PICKED: Rgb = Rgb::hex(0x24395A);
const PICKED_DIM: Rgb = Rgb::hex(0xA3ABB8);
/// The line above the bottom line.
const FOOT_EDGE: Rgb = Rgb::hex(0x20232B);
/// The open file's tab while the chat has the keyboard.
const QUIET_TAB: Rgb = Rgb::hex(0x1E2128);
const QUIET_TEXT: Rgb = Rgb::hex(0x9499A3);

/// Hover keys (fade.rs): pane, then which part.
const KEY: u64 = 11 << 40;

#[path = "filevim.rs"]
mod vim;

// Menu commands of a file pane (the ids below 20 are the ones every pane has).
const M_ASK: u32 = 20;
const M_LINE: u32 = 21;
const M_WRAP: u32 = 22;
const M_EDITOR: u32 = 23;
const M_APP: u32 = 24;
const M_PATH: u32 = 25;
const M_EXPLORER: u32 = 26;
const M_CLOSE: u32 = 27;
const M_ALL: u32 = 28;
const M_CHANGES: u32 = 29;

// ---------------- one open file ----------------

/// Selected text: where the press was and where the mouse is, each a letter gap, a word or a
/// line (from, to).
#[derive(Clone, Copy, Debug)]
struct Sel {
    from: (usize, usize),
    to: (usize, usize),
    /// 1 letters, 2 words, 3 lines.
    grain: u32,
}

impl Sel {
    fn range(&self) -> (usize, usize) {
        (self.from.0.min(self.to.0), self.from.1.max(self.to.1))
    }

    /// Only a click, no letters.
    fn empty(&self) -> bool {
        self.range().0 >= self.range().1
    }
}

/// The git folder's log of commits, and when it last changed: tells when to compare again.
#[derive(Clone, Debug, PartialEq)]
struct Commits {
    log: Option<PathBuf>,
    time: Option<SystemTime>,
}

pub struct Doc {
    pub path: String,
    pub body: Body,
    stamp: Option<Stamp>,
    commits: Option<Commits>,
    /// The background thread is looking at it, since when.
    asked: Option<Instant>,
    gone: bool,
    /// The first row on screen: a line, and which row of it (wrapped lines have several).
    top: (usize, usize),
    /// Columns scrolled to the right.
    left: usize,
    /// Rows still to glide, since when, and for how long.
    glide: Option<(f32, Instant, f32)>,
    sel: Option<Sel>,
    /// The line it was opened at, counted from 0.
    line: Option<usize>,
    /// Bring `line` on screen at the next frame.
    goto: bool,
    /// Your own choice of wrapping (Alt+Z).
    wrap: Option<bool>,
    /// Text to read, not code: wraps by itself.
    prose: bool,
    marks: Vec<Mark>,
    query: String,
    hits: Vec<u32>,
    /// Lines that just changed on disk (from, to), and when.
    fresh: Option<(Vec<(usize, usize)>, Instant)>,
    /// Rows of the wrapped lines seen, for one width.
    wraps: RefCell<(usize, HashMap<usize, Rc<[Row]>>)>,
    /// Columns and rows that fit (from the last frame).
    cols: usize,
    page: usize,
    seen: Instant,
    /// Where Vim's cursor is (filevim.rs).
    vim: vim::Cursor,
    /// A picture's size.
    size: (u32, u32),
}

fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn ms(t: Instant) -> f32 {
    t.elapsed().as_secs_f32() * 1000.0
}

impl Doc {
    pub fn new(path: &str, line: Option<usize>) -> Doc {
        let lang = syntax::lang_of(path);
        let table = [".csv", ".tsv"].iter().any(|e| path.to_ascii_lowercase().ends_with(e));
        Doc {
            path: path.to_string(),
            body: Body::Loading,
            stamp: None,
            commits: None,
            asked: None,
            gone: false,
            top: (0, 0),
            left: 0,
            glide: None,
            sel: None,
            line,
            goto: line.is_some(),
            wrap: None,
            prose: !table && (lang.is_none() || syntax::is_markdown(lang)),
            marks: Vec::new(),
            query: String::new(),
            hits: Vec::new(),
            fresh: None,
            wraps: Default::default(),
            cols: 80,
            page: 30,
            seen: Instant::now(),
            vim: Default::default(),
            size: (0, 0),
        }
    }

    pub fn name(&self) -> &str {
        self.path.rsplit(['\\', '/']).next().unwrap_or(&self.path)
    }

    fn text(&self) -> Option<&Text> {
        match &self.body {
            Body::Text(t) => Some(t),
            _ => None,
        }
    }

    fn wrapped(&self) -> bool {
        self.wrap.unwrap_or(self.prose)
    }

    fn lines(&self) -> usize {
        self.text().map_or(1, |t| t.lines())
    }

    /// A line that stays one row: all of them when nothing wraps, and table rows.
    fn flat(&self, line: usize) -> bool {
        !self.wrapped() || self.text().is_some_and(|t| t.is_table(line))
    }

    /// Columns of a line that are scrolled away.
    fn left_of(&self, line: usize) -> usize {
        if self.left > 0 && self.flat(line) { self.left } else { 0 }
    }

    /// The rows of a wrapped line.
    fn rows(&self, line: usize) -> Rc<[Row]> {
        let mut w = self.wraps.borrow_mut();
        if w.0 != self.cols || w.1.len() > 4000 {
            *w = (self.cols, HashMap::new());
        }
        let t = self.text();
        w.1.entry(line).or_insert_with(|| match t {
            Some(t) if !t.is_table(line) => filetext::wrap(t.line(line), self.cols, t.markdown),
            t => vec![Row { e: t.map_or(0, |t| t.line(line).len()), ..Row::default() }],
        }
        .into())
        .clone()
    }

    fn rows_in(&self, line: usize) -> usize {
        if self.wrapped() { self.rows(line).len() } else { 1 }
    }

    fn row(&self, at: (usize, usize)) -> Row {
        if self.wrapped() {
            let r = self.rows(at.0);
            return r[at.1.min(r.len() - 1)];
        }
        Row { a: 0, e: self.text().map_or(0, |t| t.line(at.0).len()), col: 0, ind: 0 }
    }

    /// The place `by` rows further down (or up), stopping at both ends of the file.
    fn step(&self, at: (usize, usize), by: i64) -> (usize, usize) {
        let last = self.lines() - 1;
        if !self.wrapped() {
            return ((at.0 as i64 + by).clamp(0, last as i64) as usize, 0);
        }
        let (mut line, mut row) = (at.0.min(last), at.1 as i64);
        let mut by = by;
        while by > 0 {
            let n = self.rows_in(line) as i64;
            if row + by < n {
                row += by;
                break;
            }
            if line == last {
                row = n - 1;
                break;
            }
            by -= n - row;
            line += 1;
            row = 0;
        }
        while by < 0 {
            if row + by >= 0 {
                row += by;
                break;
            }
            if line == 0 {
                row = 0;
                break;
            }
            by += row + 1;
            line -= 1;
            row = self.rows_in(line) as i64 - 1;
        }
        (line, row as usize)
    }

    /// Rows from `a` down to `b` (less than 0 when `b` is above), counting at most `cap`.
    fn between(&self, a: (usize, usize), b: (usize, usize), cap: usize) -> i64 {
        if !self.wrapped() {
            return (b.0 as i64 - a.0 as i64).clamp(-(cap as i64), cap as i64);
        }
        let (lo, hi, sign) = if a <= b { (a, b, 1) } else { (b, a, -1) };
        let mut n = 0;
        let mut at = lo;
        while at < hi && n < cap {
            n += 1;
            at = self.step(at, 1);
        }
        n as i64 * sign
    }

    /// The lowest place the page can start at: the last row is then at the bottom.
    fn end(&self) -> (usize, usize) {
        let last = self.lines() - 1;
        self.step((last, self.rows_in(last) - 1), 1 - self.page.max(1) as i64)
    }

    fn remaining(&self) -> f32 {
        self.glide.map_or(0.0, |(d, at, t)| d * (1.0 - ease(ms(at) / t)))
    }

    /// Go to a place; the text glides there from where it is.
    fn go(&mut self, to: (usize, usize), t: f32) {
        let to = to.min(self.end());
        // A long way: glide only the last part.
        let cap = (self.page * 3 / 2).max(4);
        let d = self.remaining() + self.between(self.top, to, cap) as f32;
        if to != self.top {
            self.glide = Some((d.clamp(-(cap as f32), cap as f32), Instant::now(), t));
            self.top = to;
        }
    }

    fn scroll(&mut self, by: i64, t: f32) {
        self.go(self.step(self.top, by), t);
    }

    /// Put a line a third down the page.
    fn reveal(&mut self, line: usize, t: f32) {
        self.reveal_row((line.min(self.lines() - 1), 0), t);
    }

    fn reveal_row(&mut self, at: (usize, usize), t: f32) {
        self.go(self.step(at, -(self.page as i64 / 3)), t);
    }

    fn see(&mut self, byte: usize) {
        let Some(text) = self.text() else { return };
        let line = text.line_of(byte);
        let b = byte - text.start(line);
        let col = col_of(text.line(line), b);
        // Which row of a wrapped line: a long one fills many pages.
        let row = if self.wrapped() { self.rows(line).partition_point(|r| r.a <= b).saturating_sub(1) } else { 0 };
        let below = self.between(self.top, (line, row), self.page + 1);
        if below < 0 || below >= self.page as i64 - 1 {
            self.reveal_row((line, row), GLIDE_JUMP);
        }
        if self.flat(line) && (col < self.left || col + 12 > self.left + self.cols) {
            self.left = (col + 16).saturating_sub(self.cols);
        }
    }

    /// What is drawn first now, and how much of that row is already above the page (0..1).
    fn shown(&self) -> ((usize, usize), f32) {
        let at = -self.remaining();
        let whole = at.floor();
        (self.step(self.top, whole as i64), at - whole)
    }

    pub fn selection(&self) -> Option<&str> {
        let (a, e) = self.sel?.range();
        self.text()?.text.get(a..e).filter(|s| !s.is_empty())
    }

    /// The selected lines, counted from 1.
    fn sel_lines(&self) -> Option<(usize, usize)> {
        let (a, e) = self.sel?.range();
        let t = self.text().filter(|_| e > a)?;
        Some((t.line_of(a) + 1, t.line_of(e - 1) + 1))
    }

    /// A press or a drag at `byte`: a letter gap, a word or a line.
    fn grab(&self, byte: usize, grain: u32) -> (usize, usize) {
        let Some(t) = self.text() else { return (0, 0) };
        let l = t.line_of(byte);
        match grain {
            2 => {
                let (a, e) = filetext::word_at(t.line(l), byte - t.start(l));
                (t.start(l) + a, t.start(l) + e)
            }
            3 => (t.start(l), t.start(l + 1)),
            _ => (byte, byte),
        }
    }

    fn find(&mut self) {
        self.hits = self.text().map(|t| filetext::find_all(&t.text, &self.query, MAX_HITS)).unwrap_or_default();
    }

    /// The found word that is selected now, counted from 1.
    fn hit_now(&self) -> Option<usize> {
        let a = self.sel?.range().0 as u32;
        self.hits.binary_search(&a).ok().map(|i| i + 1)
    }

    /// Select the next found word (or the one before), going around at the ends. `again`:
    /// not the one that is selected.
    fn hit(&mut self, forward: bool, again: bool) -> bool {
        if self.hits.is_empty() {
            return false;
        }
        let from = match (self.sel, self.text()) {
            (Some(s), _) => s.range().0,
            (None, Some(t)) => t.start(self.top.0),
            _ => 0,
        } as u32;
        let n = self.hits.len();
        let i = if forward {
            self.hits.partition_point(|h| if again { *h <= from } else { *h < from }) % n
        } else {
            (self.hits.partition_point(|h| *h < from) + n - 1) % n
        };
        let a = self.hits[i] as usize;
        let at = (a, a + self.query.len());
        self.sel = Some(Sel { from: at, to: at, grain: 1 });
        self.see(a);
        true
    }

    /// Go to the next place that changed since the last commit (or the one before).
    fn change(&mut self, forward: bool) {
        if self.marks.is_empty() {
            return;
        }
        // From the change we went to last, else from the top of the page.
        let here = self.line.filter(|l| self.marks.iter().any(|m| m.line == *l));
        let i = match (here, forward) {
            (Some(l), true) => self.marks.iter().position(|m| m.line > l).unwrap_or(0),
            (Some(l), false) => self.marks.iter().rposition(|m| m.line < l).unwrap_or(self.marks.len() - 1),
            (None, _) => self.marks.iter().position(|m| m.line >= self.top.0).unwrap_or(0),
        };
        let line = self.marks[i].line.min(self.lines() - 1);
        self.line = Some(line);
        self.reveal(line, GLIDE_JUMP);
    }

    /// A new version from the disk. The same text stays on screen when lines above it change.
    fn take(&mut self, new: Body, stamp: Stamp) {
        self.stamp = Some(stamp);
        self.gone = false;
        *self.wraps.get_mut() = Default::default();
        if let (Body::Text(old), Body::Text(now)) = (&self.body, &new) {
            let h = filetext::hunks(old, now);
            if let Some(first) = h.first() {
                self.sel = self.sel.filter(|s| s.range().1 <= old.start(first.old.0));
                self.top.0 = filetext::moved(&h, self.top.0);
                self.line = self.line.map(|l| filetext::moved(&h, l));
                let l = filetext::moved(&h, self.vim.line());
                self.vim.moved(l);
                self.fresh = Some((h.iter().map(|h| h.new).filter(|(a, e)| e > a).collect(), Instant::now()));
            }
        } else {
            self.sel = None;
        }
        self.body = new;
        self.top.0 = self.top.0.min(self.lines() - 1);
        if !self.query.is_empty() {
            self.find();
        }
    }
}

// ---------------- the pane ----------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Btn {
    /// The file in your editor.
    Editor,
    More,
    /// The next change since the last commit.
    Change,
    /// The app Windows has for this kind of file.
    App,
}

/// Where things were drawn in the last frame.
#[derive(Default, Clone, Copy)]
struct Geo {
    head: Rect,
    /// Between the header and the bottom line.
    page: Rect,
    /// The rows of text.
    text: Rect,
    /// The first letter's left edge.
    x0: f32,
    lh: f32,
}

#[derive(Default)]
pub struct FileView {
    pub docs: Vec<Doc>,
    pub cur: usize,
    /// The project's folder: paths are shown from here.
    root: String,
    /// `root` is still only the chat's folder; the background thread looks for the project's.
    ask_root: bool,
    /// The room for the find box above the text: is it wanted, how much there was (0..1)
    /// when that changed, and when.
    room: (bool, f32, Option<Instant>),
    geo: Geo,
    /// Each file's tab and its ×.
    tabs: Vec<(Rect, Rect)>,
    btns: Vec<(Rect, Btn)>,
    wheel: f32,
}

impl FileView {
    /// From the saved tabs: (path, line) of each file.
    pub fn saved(files: &[(String, u32)], cur: usize, cwd: Option<&str>) -> FileView {
        let docs: Vec<Doc> = files.iter().map(|(p, l)| Doc { top: (*l as usize, 0), ..Doc::new(p, None) }).collect();
        FileView { cur: cur.min(docs.len().saturating_sub(1)), docs, ..FileView::empty(cwd) }
    }

    fn empty(cwd: Option<&str>) -> FileView {
        FileView { root: cwd.unwrap_or("").to_string(), ask_root: cwd.is_some(), ..Default::default() }
    }

    /// How much of the room for the find box is there now (0..1), and is it still moving?
    fn room_now(&self) -> (f32, bool) {
        let (open, from, at) = self.room;
        let to = if open { 1.0 } else { 0.0 };
        match at.map(ms).filter(|t| *t < FIND_MS) {
            Some(t) => (from + (to - from) * ease(t / FIND_MS), true),
            None => (to, false),
        }
    }

    pub fn save(&self) -> (Vec<(String, u32)>, usize) {
        (self.docs.iter().map(|d| (d.path.clone(), d.top.0 as u32)).collect(), self.cur)
    }

    pub fn doc(&self) -> Option<&Doc> {
        self.docs.get(self.cur)
    }

    pub fn title(&self) -> String {
        self.doc().map_or("File".into(), |d| d.name().to_string())
    }

    /// Bring a file to the front, opening it when needed.
    fn show(&mut self, path: &str, line: Option<usize>) {
        if let Some(i) = self.docs.iter().position(|d| d.path.eq_ignore_ascii_case(path)) {
            self.cur = i;
            if line.is_some() {
                self.docs[i].line = line;
                self.docs[i].goto = true;
                self.docs[i].sel = None;
            }
            return;
        }
        if self.docs.len() >= MAX_FILES {
            if let Some(i) = (0..self.docs.len()).filter(|i| *i != self.cur).min_by_key(|i| self.docs[*i].seen) {
                self.docs.remove(i);
                self.tabs.clear();
            }
        }
        self.docs.push(Doc::new(path, line));
        self.cur = self.docs.len() - 1;
    }

    /// A path as people say it: from the project's folder.
    fn short(&self, path: &str) -> String {
        inside(&self.root, path).unwrap_or(path).to_string()
    }

    /// A file's name on its tab; with its folder when another one is called the same.
    fn label(&self, i: usize) -> String {
        let d = &self.docs[i];
        let twin = self.docs.iter().enumerate().any(|(j, o)| j != i && o.name().eq_ignore_ascii_case(d.name()));
        match Path::new(&d.path).parent().and_then(|p| p.file_name()).filter(|_| twin) {
            Some(dir) => format!("{}\\{}", dir.to_string_lossy(), d.name()),
            None => d.name().to_string(),
        }
    }

    /// The byte of the text at (x, y). `under`: the letter there, not the nearest gap.
    fn at(&self, x: f32, y: f32, under: bool) -> usize {
        let Some(d) = self.doc() else { return 0 };
        let Some(t) = d.text() else { return 0 };
        let (start, frac) = d.shown();
        let k = ((y - self.geo.text.y) / self.geo.lh + frac).floor() as i64;
        let to = d.step(start, k);
        if k > 0 && d.between(start, to, k as usize) < k {
            return t.text.len(); // below the last line
        }
        let line = t.line(to.0);
        let row = d.row(to).seen(line, d.left_of(to.0), d.cols);
        t.start(to.0) + row.byte_at(line, (x - self.geo.x0) / self.cell_w(), under)
    }

    fn cell_w(&self) -> f32 {
        CELL_W.with(|c| c.get())
    }

    fn bar(&self) -> Rect {
        let t = self.geo.text;
        let w = 14.0 * self.geo.lh / 20.0;
        Rect::new(t.right() - w, t.y, w, t.h)
    }
}

thread_local! {
    /// The width of a letter (the font is the same in all panes).
    static CELL_W: std::cell::Cell<f32> = const { std::cell::Cell::new(8.0) };
}

/// Asks the disk something on another thread, and waits only a moment for the answer: a
/// folder on a network that is gone must not stop the window. None = no answer yet.
fn ask_disk<T: Send + 'static>(ask: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = channel();
    let _ = std::thread::Builder::new().name("ask-disk".into()).spawn(move || tx.send(ask()));
    rx.recv_timeout(Duration::from_millis(40)).ok()
}

/// The name a file's picture is kept under (gfx.rs). A new version takes the place of the old.
fn pic_key(pane: u64, path: &str) -> String {
    format!("file:{pane}:{path}")
}

/// `path` from the folder `root` on, when it is in there.
fn inside<'a>(root: &str, path: &'a str) -> Option<&'a str> {
    let root = root.trim_end_matches(['\\', '/']);
    let head = path.get(..root.len()).filter(|h| !root.is_empty() && h.eq_ignore_ascii_case(root))?;
    path[head.len()..].strip_prefix(['\\', '/'])
}

/// "C:\x\a.rs:12" (or ":12:5") -> the file and its line, when that file exists.
pub fn file_arg(arg: &str) -> Option<(String, Option<u32>)> {
    let full = |p: &str| std::path::absolute(p).ok().filter(|p| p.is_file()).map(|p| p.to_string_lossy().into_owned());
    if let Some(p) = full(arg) {
        return Some((p, None));
    }
    let (p, line, _) = crate::links::split_line_col(arg);
    Some((full(&p)?, Some(line?)))
}

/// ":120" in the find box goes to a line; this is its "120". ":hover" is a word to look for.
fn line_query(q: &str) -> Option<&str> {
    q.strip_prefix(':').map(str::trim).filter(|l| l.bytes().all(|b| b.is_ascii_digit()))
}

// ---------------- the background thread ----------------

/// A question to the background thread: is this file still what we show?
pub struct Look {
    pane: u64,
    path: String,
    had: Option<Stamp>,
    gone: bool,
    commits: Option<Commits>,
    /// Find the project this folder is in, too.
    root: Option<String>,
}

pub struct FileEvent {
    pane: u64,
    path: String,
    news: News,
    /// The last answer to its question.
    done: bool,
}

enum News {
    Same,
    Gone,
    /// The project's folder.
    Root(String),
    /// The path is a folder, not a file.
    Folder,
    Body(Body, Stamp),
    Marks(Vec<Mark>, Commits),
}

fn time_of(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).ok()?.modified().ok()
}

fn commits_of(path: &str) -> Commits {
    let log = Path::new(path).parent().and_then(|d| crate::changes::repo_root(&d.to_string_lossy())).map(|root| {
        let git = root.join(".git");
        // In a git worktree .git is a small file that says where the real folder is.
        let dir = std::fs::read_to_string(&git).ok().and_then(|t| t.trim().strip_prefix("gitdir:").map(|d| root.join(d.trim()))).unwrap_or(git);
        dir.join("logs").join("HEAD")
    });
    Commits { time: log.as_deref().and_then(time_of), log }
}

fn look(l: Look, send: &dyn Fn(&str, u64, News, bool)) {
    let say = |news, done| send(&l.path, l.pane, news, done);
    if let Some(dir) = &l.root {
        say(News::Root(crate::changes::repo_root(dir).map_or(dir.clone(), |r| r.to_string_lossy().into_owned())), false);
    }
    let Some(now) = filetext::stamp(&l.path) else {
        if l.had.is_some() {
            return say(if l.gone { News::Same } else { News::Gone }, true);
        }
        if Path::new(&l.path).is_dir() {
            return say(News::Folder, true);
        }
        return say(News::Body(filetext::read(&l.path), Stamp { time: SystemTime::UNIX_EPOCH, len: 0 }), true);
    };
    let new = l.had != Some(now) || l.gone;
    if new {
        say(News::Body(filetext::read(&l.path), now), false);
    }
    // What git says changed: again after a change of the file, and after a commit.
    let commits = match &l.commits {
        Some(c) => Commits { time: c.log.as_deref().and_then(time_of), log: c.log.clone() },
        None => commits_of(&l.path),
    };
    if new || l.commits.as_ref() != Some(&commits) {
        let marks = if commits.log.is_some() { filetext::git_marks(&l.path) } else { Vec::new() };
        return say(News::Marks(marks, commits), true);
    }
    say(News::Same, true);
}

fn worker(rx: Receiver<Look>, tx: Sender<AppEvent>) {
    let send = |path: &str, pane: u64, news: News, done: bool| {
        // Nothing new is said too (the pane may ask again then), but it needs no new frame.
        let _ = tx.send(AppEvent::File(FileEvent { pane, path: path.to_string(), news, done }));
        wake();
    };
    for l in rx {
        look(l, &send);
    }
}

impl App {
    pub fn is_file(&self, id: u64) -> bool {
        self.panes.get(&id).is_some_and(|p| p.file.is_some())
    }

    fn view(&self, id: u64) -> Option<&FileView> {
        self.panes.get(&id)?.file.as_deref()
    }

    fn view_mut(&mut self, id: u64) -> Option<&mut FileView> {
        self.panes.get_mut(&id)?.file.as_deref_mut()
    }

    fn doc_mut(&mut self, id: u64) -> Option<&mut Doc> {
        let v = self.view_mut(id)?;
        v.docs.get_mut(v.cur)
    }

    /// The pane a tab is named after: its chat, not the file next to it.
    pub fn title_pane(&self, t: &crate::app::Tab) -> u64 {
        let shows = |id: &u64| self.panes.get(id).is_some_and(|p| p.shows());
        if shows(&t.focus) {
            return t.root.leaves().into_iter().find(|id| !shows(id)).unwrap_or(t.focus);
        }
        t.focus
    }

    // ---------------- opening and closing ----------------

    /// Shows a file in Grace, at a line (counted from 1): in this tab's file pane, or in a
    /// new one next to the chat.
    pub fn open_file(&mut self, path: &str, line: Option<u32>) {
        let mut path = path.replace('/', "\\");
        if !Path::new(&path).is_absolute() {
            if let Some(d) = self.focused_id().and_then(|id| self.pane_folder(id)) {
                path = Path::new(&d).join(&path).to_string_lossy().into_owned();
            }
        }
        // One spelling per file, without "..\".
        if let Ok(p) = std::path::absolute(&path) {
            path = p.to_string_lossy().into_owned();
        }
        // Is it a folder, and is it there? No quick answer (a slow network): the pane opens and
        // says "Opening…", and the background thread finds out.
        let p = path.clone();
        match ask_disk(move || std::fs::metadata(p).map(|m| m.is_dir()).map_err(|e| e.kind())) {
            Some(Ok(true)) => return win::shell_open(&path),
            Some(Err(std::io::ErrorKind::NotFound)) => return self.show_toast(format!("This file does not exist: {path}")),
            _ => {}
        }
        if !filetext::can_show(&path) {
            win::shell_open(&path);
            let name = Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            return self.show_toast(format!("{name} opens in its own app."));
        }
        let Some(tab) = self.tabs.get(self.active) else { return };
        let here = tab.root.leaves().into_iter().find(|id| self.is_file(*id));
        let id = match here {
            Some(id) => id,
            None => self.add_file_pane(),
        };
        if let Some(v) = self.view_mut(id) {
            v.show(&path, line.map(|l| l.saturating_sub(1) as usize));
        }
        self.ui.search = None;
        self.focus_pane(id);
        self.relayout();
        self.look_at(id);
        self.invalidate();
    }

    /// An empty file pane: right of the pane you are in, or below it when that is narrow.
    fn add_file_pane(&mut self) -> u64 {
        let target = self.tabs[self.active].focus;
        let cwd = self.pane_folder(target);
        // A chat you start from this pane (split) uses the same account.
        let account = self.panes.get(&target).map(|p| p.account.clone()).unwrap_or_default();
        let id = self.add_pane("File", cwd.clone());
        if let Some(p) = self.panes.get_mut(&id) {
            p.account = account;
            p.file = Some(Box::new(FileView::empty(cwd.as_deref())));
        }
        let wide = self.ui.panes.iter().find(|(p, _)| *p == target).map_or(self.page_rect().w, |(_, r)| r.w);
        let vertical = wide >= self.s(860.0);
        self.tabs[self.active].root.split(target, id, vertical);
        id
    }

    /// Close one file of a file pane; the last one takes the pane with it.
    fn close_doc(&mut self, id: u64, i: usize) {
        let Some(v) = self.view_mut(id) else { return };
        if i >= v.docs.len() {
            return;
        }
        v.docs.remove(i);
        v.tabs.clear(); // drawn for the old files: a click waits for the next frame
        if v.cur > i || v.cur >= v.docs.len() {
            v.cur = v.cur.saturating_sub(1);
        }
        // A press on an × names it by its number: that is another file now.
        if matches!(self.ui.drag, Drag::FileClose { pane, .. } if pane == id) {
            self.ui.drag = Drag::None;
        }
        let empty = self.view(id).is_some_and(|v| v.docs.is_empty());
        if self.ui.search.as_ref().is_some_and(|s| s.pane == id) {
            self.ui.search = None;
        }
        if empty {
            self.close_pane(id, false);
            return;
        }
        self.look_at(id);
        self.invalidate();
    }

    fn switch_doc(&mut self, id: u64, i: usize) {
        let Some(v) = self.view_mut(id) else { return };
        if i < v.docs.len() && i != v.cur {
            v.cur = i;
            self.ui.search = None;
            self.look_at(id);
        }
        self.invalidate();
    }

    /// Can Grace show this file itself?
    pub fn opens_here(&self, path: &str) -> bool {
        let p = path.to_string();
        filetext::can_show(path) && (crate::links::on_network(path) || ask_disk(move || Path::new(&p).is_dir()) != Some(true))
    }

    /// "Open in Grace" in the menu of a clicked path: on top when it is what Ctrl+click does.
    pub fn file_link_item(&self, path: &str, items: &mut Vec<crate::linkmenu::Item>) {
        use crate::linkmenu::{Item, I_DOC};
        if !self.opens_here(path) {
            return;
        }
        let it = Item::new(5, I_DOC, "Open in Grace");
        if self.cfg.open_files_in == "editor" {
            items.insert(1.min(items.len()), it);
            return;
        }
        items.iter_mut().for_each(|i| i.hint.clear());
        items.insert(0, it.hint("Ctrl+Click"));
    }

    /// Enter in the diff viewer: the file itself, at the change you are looking at.
    pub fn open_from_diff(&mut self) {
        use crate::diffview::Kind;
        let Some(v) = self.ui.diff.take() else { return };
        self.invalidate();
        let Some(f) = v.files.get(v.cur) else { return };
        let path = v.root.join(&f.path).to_string_lossy().into_owned();
        let seen = &v.lines[v.top.min(v.lines.len())..];
        let line = seen.iter().take(v.page).find(|l| l.kind == Kind::Added).or(seen.iter().find(|l| l.new.is_some())).and_then(|l| l.new);
        self.open_file(&path, line);
    }

    /// Back from a file to the chat next to it. False when there is none.
    pub fn leave_file(&mut self) -> bool {
        let Some(id) = self.focused_id().filter(|id| self.is_file(*id)) else { return false };
        let Some(t) = self.tabs.get(self.active) else { return false };
        let chat = self.title_pane(t);
        if chat != id {
            self.focus_pane(chat);
        }
        chat != id
    }

    /// Files dropped on the window: on a file pane they open there. True when that happened.
    pub fn file_drop(&mut self, files: &[String]) -> bool {
        let mut p = windows::Win32::Foundation::POINT::default();
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p);
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(self.hwnd, &mut p);
        }
        let Some((id, _)) = self.pane_at(p.x as f32, p.y as f32) else { return false };
        if !self.is_file(id) {
            // Dropped on a chat while a file has the keyboard: the path goes to that chat.
            if self.focused_id().is_some_and(|f| self.is_file(f)) {
                self.focus_pane(id);
            }
            return false;
        }
        self.focus_pane(id);
        for f in files {
            self.open_file(f, None);
        }
        true
    }

    // ---------------- keeping up with the disk ----------------

    /// Ask the background thread about the file shown in pane `id`.
    fn look_at(&mut self, id: u64) {
        let Some(v) = self.view_mut(id) else { return };
        let root = Some(v.root.clone()).filter(|_| v.ask_root);
        let Some(d) = v.docs.get_mut(v.cur) else { return };
        // One question at a time (an answer lost with a stopped thread is asked again).
        if d.asked.is_some_and(|t| t.elapsed().as_secs() < 30) {
            return;
        }
        d.asked = Some(Instant::now());
        let q = Look { pane: id, path: d.path.clone(), had: d.stamp, gone: d.gone, commits: d.commits.clone(), root };
        let tx = self.tx.clone();
        let files = self.files.get_or_insert_with(|| {
            let (ask, rx) = channel();
            let _ = std::thread::Builder::new().name("files".into()).spawn(move || worker(rx, tx));
            ask
        });
        if files.send(q).is_err() {
            self.files = None;
        }
    }

    /// Once a second: did the files on screen change on disk?
    pub fn file_tick(&mut self) {
        if self.client().0 < 50.0 {
            return; // minimized
        }
        let shown: Vec<u64> = self.ui.panes.iter().map(|(id, _)| *id).filter(|id| self.is_file(*id)).collect();
        for id in &shown {
            self.look_at(*id);
        }
        let mut any = false;
        let mut pics: Vec<String> = Vec::new();
        for (id, p) in self.panes.iter_mut() {
            let Some(v) = &mut p.file else { continue };
            any = true;
            let cur = v.cur;
            for (i, d) in v.docs.iter_mut().enumerate() {
                let hidden = i != cur || !shown.contains(id);
                if hidden && matches!(d.body, Body::Text(_) | Body::Image(_)) && d.seen.elapsed().as_secs() > FORGET_SECS {
                    d.body = Body::Loading;
                    d.stamp = None;
                    d.hits = Vec::new();
                    d.wraps = Default::default();
                }
                if matches!(d.body, Body::Image(_)) {
                    pics.push(pic_key(*id, &d.path));
                }
            }
        }
        // Pictures of files that were closed (or are hidden for long) need no memory.
        self.gfx.keep_pictures(|k| !k.starts_with("file:") || pics.iter().any(|p| p == k));
        if !any {
            // The last file was closed: the thread ends.
            self.files = None;
        }
    }

    /// An answer from the background thread. True when there is something new to draw.
    pub fn on_file(&mut self, ev: FileEvent) -> bool {
        let Some(v) = self.view_mut(ev.pane) else { return false };
        if let News::Root(r) = ev.news {
            (v.root, v.ask_root) = (r, false);
            return true;
        }
        let Some(i) = v.docs.iter().position(|d| d.path == ev.path) else { return false };
        if matches!(ev.news, News::Folder) {
            self.close_doc(ev.pane, i);
            win::shell_open(&ev.path);
            return true;
        }
        let d = &mut v.docs[i];
        if ev.done {
            d.asked = None;
        }
        match ev.news {
            News::Same | News::Root(_) | News::Folder => return false,
            News::Gone => d.gone = true,
            News::Body(b, s) => d.take(b, s),
            News::Marks(m, c) => {
                d.commits = Some(c);
                let same = d.marks == m;
                d.marks = m;
                return !same;
            }
        }
        true
    }

    // ---------------- keys ----------------

    /// Keys while a file pane has the keyboard. False: not ours (Ctrl+Tab, Ctrl+Shift+T...).
    pub fn file_key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> bool {
        let Some(id) = self.focused_id().filter(|id| self.is_file(*id)) else { return false };
        let Some(v) = self.view_mut(id) else { return false };
        let (n, cur) = (v.docs.len(), v.cur);
        let Some(d) = v.docs.get_mut(cur) else { return false };
        let page = d.page.max(3) as i64 - 2;
        match (ctrl, alt, vk) {
            (true, false, _) if shift => return false,
            (true, false, 0x46) => self.open_search(), // F
            (true, false, 0x47) => {
                // G: go to a line, typed in the find box as ":120"
                self.open_search();
                if let Some(s) = &mut self.ui.search {
                    s.query = ":".into();
                    s.picked = false;
                }
            }
            (true, false, 0x4C) => self.ask_about_file(id, None), // L
            (true, false, 0x57) => self.close_doc(id, cur),       // W
            (true, false, 0x41) => {
                // A
                let all = d.text().map_or(0, |t| t.text.len());
                d.sel = Some(Sel { from: (0, all), to: (0, all), grain: 1 });
            }
            (true, false, 0x43 | VK_INSERT) => self.copy(), // C
            (true, false, VK_NEXT) => self.switch_doc(id, (cur + 1) % n),
            (true, false, VK_PRIOR) => self.switch_doc(id, (cur + n - 1) % n),
            (true, false, VK_HOME) | (false, false, VK_HOME) => d.go((0, 0), GLIDE_JUMP),
            (true, false, VK_END) | (false, false, VK_END) => d.go((usize::MAX, 0), GLIDE_JUMP),
            (false, true, 0x5A) => self.toggle_wrap(id), // Alt+Z
            (false, true, VK_DOWN) => d.change(true),
            (false, true, VK_UP) => d.change(false),
            (false, false, VK_DOWN) => d.scroll(1, GLIDE_WHEEL),
            (false, false, VK_UP) => d.scroll(-1, GLIDE_WHEEL),
            (false, false, VK_NEXT) => d.scroll(page, GLIDE_JUMP),
            (false, false, VK_PRIOR) => d.scroll(-page, GLIDE_JUMP),
            (false, false, VK_SPACE) => d.scroll(if shift { -page } else { page }, GLIDE_JUMP),
            (false, false, VK_RIGHT) => slide(d, 8),
            (false, false, VK_LEFT) => slide(d, -8),
            (false, false, VK_ESCAPE) => {
                // The first one clears the selection. A click selects nothing: then go right away.
                if d.sel.take().is_none_or(|s| s.empty()) {
                    d.line = None;
                    self.leave_file();
                }
            }
            _ => return false,
        }
        self.invalidate();
        true
    }

    fn toggle_wrap(&mut self, id: u64) {
        if let Some(d) = self.doc_mut(id) {
            d.wrap = Some(!d.wrapped());
            d.left = 0;
            d.glide = None;
            d.top.1 = 0;
        }
    }

    // ---------------- finding words ----------------

    /// Selected text to look for when the find box opens (one short line of it).
    pub fn file_find_first(&self, id: u64) -> String {
        let s = self.view(id).and_then(|v| v.doc()).and_then(|d| d.selection()).unwrap_or("");
        if s.contains('\n') || s.len() > 80 { String::new() } else { s.to_string() }
    }

    /// The find box is for a file and its text changed. False: it is for a terminal.
    pub fn file_find(&mut self) -> bool {
        let Some((id, q)) = self.ui.search.as_ref().map(|s| (s.pane, s.query.clone())) else { return false };
        let Some(d) = self.doc_mut(id) else { return self.is_file(id) };
        let found = if let Some(line) = line_query(&q) {
            if let Ok(l) = line.parse::<usize>() {
                let l = l.clamp(1, d.lines()) - 1;
                d.line = Some(l);
                d.reveal(l, GLIDE_JUMP);
            }
            None
        } else {
            d.query = q;
            d.find();
            if d.query.is_empty() { None } else { Some(d.hit(true, false)) }
        };
        if let Some(s) = &mut self.ui.search {
            s.found = found;
        }
        self.invalidate();
        true
    }

    /// Enter in the find box of a file: the next one. False: it is for a terminal.
    pub fn file_find_step(&mut self, forward: bool) -> bool {
        let Some((id, q)) = self.ui.search.as_ref().map(|s| (s.pane, s.query.clone())) else { return false };
        if !self.is_file(id) {
            return false;
        }
        if line_query(&q).is_some() {
            self.ui.search = None;
        } else if let Some(d) = self.doc_mut(id) {
            d.hit(forward, true);
        }
        self.invalidate();
        true
    }

    /// The find box over a file: where it goes, its name, what is typed, and what it says
    /// on the right.
    pub fn file_find_box(&self, s: &crate::app::Search) -> Option<(Rect, &'static str, String, String)> {
        let v = self.view(s.pane)?;
        let (name, q, hint) = match line_query(&s.query) {
            Some(l) => ("Go to line", l.to_string(), "Enter close".into()),
            None => {
                let n = v.doc().map_or(0, |d| d.hits.len());
                let hint = match v.doc().and_then(|d| d.hit_now()) {
                    _ if s.query.is_empty() => "Enter next · Esc close".into(),
                    _ if n == 0 => "no match".into(),
                    Some(i) => format!("{i} of {n}{}", if n == MAX_HITS { "+" } else { "" }),
                    None => format!("{n} found"),
                };
                ("Find", s.query.clone(), hint)
            }
        };
        Some((v.geo.page, name, q, hint))
    }

    // ---------------- mouse ----------------

    /// A press in pane `id`. False when it is not a file pane.
    pub fn file_mouse_down(&mut self, id: u64, x: f32, y: f32, button: u8, count: u32, shift: bool) -> bool {
        if !self.is_file(id) {
            return false;
        }
        let Some(v) = self.view_mut(id) else { return true };
        if let Some(i) = v.tabs.iter().position(|(r, _)| r.contains(x, y)) {
            let on_x = v.tabs[i].1.w > 0.0 && v.tabs[i].1.contains(x, y);
            if button == 1 || (button == 0 && on_x) {
                self.ui.drag = Drag::FileClose { pane: id, i, middle: button == 1 };
                unsafe { windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(self.hwnd) };
            } else {
                self.switch_doc(id, i);
            }
            return true;
        }
        if button != 0 {
            return true;
        }
        if let Some(b) = v.btns.iter().find(|(r, _)| r.contains(x, y)).copied() {
            self.file_button(id, b);
            return true;
        }
        if !v.geo.text.contains(x, y) {
            return true;
        }
        let bar = v.bar().contains(x, y);
        let gutter = x < v.geo.x0 - 0.5 * v.cell_w();
        let grain = if gutter { 3 } else { count };
        let byte = v.at(x, y, grain == 2);
        let Some(d) = v.docs.get_mut(v.cur).filter(|d| d.text().is_some()) else { return true };
        if bar && d.end() > (0, 0) {
            self.ui.drag = Drag::Scroll(id);
            self.file_bar(id, y);
        } else {
            let at = d.grab(byte, grain);
            match &mut d.sel {
                Some(s) if shift => s.to = at,
                s => *s = Some(Sel { from: at, to: at, grain }),
            }
            d.line = None;
            self.ui.drag = Drag::File(id);
        }
        unsafe { windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(self.hwnd) };
        self.invalidate();
        true
    }

    fn file_button(&mut self, id: u64, (r, b): (Rect, Btn)) {
        match b {
            Btn::Editor => self.file_command(id, M_EDITOR),
            Btn::App => self.file_command(id, M_APP),
            Btn::Change => {
                if let Some(d) = self.doc_mut(id) {
                    d.change(true);
                }
            }
            Btn::More => {
                let (sx, sy) = self.to_screen(r.x, r.bottom() + 4.0);
                self.file_menu(id, sx, sy);
            }
        }
        self.invalidate();
    }

    /// Selecting: the mouse is at (x, y). True while it is past an edge (keep scrolling).
    pub fn file_drag(&mut self, id: u64, x: f32, y: f32) -> bool {
        let Some(v) = self.view_mut(id) else { return false };
        let t = v.geo.text;
        let past = if y < t.y { (y - t.y) / v.geo.lh - 1.0 } else if y > t.bottom() { (y - t.bottom()) / v.geo.lh + 1.0 } else { 0.0 };
        let Some(d) = v.docs.get_mut(v.cur) else { return false };
        if past != 0.0 {
            d.scroll(past.clamp(-4.0, 4.0) as i64, 60.0);
        }
        let Some(grain) = d.sel.map(|s| s.grain) else { return false };
        let byte = v.at(x, y.min(t.bottom() - 1.0).max(t.y), grain == 2);
        if let Some(d) = v.docs.get_mut(v.cur) {
            let to = d.grab(byte, grain);
            if let Some(s) = &mut d.sel {
                s.to = to;
            }
        }
        if past != 0.0 {
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), TIMER_DRAG, 60, None);
            }
        }
        self.invalidate();
        past != 0.0
    }

    /// Letting go after a press on a file's × (or a middle press on its tab).
    pub fn file_close_up(&mut self, pane: u64, i: usize, middle: bool, x: f32, y: f32) {
        let pad = self.s(2.0);
        let on = self.view(pane).and_then(|v| v.tabs.get(i)).is_some_and(|(r, c)| if middle { r.contains(x, y) } else { c.inset(-pad).contains(x, y) });
        if on {
            self.close_doc(pane, i);
        }
        self.invalidate();
    }

    /// Dragging the scrollbar of a file pane. False when `id` is not one.
    pub fn file_bar(&mut self, id: u64, y: f32) -> bool {
        let Some(v) = self.view_mut(id) else { return false };
        let t = v.geo.text;
        if let Some(d) = v.docs.get_mut(v.cur) {
            let end = d.end();
            let to = ((y - t.y) / t.h.max(1.0)).clamp(0.0, 1.0) * d.lines() as f32 - d.page as f32 / 2.0;
            d.glide = None;
            d.top = (to.max(0.0) as usize, 0).min(end);
        }
        self.invalidate();
        true
    }

    pub fn file_wheel(&mut self, id: u64, delta: i16, sideways: bool) -> bool {
        let Some(v) = self.view_mut(id) else { return false };
        v.wheel -= delta as f32 / 120.0 * 3.0;
        let n = v.wheel.trunc();
        v.wheel -= n;
        if let Some(d) = v.docs.get_mut(v.cur).filter(|_| n != 0.0) {
            if sideways {
                slide(d, n as i64 * 2);
            } else {
                d.scroll(n as i64, GLIDE_WHEEL);
            }
            self.invalidate();
        }
        true
    }

    /// The wheel sideways, over the file under the mouse.
    pub fn file_slide(&mut self, delta: i16) {
        if self.ui.diff.is_some() || self.ui.finder.is_some() {
            return;
        }
        if let Some((id, _)) = self.pane_at(self.ui.mouse.0, self.ui.mouse.1) {
            self.file_wheel(id, delta.saturating_neg(), true);
        }
    }

    /// The hover key of what is at (x, y) in a file pane.
    pub fn file_hover_key(&self, x: f32, y: f32) -> Option<u64> {
        let (id, _) = self.pane_at(x, y)?;
        let v = self.view(id)?;
        let key = KEY | id << 8;
        if let Some(i) = v.tabs.iter().position(|(r, _)| r.contains(x, y)) {
            return Some(key | i as u64);
        }
        Some(v.btns.iter().find(|(r, _)| r.contains(x, y)).map_or(0, |(_, b)| key | 100 + *b as u64))
    }

    pub fn file_cursor(&self, x: f32, y: f32) -> Option<u16> {
        let (id, _) = self.pane_at(x, y)?;
        let v = self.view(id)?;
        if v.tabs.iter().any(|(r, _)| r.contains(x, y)) || v.btns.iter().any(|(r, _)| r.contains(x, y)) {
            return Some(2);
        }
        let text = v.doc().is_some_and(|d| d.text().is_some());
        Some(if text && v.geo.text.contains(x, y) && x >= v.geo.x0 - 0.5 * v.cell_w() && !v.bar().contains(x, y) { 1 } else { 0 })
    }

    pub fn file_selection(&self, id: u64) -> Option<String> {
        self.view(id)?.doc()?.selection().map(String::from)
    }

    // ---------------- menu, and talking to Claude ----------------

    /// The right-click menu of a file pane. False when `id` is not one.
    pub fn file_menu(&mut self, id: u64, x: i32, y: i32) -> bool {
        let Some(d) = self.view(id).and_then(|v| v.doc()) else { return self.is_file(id) };
        let (path, wrapped, picked) = (d.path.clone(), d.wrapped(), d.selection().is_some());
        let (text, changes) = (d.text().is_some(), !d.marks.is_empty());
        let mut items: Vec<(u32, String)> = Vec::new();
        if picked {
            items.push((1, "Copy\tCtrl+C".into()));
        }
        items.push((M_ASK, if picked { "Ask Claude about this\tCtrl+L" } else { "Ask Claude about this file\tCtrl+L" }.into()));
        let mut others = self.ask_menu_items(id);
        if others.len() > 3 {
            others[0].1 = "Ask another chat about this".into();
            debug_assert_eq!(others[0].0, SUB_START);
            items.extend(others);
        }
        if text {
            items.extend([(0, String::new()), (5, "Find\tCtrl+F".into()), (M_LINE, "Go to line…\tCtrl+G".into())]);
            if changes {
                items.push((M_CHANGES, "Next change since the last commit\tAlt+↓".into()));
            }
            items.push((M_WRAP, if wrapped { "Do not wrap long lines\tAlt+Z" } else { "Wrap long lines\tAlt+Z" }.into()));
            items.push((M_ALL, "Select all\tCtrl+A".into()));
        }
        items.push((0, String::new()));
        if !self.cfg.editor.trim().is_empty() {
            items.push((M_EDITOR, format!("Open in {}", self.editor_name())));
        }
        if let Some(a) = crate::links::ext_of(&path).and_then(|e| win::default_app(&e)) {
            items.push((M_APP, format!("Open with {a}")));
        }
        items.extend([(M_PATH, "Copy path".into()), (M_EXPLORER, "Show in File Explorer".into()), (0, String::new())]);
        if self.tab_of(id).is_some_and(|t| self.tabs[t].root.leaves().len() > 1) {
            items.push((8, "Move to its own tab".into()));
        }
        items.extend([(M_CLOSE, "Close file\tCtrl+W".into()), (7, "Close all files\tCtrl+Shift+W".into())]);
        self.pending.push(Deferred::Menu { items, x, y, ctx: MenuCtx::Pane(id) });
        true
    }

    pub fn file_path(&self, id: u64) -> Option<String> {
        Some(self.view(id)?.doc()?.path.clone())
    }

    /// The buttons on top of a file's menu, the most important first.
    pub fn file_quick(&self) -> Vec<(u32, String)> {
        let q = |id: u32, name: &str| (id, name.to_string());
        let editor = self.editor_name();
        // Another editor than VS Code can be a whole path in the settings.
        let editor = std::path::Path::new(editor.trim_matches('"')).file_stem().map_or(editor.clone(), |n| n.to_string_lossy().into_owned());
        vec![q(1, "Copy"), q(M_ASK, "Ask Claude"), q(5, "Find"), q(M_PATH, "Copy path"), q(M_EDITOR, &editor)]
    }

    /// The icon for a line of a file's menu.
    pub fn file_glyph(&self, cmd: u32) -> Option<char> {
        Some(match cmd {
            1 | M_PATH => '\u{E8C8}',
            M_ASK => '\u{E8BD}',
            5 => '\u{E721}',
            M_LINE => '\u{E8AD}',
            M_CHANGES => '\u{E74B}',
            M_WRAP => '\u{E751}',
            M_ALL => '\u{E762}',
            M_EDITOR => '\u{E943}',
            M_APP | 8 => '\u{E8A7}',
            M_EXPLORER => '\u{EC50}',
            M_CLOSE | 7 => '\u{E711}',
            _ => return None,
        })
    }

    pub fn file_command(&mut self, id: u64, cmd: u32) {
        let Some(v) = self.view(id) else { return };
        let (cur, Some(d)) = (v.cur, v.doc()) else { return };
        let (path, line) = (d.path.clone(), d.sel_lines().map_or(d.line.unwrap_or(d.top.0) + 1, |l| l.0));
        match cmd {
            M_ASK => self.ask_about_file(id, None),
            M_LINE => {
                self.focus_pane(id);
                self.file_key(0x47, true, false, false);
            }
            M_WRAP => self.toggle_wrap(id),
            M_CHANGES => {
                if let Some(d) = self.doc_mut(id) {
                    d.change(true);
                }
            }
            M_ALL => {
                self.focus_pane(id);
                self.file_key(0x41, true, false, false);
            }
            M_EDITOR => win::open_in_editor(&self.cfg.editor, &path, Some(line as u32).filter(|l| *l > 1), None),
            M_APP => win::shell_open(&path),
            M_PATH => {
                win::set_clipboard_text(self.hwnd, &path);
                self.show_toast("Copied the path.".into());
            }
            M_EXPLORER => win::show_in_explorer(&path),
            M_CLOSE => self.close_doc(id, cur),
            _ => {}
        }
        self.invalidate();
    }

    /// The Claude a file is asked about: the one in the same tab, else one of the same project.
    fn chat_for(&self, id: u64) -> Option<u64> {
        let chat = |t: &crate::app::Tab| t.root.leaves().into_iter().find(|p| self.panes.get(p).is_some_and(|x| x.live.is_some() && x.is_claude()));
        let tab = &self.tabs[self.tab_of(id)?];
        chat(tab).or_else(|| self.tabs.iter().filter(|t| t.group == tab.group).find_map(chat))
    }

    /// Puts the selected lines (or the file) into Claude's input, and goes there. You type
    /// the question; nothing is sent yet.
    pub fn ask_about_file(&mut self, id: u64, target: Option<u64>) {
        let Some(target) = target.or_else(|| self.chat_for(id)) else {
            return self.show_toast("Open a Claude chat in this project first.".into());
        };
        let Some(d) = self.view(id).and_then(|v| v.doc()) else { return };
        let folder = self.pane_folder(target).unwrap_or_default();
        let name = inside(&folder, &d.path).unwrap_or(&d.path).replace('\\', "/");
        let body = about(&name, d.sel_lines(), d.selection());
        if let Some(ti) = self.tab_of(target) {
            if ti != self.active {
                self.activate(ti);
            }
        }
        self.focus_pane(target);
        if self.box_takes_keys() == Some(target) {
            self.box_insert(target, &body);
        } else {
            self.paste_text(target, body, false);
        }
        self.show_toast("Added to the chat. Type your question, then press Enter.".into());
        self.invalidate();
    }

    // ---------------- drawing ----------------

    /// Draws a file pane.
    pub fn paint_file(&mut self, id: u64, r: Rect, focused: bool) {
        CELL_W.with(|c| c.set(self.gfx.cell_w));
        let Some(mut v) = self.panes.get_mut(&id).and_then(|p| p.file.take()) else { return };
        let busy = self.draw_file(&mut v, id, r, focused);
        if let Some(p) = self.panes.get_mut(&id) {
            p.file = Some(v);
        }
        // Not read yet, or its picture went away with the window's graphics.
        if self.view(id).and_then(|v| v.doc()).is_some_and(|d| d.stamp.is_none() && d.asked.is_none()) {
            self.look_at(id);
        }
        if busy {
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), TIMER_ANIM, 15, None);
            }
        }
    }

    /// True while something moves or fades.
    fn draw_file(&self, v: &mut FileView, id: u64, r: Rect, focused: bool) -> bool {
        let g = &self.gfx;
        let s = g.scale;
        let head = Rect::new(r.x, r.y, r.w, (HEAD_H * s).round());
        // A very low pane has no bottom line.
        let fh = if r.h >= (HEAD_H + FOOT_H) * s { (FOOT_H * s).round() } else { 0.0 };
        let foot = Rect::new(r.x, r.bottom() - fh, r.w, fh);
        let body = Rect::new(r.x, head.bottom(), r.w, (foot.y - head.bottom()).max(0.0));
        v.btns.clear();
        v.geo.head = head;
        v.geo.page = body;
        v.geo.text = body;
        // The text goes down to make room for the find box, and back up.
        let open = self.ui.search.as_ref().is_some_and(|x| x.pane == id);
        if open != v.room.0 {
            v.room = (open, v.room_now().0, Some(Instant::now()));
        }
        let (room, moving) = v.room_now();
        let shift = Shift { now: room * FIND_H * s, end: if open { FIND_H * s } else { 0.0 }, moving };
        self.draw_file_head(v, id, head, focused);
        let key = KEY | id << 8;
        let mut busy = moving;
        let mut info = String::new();
        let searching = self.ui.search.as_ref().is_some_and(|x| x.pane == id && !x.query.is_empty() && line_query(&x.query).is_none());
        let Some(d) = v.docs.get_mut(v.cur) else { return false };
        d.seen = Instant::now();
        let pic = pic_key(id, &d.path);
        if let Body::Image(Some(p)) = &mut d.body {
            // New from the background thread: to the graphics memory, once.
            if !p.bits.is_empty() {
                let ok = g.put_picture(&pic, p);
                p.bits = Vec::new();
                if !ok {
                    d.body = Body::Image(None);
                }
            }
        }
        let mut say: Option<(String, bool)> = None;
        match &d.body {
            Body::Loading => {
                // Nothing at first: most files are there at once.
                if d.asked.is_some_and(|t| ms(t) > 300.0) {
                    g.text("Opening…", &g.ui_center, body, TEXT_DIM);
                } else {
                    busy = true;
                }
            }
            Body::Text(_) => {
                busy |= draw_text(g, d, &mut v.geo, body, shift, searching, self.ui.mouse, matches!(self.ui.drag, Drag::Scroll(x) if x == id), self.cfg.vim.then_some(focused && self.focused));
                let t = d.text().unwrap();
                let n = t.lines();
                info = match d.sel_lines() {
                    Some((a, e)) if e > a => format!("{} lines selected", e - a + 1),
                    _ => {
                        let lang = t.lang.map(syntax::lang_name).unwrap_or("Text");
                        format!("{lang}  ·  {n} line{}", if n == 1 { "" } else { "s" })
                    }
                };
            }
            Body::Image(None) => say = Some(("Windows cannot show this picture.".into(), true)),
            Body::Image(Some(p)) => {
                let clear = p.clear;
                if let Some((b, w, h)) = g.picture(&pic, 0, || None) {
                    let room = body.inset((28.0 * s).min(body.w / 8.0).min(body.h / 8.0));
                    let f = (room.w / w as f32).min(room.h / h as f32).min(1.0);
                    let (pw, ph) = ((w as f32 * f).round().max(1.0), (h as f32 * f).round().max(1.0));
                    let at = Rect::new((body.cx() - pw / 2.0).round(), (body.cy() - ph / 2.0).round(), pw, ph);
                    g.float(at, 4.0 * s, CARD, BORDER);
                    if clear {
                        // So you see which parts are see-through, and dark parts show.
                        g.checker(at, (8.0 * s).round(), CARD, CARD.mix(BORDER, 0.6));
                    }
                    g.draw_picture(&b, at);
                    d.size = (w, h);
                    info = format!("{w} × {h}");
                } else {
                    d.stamp = None;
                }
            }
            Body::Binary => say = Some(("This is not a text file, so there is nothing to read here.".into(), true)),
            Body::TooBig(n) => say = Some((format!("This file is {}. Grace shows text up to 20 MB.", crate::procmon::fmt_bytes(*n)), true)),
            Body::Error(e) => say = Some((e.clone(), false)),
        }
        let (path, marks) = (d.path.clone(), &d.marks);
        let gone = d.gone;
        let (added, removed) = marks.iter().fold((0, 0), |n, m| (n.0 + m.added, n.1 + m.removed));
        let changed = !marks.is_empty();
        if let Some((why, app)) = say.filter(|_| body.h > 40.0 * s) {
            // What it is, and what to do with it.
            g.clip(body);
            let cy = body.cy() - 30.0 * s;
            g.text(v.docs[v.cur].name(), &g.ui_center, Rect::new(body.x + 12.0 * s, cy - 22.0 * s, body.w - 24.0 * s, 22.0 * s), TEXT);
            g.text(&why, &g.ui_center, Rect::new(body.x + 12.0 * s, cy, body.w - 24.0 * s, 22.0 * s), TEXT_DIM);
            if app {
                let name = crate::links::ext_of(&path).and_then(|e| win::default_app(&e));
                let label = name.map_or("Open with another app".to_string(), |a| format!("Open with {a}"));
                let w = (g.measure(&label, &g.ui) + 32.0 * s).round();
                let b = Rect::new((body.cx() - w / 2.0).round(), (cy + 36.0 * s).round(), w, (32.0 * s).round());
                g.round(b, 8.0 * s, TAB_ON.mix(BORDER, self.hover_fade.amount(key | 100 + Btn::App as u64)), 1.0);
                g.text(&label, &g.ui_center, b, TEXT);
                if b.bottom() <= body.bottom() {
                    v.btns.push((b, Btn::App));
                }
            }
            g.unclip();
        }
        if foot.h < 1.0 {
            return busy;
        }

        // The bottom line: where the file is, what changed, what it is.
        g.fill(Rect::new(foot.x, foot.y, foot.w, 1.0), FOOT_EDGE);
        let mut right = foot.right() - 14.0 * s;
        if gone {
            info = "Deleted from the disk".into();
        }
        let iw = g.measure(&info, &g.ui_small);
        let roomy = foot.w > 380.0 * s || gone;
        if !info.is_empty() && roomy {
            right -= iw;
            g.text(&info, &g.ui_small, Rect::new(right, foot.y, iw + 2.0, foot.h), if gone { RED } else { TEXT_DIM });
            right -= 10.0 * s;
        }
        if changed {
            let (a, b) = (format!("+{added}"), format!("−{removed}"));
            let (wa, wb) = (g.measure(&a, &g.ui_small), g.measure(&b, &g.ui_small));
            let ch = (22.0 * s).round();
            let w = (wa + wb + 22.0 * s).round();
            let c = Rect::new((right - w).round(), (foot.cy() - ch / 2.0).round(), w, ch);
            g.round(c, 6.0 * s, BG.mix(TAB_HOVER, self.hover_fade.amount(key | 100 + Btn::Change as u64)), 1.0);
            g.text(&a, &g.ui_small, Rect::new(c.x + 8.0 * s, c.y, wa + 2.0, c.h), GREEN);
            g.text(&b, &g.ui_small, Rect::new(c.x + 14.0 * s + wa, c.y, wb + 2.0, c.h), RED);
            v.btns.push((c, Btn::Change));
            right = c.x - 6.0 * s;
        }
        // src › app.rs: the folders dim, and cut from the left when there is no room.
        let short = v.short(&path);
        let mut parts: Vec<&str> = short.split('\\').collect();
        let name = parts.pop().unwrap_or("").to_string();
        let x = foot.x + 14.0 * s;
        let nw = g.measure(&name, &g.ui_small);
        let mut dirs = parts.iter().map(|p| format!("{p}  ›  ")).collect::<String>();
        while !parts.is_empty() && x + g.measure(&dirs, &g.ui_small) + nw > right - 8.0 * s {
            parts.remove(0);
            dirs = if parts.is_empty() { String::new() } else { format!("…  ›  {}", parts.iter().map(|p| format!("{p}  ›  ")).collect::<String>()) };
        }
        let dw = g.measure(&dirs, &g.ui_small);
        g.text(&dirs, &g.ui_small, Rect::new(x, foot.y, dw + 2.0, foot.h), TEXT_DIM);
        g.text(&name, &g.ui_small, Rect::new(x + dw, foot.y, (right - x - dw).max(0.0).min(nw + 2.0), foot.h), TEXT);
        busy
    }

    fn draw_file_head(&self, v: &mut FileView, id: u64, head: Rect, focused: bool) {
        let g = &self.gfx;
        let s = g.scale;
        let key = KEY | id << 8;
        let bs = (26.0 * s).round();
        let mut right = head.right() - 8.0 * s;
        let mut icons = vec![(Btn::More, "\u{E712}")];
        if !self.cfg.editor.trim().is_empty() {
            icons.push((Btn::Editor, crate::linkmenu::I_OPEN_SMALL));
        }
        for (b, icon) in icons {
            let r = Rect::new((right - bs).round(), (head.cy() - bs / 2.0).round(), bs, bs);
            let lit = self.hover_fade.amount(key | 100 + b as u64);
            g.round(r, 7.0 * s, BG.mix(TAB_HOVER, lit), 1.0);
            g.text(icon, &g.icons, r, TEXT_DIM.mix(TEXT, lit));
            v.btns.push((r, b));
            right = r.x - 2.0 * s;
        }
        // The files. Little room: the names of the others are cut, then some hide. The open
        // one keeps its whole name.
        let gap = 2.0 * s;
        let room = (right - 8.0 * s - head.x - 8.0 * s).max(0.0);
        let names: Vec<String> = (0..v.docs.len()).map(|i| v.label(i)).collect();
        let xw = (18.0 * s).round();
        let wish: Vec<f32> = names.iter().map(|n| (g.measure(n, &g.ui) + 20.0 * s).min(220.0 * s).ceil()).collect();
        let open = wish.get(v.cur).map_or(0.0, |w| w.min(room));
        let others: Vec<f32> = wish.iter().enumerate().filter(|(i, _)| *i != v.cur).map(|(_, w)| *w).collect();
        let most = fit_widths(&others, room - open - gap, gap, 56.0 * s);
        let width = |i: usize| if i == v.cur { open } else { wish[i].min(most) };
        let fits = |i: usize, from: usize| (from..=i).map(|k| width(k) + gap).sum::<f32>() <= room + gap;
        let mut first = 0;
        while first < v.cur && !fits(v.cur, first) {
            first += 1;
        }
        let th = (26.0 * s).round();
        let mut x = head.x + 8.0 * s;
        v.tabs.clear();
        let (mx, my) = self.ui.mouse;
        for (i, name) in names.iter().enumerate() {
            let w = width(i);
            if i < first || x + w > right - 6.0 * s && i > first {
                v.tabs.push((Rect::default(), Rect::default()));
                continue;
            }
            let r = Rect::new(x.round(), (head.cy() - th / 2.0).round(), w.min(right - 6.0 * s - x).max(0.0).round(), th);
            let on = i == v.cur;
            let lit = self.hover_fade.amount(key | i as u64);
            // The keyboard is in the chat: the open file steps back.
            let under = if !on { BG.mix(TAB_HOVER, lit) } else if focused { TAB_ON } else { QUIET_TAB };
            if on || lit > 0.0 {
                g.round(r, 7.0 * s, under, 1.0);
            }
            let has_x = r.w > 34.0 * s;
            let c = Rect::new(r.right() - xw - 5.0 * s, (r.cy() - xw / 2.0).round(), if has_x { xw } else { 0.0 }, xw);
            let ink = if !on { TEXT_DIM.mix(TEXT, lit) } else if focused { TEXT } else { QUIET_TEXT };
            g.text(name, &g.ui, Rect::new(r.x + 10.0 * s, r.y, (r.w - 19.0 * s).max(0.0), r.h), if v.docs[i].gone { RED.mix(ink, 0.4) } else { ink });
            // The × only under the mouse, over the end of the name.
            if has_x && lit > 0.0 {
                let hot = c.contains(mx, my);
                g.blend_side(Rect::new(c.x - 16.0 * s, r.y, 16.0 * s, r.h), (under, 0.0), (under, 1.0), lit);
                g.fill_a(Rect::new(c.x, r.y, r.right() - 7.0 * s - c.x, r.h), under, lit);
                if hot {
                    g.round(c, 5.0 * s, under.mix(TEXT_DIM, 0.28), 1.0);
                }
                let k = 3.4 * s;
                let col = under.mix(if hot { TEXT } else { TEXT_DIM }, lit);
                g.line(c.cx() - k, c.cy() - k, c.cx() + k, c.cy() + k, 1.2 * s, col);
                g.line(c.cx() + k, c.cy() - k, c.cx() - k, c.cy() + k, 1.2 * s, col);
            }
            v.tabs.push((r, c));
            x = r.right() + gap;
        }
        g.fill(Rect::new(head.x, head.bottom() - 1.0, head.w, 1.0), BORDER.mix(BG, 0.35));
    }

    /// What a small button in a file pane does, under it.
    pub fn paint_file_tip(&self) {
        let (mx, my) = self.ui.mouse;
        let u = &self.ui;
        if !matches!(u.drag, Drag::None) || u.pop.is_some() || u.finder.is_some() || u.diff.is_some() || u.modal.is_some() {
            return;
        }
        let Some((id, r)) = self.pane_at(mx, my) else { return };
        let Some(v) = self.view(id) else { return };
        let g = &self.gfx;
        let s = g.scale;
        let (b, text) = if let Some((b, k)) = v.btns.iter().find(|(b, _)| b.contains(mx, my)) {
            let t = match k {
                Btn::Editor => format!("Open in {}", self.editor_name()),
                Btn::More => "More".into(),
                Btn::Change => "Next change since the last commit   Alt+↓".into(),
                Btn::App => return,
            };
            (*b, t)
        } else if let Some(i) = v.tabs.iter().position(|(t, _)| t.contains(mx, my)) {
            let Some(d) = v.docs.get(i) else { return };
            (v.tabs[i].0, v.short(&d.path))
        } else {
            return;
        };
        let w = g.measure(&text, &g.ui_small) + 20.0 * s;
        let h = 26.0 * s;
        let x = (b.cx() - w / 2.0).clamp(r.x + 6.0 * s, (r.right() - w - 6.0 * s).max(r.x + 6.0 * s));
        // Below it, or above it when it is in the bottom line.
        let y = if b.y > r.cy() { b.y - h - 6.0 * s } else { b.bottom() + 8.0 * s };
        let t = Rect::new(x.round(), y.round(), w.round(), h.round());
        g.float(t, 7.0 * s, CARD, BORDER);
        g.text(&text, &g.ui_small, Rect::new(t.x + 10.0 * s, t.y, t.w - 18.0 * s, t.h), TEXT);
    }

    /// The file pane of the open tab, for tests.
    pub fn file_state(&self) -> serde_json::Value {
        let Some(id) = self.tabs.get(self.active).and_then(|t| t.root.leaves().into_iter().find(|id| self.is_file(*id))) else {
            return json!({"ok": true, "files": []});
        };
        let v = self.view(id).unwrap();
        let r4 = |r: &Rect| json!([r.x, r.y, r.w, r.h]);
        let Some(d) = v.doc() else { return json!({"ok": true, "files": []}) };
        let kind = match &d.body {
            Body::Loading => "loading",
            Body::Text(_) => "text",
            Body::Image(_) => "image",
            Body::Binary => "binary",
            Body::TooBig(_) => "too big",
            Body::Error(_) => "error",
        };
        json!({
            "ok": true, "pane": id, "focused": self.focused_id() == Some(id), "cur": v.cur, "kind": kind, "gone": d.gone,
            "files": v.docs.iter().map(|d| v.short(&d.path)).collect::<Vec<_>>(),
            "lines": d.lines(), "top": [d.top.0 + 1, d.top.1], "left": d.left, "page": d.page, "cols": d.cols, "wrap": d.wrapped(),
            "line": d.line.map(|l| l + 1), "moving": d.remaining().abs() > 0.01 || v.room_now().1 || v.room.0 != self.ui.search.as_ref().is_some_and(|s| s.pane == id), "size": [d.size.0, d.size.1],
            "selection": d.selection(), "hits": d.hits.len(), "hit": d.hit_now(),
            "marks": d.marks.iter().map(|m| json!([m.line + 1, m.n, format!("{:?}", m.kind)])).collect::<Vec<_>>(),
            "fresh": d.fresh.as_ref().map(|(l, _)| l.iter().map(|(a, e)| [a + 1, *e]).collect::<Vec<_>>()),
            "text": r4(&v.geo.text), "x0": v.geo.x0, "lh": v.geo.lh, "cw": v.cell_w(), "head": r4(&v.geo.head),
            "tabs": v.tabs.iter().map(|(r, c)| json!([r4(r), r4(c)])).collect::<Vec<_>>(),
            "buttons": v.btns.iter().map(|(r, b)| json!([format!("{b:?}"), r4(r)])).collect::<Vec<_>>(),
            "thread": self.files.is_some(),
        })
    }
}

fn slide(d: &mut Doc, by: i64) {
    // Wrapped text has only its tables to move.
    let widest = d.text().map_or(0, |t| if d.wrapped() { t.tables } else { t.widest });
    if widest == 0 {
        return;
    }
    d.left = (d.left as i64 + by).clamp(0, (widest + 4).saturating_sub(d.cols) as i64) as usize;
}

/// The words for Claude: the place, and the lines themselves when they are not too many.
fn about(name: &str, lines: Option<(usize, usize)>, text: Option<&str>) -> String {
    let (Some((a, e)), Some(text)) = (lines, text) else {
        return if name.contains(' ') { format!("@\"{name}\" ") } else { format!("@{name} ") };
    };
    let place = if a == e { format!("{name}, line {a}") } else { format!("{name}, lines {a}-{e}") };
    if e - a >= 200 {
        return format!("{place}: ");
    }
    let text = text.trim_end();
    let fence = if text.contains("```") { "~~~" } else { "```" };
    format!("From {place}:\n{fence}\n{text}\n{fence}\n")
}

/// The widest a tab may be so that all fit in `room` (never under `least`).
fn fit_widths(wish: &[f32], room: f32, gap: f32, least: f32) -> f32 {
    let total = |most: f32| wish.iter().map(|w| w.min(most) + gap).sum::<f32>() - gap;
    let mut most = wish.iter().copied().fold(least, f32::max);
    while most > least && total(most) > room {
        most = (most - 4.0).max(least);
    }
    most
}

// ---------------- drawing the text ----------------

/// Colours that sit well on the page's dark blue-grey, close to the terminal's own.
/// `picked`: on the selection, where the quiet ones need more light.
fn ink(k: K, picked: bool) -> (Rgb, usize) {
    match k {
        K::Comment | K::Mark | K::Soft if picked => (PICKED_DIM, 0),
        K::Comment => (Rgb::hex(0x7F8794), 0),
        K::Str => (Rgb::hex(0x9FCB8C), 0),
        K::Num => (Rgb::hex(0xE0AC7B), 0),
        K::Kw => (Rgb::hex(0xC49CE8), 0),
        K::Call => (Rgb::hex(0x82B6F2), 0),
        K::Type => (Rgb::hex(0xE2C78D), 0),
        K::Tag => (Rgb::hex(0xE78E95), 0),
        K::Key => (Rgb::hex(0x86CAD4), 0),
        K::Head => (HEAD_TEXT, 1),
        K::Bold => (HEAD_TEXT, 1),
        K::Italic => (FG, 2),
        K::Code => (Rgb::hex(0xDDE1E8), 0),
        K::Link => (Rgb::hex(0x82B6F2), 0),
        K::Quote => (Rgb::hex(0x9AA1AD), 0),
        K::Mark => (Rgb::hex(0x4A505B), 0),
        K::Soft => (Rgb::hex(0x6F7683), 0),
    }
}

/// A row on screen.
struct Vis {
    y: f32,
    line: usize,
    row: Row,
    /// Its line's first row (gets the number).
    first: bool,
    /// Its line's last row.
    last: bool,
    /// The line goes on past the right edge.
    more: bool,
    /// The column of each byte (Row::columns).
    cols: Vec<u32>,
}

/// How far the text is moved down for the find box: now, and when it stops moving.
#[derive(Clone, Copy)]
struct Shift {
    now: f32,
    end: f32,
    moving: bool,
}

/// The scrollbar's handle in a bar of height `h`: where it starts, and how high it is. None
/// when a handle of at least `least` has no room to move.
fn thumb(h: f32, page: f32, now: f32, last: f32, least: f32) -> Option<(f32, f32)> {
    if h <= least {
        return None;
    }
    let th = (h * page / (page + last).max(1.0)).max(least).min(h);
    Some(((h - th) * (now / last.max(0.01)).clamp(0.0, 1.0), th))
}

/// Draws the page of text. True while it glides or fades.
/// `cursor`: Vim's one shows, and if the keys go here.
fn draw_text(g: &Gfx, d: &mut Doc, geo: &mut Geo, body: Rect, shift: Shift, searching: bool, mouse: (f32, f32), dragging: bool, cursor: Option<bool>) -> bool {
    let s = g.scale;
    let cw = g.cell_w;
    let lh = (g.cell_h * 1.12).round();
    let pad = (6.0 * s + shift.now).round();
    let area = Rect::new(body.x, body.y + pad, body.w, (body.h - pad).max(1.0).round());
    let digits = d.lines().to_string().len().max(3) as f32;
    let num_right = (area.x + 14.0 * s + digits * cw).round();
    let strip = num_right + (8.0 * s).round();
    let x0 = strip + (16.0 * s).round();
    *geo = Geo { text: area, x0, lh, ..*geo };
    d.cols = ((area.right() - 18.0 * s - x0) / cw).floor().max(4.0) as usize;
    d.page = ((body.h - 6.0 * s - shift.end) / lh).floor().max(1.0) as usize;
    if !d.wrapped() {
        d.top.1 = 0;
    }
    d.top.0 = d.top.0.min(d.lines() - 1);
    d.top.1 = d.top.1.min(d.rows_in(d.top.0) - 1);
    let end = d.end();
    if d.top > end && shift.moving {
        // At the end of the file, and the find box closed: the text stays where it is.
        d.go(end, FIND_MS);
    }
    d.top = d.top.min(end);
    if std::mem::take(&mut d.goto) {
        if let Some(l) = d.line {
            let first = d.stamp.is_none();
            d.line = Some(l.min(d.lines() - 1));
            d.vim.go(l.min(d.lines() - 1));
            d.reveal(l, GLIDE_JUMP);
            if first {
                d.glide = None;
            }
        }
    }
    let mut busy = false;
    if let Some((_, at, t)) = d.glide {
        if ms(at) >= t {
            d.glide = None;
        } else {
            busy = true;
        }
    }

    let d = &*d;
    let Some(t) = d.text() else { return false };
    let (start, frac) = d.shown();
    let mut vis: Vec<Vis> = Vec::new();
    let mut at = start;
    let mut y = area.y - (frac * lh).round();
    while y < area.bottom() {
        let l = t.line(at.0);
        let row = d.row(at).seen(l, d.left_of(at.0), d.cols);
        let last = at.1 + 1 >= d.rows_in(at.0);
        vis.push(Vis { y, line: at.0, row, first: at.1 == 0, last, more: d.flat(at.0) && row.e < l.len(), cols: row.columns(l) });
        if !last {
            at.1 += 1;
        } else if at.0 + 1 < t.lines() {
            at = (at.0 + 1, 0);
        } else {
            break;
        }
        y += lh;
    }
    let (Some(top), Some(bottom)) = (vis.first(), vis.last()) else { return false };
    let seen = (t.start(top.line) + top.row.a, t.start(bottom.line) + bottom.row.e);
    g.clip(area);

    // Behind the text: code blocks, the line it was opened at, lines that just changed.
    let right = area.right() - 14.0 * s;
    if t.markdown {
        let mut i = 0;
        while i < vis.len() {
            if !t.in_fence(vis[i].line) {
                i += 1;
                continue;
            }
            let from = i;
            while i < vis.len() && t.in_fence(vis[i].line) {
                i += 1;
            }
            // Cut off by the page's edge: no round corners there.
            let up = if from == 0 && (vis[0].line > 0 && t.in_fence(vis[0].line - 1) || !vis[0].first) { 20.0 * s } else { 0.0 };
            let down = if i == vis.len() && bottom.line + 1 < t.lines() && t.in_fence(bottom.line + 1) { 20.0 * s } else { 0.0 };
            let (a, b) = (vis[from].y - up, vis[i - 1].y + lh + down);
            g.round(Rect::new(x0 - 10.0 * s, a, right - x0 + 10.0 * s, b - a), 7.0 * s, CODE_BG, 1.0);
        }
    }
    let fresh = d.fresh.as_ref().map(|(l, at)| (l, 1.0 - ease(ms(*at) / FRESH_MS))).filter(|f| f.1 > 0.0);
    busy |= fresh.is_some();
    for r in &vis {
        if d.line == Some(r.line) {
            g.fill_a(Rect::new(area.x, r.y, area.w, lh), SELECTION, 0.34);
        }
        if let Some((l, k)) = fresh {
            if l.iter().any(|(a, e)| (*a..*e).contains(&r.line)) {
                g.fill_a(Rect::new(area.x, r.y, area.w, lh), GREEN, 0.16 * k);
            }
        }
    }

    // A part of the text (bytes a..e) on one row: its left edge and width.
    let span = |r: &Vis, a: usize, e: usize| -> Option<(f32, f32)> {
        let ls = t.start(r.line);
        let len = t.line(r.line).len();
        let (ra, re) = (ls + r.row.a, ls + r.row.e);
        if r.row.a == len && d.left_of(r.line) > 0 {
            return None; // all of it is scrolled away
        }
        // The line end counts as half a letter, so a selected empty line shows.
        let tail = r.row.e == len && a <= re && e > re;
        let (a, e) = (a.max(ra), e.min(re));
        if a > e || (a == e && !tail) {
            return None;
        }
        let (ca, ce) = (r.cols[a - ra] as f32, r.cols[e - ra] as f32 + if tail { 0.5 } else { 0.0 });
        (ce > ca).then_some((x0 + ca * cw, (ce - ca) * cw))
    };
    let mut pieces: Vec<Vec<Piece>> = Vec::with_capacity(vis.len());
    for (i, r) in vis.iter().enumerate() {
        let mut p = Vec::new();
        if i > 0 && vis[i - 1].line == r.line {
            p = pieces[i - 1].clone();
        } else {
            t.pieces(r.line, &mut p);
        }
        let ls = t.start(r.line);
        for (a, e, _) in p.iter().filter(|x| x.2 == K::Code) {
            if let Some((x, w)) = span(r, ls + *a as usize, ls + *e as usize) {
                g.round(Rect::new(x - 2.0 * s, r.y + 1.0 * s, w + 4.0 * s, lh - 2.0 * s), 4.0 * s, PILL, 1.0);
            }
        }
        pieces.push(p);
    }
    if searching {
        // Per row, only the words that show: one long line can have thousands.
        for r in &vis {
            let (a, e) = (t.start(r.line) + r.row.a, t.start(r.line) + r.row.e);
            let from = d.hits.partition_point(|h| *h as usize + d.query.len() <= a);
            for h in d.hits[from..].iter().map(|h| *h as usize).take_while(|h| *h < e) {
                if let Some((x, w)) = span(r, h, h + d.query.len()) {
                    g.round(Rect::new(x, r.y + 1.0, w, lh - 2.0), 3.0 * s, AMBER, 0.28);
                }
            }
        }
    }
    let sel = d.sel.map(|x| x.range()).filter(|(a, e)| e > a && *a <= seen.1 && *e >= seen.0);
    if let Some((a, e)) = sel {
        for r in &vis {
            if let Some((x, w)) = span(r, a, e) {
                g.fill(Rect::new(x, r.y, w, lh), PICKED);
            }
        }
    }

    // The text, the line numbers, and what changed since the last commit.
    let dy = ((lh - g.cell_h) / 2.0).round();
    for (r, p) in vis.iter().zip(&pieces) {
        let ls = t.start(r.line);
        let picked = sel.map_or((0, 0), |(a, e)| (a.saturating_sub(ls), e.saturating_sub(ls)));
        draw_row(g, t.line(r.line), &r.row, p, picked, (x0, r.y, dy, lh));
        if r.last && matches!(p[..], [(a, e, K::Mark), (_, _, K::Head), ..] if e - a <= 2) {
            // Under the big headings.
            g.fill(Rect::new(x0, r.y + lh - 1.0, right - x0, 1.0), RULE);
        }
        if r.first {
            let n = (r.line + 1).to_string();
            let c = if d.line == Some(r.line) { TEXT } else { TEXT_DIM.mix(BG, 0.20) };
            if let Some(l) = g.make_layout(&wstr(&n), 0, false, false) {
                g.draw_layout(&l, num_right - n.len() as f32 * cw, r.y + dy, c);
            }
        }
        for m in &d.marks[d.marks.partition_point(|m| m.line + m.n.max(1) <= r.line)..] {
            if m.line > r.line {
                break;
            }
            let bar = (3.0 * s).round();
            match m.kind {
                Change::Removed if r.first => g.round(Rect::new(strip - 1.0 * s, r.y - 1.5 * s, 9.0 * s, 3.0 * s), 1.5 * s, RED, 0.9),
                Change::Removed => {}
                k => g.fill(Rect::new(strip, r.y, bar, lh), if k == Change::Added { GREEN.mix(BG, 0.2) } else { BLUE.mix(BG, 0.2) }),
            }
        }
        // Lines removed at the very end of the file have no line after them.
        if r.line + 1 == t.lines() {
            if d.marks.last().is_some_and(|m| m.kind == Change::Removed && m.line > r.line) {
                g.round(Rect::new(strip - 1.0 * s, r.y + lh - 1.5 * s, 9.0 * s, 3.0 * s), 1.5 * s, RED, 0.9);
            }
        }
    }
    if let Some(keys) = cursor.filter(|_| !t.text.is_empty()) {
        let (a, e) = d.vim_cursor();
        for r in vis.iter().filter(|r| r.line == t.line_of(a)) {
            let ls = t.start(r.line);
            // The end of a wrapped row is the start of the next one.
            if a < ls + r.row.a || a > ls + r.row.e || (a == ls + r.row.e && !r.last) {
                continue;
            }
            let (x, w) = if e > a { span(r, a, e).unwrap_or((x0, cw)) } else { (x0 + r.cols[a - ls - r.row.a] as f32 * cw, cw) };
            let at = Rect::new(x.round(), r.y, w.min(4.0 * cw).round(), lh);
            if keys {
                g.fill(at, ACCENT);
                let letter = &t.text[a..e];
                if let Some(l) = g.make_layout(&wstr(letter), 0, false, false).filter(|_| !letter.trim().is_empty()) {
                    g.draw_layout(&l, x, r.y + dy, BG);
                }
            } else {
                g.outline(at, 0.0, ACCENT.mix(BG, 0.5), 1.0);
            }
        }
    }
    // Rows that go on fade out at the right, in the colour they stand on.
    let edge = x0 + (d.cols + 1) as f32 * cw;
    let under = |r: &Vis| {
        if sel.is_some_and(|(a, e)| a < t.start(r.line) + r.row.e && e >= t.start(r.line) + r.row.e) {
            return PICKED;
        }
        let mut c = if t.in_fence(r.line) { CODE_BG } else { BG };
        if d.line == Some(r.line) {
            c = c.mix(SELECTION, 0.34);
        }
        match fresh {
            Some((l, k)) if l.iter().any(|(a, e)| (*a..*e).contains(&r.line)) => c.mix(GREEN, 0.16 * k),
            _ => c,
        }
    };
    let mut i = 0;
    while i < vis.len() {
        let from = i;
        let c = under(&vis[i]);
        i += 1;
        if vis[from].more {
            while i < vis.len() && vis[i].more && under(&vis[i]) == c {
                i += 1;
            }
            let w = (24.0 * s).min(edge - x0);
            g.blend_side(Rect::new(edge - w, vis[from].y, w, (i - from) as f32 * lh), (c, 0.0), (c, 1.0), 1.0);
        }
    }
    // And at the bottom, as long as there is more below.
    let below = if bottom.last && bottom.line + 1 == t.lines() { ((bottom.y + lh - area.bottom()) / lh).clamp(0.0, 1.0) } else { 1.0 };
    let fade = (20.0 * s).round().min(area.h);
    g.blend(Rect::new(area.x, area.bottom() - fade, area.w, fade), 0.0, (BG, 0.0), (BG, 1.0), below);
    g.unclip();
    if t.text.is_empty() {
        g.text("This file is empty.", &g.ui_center, body, TEXT_DIM);
    }

    // The scrollbar, with a tick for each change and each found word.
    let end = d.end();
    let n = t.lines() as f32;
    let bar = Rect::new(area.right() - 14.0 * s, area.y, 14.0 * s, area.h - 4.0 * s);
    if end > (0, 0) && bar.h > 8.0 * s {
        let tick = |line: usize, rows: usize, c: Rgb, x: f32, w: f32| {
            let y = bar.y + bar.h * line as f32 / n;
            let h = (bar.h * rows as f32 / n).max(2.0 * s);
            g.fill_a(Rect::new(x, y.min(bar.bottom() - h).round(), w, h.round()), c, 0.75);
        };
        for m in d.marks.iter().take(400) {
            let c = match m.kind {
                Change::Added => GREEN,
                Change::Changed => BLUE,
                Change::Removed => RED,
            };
            tick(m.line, m.n, c, bar.right() - 3.0 * s, 3.0 * s);
        }
        if searching {
            let step = (d.hits.len() / 400).max(1);
            let mut before = usize::MAX;
            for h in d.hits.iter().step_by(step) {
                let line = t.line_of(*h as usize);
                if line != before {
                    tick(line, 1, AMBER, bar.x + 2.0 * s, 8.0 * s);
                }
                before = line;
            }
        }
        let hot = dragging || bar.contains(mouse.0, mouse.1);
        let pos = |p: (usize, usize), part: f32| p.0 as f32 + (p.1 as f32 + part) / d.rows_in(p.0) as f32;
        let (now, last) = (pos(start, frac), pos(end, 0.0));
        if let Some((ty, th)) = thumb(bar.h, d.page as f32, now, last, 28.0 * s) {
            let w = if hot { 8.0 } else { 5.0 } * s;
            g.round(Rect::new(bar.right() - 5.0 * s - w, bar.y + ty, w, th), w / 2.0, TEXT_DIM, if hot { 0.6 } else { 0.32 });
        }
    }
    busy
}

/// What a row is drawn from.
#[derive(Debug, PartialEq)]
enum Part<'a> {
    /// Letters of one colour, drawn in one go.
    Run(&'a [u16]),
    /// A word whose letters join (script.rs): its columns, and whether the one behind it is empty.
    Word(&'a [u16], usize, bool),
    /// An odd letter, alone in its own cell.
    One(char),
    /// A control sign: a small dot.
    Dot,
    /// A hidden sign that turns the reading direction around: a small bar in a warning colour.
    Turn,
}

/// Cuts a row into the parts to draw, each with its column and its colour. `picked` is the
/// selected part of the line, in bytes; `easy` says that the font has a letter.
///
/// A sign that turns the reading direction around ends the run and is never part of one:
/// the text engine would obey it, and code would show in another order than it runs in.
fn parts(line: &str, row: &Row, pieces: &[Piece], picked: (usize, usize), easy: &dyn Fn(char) -> bool, put: &mut dyn FnMut(usize, (Rgb, usize), Part)) {
    let mut run: Vec<u16> = Vec::new();
    let (mut run_col, mut run_ink) = (0, (FG, 0));
    // A word whose letters join (script.rs), and how many columns it has.
    let mut word: Vec<u16> = Vec::new();
    let (mut word_col, mut word_ink, mut word_w) = (0, (FG, 0), 0);
    let mut k = 0;
    let mut two = [0u16; 2];
    for c in row.cells(line) {
        let col = c.col - row.col + row.ind;
        while k < pieces.len() && pieces[k].1 as usize <= c.byte {
            k += 1;
        }
        let on = (picked.0..picked.1).contains(&c.byte);
        let ink = pieces.get(k).filter(|p| p.0 as usize <= c.byte).map_or((FG, 0), |p| ink(p.2, on));
        if !word.is_empty() {
            if c.w == 0 || crate::script::joins(c.c) && ink == word_ink {
                word.extend_from_slice(c.c.encode_utf16(&mut two));
                word_w += c.w;
                continue;
            }
            put(word_col, word_ink, Part::Word(&word, word_w, c.c == ' '));
            word.clear();
        }
        if crate::script::joins(c.c) && c.w > 0 {
            if !run.is_empty() {
                put(run_col, run_ink, Part::Run(&run));
                run.clear();
            }
            (word_col, word_ink, word_w) = (col, ink, c.w);
            word.extend_from_slice(c.c.encode_utf16(&mut two));
            continue;
        }
        if (c.c == ' ' || c.w == 0) && !run.is_empty() {
            run.extend_from_slice(c.c.encode_utf16(&mut two));
        }
        if c.c == ' ' || c.w == 0 {
            continue;
        }
        let alone = if filetext::turns(c.c) {
            Some(Part::Turn)
        } else if c.c < ' ' {
            Some(Part::Dot)
        } else if c.w != 1 || crate::render::is_box(c.c) || !easy(c.c) {
            Some(Part::One(c.c))
        } else {
            None
        };
        if !run.is_empty() && (alone.is_some() || ink != run_ink) {
            put(run_col, run_ink, Part::Run(&run));
            run.clear();
        }
        if let Some(p) = alone {
            if c.c != '\t' {
                put(col, ink, p);
            }
            continue;
        }
        if run.is_empty() {
            (run_col, run_ink) = (col, ink);
        }
        run.extend_from_slice(c.c.encode_utf16(&mut two));
    }
    if !run.is_empty() {
        put(run_col, run_ink, Part::Run(&run));
    }
    if !word.is_empty() {
        put(word_col, word_ink, Part::Word(&word, word_w, true));
    }
}

fn draw_row(g: &Gfx, line: &str, row: &Row, pieces: &[Piece], picked: (usize, usize), (x0, y, dy, lh): (f32, f32, f32, f32)) {
    let (cw, s) = (g.cell_w, g.scale);
    parts(line, row, pieces, picked, &|c| g.has_glyph(c), &mut |col, (c, font), part| {
        let x = x0 + col as f32 * cw;
        match part {
            Part::Run(run) => {
                if let Some(l) = g.make_layout(run, font, false, false) {
                    g.draw_layout(&l, x, y + dy, c);
                }
            }
            Part::Word(text, places, free) => {
                if let Some(w) = g.word(text, font, places, free) {
                    g.draw_word(&w, x, y + dy, c);
                }
            }
            Part::One(ch) if crate::render::is_box(ch) => crate::render::draw_box(g, ch, x, y, cw, lh, c),
            Part::One(ch) => g.draw_special(ch.encode_utf16(&mut [0; 2]), font, false, false, x, y + dy, c),
            Part::Dot => g.round(Rect::new(x + cw * 0.35, y + lh * 0.45, cw * 0.3, cw * 0.3), cw * 0.15, TEXT_DIM, 1.0),
            Part::Turn => g.round(Rect::new(x + (cw - 3.0 * s) / 2.0, y + lh * 0.2, 3.0 * s, lh * 0.6), 1.5 * s, AMBER, 1.0),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(path: &str, text: &str, cols: usize, page: usize) -> Doc {
        let mut d = Doc::new(path, None);
        d.body = Body::Text(Text::new(text.into(), syntax::lang_of(path)));
        d.cols = cols;
        d.page = page;
        d
    }

    fn st() -> Stamp {
        Stamp { time: SystemTime::UNIX_EPOCH, len: 1 }
    }

    #[test]
    fn steps_over_wrapped_rows() {
        // Rows: "aa bb cc " + "dd" (8 columns is the least), "", "x".
        let d = doc("a.md", "aa bb cc dd\n\nx", 9, 2);
        assert_eq!(d.rows_in(0), 2);
        assert_eq!(d.step((0, 0), 1), (0, 1));
        assert_eq!(d.step((0, 0), 2), (1, 0));
        assert_eq!(d.step((0, 0), 99), (2, 0));
        assert_eq!(d.step((2, 0), -2), (0, 1));
        assert_eq!(d.step((2, 0), -99), (0, 0));
        assert_eq!((d.between((0, 0), (2, 0), 99), d.between((2, 0), (0, 1), 99)), (3, -2));
        assert_eq!(d.end(), (1, 0));
        // Code does not wrap: one row per line.
        let d = doc("a.rs", "aa bb cc dd\n\nx", 9, 2);
        assert_eq!((d.step((0, 0), 1), d.end()), ((1, 0), (1, 0)));
    }

    #[test]
    fn the_same_text_stays_on_screen() {
        let old: String = (0..100).map(|i| format!("line {i}\n")).collect();
        let mut d = doc("a.rs", &old, 80, 10);
        d.top = (50, 0);
        d.line = Some(52);
        // Three new lines above, one line gone below.
        let new = old.replace("line 10\n", "line 10\nnew\nnew\nnew\n");
        d.take(Body::Text(Text::new(new.clone(), None)), st());
        assert_eq!((d.top.0, d.line), (53, Some(55)));
        assert_eq!(d.fresh.as_ref().map(|f| f.0.clone()), Some(vec![(11, 14)]));
        assert_eq!(d.text().unwrap().line(d.top.0), "line 50");
        // A change below changes nothing here.
        d.take(Body::Text(Text::new(new.replace("line 90\n", ""), None)), st());
        assert_eq!(d.top.0, 53);
        // Nearly everything gone: still inside the file.
        d.take(Body::Text(Text::new("x".into(), None)), st());
        assert_eq!(d.top, (0, 0));
    }

    #[test]
    fn finds_and_goes_around() {
        let mut d = doc("a.rs", "foo bar\nFoo\nbar foo", 80, 10);
        d.query = "foo".into();
        d.find();
        assert!(d.hit(true, false));
        assert_eq!((d.selection(), d.hit_now()), (Some("foo"), Some(1)));
        d.hit(true, true);
        assert_eq!((d.selection(), d.hit_now()), (Some("Foo"), Some(2)));
        d.hit(true, true);
        d.hit(true, true);
        assert_eq!(d.hit_now(), Some(1), "around the end");
        d.hit(false, true);
        assert_eq!(d.hit_now(), Some(3), "and back");
    }

    #[test]
    fn goes_from_change_to_change() {
        let mut d = doc("a.rs", &"x\n".repeat(200), 80, 10);
        let m = |line| Mark { line, n: 1, kind: Change::Changed, added: 1, removed: 1 };
        d.marks = vec![m(20), m(90), m(150)];
        let mut go = |f| {
            d.change(f);
            d.line.unwrap()
        };
        assert_eq!([go(true), go(true), go(true), go(true), go(false)], [20, 90, 150, 20, 150]);
    }

    #[test]
    fn selects_words_and_lines() {
        let mut d = doc("a.rs", "let my_var = 1;\nnext", 80, 10);
        d.sel = Some(Sel { from: d.grab(6, 2), to: d.grab(6, 2), grain: 2 });
        assert_eq!(d.selection(), Some("my_var"));
        // Dragged back over "let": both words.
        d.sel = Some(Sel { from: d.grab(6, 2), to: d.grab(1, 2), grain: 2 });
        assert_eq!(d.selection(), Some("let my_var"));
        d.sel = Some(Sel { from: d.grab(6, 3), to: d.grab(6, 3), grain: 3 });
        assert_eq!((d.selection(), d.sel_lines()), (Some("let my_var = 1;\n"), Some((1, 1))));
    }

    #[test]
    fn words_for_claude() {
        assert_eq!(about("src/a.rs", None, None), "@src/a.rs ");
        assert_eq!(about("my docs/a.md", None, None), "@\"my docs/a.md\" ");
        assert_eq!(about("a.rs", Some((3, 4)), Some("x\ny\n")), "From a.rs, lines 3-4:\n```\nx\ny\n```\n");
        assert_eq!(about("a.rs", Some((3, 900)), Some("x")), "a.rs, lines 3-900: ");
    }

    #[test]
    fn paths_inside_a_folder() {
        assert_eq!(inside("C:\\Work\\app", "c:\\work\\app\\src\\a.rs"), Some("src\\a.rs"));
        assert_eq!(inside("C:\\Work\\app", "C:\\Work\\apple\\a.rs"), None);
        assert_eq!(inside("", "C:\\a.rs"), None);
    }

    #[test]
    fn same_names_show_their_folder() {
        let mut v = FileView::default();
        for p in ["C:\\w\\auth\\index.ts", "C:\\w\\shop\\index.ts", "C:\\w\\a.ts"] {
            v.show(p, None);
        }
        assert_eq!((0..3).map(|i| v.label(i)).collect::<Vec<_>>(), ["auth\\index.ts", "shop\\index.ts", "a.ts"]);
        v.show("c:\\W\\Shop\\index.ts", Some(4));
        assert_eq!((v.docs.len(), v.cur, v.docs[1].line), (3, 1, Some(4)));
        for i in 0..20 {
            v.show(&format!("C:\\w\\{i}.ts"), None);
        }
        assert_eq!(v.docs.len(), MAX_FILES);
        assert_eq!(v.doc().unwrap().name(), "19.ts");
    }

    #[test]
    fn a_handle_fits_any_bar() {
        // A pane of 60 pixels: the bar is lower than the smallest handle.
        for h in [-3.0, 0.0, 12.0, 28.0] {
            assert_eq!(thumb(h, 1.0, 0.0, 500.0, 28.0), None);
        }
        for h in [28.5, 40.0, 700.0] {
            for now in [0.0, 250.0, 500.0, 900.0] {
                let (y, th) = thumb(h, 10.0, now, 500.0, 28.0).unwrap();
                assert!(th >= 28.0 && y >= 0.0 && y + th <= h + 0.01, "{h} {now}: {y} {th}");
            }
        }
    }

    #[test]
    fn only_numbers_go_to_a_line() {
        assert_eq!([":", ":12", ": 12 "].map(line_query), [Some(""), Some("12"), Some("12")]);
        assert_eq!([":hover", "::", ":1a", "12", ""].map(line_query), [None; 5]);
    }

    #[test]
    fn reads_a_place_in_a_file() {
        let me = concat!(env!("CARGO_MANIFEST_DIR"), "\\src\\main.rs");
        let line = |a: &str| file_arg(&format!("{me}{a}")).map(|(p, l)| (p.ends_with("main.rs"), l));
        assert_eq!([line(""), line(":12"), line(":12:5")], [Some((true, None)), Some((true, Some(12))), Some((true, Some(12)))]);
        assert_eq!([line(":x"), line(".nope:3")], [None, None]);
    }

    #[test]
    fn signs_that_turn_text_are_never_drawn() {
        // "Trojan source": the engine would show the part after U+202E backwards.
        let l = "if ok\u{202E} { // \u{2066}end\u{2069}} x";
        let row = Row { e: l.len(), ..Row::default() };
        let mut got = Vec::new();
        parts(l, &row, &[], (0, 0), &|_| true, &mut |col, _, p| {
            got.push(match p {
                Part::Run(r) => (col, String::from_utf16(r).unwrap()),
                Part::Word(r, w, free) => (col, format!("{}:{w}{}", String::from_utf16(r).unwrap(), if free { "+" } else { "" })),
                p => (col, format!("<{p:?}>")),
            })
        });
        let got: Vec<(usize, &str)> = got.iter().map(|(c, p)| (*c, p.as_str())).collect();
        assert_eq!(got, [(0, "if ok"), (5, "<Turn>"), (7, "{ // "), (12, "<Turn>"), (13, "end"), (16, "<Turn>"), (17, "} x")]);
    }

    #[test]
    fn quiet_words_are_brighter_when_selected() {
        let l = "a // note";
        let row = Row { e: l.len(), ..Row::default() };
        let mut got = Vec::new();
        parts(l, &row, &[(2, 9, K::Comment)], (0, 7), &|_| true, &mut |col, (c, _), _| got.push((col, c)));
        assert_eq!(got, [(0, FG), (2, PICKED_DIM), (7, ink(K::Comment, false).0)]);
    }

    #[test]
    fn a_click_is_no_selection() {
        let mut d = doc("a.rs", "let a = 1;", 80, 10);
        d.sel = Some(Sel { from: d.grab(3, 1), to: d.grab(3, 1), grain: 1 });
        assert!(d.sel.unwrap().empty());
        d.sel = Some(Sel { from: d.grab(3, 1), to: d.grab(5, 1), grain: 1 });
        assert!(!d.sel.unwrap().empty());
    }

    #[test]
    fn tables_do_not_wrap() {
        let mut d = doc("a.md", "one two three four five\n| one | two | three | four |\nx", 9, 2);
        assert_eq!([d.rows_in(0) > 1, d.rows_in(1) > 1], [true, false]);
        // Only the table goes sideways.
        slide(&mut d, 8);
        assert_eq!((d.left, d.left_of(0), d.left_of(1)), (8, 0, 8));
        let mut d = doc("a.md", "one two three four five", 9, 2);
        slide(&mut d, 8);
        assert_eq!(d.left, 0);
    }

    #[test]
    fn a_word_far_into_one_long_line() {
        let text = "word ".repeat(4000) + "needle " + &"word ".repeat(4000);
        for path in ["a.txt", "a.rs"] {
            let mut d = doc(path, &text, 80, 20);
            d.query = "needle".into();
            d.find();
            assert!(d.hit(true, false));
            // On the page: in its rows, or in the columns that show.
            let b = d.hits[0] as usize;
            let r = d.row(d.step(d.top, 20 / 3)).seen(&text, d.left_of(0), 80);
            assert!(r.a <= b && b + 6 <= r.e, "{path}: {r:?}");
        }
    }

    #[test]
    fn tabs_share_the_room() {
        assert_eq!(fit_widths(&[100.0, 50.0], 200.0, 2.0, 40.0), 100.0);
        let w = fit_widths(&[200.0, 200.0, 50.0], 300.0, 2.0, 40.0);
        assert!(w < 130.0 && w >= 120.0, "{w}");
        assert_eq!(fit_widths(&[200.0; 9], 300.0, 2.0, 60.0), 60.0);
    }
}
