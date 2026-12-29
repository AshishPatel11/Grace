//! Vim keys outside the typing box: to read and copy from a chat or a shell, and in open files.
//!
//! - In a file they always work: a file is only shown, so there is nothing to type.
//! - In a chat or a shell your keys belong to the program, and Esc stops Claude. So reading starts
//!   with a shortcut (Ctrl+Shift+X), and until `i` nothing you type reaches the program.
//!
//! A shell's old lines are in the terminal, and the cursor walks through all of them. A program
//! that fills the screen (Claude) keeps its old lines itself: at the edge Grace turns the mouse
//! wheel, and the cursor goes along with the text (`Reader::follow`).
//!
//! `vimkeys.rs` says what a key does, `vimtext.rs` where a move goes, `vimbox.rs` edits the Rich
//! input box, and `vimcard.rs` is the list of keys.

use std::borrow::Cow;
use std::collections::HashMap;
use std::time::Instant;

use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Boundary, Column, Direction, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::search::RegexSearch;
use alacritty_terminal::term::{Term, TermMode};
use serde_json::json;

use crate::app::App;
use crate::config;
use crate::input::*;
use crate::layout::{neighbor, Rect};
use crate::theme::*;
use crate::vimbox::Cut;
use crate::vimkeys::{change_settings, Act, Arg, Cmd, Key, Map, Parser, Step};
use crate::vimtext::{self as vt, At, LastFind, Lines, Range};
use crate::win;

#[derive(Default)]
pub struct VimUi {
    pub map: Map,
    /// Keys go to the cursor and not to the program, in every chat and shell.
    pub reading: bool,
    /// What was typed of a command, for files, chats and shells.
    pub parser: Parser,
    pub find: LastFind,
    /// The words of the last "/" or "*".
    pub query: String,
    /// What was copied or deleted last, and the number that Windows' clipboard had then.
    cut: (Cut, u32),
    /// Said in the mode sign until the next key: "3 lines copied".
    pub said: Option<String>,
    readers: HashMap<u64, Reader>,
    /// The mode sign comes softly.
    since: Option<Instant>,
    /// The list of all keys (vimcard.rs).
    pub card: Option<crate::vimcard::Card>,
}

/// The cursor in one pane.
#[derive(Default)]
pub struct Reader {
    /// Its row and column, for a program that fills the screen. (For a shell the terminal has a
    /// cursor for this, and moves it when new lines come.)
    at: At,
    /// Up and down keep this column through short lines.
    goal: Option<usize>,
    /// Something is being selected; true: whole lines.
    pub visual: Option<bool>,
    /// The rows of the last frame, to see how far the text moved.
    prev: Vec<Option<u64>>,
    /// The program was told to scroll, and has not done it yet.
    settle: Option<(Settle, Instant)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Settle {
    /// Go this many rows further when the text has moved.
    Rows(i64),
    /// Keep the place on the screen: the text goes by.
    Stay,
    /// To the first or last row (true: last).
    Edge(bool),
}

/// Claude can take a moment to scroll in a long chat.
const SETTLE_MS: u128 = 600;

impl Reader {
    /// A new frame of a program that fills the screen. `rows`: what each row holds, None for an
    /// empty one. `end`: rows from here on do not scroll.
    pub fn follow(&mut self, rows: &[Option<u64>], end: usize) {
        let n = end.min(rows.len()).max(1);
        let moved = if self.prev.len() == rows.len() { crate::selmem::shift(&self.prev[..n], &rows[..n]) as i64 } else { 0 };
        let settle = self.settle.filter(|s| s.1.elapsed().as_millis() < SETTLE_MS).map(|s| s.0);
        let mut row = self.at.0 as i64;
        match settle {
            Some(Settle::Stay) => {}
            Some(Settle::Edge(down)) => row = if down { rows[..n].iter().rposition(|r| r.is_some()).unwrap_or(0) as i64 } else { 0 },
            Some(Settle::Rows(_)) if moved == 0 => {}
            s => {
                row -= moved;
                if let Some(Settle::Rows(more)) = s {
                    row += more;
                }
                self.settle = None;
            }
        }
        self.at.0 = row.clamp(0, n as i64 - 1) as usize;
        self.prev = rows.to_vec();
    }

    pub fn at(&self) -> At {
        self.at
    }

    /// The program was told to scroll. Fast keys: it has not done the last one yet, so the rows of
    /// both count.
    fn wait_for(&mut self, what: Settle) {
        let waiting = self.settle.filter(|s| s.1.elapsed().as_millis() < SETTLE_MS).map(|s| s.0);
        let what = match (what, waiting) {
            (Settle::Rows(a), Some(Settle::Rows(b))) if a.signum() == b.signum() => Settle::Rows(a + b),
            _ => what,
        };
        self.settle = Some((what, Instant::now()));
    }

    /// Nobody looked: how far the text moved since then is not known.
    pub fn lost(&mut self) {
        self.prev.clear();
    }
}

/// The lines of a terminal: all old ones of a shell, or what a full-screen program shows.
struct Grid<'a, T> {
    t: &'a Term<T>,
    /// The terminal's number of line 0.
    top: i32,
    n: usize,
}

impl<'a, T> Grid<'a, T> {
    fn new(t: &'a Term<T>, end: Option<usize>) -> Self {
        let rows = t.screen_lines();
        if t.mode().contains(TermMode::ALT_SCREEN) {
            return Grid { t, top: 0, n: end.unwrap_or(rows).clamp(1, rows) };
        }
        // Up to the shell's own cursor, or the last line with text.
        let cursor = t.grid().cursor.point.line.0.max(0);
        let last = (cursor + 1..rows as i32).rev().find(|l| !t.grid()[Line(*l)].is_clear()).unwrap_or(cursor);
        let hist = t.grid().history_size() as i32;
        Grid { t, top: -hist, n: (hist + last + 1) as usize }
    }

    fn point(&self, at: At) -> Point {
        Point::new(Line(self.top + at.0 as i32), Column(at.1.min(self.t.columns() - 1)))
    }

    fn place(&self, p: Point) -> At {
        (((p.line.0 - self.top).max(0) as usize).min(self.n - 1), p.column.0)
    }

    fn text(&self, (a, e, lines): Range) -> String {
        let last = Column(self.t.columns() - 1);
        let (from, to) = if lines {
            // A long line that was wrapped is one line.
            let mut s = Selection::new(SelectionType::Lines, self.point((a.0, 0)), Side::Left);
            s.update(self.point((e.0, last.0)), Side::Right);
            match s.to_range(self.t) {
                Some(r) => (r.start, r.end),
                None => return String::new(),
            }
        } else if e <= a {
            return String::new();
        } else if e.1 == 0 {
            (self.point(a), self.point((e.0 - 1, last.0)))
        } else {
            (self.point(a), self.point((e.0, e.1 - 1)))
        };
        self.t.bounds_to_string(from, to)
    }
}

impl<T> Lines for Grid<'_, T> {
    fn count(&self) -> usize {
        self.n
    }

    fn line(&self, i: usize) -> Cow<'_, [char]> {
        let row = &self.t.grid()[Line(self.top + i as i32)];
        let mut out: Vec<char> = (0..self.t.columns())
            .map(|c| &row[Column(c)])
            .map(|c| if c.flags.contains(Flags::WIDE_CHAR_SPACER) { '\0' } else if c.c == '\t' { ' ' } else { c.c })
            .collect();
        out.truncate(out.iter().rposition(|c| *c != ' ').map_or(0, |i| i + 1));
        Cow::Owned(out)
    }
}

fn kind_of(lines: bool) -> SelectionType {
    if lines { SelectionType::Lines } else { SelectionType::Simple }
}

/// Whole letters at both ends.
fn select(ty: SelectionType, from: Point, to: Point) -> Selection {
    let mut s = Selection::new(ty, from, Side::Left);
    s.update(to, Side::Left);
    s.include_all();
    s
}

/// The mode sign's words for something copied.
fn copied_words(text: &str) -> String {
    match text.lines().count() {
        0 | 1 => "copied".into(),
        n => format!("{n} lines copied"),
    }
}

impl App {
    /// The keys of `[vim_keys]`, after the settings were read.
    pub fn vim_load(&mut self) {
        let empty = toml::Table::new();
        let own = self.cfg.vim_keys.as_table();
        let map = Map::new(own.unwrap_or(&empty));
        let wrong = if own.is_none() { Some("it is no table".to_string()) } else { map.problems.first().cloned() };
        self.ui.vim.map = map;
        if !self.cfg.vim {
            self.vim_read(false);
            self.panes.values_mut().for_each(|p| p.compose.vim = Default::default());
        } else if let Some(w) = wrong {
            self.show_toast(format!("[vim_keys] in the settings: {w}."));
        }
    }

    /// Changes config.toml, and only these lines in it. False: it cannot (it says why).
    pub(crate) fn vim_write(&mut self, changes: Vec<(&str, &str, Option<toml_edit::Value>)>) -> bool {
        let path = config::config_path();
        let old = std::fs::read_to_string(&path).unwrap_or_default();
        let mut text = Ok(old);
        for (table, name, value) in changes {
            text = text.and_then(|t| change_settings(&t, table, name, value));
        }
        let new = text.and_then(|t| {
            let cfg = toml::from_str::<config::Config>(t.trim_start_matches('\u{FEFF}')).map_err(|e| e.message().to_string())?;
            std::fs::write(&path, &t).map_err(|e| e.to_string())?;
            Ok(cfg)
        });
        match new {
            Ok(c) => {
                (self.cfg.vim, self.cfg.vim_keys) = (c.vim, c.vim_keys);
                self.vim_load();
                true
            }
            Err(e) => {
                self.show_toast(format!("The settings file could not be changed: {}", e.lines().next().unwrap_or("")));
                false
            }
        }
    }

    pub fn vim_switch(&mut self, on: bool) {
        if !self.vim_write(vec![("", "vim", Some(on.into()))]) {
            return;
        }
        if on {
            self.toast = None;
            self.vim_card_open();
            self.vim_card_said("On. Chats you open from now on have them in Claude's own line, too".into());
        } else {
            self.ui.vim.card = None;
            self.show_toast("Vim keys are off. Chats that run now keep them in Claude's own line until you open them again.".into());
        }
        self.invalidate();
    }

    // ---------------- keys ----------------

    /// You read in the pane that has the keyboard: nothing you type goes to its program.
    pub fn vim_reads(&self) -> bool {
        self.cfg.vim && self.ui.vim.reading && self.focused_pane().is_some_and(|p| p.live.is_some() && p.dormant.is_none())
    }

    /// Starts or ends reading.
    pub fn vim_read(&mut self, on: bool) {
        self.ui.vim.parser.clear();
        self.ui.vim.said = None;
        if on {
            // From a file to the chat behind it.
            self.leave_file();
            if !self.focused_pane().is_some_and(|p| p.live.is_some()) {
                self.invalidate();
                return;
            }
            self.guess_clear();
            self.ui.vim.reading = true;
            self.ui.vim.since = Some(Instant::now());
        } else if self.ui.vim.reading {
            self.ui.vim.reading = false;
            for (id, r) in std::mem::take(&mut self.ui.vim.readers) {
                if r.visual.is_some() {
                    self.vim_drop_selection(id);
                }
            }
            if let Some(l) = self.focused_pane().and_then(|p| p.live.as_ref()) {
                let mut t = l.term.lock();
                if t.grid().display_offset() != 0 {
                    t.scroll_display(Scroll::Bottom);
                }
            }
        }
        self.blink_reset();
        self.invalidate();
    }

    fn vim_drop_selection(&mut self, id: u64) {
        let Some(p) = self.panes.get(&id) else { return };
        if let Some(l) = &p.live {
            l.term.lock().selection = None;
        }
        p.selmem.forget();
    }

    /// Ends a selection made with v or V. False: there was none.
    fn vim_unselect(&mut self, id: u64) -> bool {
        if self.is_file(id) {
            return self.file_vim_unselect(id);
        }
        let had = self.ui.vim.readers.get_mut(&id).is_some_and(|r| r.visual.take().is_some());
        if had {
            self.vim_drop_selection(id);
        }
        had
    }

    /// A key while Vim keys are on. Some(true): used. Some(false): it makes a letter, which comes
    /// to `vim_char`. None: not for Vim here.
    pub fn vim_key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> Option<bool> {
        if !self.cfg.vim {
            return None;
        }
        let key = Key::pressed(vk, ctrl, shift, alt);
        if key.is_some_and(|k| self.ui.vim.map.normal(k)) {
            self.vim_read(!self.vim_reads());
            return Some(true);
        }
        let id = self.focused_id()?;
        if !self.is_file(id) && !self.ui.vim.reading {
            return None;
        }
        if vk == VK_ESCAPE && !ctrl && !alt {
            let ended = self.ui.vim.parser.clear() | self.vim_unselect(id);
            self.invalidate();
            // In a file, one more Esc goes back to the chat. While you read a chat it does nothing:
            // you press it to be sure, and the next one would stop Claude.
            return if ended || self.vim_reads() { Some(true) } else { None };
        }
        let Some(key) = key else { return Some(false) };
        if self.vim_feed(id, key) {
            return Some(true);
        }
        if vk == 0x43 && ctrl && !shift && !alt && self.vim_reads() && self.focused_id().and_then(|id| self.selection_text(id)).is_none_or(|t| t.is_empty()) {
            self.vim_read(false); // Ctrl+C ends it too
            return Some(true);
        }
        None
    }

    /// Typed letters. True: they were for the cursor.
    pub fn vim_char(&mut self, s: &str) -> bool {
        let Some(id) = self.focused_id().filter(|_| self.cfg.vim) else { return false };
        if !self.is_file(id) && !self.ui.vim.reading {
            return false;
        }
        for c in s.chars().filter(|c| !c.is_control()) {
            self.vim_feed(id, Key::char(c));
        }
        true
    }

    /// False: the key is no command.
    fn vim_feed(&mut self, id: u64, key: Key) -> bool {
        let file = self.is_file(id);
        // The first key can come before the first picture: the cursor has its place already.
        if let Some(p) = self.panes.get(&id).filter(|_| !file) {
            if let Some(l) = &p.live {
                self.ui.vim.reader(id, &mut *l.term.lock(), p.chat_bottom);
            }
        }
        let selecting = if file { self.file_vim_visual(id).is_some() } else { self.vim_visual(id).is_some() };
        let v = &mut self.ui.vim;
        v.said = None;
        let step = v.parser.key(&v.map, key, selecting);
        self.invalidate();
        let cmd = match step {
            Step::Wait => return true,
            Step::No => return false,
            Step::Do(c) => c,
        };
        if cmd.op.is_none() && self.vim_grace(cmd) {
            return true;
        }
        if file {
            self.file_vim(id, cmd);
        } else if self.vim_reads() {
            self.vim_screen(id, cmd);
        }
        self.invalidate();
        true
    }

    /// The selection of `v`, if it is still there: a click or the program can end it.
    fn vim_visual(&mut self, id: u64) -> Option<bool> {
        let there = self.panes.get(&id).is_some_and(|p| p.selmem.active() || p.live.as_ref().is_some_and(|l| l.term.lock().selection.is_some()));
        let r = self.ui.vim.readers.get_mut(&id)?;
        if !there {
            r.visual = None;
        }
        r.visual
    }

    /// What the keys do in every place: panes, tabs, projects, boxes. False: `cmd` is none of these.
    pub fn vim_grace(&mut self, cmd: Cmd) -> bool {
        let Some(id) = self.focused_id() else { return false };
        let n = cmd.count.unwrap_or(1).max(1) as i32;
        let mut to = |dx, dy| {
            if let Some(p) = neighbor(&self.ui.panes, id, dx, dy) {
                self.focus_pane(p);
            }
        };
        match cmd.act {
            Act::PaneLeft => to(-1, 0),
            Act::PaneRight => to(1, 0),
            Act::PaneUp => to(0, -1),
            Act::PaneDown => to(0, 1),
            Act::PaneNext => {
                let all: Vec<u64> = self.ui.panes.iter().map(|p| p.0).collect();
                if let Some(i) = all.iter().position(|p| *p == id) {
                    self.focus_pane(all[(i + 1) % all.len()]);
                }
            }
            Act::SplitRight => self.split(true),
            Act::SplitDown => self.split(false),
            Act::PaneZoom => self.toggle_zoom(),
            Act::PaneClose if self.is_file(id) => self.file_vim_close(id),
            Act::PaneClose => self.close_pane(id, true),
            Act::TabNew => {
                let p = self.cfg.default_profile.clone();
                self.new_tab(&p, None);
            }
            Act::TabNext if cmd.count.is_some() => {
                if let Some(i) = self.strip_tabs().get(n as usize - 1) {
                    self.activate(*i);
                }
            }
            Act::TabNext => self.step_tab(1),
            Act::TabPrev => self.step_tab(-n),
            Act::ProjectNext => self.step_project(n),
            Act::ProjectPrev => self.step_project(-n),
            Act::NeedsYou => self.go_to_needing(),
            Act::FindFile => self.open_find_file(),
            Act::FindChat => self.open_finder(),
            Act::Changes => self.open_diff_view(id),
            Act::Sidebar => self.toggle_side(),
            Act::RichInput => self.box_toggle(),
            Act::Help => self.vim_card_open(),
            Act::Normal => self.vim_read(!self.vim_reads()),
            _ => return false,
        }
        self.invalidate();
        true
    }

    // ---------------- copying ----------------

    /// Keeps text for the next "p". Copied text goes to Windows' clipboard; deleted text does not,
    /// so what you copied somewhere else is still there.
    pub fn vim_keep(&mut self, cut: Cut, copied: bool) {
        if cut.text.is_empty() {
            return;
        }
        if copied {
            win::set_clipboard_text(self.hwnd, &cut.text);
        }
        self.ui.vim.cut = (cut, win::clipboard_number());
    }

    /// What "p" puts in: the newest of what you deleted here and what is on the clipboard.
    pub fn vim_register(&self) -> Cut {
        let (cut, number) = &self.ui.vim.cut;
        if *number == win::clipboard_number() && !cut.text.is_empty() {
            return cut.clone();
        }
        let t = win::clipboard_text(self.hwnd).unwrap_or_default().replace("\r\n", "\n");
        match t.strip_suffix('\n') {
            Some(l) => Cut { text: l.into(), lines: true },
            None => Cut { text: t, lines: false },
        }
    }

    pub fn vim_copy(&mut self, mut text: String, lines: bool) {
        if lines && text.ends_with('\n') {
            text.pop();
        }
        if !text.is_empty() {
            self.ui.vim.said = Some(copied_words(&text));
            self.vim_keep(Cut { text, lines }, true);
        }
    }

    // ---------------- a chat or a shell ----------------

    /// The scrolling keys in the typing box: the chat above it moves. False: `cmd` is none of them.
    pub fn vim_scroll_chat(&mut self, id: u64, cmd: Cmd) -> bool {
        let n = cmd.count.unwrap_or(1).clamp(1, 40);
        let (down, page) = match cmd.act {
            Act::LineDown | Act::LineUp => (cmd.act == Act::LineDown, 0),
            Act::HalfDown | Act::HalfUp => (cmd.act == Act::HalfDown, 1),
            Act::PageDown | Act::PageUp => (cmd.act == Act::PageDown, 2),
            _ => return false,
        };
        let Some((l, claude)) = self.panes.get(&id).and_then(|p| Some((p.live.as_ref()?, p.is_claude()))) else { return true };
        let (full, rows) = {
            let t = l.term.lock();
            (t.mode().contains(TermMode::ALT_SCREEN), t.screen_lines())
        };
        if page == 0 {
            let Some((_, r)) = self.ui.panes.iter().find(|p| p.0 == id).copied() else { return true };
            self.wheel_over(id, r, r.x + r.w / 2.0, r.y + r.h / 3.0, if down { -(n as i32) } else { n as i32 });
        } else if full {
            let key: &[u8] = if down { b"\x1b[6~" } else { b"\x1b[5~" };
            l.write(key.repeat(if claude { n * page } else { n }));
        } else {
            let by = (rows * page / 2).max(1) * n;
            l.term.lock().scroll_display(Scroll::Delta(if down { -(by as i32) } else { by as i32 }));
        }
        self.invalidate();
        true
    }

    fn vim_screen(&mut self, id: u64, cmd: Cmd) {
        use Act::*;
        let Some((claude, end)) = self.panes.get(&id).map(|p| (p.is_claude(), p.chat_bottom)) else { return };
        let Some(term) = self.panes[&id].live.as_ref().map(|l| l.term.clone()) else { return };
        let mut find = self.ui.vim.find;
        let visual = self.vim_visual(id);
        let n = cmd.count.unwrap_or(1).max(1);
        match cmd.act {
            Insert | Append | InsertStart | AppendEnd if cmd.arg == Arg::None => return self.vim_read(false),
            Paste | PasteBefore => {
                self.vim_read(false);
                return self.paste();
            }
            Search => return self.open_search(),
            SearchNext | SearchPrev => return self.vim_find(id, cmd.act == SearchNext, n),
            Yank | YankLine if visual.is_some() => {
                let text = self.selection_text(id).unwrap_or_default();
                let start = {
                    let t = term.lock();
                    let r = t.selection.as_ref().and_then(|s| s.to_range(&*t)).map(|r| r.start);
                    r
                };
                self.vim_unselect(id);
                self.vim_copy(text, visual == Some(true) || cmd.act == YankLine);
                if let Some(p) = start {
                    let at = {
                        let t = term.lock();
                        let g = Grid::new(&*t, end);
                        let at = self.vim_at(id, &g);
                        let to = g.place(p);
                        if visual == Some(true) { (to.0, at.1) } else { to }
                    };
                    self.vim_put(id, at, None);
                }
                return;
            }
            _ => {}
        }
        let mut t = term.lock();
        let full = t.mode().contains(TermMode::ALT_SCREEN);
        let rows = t.screen_lines();
        let g = Grid::new(&*t, end);
        let at = self.vim_at(id, &g);
        let last = g.n - 1;
        // The first and the last line on the screen.
        let first = if full { 0 } else { g.place(Point::new(Line(-(t.grid().display_offset() as i32)), Column(0))).0 };
        let low = (first + rows - 1).min(last);
        let goal = self.ui.vim.readers.get(&id).and_then(|r| r.goal).unwrap_or(at.1);
        let half = matches!(cmd.act, HalfDown | HalfUp);
        match cmd.act {
            _ if cmd.op == Some(Yank) => {
                let Some(r) = vt::range(&g, at, cmd, &mut find) else { return };
                let text = g.text(r);
                drop(t);
                self.ui.vim.find = find;
                self.vim_copy(text, r.2);
                self.vim_put(id, if r.2 { (r.0 .0, at.1) } else { r.0 }, None);
            }
            _ if cmd.op.is_some() => {} // a chat cannot be changed
            YankLine => {
                let text = g.text(((at.0, 0), ((at.0 + n - 1).min(last), usize::MAX), true));
                drop(t);
                self.vim_copy(text, true);
            }
            Down | Up => {
                let want = at.0 as i64 + if cmd.act == Down { n as i64 } else { -(n as i64) };
                let to = want.clamp(0, last as i64);
                drop(t);
                self.vim_put(id, (to as usize, goal), Some(goal));
                if full && want != to {
                    self.vim_wheel(id, want - to, Settle::Rows(want - to));
                }
            }
            LineDown | LineUp if full => {
                drop(t);
                self.vim_wheel(id, if cmd.act == LineDown { n as i64 } else { -(n as i64) }, Settle::Rows(0));
            }
            LineDown | LineUp => t.scroll_display(Scroll::Delta(if cmd.act == LineDown { -(n as i32) } else { n as i32 })),
            HalfDown | HalfUp | PageDown | PageUp if full => {
                let down = matches!(cmd.act, HalfDown | PageDown);
                // Claude goes half a page with these keys. A whole page at once would take the rows
                // of a selection away before Grace has seen them.
                let times = if claude && !half && visual.is_none() { 2 * n } else { n };
                drop(t);
                let key: &[u8] = if down { b"\x1b[6~" } else { b"\x1b[5~" };
                self.vim_send(id, key.repeat(times.min(20)), Settle::Stay);
            }
            HalfDown | HalfUp | PageDown | PageUp => {
                let by = if half { cmd.count.unwrap_or((rows / 2).max(1)) } else { n * rows.saturating_sub(2).max(1) } as i64;
                let by = if matches!(cmd.act, HalfDown | PageDown) { by } else { -by };
                t.scroll_display(Scroll::Delta(-by as i32));
                drop(t);
                self.vim_put(id, ((at.0 as i64 + by).clamp(0, last as i64) as usize, goal), Some(goal));
            }
            Top | Bottom if full && claude && visual.is_none() => {
                drop(t);
                // Claude's own keys for the start and the end of a chat: Ctrl+Home, Ctrl+End.
                let down = cmd.act == Bottom;
                self.vim_send(id, if down { b"\x1b[1;5F".to_vec() } else { b"\x1b[1;5H".to_vec() }, Settle::Edge(down));
            }
            ScreenTop | ScreenMiddle | ScreenBottom => {
                let to = match cmd.act {
                    ScreenTop => (first + n - 1).min(low),
                    ScreenMiddle => (first + low) / 2,
                    _ => (low + 1).saturating_sub(n).max(first),
                };
                let col = vt::first_letter(&g.line(to));
                drop(t);
                self.vim_put(id, (to, col), None);
            }
            Center if !full => {
                let line = g.point(at).line.0;
                let off = t.grid().display_offset() as i32;
                t.scroll_display(Scroll::Delta(rows as i32 / 2 - line - off));
            }
            SearchWord => {
                let word = vt::word_here(&g, at);
                drop(t);
                if let Some(w) = word {
                    self.ui.vim.query = w;
                    self.vim_find(id, true, n);
                }
            }
            Select | SelectLines => {
                let lines = cmd.act == SelectLines;
                let here = g.point(at);
                if visual == Some(lines) {
                    drop(t);
                    self.vim_unselect(id);
                    return;
                }
                let p = self.panes.get_mut(&id).unwrap();
                if visual.is_some() {
                    // From letters to lines, or back.
                    if let Some(s) = &mut t.selection {
                        s.ty = kind_of(lines);
                    }
                    p.selmem.set_type(kind_of(lines));
                } else {
                    t.selection = Some(select(kind_of(lines), here, here));
                    if full {
                        p.selmem.start_whole(kind_of(lines), here);
                    }
                }
                self.ui.vim.readers.entry(id).or_default().visual = Some(lines);
            }
            OpenBelow | OpenAbove if visual.is_some() => {
                // To the other end of the selection.
                let p = self.panes.get_mut(&id).unwrap();
                let other = if full {
                    p.selmem.swap()
                } else {
                    let here = g.point(at);
                    let r = t.selection.as_ref().and_then(|s| s.to_range(&*t));
                    r.map(|r| if here.line == r.start.line && (visual == Some(true) || here.column == r.start.column) { r.end } else { r.start })
                };
                let Some(other) = other else { return };
                let to = g.place(other);
                let to = if visual == Some(true) { (to.0, at.1) } else { to };
                if !full {
                    t.selection = Some(select(kind_of(visual == Some(true)), g_point(&t, at, end), other));
                }
                drop(t);
                self.vim_put(id, to, None);
            }
            Insert | Append => {
                // "iw", "a(" in a selection.
                let Arg::Object(around, what) = cmd.arg else { return };
                let Some((a, e, lines)) = vt::object(&g, at, around, what, n) else { return };
                let (from, to) = (g.point(a), (e.0, e.1.saturating_sub(1)));
                let p = self.panes.get_mut(&id).unwrap();
                let s = select(kind_of(lines), from, g.point(to));
                t.selection = Some(s);
                if full {
                    p.selmem.start_whole(kind_of(lines), from);
                }
                drop(t);
                self.ui.vim.readers.entry(id).or_default().visual = Some(lines);
                self.vim_put(id, to, None);
            }
            act => {
                let Some((to, _)) = vt::go(&g, at, act, cmd.count, cmd.arg, &mut find) else { return };
                let to = vt::stand(&g, to);
                drop(t);
                self.ui.vim.find = find;
                self.vim_put(id, to, (act == LineEnd).then_some(usize::MAX));
                if full && to == at {
                    // At the edge of what the program shows: one line further.
                    match act {
                        Word | BigWord | WordEnd | BigWordEnd | Paragraph => self.vim_wheel(id, 1, Settle::Rows(1)),
                        WordBack | BigWordBack | ParagraphBack => self.vim_wheel(id, -1, Settle::Rows(-1)),
                        _ => {}
                    }
                }
            }
        }
    }

    /// Where the cursor is now. A new reader starts at the last line.
    fn vim_at<T>(&mut self, id: u64, g: &Grid<T>) -> At {
        let full = g.t.mode().contains(TermMode::ALT_SCREEN);
        let r = self.ui.vim.readers.entry(id).or_insert_with(|| Reader::start(g));
        vt::stand(g, if full { r.at } else { g.place(g.t.vi_mode_cursor.point) })
    }

    /// Puts the cursor there, and the end of the selection. `goal`: the column that up and down
    /// keep.
    fn vim_put(&mut self, id: u64, at: At, goal: Option<usize>) {
        let Some(p) = self.panes.get(&id) else { return };
        let Some(l) = &p.live else { return };
        let mut t = l.term.lock();
        let g = Grid::new(&*t, p.chat_bottom);
        let at = vt::stand(&g, at);
        let to = g.point(at);
        let r = self.ui.vim.readers.entry(id).or_default();
        // A move right after "G" counts: the cursor is not held at the edge any longer.
        r.settle = r.settle.filter(|s| r.at == at || !matches!(s.0, Settle::Edge(_)));
        (r.at, r.goal) = (at, goal);
        if !t.mode().contains(TermMode::ALT_SCREEN) {
            t.vi_goto_point(to);
            if let (Some(_), Some(s)) = (r.visual, &mut t.selection) {
                s.update(to, Side::Left);
                s.include_all();
            }
        }
    }

    /// Bytes for the program, though you read. The selection stays.
    fn vim_send(&mut self, id: u64, bytes: Vec<u8>, settle: Settle) {
        if let Some(l) = self.panes.get(&id).and_then(|p| p.live.as_ref()) {
            l.write(bytes);
        }
        self.ui.vim.readers.entry(id).or_default().wait_for(settle);
    }

    /// Turns the mouse wheel over a program that fills the screen, `by` steps down.
    fn vim_wheel(&mut self, id: u64, by: i64, settle: Settle) {
        let Some((_, r)) = self.ui.panes.iter().find(|p| p.0 == id).copied() else { return };
        let (_, oy) = self.text_origin(r);
        let at = (r.x + r.w / 2.0, oy + self.gfx.cell_h * 1.5);
        self.wheel_over(id, r, at.0, at.1, -by.clamp(-40, 40) as i32);
        self.ui.vim.readers.entry(id).or_default().wait_for(settle);
    }

    /// The next place with the words of the last search. In a chat the newest lines are at the
    /// bottom, so "next" goes up.
    fn vim_find(&mut self, id: u64, up: bool, n: usize) {
        let Ok(mut re) = RegexSearch::new(&regex::escape(&self.ui.vim.query)) else { return };
        if self.ui.vim.query.is_empty() {
            return;
        }
        let Some((term, end)) = self.panes.get(&id).and_then(|p| Some((p.live.as_ref()?.term.clone(), p.chat_bottom))) else { return };
        let t = term.lock();
        let g = Grid::new(&*t, end);
        let mut here = g.point(self.vim_at(id, &g));
        let mut found = None;
        for _ in 0..n.min(100) {
            let m = if up {
                t.search_next(&mut re, here.sub(&*t, Boundary::Grid, 1), Direction::Left, Side::Left, None)
            } else {
                t.search_next(&mut re, here.add(&*t, Boundary::Grid, 1), Direction::Right, Side::Left, None)
            };
            let Some(m) = m else { break };
            here = *m.start();
            found = Some(here);
        }
        let to = found.map(|p| g.place(p));
        drop(t);
        match to {
            Some(at) => self.vim_put(id, at, None),
            None => self.ui.vim.said = Some(format!("no “{}”", self.ui.vim.query)),
        }
    }

    /// Enter in the find box, opened with "/": the cursor goes to what was found.
    pub fn vim_found(&mut self) -> bool {
        if !self.cfg.vim {
            return false;
        }
        let Some((id, q, found)) = self.ui.search.as_ref().map(|s| (s.pane, s.query.clone(), s.found)) else { return false };
        if self.is_file(id) {
            self.ui.search = None;
            self.ui.vim.query = q;
            self.file_vim_found(id);
        } else if self.ui.vim.reading && self.focused_id() == Some(id) {
            self.ui.search = None;
            self.ui.vim.query = q;
            let start = self.panes.get(&id).and_then(|p| p.live.as_ref()).and_then(|l| {
                let t = l.term.lock();
                let r = t.selection.as_ref().and_then(|s| s.to_range(&*t));
                r.map(|r| r.start)
            });
            self.vim_drop_selection(id);
            if let Some(p) = start.filter(|_| found == Some(true)) {
                let Some(pane) = self.panes.get(&id) else { return true };
                let at = pane.live.as_ref().map(|l| Grid::new(&*l.term.lock(), pane.chat_bottom).place(p));
                if let Some(at) = at {
                    self.vim_put(id, at, None);
                }
            }
        } else {
            return false;
        }
        self.invalidate();
        true
    }

    /// A press in a pane: the cursor goes there too.
    pub fn vim_click(&mut self, id: u64, r: Rect, x: f32, y: f32) {
        if !self.cfg.vim {
            return;
        }
        self.ui.vim.parser.clear();
        if self.is_file(id) {
            self.file_vim_click(id);
        } else if self.ui.vim.reading {
            let Some((pt, _)) = self.grid_point(id, r, x, y) else { return };
            let Some(p) = self.panes.get(&id) else { return };
            let at = p.live.as_ref().map(|l| Grid::new(&*l.term.lock(), p.chat_bottom).place(pt));
            self.ui.vim.readers.entry(id).or_default().visual = None;
            if let Some(at) = at {
                self.vim_put(id, at, None);
            }
        }
    }

    // ---------------- drawing ----------------

    /// The mode sign, at the bottom right of the pane that has the keyboard: which mode, what was
    /// typed so far, and how to get out.
    pub fn paint_vim(&mut self) {
        if !self.cfg.vim {
            return;
        }
        let Some(id) = self.focused_id() else { return };
        let Some((_, r)) = self.ui.panes.iter().find(|p| p.0 == id).copied() else { return };
        let boxed = self.box_takes_keys().and_then(|b| self.ui.boxes.iter().find(|x| x.id == b)).map(|b| (b.rect, b.mic.x));
        let file = self.is_file(id);
        let name = |v: Option<bool>| match v {
            Some(false) => "VISUAL",
            Some(true) => "V-LINE",
            None => "NORMAL",
        };
        let v = &self.ui.vim;
        let said = v.said.clone().unwrap_or_default();
        let (mode, typed, more) = if file {
            let visual = self.file_vim_visual(id);
            if visual.is_none() && v.parser.shown().is_empty() && said.is_empty() {
                return; // the cursor says enough
            }
            (name(visual), v.parser.shown().to_string(), said)
        } else if self.vim_reads() {
            let visual = v.readers.get(&id).and_then(|r| r.visual);
            let hint = if !said.is_empty() { said } else if visual.is_some() { "y  copies".into() } else { "i  types again".into() };
            (name(visual), v.parser.shown().to_string(), hint)
        } else if let Some(b) = boxed.and(self.panes.get(&id)).filter(|p| p.compose.vim.normal) {
            (name(b.compose.vim.visual), b.compose.vim.parser.shown().to_string(), String::new())
        } else {
            return;
        };
        let more = if typed.is_empty() { more } else { String::new() };
        let since = v.since.map_or(1.0, |t| (t.elapsed().as_secs_f32() / 0.18).min(1.0));
        let a = 1.0 - (1.0 - since).powi(3);
        let g = &self.gfx;
        let s = g.scale;
        let (mw, tw, hw) = (g.measure(mode, &g.ui_sub_bold), g.measure(&typed, &g.ui_small), g.measure(&more, &g.ui_small));
        let gap = 9.0 * s;
        let w = (mw + if tw > 0.0 { tw + gap } else { 0.0 } + if hw > 0.0 { hw + gap } else { 0.0 } + 22.0 * s).round();
        let h = (24.0 * s).round();
        let at = match boxed.filter(|_| !file && !self.vim_reads()) {
            // On the edge of the typing box, like a label, and left of its buttons.
            Some((b, mic)) => Rect::new((mic - w - 10.0 * s).round(), (b.y - h / 2.0).round(), w, h),
            None => {
                let floor = self.ui.boxes.iter().filter(|b| b.id == id).map(|b| b.rect.y).fold(r.bottom(), f32::min) - if file { 30.0 * s } else { 0.0 };
                // In Claude above its own line: what it says under that line stays readable.
                let chat = self.panes.get(&id).and_then(|p| p.chat_bottom).map(|n| self.text_origin(r).1 + n as f32 * g.cell_h + 8.0 * s);
                let floor = floor.min(chat.unwrap_or(floor));
                // Next to "N lines below".
                let right = self.ui.jump.iter().find(|j| j.0 == id).map_or(r.right() - 18.0 * s, |j| j.1.x - 8.0 * s);
                Rect::new((right - w).round(), (floor - h - 12.0 * s).round(), w, h)
            }
        };
        if a < 1.0 {
            g.begin_layer(at.inset(-14.0 * s), a);
        }
        g.shadow(at, h / 2.0, 2.0 * s, 10.0 * s, 0.35);
        g.round(at, h / 2.0, BG, 1.0);
        g.blend(at, h / 2.0, (ACCENT, 0.15), (ACCENT, 0.08), 1.0);
        g.blend_edge(at, h / 2.0, (ACCENT, 0.34), (ACCENT, 0.16), 1.0, 1.0);
        let mut x = at.x + 11.0 * s;
        g.text(mode, &g.ui_sub_bold, Rect::new(x, at.y, mw + 2.0, h), ACCENT);
        x += mw + gap;
        g.text(&typed, &g.ui_small, Rect::new(x, at.y, tw + 2.0, h), TEXT);
        g.text(&more, &g.ui_small, Rect::new(x, at.y, hw + 2.0, h), TEXT_DIM.mix(TEXT, 0.35));
        if a < 1.0 {
            g.end_fade();
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), crate::app::TIMER_ANIM, 15, None);
            }
        }
    }

    /// For the tests.
    pub fn vim_state(&self) -> serde_json::Value {
        let v = &self.ui.vim;
        let id = self.focused_id().unwrap_or(0);
        let r = v.readers.get(&id);
        let p = self.panes.get(&id);
        let cursor = p.and_then(|p| p.live.as_ref()).zip(r).map(|(l, r)| {
            let t = l.term.lock();
            let off = t.grid().display_offset() as i32;
            if t.mode().contains(TermMode::ALT_SCREEN) { json!([r.at.0, r.at.1]) } else { json!([t.vi_mode_cursor.point.line.0 + off, t.vi_mode_cursor.point.column.0]) }
        });
        json!({
            "ok": true, "on": self.cfg.vim, "reading": self.vim_reads(), "visual": r.and_then(|r| r.visual), "typed": v.parser.shown(), "said": v.said,
            "cursor": cursor, "selection": self.selection_text(id), "file": self.file_vim_state(id), "panes": self.ui.panes.len(), "problems": v.map.problems,
            "box": p.map(|p| json!({"normal": p.compose.vim.normal, "visual": p.compose.vim.visual, "typed": p.compose.vim.parser.shown()})),
            "card": self.vim_card_state(),
        })
    }
}

fn g_point<T>(t: &Term<T>, at: At, end: Option<usize>) -> Point {
    Grid::new(t, end).point(at)
}

impl Reader {
    fn start<T>(g: &Grid<T>) -> Reader {
        let last = (0..g.n).rev().take(g.t.screen_lines()).find(|l| !g.line(*l).is_empty()).unwrap_or(g.n - 1);
        Reader { at: (last, vt::first_letter(&g.line(last))), ..Reader::default() }
    }
}

impl VimUi {
    /// The reader of a pane in this frame, for `paint_pane`. `end`: where the chat stops.
    pub fn reader<T>(&mut self, id: u64, t: &mut Term<T>, end: Option<usize>) -> &mut Reader {
        self.readers.entry(id).or_insert_with(|| {
            let g = Grid::new(&*t, end);
            let r = Reader::start(&g);
            if !t.mode().contains(TermMode::ALT_SCREEN) {
                // A shell: where its own cursor is.
                t.vi_mode_cursor.point = t.grid().cursor.point;
            }
            r
        })
    }

    pub fn lost(&mut self, id: u64) {
        if let Some(r) = self.readers.get_mut(&id) {
            r.lost();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(a: std::ops::Range<u64>) -> Vec<Option<u64>> {
        a.map(|x| (x % 5 != 0).then_some(x)).collect()
    }

    fn reader(row: usize) -> Reader {
        let mut r = Reader { at: (row, 3), ..Reader::default() };
        r.follow(&rows(10..22), 12);
        r
    }

    #[test]
    fn the_cursor_goes_with_the_text() {
        let mut r = reader(6);
        r.follow(&rows(13..25), 12);
        assert_eq!(r.at, (3, 3));
        r.follow(&rows(12..24), 12);
        assert_eq!(r.at, (4, 3));
        // It never leaves the screen.
        r.follow(&rows(18..30), 12);
        assert_eq!(r.at, (0, 3));
    }

    #[test]
    fn one_line_down_at_the_edge() {
        // The program scrolls 3 lines for one step of the wheel: the cursor takes only one.
        let mut r = reader(11);
        r.settle = Some((Settle::Rows(1), Instant::now()));
        r.follow(&rows(10..22), 12);
        assert_eq!(r.at.0, 11, "nothing moved yet");
        r.follow(&rows(13..25), 12);
        assert_eq!((r.at.0, r.settle), (9, None));
    }

    #[test]
    fn fast_keys_at_the_edge() {
        // Two steps of the wheel, and the program draws once.
        let mut r = reader(0);
        r.wait_for(Settle::Rows(-1));
        r.wait_for(Settle::Rows(-1));
        r.follow(&rows(4..16), 12);
        assert_eq!(r.at.0, 4);
        // Or it draws two times: the same place.
        let mut r = reader(0);
        r.wait_for(Settle::Rows(-1));
        r.wait_for(Settle::Rows(-1));
        r.follow(&rows(7..19), 12);
        r.follow(&rows(4..16), 12);
        assert_eq!(r.at.0, 4);
        // The other way counts new.
        r.wait_for(Settle::Rows(-1));
        r.wait_for(Settle::Rows(1));
        assert_eq!(r.settle.unwrap().0, Settle::Rows(1));
    }

    #[test]
    fn half_a_page_keeps_the_place() {
        let mut r = reader(5);
        r.settle = Some((Settle::Stay, Instant::now()));
        r.follow(&rows(16..28), 12);
        assert_eq!(r.at.0, 5);
        r.settle = Some((Settle::Edge(true), Instant::now()));
        r.follow(&rows(60..72), 12);
        assert_eq!(r.at.0, 11);
    }
}
