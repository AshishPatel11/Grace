//! Vim keys in an open file (part of fileview.rs). A file is only shown, so they always work here:
//! nothing you type could go anywhere else.
//!
//! In text that wraps, `j` and `k` go by the rows you see: a paragraph is one very long line.

use super::*;
use crate::vimkeys::{Act, Arg, Cmd};
use crate::vimtext::{self as vt, At, Lines};
use std::borrow::Cow;

/// The cursor of one file.
#[derive(Default)]
pub struct Cursor {
    /// Line, and letter in it.
    at: At,
    /// Up and down keep this column on screen through short lines.
    goal: Option<usize>,
    /// Something is being selected, from where; true: whole lines.
    visual: Option<(bool, At)>,
}

impl Cursor {
    /// The file changed on the disk: the line it stands in is another one now.
    pub fn moved(&mut self, line: usize) {
        self.at.0 = line;
        self.visual = None;
    }

    pub fn line(&self) -> usize {
        self.at.0
    }

    pub fn go(&mut self, line: usize) {
        self.at = (line, 0);
        self.goal = None;
    }
}

struct Page<'a>(&'a Text);

impl Lines for Page<'_> {
    fn count(&self) -> usize {
        self.0.lines()
    }
    fn line(&self, i: usize) -> Cow<'_, [char]> {
        Cow::Owned(self.0.line(i).chars().collect())
    }
}

/// Rows between the cursor and the edge of the page, where there are more.
const ROOM: usize = 2;

impl Doc {
    fn byte_of(&self, at: At) -> usize {
        let Some(t) = self.text() else { return 0 };
        let line = t.line(at.0);
        t.start(at.0) + line.char_indices().nth(at.1).map_or(line.len(), |c| c.0)
    }

    fn place_of(&self, byte: usize) -> At {
        let Some(t) = self.text() else { return (0, 0) };
        let l = t.line_of(byte);
        (l, t.line(l)[..(byte - t.start(l)).min(t.line(l).len())].chars().count())
    }

    /// The letter under the cursor, for drawing: its bytes.
    pub fn vim_cursor(&self) -> (usize, usize) {
        let a = self.byte_of(self.vim.at);
        let next = self.text().and_then(|t| t.text[a..].chars().next()).filter(|c| *c != '\n' && *c != '\r');
        (a, a + next.map_or(0, |c| c.len_utf8()))
    }

    /// The row on screen where a place is, and its column there.
    fn row_of(&self, at: At) -> ((usize, usize), usize) {
        let Some(t) = self.text() else { return ((0, 0), 0) };
        let b = self.byte_of(at) - t.start(at.0);
        let row = if self.wrapped() { self.rows(at.0).partition_point(|r| r.a <= b).saturating_sub(1) } else { 0 };
        let r = self.row((at.0, row));
        ((at.0, row), (col_of(t.line(at.0), b) + r.ind).saturating_sub(r.col))
    }

    /// The letter at a column of a row.
    fn at_column(&self, row: (usize, usize), col: usize) -> At {
        let Some(t) = self.text() else { return (0, 0) };
        let r = self.row(row);
        let line = t.line(row.0);
        let mut b = r.byte_at(line, col.min(1 << 20) as f32 + 0.5, true);
        // The end of a wrapped row is the start of the next one.
        if b >= r.e && row.1 + 1 < self.rows_in(row.0) {
            b = line[..r.e].char_indices().next_back().map_or(0, |c| c.0);
        }
        self.place_of(t.start(row.0) + b)
    }

    /// Scrolled away from the cursor (with the wheel): it comes along.
    fn vim_in_view(&mut self) {
        let (row, col) = self.row_of(self.vim.at);
        let col = self.vim.goal.unwrap_or(col);
        let below = self.between(self.top, row, self.page + 1);
        if below < 0 {
            self.vim.at = self.at_column(self.top, col);
        } else if below >= self.page as i64 {
            self.vim.at = self.at_column(self.step(self.top, self.page as i64 - 1), col);
        }
    }

    /// The page follows the cursor.
    fn vim_show(&mut self) {
        let (row, col) = self.row_of(self.vim.at);
        let room = ROOM.min(self.page.saturating_sub(1) / 2) as i64;
        let page = self.page as i64;
        let below = self.between(self.top, row, self.page * 2);
        let far = below < -page || below >= 2 * page;
        if far {
            self.reveal_row(row, GLIDE_JUMP);
        } else if below < room {
            self.go(self.step(row, -room), GLIDE_WHEEL);
        } else if below >= page - room {
            self.go(self.step(row, room + 1 - page), GLIDE_WHEEL);
        }
        if self.flat(row.0) && (col < self.left || col + 6 > self.left + self.cols) {
            self.left = if col < self.left { col.saturating_sub(8) } else { (col + 16).saturating_sub(self.cols) };
        }
        self.vim_mark();
    }

    /// The selection reaches from where it started to the cursor, with the letters at both ends.
    fn vim_mark(&mut self) {
        let Some((lines, from)) = self.vim.visual else { return };
        let Some(t) = self.text() else { return };
        let (a, e) = (from.min(self.vim.at), from.max(self.vim.at));
        let at = if lines {
            (t.start(a.0), t.start(e.0 + 1))
        } else {
            let e = self.byte_of(e);
            (self.byte_of(a), e + t.text[e..].chars().next().map_or(0, |c| c.len_utf8()))
        };
        self.sel = Some(Sel { from: at, to: at, grain: 1 });
    }
}

impl App {
    pub fn file_vim_visual(&self, id: u64) -> Option<bool> {
        self.view(id)?.doc()?.vim.visual.map(|v| v.0)
    }

    pub fn file_vim_unselect(&mut self, id: u64) -> bool {
        let Some(d) = self.doc_mut(id) else { return false };
        let had = d.vim.visual.take().is_some();
        if had {
            d.sel = None;
        }
        had
    }

    /// The mouse put something: the cursor goes there.
    pub fn file_vim_click(&mut self, id: u64) {
        let Some(d) = self.doc_mut(id) else { return };
        if let Some(s) = d.sel {
            d.vim = Cursor { at: d.place_of(s.range().0), ..Cursor::default() };
        }
    }

    pub fn file_vim_close(&mut self, id: u64) {
        if let Some(cur) = self.view(id).map(|v| v.cur) {
            self.close_doc(id, cur);
        }
    }

    pub fn file_vim_state(&self, id: u64) -> serde_json::Value {
        self.view(id).and_then(|v| v.doc()).map_or(json!(null), |d| json!({"at": [d.vim.at.0 + 1, d.vim.at.1 + 1], "visual": d.vim.visual.map(|v| v.0)}))
    }

    /// Enter in the find box: the cursor goes to the word, or to the line of ":120".
    pub fn file_vim_found(&mut self, id: u64) {
        let line = line_query(&self.ui.vim.query).is_some();
        let Some(d) = self.doc_mut(id) else { return };
        d.vim.visual = None;
        d.vim.goal = None;
        if line {
            d.vim.at = (d.line.take().unwrap_or(d.vim.at.0), 0);
        } else if let Some(s) = d.sel.take().filter(|_| !d.hits.is_empty()) {
            d.vim.at = d.place_of(s.range().0);
        }
        d.vim_show();
    }

    fn file_vim_find(&mut self, id: u64, forward: bool, n: usize) {
        let q = self.ui.vim.query.clone();
        let Some(d) = self.doc_mut(id).filter(|_| !q.is_empty()) else { return };
        if d.query != q {
            d.query = q.clone();
            d.find();
        }
        if d.hits.is_empty() {
            self.ui.vim.said = Some(format!("no “{q}”"));
            return;
        }
        let here = d.byte_of(d.vim.at) as u32;
        let all = d.hits.len();
        let i = if forward { d.hits.partition_point(|h| *h <= here) + n - 1 } else { d.hits.partition_point(|h| *h < here) + all * n - n };
        d.vim.at = d.place_of(d.hits[i % all] as usize);
        d.vim.goal = None;
        d.vim_show();
    }

    pub fn file_vim(&mut self, id: u64, cmd: Cmd) {
        use Act::*;
        let mut find = self.ui.vim.find;
        let n = cmd.count.unwrap_or(1).clamp(1, 99_999);
        match cmd.act {
            Search | LineNumber => {
                self.open_search();
                if let Some(s) = self.ui.search.as_mut().filter(|_| cmd.act == LineNumber) {
                    s.query = ":".into();
                    s.picked = false;
                }
                return;
            }
            SearchNext | SearchPrev => return self.file_vim_find(id, cmd.act == SearchNext, n),
            // To where you can type.
            Insert | Append | InsertStart | AppendEnd if cmd.arg == Arg::None => {
                self.leave_file();
                return self.vim_read(false);
            }
            _ => {}
        }
        let Some(d) = self.doc_mut(id) else { return };
        if d.text().is_none() {
            return;
        }
        if d.vim.at.0 >= d.lines() {
            d.vim.at = (d.lines() - 1, 0);
        }
        d.vim_in_view();
        let at = vt::stand(&Page(d.text().unwrap()), d.vim.at);
        let (row, col) = d.row_of(at);
        let goal = d.vim.goal.unwrap_or(col);
        let visual = d.vim.visual;
        let page = d.page as i64;
        let mut keep = None;
        let to = match cmd.act {
            Yank | YankLine if cmd.op.is_none() && (visual.is_some() || d.sel.is_some_and(|s| !s.empty())) => {
                if cmd.act == YankLine || visual.is_some_and(|v| v.0) {
                    d.vim.visual = Some((true, visual.map_or(at, |v| v.1)));
                    d.vim_mark();
                }
                let text = d.selection().unwrap_or("").to_string();
                let start = d.sel.map_or(at, |s| d.place_of(s.range().0));
                let lines = d.vim.visual.is_some_and(|v| v.0);
                d.vim.visual = None;
                d.sel = None;
                d.vim.at = if lines { (start.0, at.1) } else { start };
                d.vim_show();
                let text = if lines { text.trim_end_matches(['\n', '\r']).to_string() } else { text };
                return self.vim_copy(text.replace("\r\n", "\n"), lines);
            }
            Yank | YankLine if cmd.op.is_some() || cmd.act == YankLine => {
                let cmd = if cmd.act == YankLine { Cmd { op: Some(Yank), arg: Arg::Line, ..cmd } } else { cmd };
                return self.file_vim_yank(id, cmd, at);
            }
            _ if cmd.op == Some(Yank) => return self.file_vim_yank(id, cmd, at),
            _ if cmd.op.is_some() => return self.vim_only_shown(),
            Delete | DeleteEnd | DeleteChar | DeleteBefore | Change | ChangeEnd | Substitute | SubstituteLine | Replace | SwapCase | Join | Paste | PasteBefore => {
                return self.vim_only_shown();
            }
            Down | Up => {
                keep = Some(goal);
                d.at_column(d.step(row, if cmd.act == Down { n as i64 } else { -(n as i64) }), goal)
            }
            LineDown | LineUp => {
                d.scroll(if cmd.act == LineDown { n as i64 } else { -(n as i64) }, GLIDE_WHEEL);
                d.vim.goal = Some(goal);
                d.vim_in_view();
                d.vim_mark();
                return;
            }
            HalfDown | HalfUp | PageDown | PageUp => {
                let by = if matches!(cmd.act, HalfDown | HalfUp) { cmd.count.map_or(page / 2, |c| c as i64).max(1) } else { (page - 2).max(1) * n as i64 };
                let by = if matches!(cmd.act, HalfDown | PageDown) { by } else { -by };
                d.scroll(by, GLIDE_JUMP);
                keep = Some(goal);
                d.at_column(d.step(row, by), goal)
            }
            ScreenTop | ScreenMiddle | ScreenBottom => {
                let last = d.between(d.top, (usize::MAX, 0).min((d.lines() - 1, usize::MAX)), d.page).min(page - 1).max(0);
                let by = match cmd.act {
                    ScreenTop => (n as i64 - 1).min(last),
                    ScreenMiddle => last / 2,
                    _ => (last + 1 - n as i64).max(0),
                };
                let l = d.step(d.top, by);
                let line: Vec<char> = d.text().unwrap().line(l.0).chars().collect();
                if l.1 == 0 { (l.0, vt::first_letter(&line)) } else { d.at_column(l, 0) }
            }
            Center => {
                d.go(d.step(row, -(page / 2)), GLIDE_JUMP);
                return;
            }
            NextChange | PrevChange => {
                d.line = Some(at.0);
                let lines: Vec<usize> = d.marks.iter().map(|m| m.line).collect();
                d.line = None;
                let next = if cmd.act == NextChange { lines.iter().find(|l| **l > at.0).or(lines.first()) } else { lines.iter().rev().find(|l| **l < at.0).or(lines.last()) };
                match next {
                    Some(l) => ((*l).min(d.lines() - 1), 0),
                    None => {
                        self.ui.vim.said = Some("no changes".into());
                        return;
                    }
                }
            }
            SearchWord => {
                if let Some(w) = vt::word_here(&Page(d.text().unwrap()), at) {
                    self.ui.vim.query = w;
                    self.file_vim_find(id, true, n);
                }
                return;
            }
            Select | SelectLines => {
                let lines = cmd.act == SelectLines;
                if visual.is_some_and(|v| v.0 == lines) {
                    d.vim.visual = None;
                    d.sel = None;
                    return;
                }
                // Something selected with the mouse goes on from there.
                let from = visual.map(|v| v.1).or(d.sel.filter(|s| !s.empty()).map(|s| d.place_of(s.range().0)));
                d.vim.visual = Some((lines, from.unwrap_or(at)));
                d.vim.at = at;
                d.vim_mark();
                return;
            }
            OpenBelow | OpenAbove => {
                let Some((lines, from)) = visual else { return self.vim_only_shown() };
                d.vim.visual = Some((lines, at));
                from
            }
            Insert | Append => {
                let Arg::Object(around, what) = cmd.arg else { return };
                let t = Page(d.text().unwrap());
                let Some((a, e, lines)) = vt::object(&t, at, around, what, n) else { return };
                d.vim.visual = Some((lines, a));
                (e.0, e.1.saturating_sub(1))
            }
            act => {
                let t = Page(d.text().unwrap());
                let Some((to, _)) = vt::go(&t, at, act, cmd.count, cmd.arg, &mut find) else { return };
                keep = (act == LineEnd).then_some(1 << 20);
                vt::stand(&t, to)
            }
        };
        d.vim.at = vt::stand(&Page(d.text().unwrap()), to);
        d.vim.goal = keep;
        d.line = None;
        if visual.is_none() {
            d.sel = None;
        }
        d.vim_show();
        self.ui.vim.find = find;
    }

    fn file_vim_yank(&mut self, id: u64, cmd: Cmd, at: At) {
        let mut find = self.ui.vim.find;
        let Some(d) = self.doc_mut(id) else { return };
        let Some((a, e, lines)) = vt::range(&Page(d.text().unwrap()), at, cmd, &mut find) else { return };
        let text = d.text().unwrap().text[d.byte_of(a)..d.byte_of(e)].replace("\r\n", "\n");
        d.vim.at = if lines { (a.0, at.1) } else { a };
        d.vim_show();
        self.ui.vim.find = find;
        self.vim_copy(text, lines);
    }

    fn vim_only_shown(&mut self) {
        self.ui.vim.said = Some("files are only shown here".into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(text: &str, wrap: bool) -> Doc {
        let mut d = Doc::new("a.rs", None);
        d.body = Body::Text(Text::new(text.into(), None));
        d.wrap = Some(wrap);
        (d.cols, d.page) = (20, 5);
        d
    }

    #[test]
    fn places_and_bytes() {
        let d = doc("é日b\nsecond\n", false);
        assert_eq!((d.byte_of((0, 2)), d.byte_of((0, 9)), d.byte_of((1, 1))), (5, 6, 8));
        assert_eq!((d.place_of(5), d.place_of(8)), ((0, 2), (1, 1)));
    }

    #[test]
    fn rows_of_a_wrapped_line() {
        let d = doc("one two three four five six seven\nx", true);
        let (row, col) = d.row_of((0, 25));
        assert_eq!(row.1, 1);
        // Back to the same letter, and the end of the first row is not the start of the second.
        assert_eq!(d.at_column(row, col), (0, 25));
        assert_eq!(d.row_of(d.at_column((0, 0), 500)).0, (0, 0));
    }

    #[test]
    fn the_page_follows() {
        let mut d = doc(&"line\n".repeat(60), false);
        d.vim.at = (4, 0);
        d.vim_show();
        assert_eq!(d.top.0, 2, "two rows of room below");
        d.vim.at = (40, 0);
        d.vim_show();
        assert!(d.top.0 > 35 && d.top.0 <= 40);
        // Scrolled away with the wheel: the cursor comes along.
        d.top = (10, 0);
        d.vim_in_view();
        assert_eq!(d.vim.at.0, 14);
    }
}
