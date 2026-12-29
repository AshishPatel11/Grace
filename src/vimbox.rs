//! Vim keys in the Rich input box. A new box starts with typing, like Claude's own line. Esc goes
//! to normal mode, where every key is a command; `i`, `a`, `o` and `c` go back to typing.
//!
//! In an empty box, Esc goes to Claude, as without Vim keys: there is nothing to edit, and it is
//! how you stop Claude. So with text, press Esc twice for that.
//!
//! The first half works on the text only (`Compose`), so the tests need no window.

use std::borrow::Cow;
use std::time::Instant;

use crate::app::App;
use crate::compose::Compose;
use crate::input::*;
use crate::vimkeys::{Act, Arg, Cmd, Key, Parser, Step};
use crate::vimtext::{self as vt, At, LastFind, Lines, Range};

/// "jk" ends typing only when it is typed fast: some words have these letters.
const TOGETHER_MS: u128 = 400;

#[derive(Default)]
pub struct BoxVim {
    /// Keys are commands. Else they are typed.
    pub normal: bool,
    /// Something is being selected; true: whole lines.
    pub visual: Option<bool>,
    /// Where the selection started (UTF-16, like the caret).
    anchor: usize,
    pub parser: Parser,
    find: LastFind,
    /// The last change, and what was typed after it: "." does it again.
    change: Option<(Cmd, String)>,
    /// The text and the caret when typing started. All of it is one step for undo.
    session: Option<(Vec<u16>, usize)>,
    /// The letter typed last, and when.
    before: Option<(char, Instant)>,
}

/// Text that was copied or deleted, and if it is whole lines.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Cut {
    pub text: String,
    pub lines: bool,
}

/// What a command did to the outside.
#[derive(Default, Debug, PartialEq)]
pub struct Did {
    /// False: nothing to do here (the start of the text, no such bracket).
    pub ok: bool,
    /// For the next "p". Copied with "y": for Windows' clipboard too.
    pub cut: Option<(Cut, bool)>,
}

/// The text as lines of letters.
struct Buf {
    lines: Vec<Vec<char>>,
    /// Where each line starts, in UTF-16.
    starts: Vec<usize>,
}

impl Lines for Buf {
    fn count(&self) -> usize {
        self.lines.len()
    }
    fn line(&self, i: usize) -> Cow<'_, [char]> {
        Cow::Borrowed(&self.lines[i])
    }
}

impl Buf {
    fn new(text: &[u16]) -> Buf {
        let mut b = Buf { lines: Vec::new(), starts: Vec::new() };
        let mut start = 0;
        for l in text.split(|c| *c == b'\n' as u16) {
            b.lines.push(char::decode_utf16(l.iter().copied()).map(|c| c.unwrap_or('\u{FFFD}')).collect());
            b.starts.push(start);
            start += l.len() + 1;
        }
        b
    }

    fn at(&self, pos: usize) -> At {
        let l = self.starts.partition_point(|s| *s <= pos) - 1;
        let mut left = pos - self.starts[l];
        let col = self.lines[l].iter().take_while(|c| {
            let n = c.len_utf16();
            let fits = left >= n;
            left -= n.min(left);
            fits
        });
        (l, col.count())
    }

    fn pos(&self, at: At) -> usize {
        self.starts[at.0] + self.lines[at.0].iter().take(at.1).map(|c| c.len_utf16()).sum::<usize>()
    }
}

impl Compose {
    /// What is selected with v or V, as places in the text.
    pub fn vim_range(&self) -> Option<(usize, usize)> {
        let (a, e, _) = self.vim_picked()?;
        let b = Buf::new(&self.text);
        Some((b.pos(a), b.pos(e)))
    }

    fn vim_picked(&self) -> Option<Range> {
        let lines = self.vim.visual?;
        let b = Buf::new(&self.text);
        let (x, y) = (b.at(self.vim.anchor.min(self.text.len())), b.at(self.caret));
        let (a, e) = (x.min(y), x.max(y));
        if lines {
            return Some(((a.0, 0), (e.0, b.lines[e.0].len()), true));
        }
        // With the letter under the cursor. At a line's end that is the new line itself.
        let e = if e.1 < b.lines[e.0].len() {
            (e.0, e.1 + 1)
        } else if e.0 + 1 < b.lines.len() {
            (e.0 + 1, 0)
        } else {
            e
        };
        Some((a, e, false))
    }

    /// Esc while typing.
    pub fn vim_stop_typing(&mut self) {
        self.vim_end_session();
        self.vim.normal = true;
        self.vim.parser.clear();
        let b = Buf::new(&self.text);
        let at = b.at(self.caret);
        self.move_to(b.pos((at.0, at.1.saturating_sub(1))), false);
    }

    fn vim_end_session(&mut self) {
        let Some((old, at)) = self.vim.session.take() else { return };
        // Typed in one place: what is new is what stands there now.
        let new = self.text.len().checked_sub(old.len()).filter(|n| self.text[..at] == old[..at] && self.text[at + n..] == old[at..]);
        let typed = new.map(|n| String::from_utf16_lossy(&self.text[at..at + n])).unwrap_or_default();
        if let Some(c) = &mut self.vim.change {
            c.1 = typed;
        }
        self.end_step();
    }

    /// From now on, keys are typed. Everything until Esc is one step for undo.
    fn vim_type(&mut self) {
        self.vim.normal = false;
        self.vim.visual = None;
        self.vim.session = Some((self.text.clone(), self.caret));
    }

    /// The caret stands on a letter, not behind the last one.
    fn vim_stand(&mut self) {
        let b = Buf::new(&self.text);
        let pos = b.pos(vt::stand(&b, b.at(self.caret)));
        self.caret = pos;
    }

    fn vim_put(&mut self, a: usize, e: usize, new: &str) {
        let u: Vec<u16> = new.encode_utf16().collect();
        self.text.splice(a..e, u);
        self.caret = self.caret.min(self.text.len());
    }

    /// Text selected with the mouse is for the next command, like one made with "v".
    fn vim_from_mouse(&mut self) {
        if self.vim.visual.is_some() {
            return;
        }
        if let Some((a, e)) = self.selection() {
            self.vim.anchor = a;
            self.vim.visual = Some(false);
            self.move_to(self.prev_at(e), false);
        } else {
            self.anchor = None;
            self.vim_stand();
        }
    }

    /// Esc: ends a selection. False: there was none.
    pub fn vim_unselect(&mut self) -> bool {
        self.vim.visual.take().is_some()
    }

    /// Copies, deletes or changes a range.
    fn vim_operate(&mut self, op: Act, (a, e, lines): Range, keep: bool) -> Did {
        let b = Buf::new(&self.text);
        let (from, to) = (b.pos(a), b.pos(e));
        let text = String::from_utf16_lossy(&self.text[from..to]);
        let cut = Cut { text, lines };
        self.vim.visual = None;
        match op {
            Act::Yank => {
                if !keep {
                    self.move_to(from, false);
                }
            }
            Act::Change => {
                self.begin_step();
                self.vim_put(from, to, "");
                self.caret = from;
                self.end_change();
                self.vim_type();
            }
            _ => {
                self.begin_step();
                // Whole lines go with their line end. The last line has none: the one before it.
                let (from, to) = match lines {
                    true if to < self.text.len() => (from, to + 1),
                    true => (from.saturating_sub(1), to),
                    false => (from, to),
                };
                self.vim_put(from, to, "");
                let b = Buf::new(&self.text);
                let l = b.at(from.min(self.text.len())).0.min(b.lines.len() - 1);
                let line = if lines { a.0.min(b.lines.len() - 1) } else { l };
                self.caret = if lines { b.pos((line, vt::first_letter(&b.lines[line]))) } else { from.min(self.text.len()) };
                self.end_change();
            }
        }
        Did { ok: true, cut: Some((cut, op == Act::Yank)) }
    }

    /// Does a command. `paste`: what "p" puts in.
    pub fn vim_do(&mut self, cmd: Cmd, paste: &dyn Fn() -> Cut) -> Did {
        if cmd.act == Act::Repeat {
            let Some((mut old, typed)) = self.vim.change.clone() else { return Did::default() };
            old.count = cmd.count.or(old.count);
            let did = self.vim_run(old, paste);
            if self.vim.session.is_some() {
                self.insert(&typed);
                self.vim_stop_typing();
            } else {
                self.end_step();
            }
            return did;
        }
        let selected = self.vim.visual.is_some();
        let version = self.version;
        let did = self.vim_run(cmd, paste);
        let changes = version != self.version || self.vim.session.is_some();
        // The next command is another step for undo. (Typing after "cw" still belongs to this one.)
        if self.vim.session.is_none() {
            self.end_step();
        }
        if changes && !matches!(cmd.act, Act::Undo | Act::Redo) {
            // A selection cannot be made again somewhere else: "." does nothing then.
            self.vim.change = (!selected).then_some((cmd, String::new()));
        }
        if self.vim.normal {
            self.vim_stand();
        }
        did
    }

    fn vim_run(&mut self, cmd: Cmd, paste: &dyn Fn() -> Cut) -> Did {
        let yes = Did { ok: true, cut: None };
        let n = cmd.count.unwrap_or(1).max(1);
        if let Some(op) = cmd.op {
            let b = Buf::new(&self.text);
            let Some(r) = vt::range(&b, b.at(self.caret), cmd, &mut self.vim.find) else { return Did::default() };
            return self.vim_operate(op, r, cmd.arg == Arg::Line);
        }
        let b = Buf::new(&self.text);
        let at = b.at(self.caret);
        let len = b.lines[at.0].len();
        // The letter commands are operators with a move of their own.
        let own = |op: Act, act: Act| Cmd { act, count: cmd.count, op: Some(op), arg: Arg::None };
        if let Some(r) = self.vim_picked() {
            let lines = |r: Range| ((r.0 .0, 0), (r.1 .0, b.lines[r.1 .0].len()), true);
            match (cmd.act, cmd.arg) {
                (_, Arg::Object(around, c)) => {
                    let Some((a, e, whole)) = vt::object(&b, at, around, c, n) else { return Did::default() };
                    self.vim.anchor = b.pos(a);
                    let last = if e.1 > 0 { (e.0, e.1 - 1) } else { e };
                    self.caret = b.pos(last);
                    self.vim.visual = Some(whole);
                    return yes;
                }
                (Act::Delete | Act::DeleteChar, _) => return self.vim_operate(Act::Delete, r, false),
                (Act::DeleteEnd | Act::DeleteBefore, _) => return self.vim_operate(Act::Delete, lines(r), false),
                (Act::Change | Act::Substitute, _) => return self.vim_operate(Act::Change, r, false),
                (Act::ChangeEnd | Act::SubstituteLine, _) => return self.vim_operate(Act::Change, lines(r), false),
                (Act::Yank, _) => return self.vim_operate(Act::Yank, r, false),
                (Act::YankLine, _) => return self.vim_operate(Act::Yank, lines(r), false),
                (Act::OpenBelow | Act::OpenAbove, _) => {
                    std::mem::swap(&mut self.vim.anchor, &mut self.caret);
                    return yes;
                }
                (Act::Select | Act::SelectLines, _) => {
                    let whole = cmd.act == Act::SelectLines;
                    self.vim.visual = (self.vim.visual != Some(whole)).then_some(whole);
                    return yes;
                }
                (Act::Paste | Act::PasteBefore, _) => {
                    let new = paste();
                    let (from, to) = (b.pos(r.0), b.pos(r.1));
                    let old = Cut { text: String::from_utf16_lossy(&self.text[from..to]), lines: r.2 };
                    self.begin_step();
                    let text = if new.lines && !r.2 { format!("\n{}\n", new.text) } else { new.text };
                    self.vim_put(from, to, &text);
                    self.caret = from;
                    self.vim.visual = None;
                    self.end_change();
                    return Did { ok: true, cut: Some((old, false)) };
                }
                (Act::SwapCase | Act::Replace, arg) => {
                    let (from, to) = (b.pos(r.0), b.pos(r.1));
                    let old = String::from_utf16_lossy(&self.text[from..to]);
                    let new: String = match arg {
                        Arg::Char(c) => old.chars().map(|x| if x == '\n' { x } else { c }).collect(),
                        _ => swap(&old),
                    };
                    self.begin_step();
                    self.vim_put(from, to, &new);
                    self.caret = from;
                    self.vim.visual = None;
                    self.end_change();
                    return yes;
                }
                (Act::Join, _) => {
                    self.vim.visual = None;
                    self.caret = b.pos((r.0 .0, 0));
                    return self.vim_join(r.1 .0 - r.0 .0 + 1);
                }
                (Act::Undo | Act::Redo | Act::Insert | Act::Append, _) => return Did::default(),
                _ => {}
            }
        }
        match cmd.act {
            Act::Undo | Act::Redo => {
                let (before, old) = (self.version, self.text.clone());
                for _ in 0..n {
                    if cmd.act == Act::Undo { self.undo() } else { self.redo() }
                }
                if self.version != before {
                    // To where the text changed.
                    let at = self.text.iter().zip(&old).take_while(|(a, b)| a == b).count();
                    self.move_to(at, false);
                }
                return Did { ok: self.version != before, cut: None };
            }
            Act::Insert | Act::InsertStart | Act::Append | Act::AppendEnd | Act::OpenBelow | Act::OpenAbove => {
                let to = match cmd.act {
                    Act::InsertStart => (at.0, b.lines[at.0].iter().position(|c| !c.is_whitespace()).unwrap_or(len)),
                    Act::Append => (at.0, (at.1 + 1).min(len)),
                    Act::AppendEnd | Act::OpenBelow => (at.0, len),
                    Act::OpenAbove => (at.0, 0),
                    _ => at,
                };
                self.move_to(b.pos(to), false);
                self.begin_step();
                if matches!(cmd.act, Act::OpenBelow | Act::OpenAbove) {
                    let p = self.caret;
                    self.vim_put(p, p, "\n");
                    self.caret = p + (cmd.act == Act::OpenBelow) as usize;
                    self.end_change();
                }
                self.vim_type();
            }
            Act::Select | Act::SelectLines => {
                self.vim.anchor = self.caret;
                self.vim.visual = Some(cmd.act == Act::SelectLines);
            }
            Act::DeleteChar if at.1 < len => return self.vim_run(own(Act::Delete, Act::Right), paste),
            Act::DeleteBefore if at.1 > 0 => return self.vim_run(own(Act::Delete, Act::Left), paste),
            Act::DeleteEnd if at.1 < len => return self.vim_run(own(Act::Delete, Act::LineEnd), paste),
            Act::ChangeEnd | Act::Substitute if at.1 >= len => {
                self.begin_step();
                self.vim_type();
            }
            Act::ChangeEnd => return self.vim_run(own(Act::Change, Act::LineEnd), paste),
            Act::Substitute => return self.vim_run(own(Act::Change, Act::Right), paste),
            Act::SubstituteLine => return self.vim_run(Cmd { arg: Arg::Line, ..own(Act::Change, Act::Change) }, paste),
            Act::YankLine => return self.vim_run(Cmd { arg: Arg::Line, ..own(Act::Yank, Act::Yank) }, paste),
            Act::Replace | Act::SwapCase => {
                let e = at.1 + n;
                if at.1 >= len || (cmd.act == Act::Replace && e > len) {
                    return Did::default();
                }
                let e = e.min(len);
                let (from, to) = (b.pos(at), b.pos((at.0, e)));
                let new: String = match cmd.arg {
                    Arg::Char('\n') => "\n".into(),
                    Arg::Char(c) => std::iter::repeat_n(c, n).collect(),
                    _ => swap(&b.lines[at.0][at.1..e].iter().collect::<String>()),
                };
                let size = new.encode_utf16().count();
                self.begin_step();
                self.vim_put(from, to, &new);
                // "r" stays on the last new letter; "~" goes on behind it.
                self.caret = if cmd.act == Act::SwapCase || new == "\n" { from + size } else { from + size - new.chars().last().map_or(0, |c| c.len_utf16()) };
                self.end_change();
            }
            Act::Join => return self.vim_join(n),
            Act::Paste | Act::PasteBefore => {
                let c = paste();
                if c.text.is_empty() {
                    return Did::default();
                }
                let many = vec![c.text.as_str(); n.min(100)];
                self.begin_step();
                if c.lines {
                    let text = many.join("\n");
                    let p = if cmd.act == Act::Paste { b.pos((at.0, len)) } else { b.pos((at.0, 0)) };
                    self.vim_put(p, p, &if cmd.act == Act::Paste { format!("\n{text}") } else { format!("{text}\n") });
                    let line = at.0 + (cmd.act == Act::Paste) as usize;
                    let b = Buf::new(&self.text);
                    self.caret = b.pos((line, vt::first_letter(&b.lines[line])));
                } else {
                    let text = many.concat();
                    let p = b.pos((at.0, if cmd.act == Act::Paste { (at.1 + 1).min(len) } else { at.1 }));
                    self.vim_put(p, p, &text);
                    // On its last letter; at its first one when it has several lines.
                    self.caret = if text.contains('\n') { p } else { p + text.encode_utf16().count() - text.chars().last().map_or(0, |c| c.len_utf16()) };
                }
                self.end_change();
            }
            Act::Up | Act::Down => {
                let l = if cmd.act == Act::Up { at.0.checked_sub(n) } else { Some(at.0 + n).filter(|l| *l < b.lines.len()) };
                let Some(l) = l else { return Did::default() };
                self.caret = b.pos((l, at.1.min(b.lines[l].len())));
            }
            _ => {
                let Some((to, _)) = vt::go(&b, at, cmd.act, cmd.count, cmd.arg, &mut self.vim.find) else { return Did::default() };
                let to = b.pos(vt::stand(&b, to));
                let moved = to != self.caret;
                self.caret = to;
                self.goal_x = None;
                self.break_undo();
                return Did { ok: moved, cut: None };
            }
        }
        yes
    }

    /// Puts `n` lines behind each other, with one space between them.
    fn vim_join(&mut self, n: usize) -> Did {
        let b = Buf::new(&self.text);
        let l = b.at(self.caret).0;
        let last = (l + n.max(2) - 1).min(b.lines.len() - 1);
        if last == l {
            return Did::default();
        }
        let mut out: String = b.lines[l].iter().collect();
        let mut at = 0;
        for i in l + 1..=last {
            let next: String = b.lines[i].iter().collect();
            let next = next.trim_start();
            at = out.encode_utf16().count();
            if !out.is_empty() && !out.ends_with(' ') && !next.is_empty() && !next.starts_with(')') {
                out.push(' ');
            }
            out.push_str(next);
        }
        let (from, to) = (b.pos((l, 0)), b.pos((last, b.lines[last].len())));
        self.begin_step();
        self.vim_put(from, to, &out);
        self.caret = from + at;
        self.end_change();
        Did { ok: true, cut: None }
    }
}

fn swap(t: &str) -> String {
    t.chars().flat_map(|c| if c.is_lowercase() { c.to_uppercase().collect::<Vec<_>>() } else { c.to_lowercase().collect() }).collect()
}

// ---------------- in the window ----------------

impl App {
    /// A key for the box. Some(true): used. Some(false): it makes a letter, which comes to
    /// `vim_box_char`. None: the box does with it what it does without Vim keys.
    pub fn vim_box_key(&mut self, id: u64, vk: u16, ctrl: bool, shift: bool, alt: bool) -> Option<bool> {
        if !self.cfg.vim {
            return None;
        }
        let key = Key::pressed(vk, ctrl, shift, alt);
        let c = &mut self.panes.get_mut(&id)?.compose;
        if !c.vim.normal {
            // Esc always ends typing, also when you gave it other keys.
            let ends = vk == VK_ESCAPE && !ctrl && !alt || key.is_some_and(|k| self.ui.vim.map.who(&[k]) == Some(Act::LeaveInsert));
            if !ends || c.is_empty() {
                return None;
            }
            c.vim_stop_typing();
            self.box_changed(id);
            return Some(true);
        }
        let waits = !c.vim.parser.shown().is_empty();
        if vk == VK_ESCAPE && !ctrl && !alt {
            if c.vim.parser.clear() | c.vim_unselect() {
                self.box_changed(id);
                return Some(true);
            }
            return None; // Claude gets it, and stops
        }
        if vk == VK_RETURN && !waits {
            return None; // sends
        }
        let Some(key) = key else { return Some(false) };
        let used = self.vim_box_feed(id, key);
        // A shortcut of Grace, like Ctrl+V. Every other key was only a mistake.
        if used || !(ctrl || alt || vk == VK_TAB) { Some(true) } else { None }
    }

    /// Typed letters. True: they were commands, or the end of typing.
    pub fn vim_box_char(&mut self, id: u64, s: &str) -> bool {
        if !self.cfg.vim {
            return false;
        }
        let Some(p) = self.panes.get_mut(&id) else { return false };
        let claude = p.is_claude();
        let c = &mut p.compose;
        let Some(ch) = s.chars().next() else { return false };
        if c.vim.normal {
            if claude && c.is_empty() && s == "/" {
                // Claude's own commands start with it.
                c.vim.normal = false;
                return false;
            }
            for ch in s.chars() {
                self.vim_box_feed(id, Key::char(ch));
            }
            return true;
        }
        let before = c.vim.before.replace((ch, Instant::now())).filter(|b| b.1.elapsed().as_millis() < TOGETHER_MS);
        let Some((a, _)) = before.filter(|(a, _)| self.ui.vim.map.ends_typing(*a, ch)) else { return false };
        // The first one is in the text already.
        if c.caret == 0 || c.text[c.caret - 1] != a as u16 {
            return false;
        }
        c.vim.before = None;
        c.backspace(false);
        c.vim_stop_typing();
        self.box_changed(id);
        true
    }

    /// A key in normal mode. False: it is no command.
    fn vim_box_feed(&mut self, id: u64, key: Key) -> bool {
        let Some(p) = self.panes.get_mut(&id) else { return false };
        p.compose.vim_from_mouse();
        let step = p.compose.vim.parser.key(&self.ui.vim.map, key, p.compose.vim.visual.is_some());
        let cmd = match step {
            Step::Do(c) => c,
            Step::Wait => {
                self.invalidate();
                return true;
            }
            Step::No => {
                self.invalidate();
                return false;
            }
        };
        if cmd.op.is_none() && self.vim_grace(cmd) {
            return true;
        }
        if cmd.op.is_none() && self.vim_scroll_chat(id, cmd) {
            return true;
        }
        // Up and down go by the lines you see: a long one has several.
        if cmd.op.is_none() && matches!(cmd.act, Act::Up | Act::Down) {
            let up = cmd.act == Act::Up;
            for _ in 0..cmd.count.unwrap_or(1).min(200) {
                self.box_step(id, up);
            }
            self.box_changed(id);
            return true;
        }
        if cmd.act == Act::LeaveInsert {
            return true;
        }
        let needs = matches!(cmd.act, Act::Paste | Act::PasteBefore | Act::Repeat);
        let cut = if needs { self.vim_register() } else { Cut::default() };
        let Some(p) = self.panes.get_mut(&id) else { return true };
        let did = p.compose.vim_do(cmd, &|| cut.clone());
        if let Some((c, copied)) = did.cut {
            self.vim_keep(c, copied);
        }
        self.box_changed(id);
        true
    }

    /// One line up or down. Above the first one are the messages you sent before.
    fn box_step(&mut self, id: u64, up: bool) {
        if self.box_line_by(id, up) {
            let Some(p) = self.panes.get_mut(&id) else { return };
            let goal = p.compose.goal_x;
            p.compose.vim_stand();
            p.compose.goal_x = goal;
            return;
        }
        let Some(c) = self.panes.get_mut(&id).map(|p| &mut p.compose) else { return };
        // A text you are writing stays: only an empty box, or an old message, gives way.
        if (c.is_empty() || c.hist_pos.is_some()) && c.vim.visual.is_none() {
            c.history_step(up);
            c.vim_stand();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vimkeys::{parse, Map};

    /// A box with this text, the caret on the letter before "|" (or at the start), in normal mode.
    fn start(s: &str) -> Compose {
        let mut c = Compose::default();
        let at = s.find('|').unwrap_or(0);
        c.insert(&s.replace('|', ""));
        c.move_to(s[..at].encode_utf16().count(), false);
        c.vim.normal = true;
        c
    }

    /// Types keys, as in the window: letters go in while it is typing.
    fn keys(c: &mut Compose, reg: &mut Cut, k: &str) {
        thread_local!(static MAP: Map = Map::new(&toml::Table::new()));
        // One key at a time: a shortcut has at most 6.
        let mut list = Vec::new();
        let mut rest = k;
        while !rest.is_empty() {
            let n = if rest.starts_with('<') { rest.find('>').map_or(1, |i| i + 1) } else { rest.chars().next().unwrap().len_utf8() };
            list.extend(parse(&rest[..n]).unwrap());
            rest = &rest[n..];
        }
        for key in list {
            let esc = key == Key::named(VK_ESCAPE, false, false, false);
            if !c.vim.normal {
                match key.k {
                    _ if esc => c.vim_stop_typing(),
                    crate::vimkeys::K::Char(x) => c.insert(&x.to_string()),
                    _ => {}
                }
                continue;
            }
            if esc {
                let _ = c.vim.parser.clear() | c.vim_unselect();
                continue;
            }
            let selecting = c.vim.visual.is_some();
            if let Step::Do(cmd) = MAP.with(|m| c.vim.parser.key(m, key, selecting)) {
                let now = reg.clone();
                if let Some((cut, _)) = c.vim_do(cmd, &|| now.clone()).cut {
                    *reg = cut;
                }
            }
        }
    }

    /// The text with "|" before the letter the caret is on.
    fn show(c: &Compose) -> String {
        let (a, b) = c.text.split_at(c.caret);
        format!("{}|{}", String::from_utf16_lossy(a), String::from_utf16_lossy(b))
    }

    #[track_caller]
    fn check(from: &str, k: &str, to: &str) {
        let mut c = start(from);
        keys(&mut c, &mut Cut::default(), k);
        assert_eq!(show(&c), to, "{from:?} {k}");
    }

    #[test]
    fn moves() {
        check("one two three", "w", "one |two three");
        check("one two three", "2w", "one two |three");
        check("one two three", "e", "on|e two three");
        check("one two three", "$", "one two thre|e");
        check("one two| three", "b", "one |two three");
        check("one two| three", "0", "|one two three");
        check("one two three", "fw", "one t|wo three");
        check("one two three", "tw", "one |two three");
        check("one\ntwo\nthree", "G", "one\ntwo\n|three");
        check("on|e\nlonger", "j", "on|e\nlonger".replace("on|e\nlonger", "one\nlo|nger").as_str());
        check("one\n|", "l", "one\n|");
    }

    #[test]
    fn deletes() {
        check("one |two three", "dw", "one |three");
        check("one two |three", "dw", "one two| ");
        check("one |two\nthree", "dw", "one| \nthree");
        check("one |two three", "de", "one | three");
        check("one t|wo three", "diw", "one | three");
        check("one t|wo three", "daw", "one |three");
        check("one t|wo three", "db", "one |wo three");
        check("one |two three", "d$", "one| ");
        check("one |two three", "D", "one| ");
        check("one |two three", "d0", "|two three");
        check("on|e", "x", "o|n");
        check("|one", "3x", "|");
        check("on|e", "X", "o|e");
        check("a\n|b\nc", "dd", "a\n|c");
        check("a\nb\n|c", "dd", "a\n|b");
        check("|a", "dd", "|");
        check("|a\nb\nc", "2dd", "|c");
        check("|a\nb\nc", "dj", "|c");
        check("a\nb\n|c", "dk", "|a");
        check("say \"on|e two\" now", "di\"", "say \"|\" now");
        check("f(a, |b)", "di(", "f(|)");
        check("f(a, |b) c", "da(", "f| c");
        check("f(a, |b) c", "dt)", "f(a, |) c");
        check("|one", "dk", "|one");
        check("|a\nb\n\nc", "d}", "|\nc");
    }

    #[test]
    fn changes_and_typing() {
        check("one |two three", "cwnew<Esc>", "one ne|w three");
        check("one tw|o three", "cwX<Esc>", "one tw|X three");
        check("one t|wo three", "ciwnew<Esc>", "one ne|w three");
        check("|one two", "2cwx<Esc>", "|x");
        check("a\nb|c\nd", "ccnew<Esc>", "a\nne|w\nd");
        check("one |two", "CX<Esc>", "one |X");
        check("|one", "sX<Esc>", "|Xne");
        check("|one", "ix<Esc>", "|xone");
        check("|one", "ax<Esc>", "o|xne");
        check("|one", "Ax<Esc>", "one|x");
        check("  on|e", "Ix<Esc>", "  |xone");
        check("on|e\ntwo", "ox<Esc>", "one\n|x\ntwo");
        check("one\ntw|o", "Ox<Esc>", "one\n|x\ntwo");
        check("|one", "rX", "|Xne");
        check("|one", "3rX", "XX|X");
        check("|one", "4rX", "|one");
        check("|one", "~~", "ON|e");
        check("|one\n  two\nthree", "J", "one| two\nthree");
        check("|one\n  two\nthree", "3J", "one two| three");
    }

    #[test]
    fn copies_and_pastes() {
        check("|one two", "yiwwP", "one on|etwo");
        check("|one two", "ywp", "oone| ne two");
        check("|a\nb", "yyp", "a\n|a\nb");
        check("|a\nb", "yyP", "|a\na\nb");
        check("|a\nb\nc", "ddp", "b\n|a\nc");
        check("|a\nb", "ddGp", "b\n|a");
        check("|ab", "xp", "b|a");
        check("|ab", "x3p", "baa|a");
        check("a|b", "yyjp", "ab\n|ab");
    }

    #[test]
    fn selections() {
        check("|one two", "vex", "| two");
        check("one |two three", "vbd", "|wo three");
        check("a\n|b\nc", "Vd", "a\n|c");
        check("|a\nb\nc", "Vjd", "|c");
        check("|one two", "veyP", "on|eone two");
        check("one |two", "viwcX<Esc>", "one |X");
        check("|one two", "ve~", "|ONE two");
        check("|one two", "verx", "|xxx two");
        check("on|e two", "vlohd", "o|two");
        check("|a\nb", "VjJ", "a| b");
        check("|one two", "yiwwviwp", "one |one");
        check("|one", "v<Esc>x", "|ne");
    }

    #[test]
    fn undo_takes_a_whole_command() {
        check("|one", "cwnew text<Esc>u", "|one");
        check("|one", "cwnew text<Esc>u<C-r>", "|new text");
        check("|a b c", "dwdwuu", "|a b c");
        check("|a b c", "dwdw2u", "|a b c");
        check("|a", "i<Esc>xu", "|a");
    }

    #[test]
    fn a_dot_does_it_again() {
        check("|a b c d", "dw..", "|d");
        check("|a b c", "cwX<Esc>w.", "X |X c");
        check("|a\nb", "Ax<Esc>j.", "ax\nb|x");
        check("|abcdef", "x3.", "|ef");
        check("|a\nb\nc\nd", "ddu.", "|b\nc\nd");
        check("|a", "ox<Esc>.", "a\nx\n|x");
    }

    #[test]
    fn letters_of_two_units() {
        check("|😀é x", "x", "|é x");
        check("|😀é x", "wx", "😀| x");
        check("a😀|", "hx", "|😀");
        check("|😀", "yyp", "😀\n|😀");
    }

    #[test]
    fn strange_commands_do_no_harm() {
        let all = "h j k l w e b W E B 0 ^ $ gg G { } % fa Fa ta Ta ; , v V y Y p P i a I A o O d D c C x X s S ra ~ J u . dd cc yy diw ciw daw di( ca\" dip yap 3dw 99G 0 d2j d9k g~ zz H L <Esc>";
        let list: Vec<&str> = all.split(' ').collect();
        for text in ["", "|", "a", "\n", "\n\n", "a b\n\n  c(d)", "😀\n\"é\" x\n"] {
            for (i, a) in list.iter().enumerate() {
                for b in &list[i % 3..] {
                    let mut c = start(text);
                    let mut reg = Cut { text: "r".into(), lines: i % 2 == 0 };
                    for k in [*a, *b, "<Esc>", "u"] {
                        keys(&mut c, &mut reg, k);
                        assert!(c.caret <= c.text.len(), "{text:?} {a} {b}");
                        let _ = c.selection();
                    }
                }
            }
        }
    }
}
