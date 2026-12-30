//! Grace's own menus: every right-click menu, the ☰ menu, the folder menu and a link's menu.
//!
//! What a menu offers is written down as plain lines, `(id, label)`, by the code that knows
//! it (app.rs, projects.rs, fileview.rs ...). This file turns such lines into a glass card:
//! what the menu is for on top, the four most used actions as buttons, the rest as a short
//! list. A submenu opens as a second card beside its line.
//!
//! In a label, text after a tab stands on the right ("Close\tCtrl+W"), and "   (now)" or a
//! "✓" on the right marks the current choice. A submenu called "Colour" becomes dots.

use std::time::{Duration, Instant};

use crate::app::{App, MenuCtx, SUB_END, SUB_HEAD, SUB_START, TIMER_ANIM};
use crate::gfx::{IconLook, Rgb};
use crate::input::*;
use crate::layout::Rect;
use crate::projects::{COLORS, SKINS};
use crate::theme::*;

/// Fires when the mouse has rested long enough to open or close a submenu.
pub const TIMER_MENU: usize = 8;

/// The menu comes in with a short glide and goes away a little faster (ms).
const IN_MS: f32 = 200.0;
const OUT_MS: f32 = 110.0;
/// A line lights up and goes dark again.
const LIT_MS: f32 = 160.0;
/// How long the mouse rests on a line before its submenu opens, and how long an open
/// submenu waits while the mouse is on its way to it across other lines.
const REST_MS: u64 = 110;
const PATIENCE_MS: u64 = 260;

/// Sizes at 100% scaling.
const RADIUS: f32 = 14.0;
const PAD: f32 = 6.0;
const HEAD_BOX: f32 = 56.0;
const TILE: f32 = 34.0;
const ROW_H: f32 = 31.0;
const LINE_H: f32 = 11.0;
const NOTE_H: f32 = 26.0;
const QUICK_H: f32 = 54.0;
const QUICK_GAP: f32 = 6.0;
const DOTS_H: f32 = 36.0;
const DOT: f32 = 17.0;
const DOT_STEP: f32 = 26.0;
/// Where a line's words start, from its left edge.
const WORDS_X: f32 = 37.0;
/// The air between the window's edge and a card.
const EDGE: f32 = 8.0;
const MAX_W: f32 = 380.0;

pub const GLASS: (Rgb, Rgb) = (Rgb::hex(0x1E2129), Rgb::hex(0x191C22));
const WHITE: Rgb = Rgb::hex(0xFFFFFF);
const INK: Rgb = Rgb::hex(0xA9B0BE);
const WORDS: Rgb = Rgb::hex(0xDFE3EA);
const QUIET: Rgb = Rgb::hex(0x8D95A3);
const SUB_TEXT: Rgb = Rgb::hex(0xAEB4C0);

/// The picture before a line.
#[derive(Clone, Debug, PartialEq)]
pub enum Ink {
    None,
    /// From Windows' icon font.
    Glyph(char),
    /// Two halves next to each other, or one above the other.
    Split { down: bool },
    /// A project's icon.
    Project(String),
    /// What a tab is doing.
    Tab(u64),
    /// An account's colour.
    Color(usize),
    /// The arrow out of a box, as on a port's button (sharecard.rs).
    Share,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Act {
    pub cmd: u32,
    pub ink: Ink,
    pub label: String,
    /// On the right: the keys that do the same, or what you gain.
    pub hint: String,
    /// This is the current choice.
    pub now: bool,
    /// Cannot be picked at the moment.
    pub off: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Line,
    Note(String),
    Item(Act),
    Quick(Vec<Act>),
    Dots { base: u32, now: usize },
    Sub { ink: Ink, label: String, hint: String, rows: Vec<Row> },
}

impl Row {
    pub fn item(cmd: u32, ink: Ink, label: &str, hint: &str) -> Row {
        Row::Item(Act { cmd, ink, label: label.into(), hint: hint.into(), now: false, off: false })
    }

    fn height(&self) -> f32 {
        match self {
            Row::Line => LINE_H,
            Row::Note(_) => NOTE_H,
            Row::Item(_) | Row::Sub { .. } => ROW_H,
            Row::Quick(_) => QUICK_H + 10.0,
            Row::Dots { .. } => DOTS_H,
        }
    }

    /// How many things next to each other can be picked here (0 = nothing).
    fn cols(&self) -> usize {
        match self {
            Row::Line | Row::Note(_) => 0,
            Row::Item(_) | Row::Sub { .. } => 1,
            Row::Quick(q) => q.len(),
            Row::Dots { .. } => COLORS.len(),
        }
    }

    fn can(&self, col: usize) -> bool {
        match self {
            Row::Item(a) => !a.off,
            Row::Quick(q) => q.get(col).is_some_and(|a| !a.off),
            _ => col < self.cols(),
        }
    }

    /// The id behind column `col`.
    fn cmd(&self, col: usize) -> Option<u32> {
        match self {
            Row::Item(a) => Some(a.cmd),
            Row::Quick(q) => q.get(col).map(|a| a.cmd),
            Row::Dots { base, .. } => Some(base + col as u32),
            _ => None,
        }
    }
}

pub enum Tile {
    Project(String),
    Glyph(char),
}

/// The top of a menu: what it is for.
pub struct Head {
    pub tile: Tile,
    pub title: String,
    pub sub: String,
}

/// Something that can be picked: (row, column).
type Spot = (usize, usize);

struct Card {
    /// The rows to go through to get here: the lines whose submenus are open.
    path: Vec<usize>,
    r: Rect,
    /// The part with the rows (it can scroll), and how high all of them are.
    body: Rect,
    full: f32,
    scroll: f32,
    /// Where everything is, from the top of the rows.
    spots: Vec<(Rect, Spot)>,
    /// How wide the text on the right of each row is.
    hints: Vec<f32>,
    sel: Option<Spot>,
    since: Instant,
    /// It opened upwards.
    up: bool,
}

pub struct Menu {
    ctx: MenuCtx,
    head: Option<Head>,
    rows: Vec<Row>,
    /// The first one is the menu itself, every next one a submenu of the one before.
    cards: Vec<Card>,
    /// Submenus that just closed, and when.
    gone: Vec<(Card, Instant)>,
    closing: Option<Instant>,
    lit: Vec<Lit>,
    /// Pressed, and not let go yet.
    press: Option<(usize, Spot)>,
    /// (card, what the mouse rests on, when that counts).
    wait: Option<(usize, Spot, Instant)>,
    mouse: (f32, f32),
}

/// The highlight of one line, on its way in or out.
struct Lit {
    key: (Vec<usize>, Spot),
    on: bool,
    from: f32,
    since: Instant,
}

fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn part(t: Instant, ms: f32) -> f32 {
    (t.elapsed().as_secs_f32() * 1000.0 / ms).min(1.0)
}

impl Lit {
    fn amount(&self) -> f32 {
        let to = if self.on { 1.0 } else { 0.0 };
        self.from + (to - self.from) * ease(part(self.since, LIT_MS))
    }
}

/// Lines -> rows, submenus inside their line. `ink` gives a line its picture (a submenu is
/// asked for with the id `SUB_START`).
fn tree(lines: Vec<(u32, String)>, ink: &dyn Fn(u32, &str) -> Ink) -> Vec<Row> {
    fn close(open: &mut Vec<(String, Vec<Row>)>, ink: &dyn Fn(u32, &str) -> Ink) {
        let (label, rows) = open.pop().unwrap();
        let now = |a: &&Act| a.now;
        let items = || rows.iter().filter_map(|r| if let Row::Item(a) = r { Some(a) } else { None });
        let row = if label == "Colour" {
            Row::Dots { base: items().next().map_or(0, |a| a.cmd), now: items().position(|a| a.now).unwrap_or(usize::MAX) }
        } else {
            Row::Sub { ink: ink(SUB_START, &label), hint: items().find(now).map(|a| a.label.clone()).unwrap_or_default(), rows: tidy(rows), label }
        };
        open.last_mut().unwrap().1.push(row);
    }
    let mut open: Vec<(String, Vec<Row>)> = vec![Default::default()];
    for (id, text) in lines {
        match id {
            SUB_START => open.push((text, Vec::new())),
            SUB_END if open.len() > 1 => close(&mut open, ink),
            SUB_END => {}
            _ => {
                let row = match id {
                    0 => Row::Line,
                    SUB_HEAD => Row::Note(text),
                    _ => {
                        let (label, hint) = text.split_once('\t').unwrap_or((&text, ""));
                        let (label, now) = label.strip_suffix("   (now)").map_or((label, hint == "✓"), |l| (l, true));
                        let hint = if now { "" } else { hint };
                        Row::Item(Act { cmd: id, ink: ink(id, label), label: label.trim().into(), hint: hint.into(), now, off: false })
                    }
                };
                open.last_mut().unwrap().1.push(row);
            }
        }
    }
    // A submenu left open by mistake is still shown.
    while open.len() > 1 {
        close(&mut open, ink);
    }
    tidy(open.pop().unwrap().1)
}

/// No dividing line at an end, after another one, or right under a heading.
fn tidy(rows: Vec<Row>) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    for r in rows {
        if r == Row::Line && matches!(out.last(), None | Some(Row::Line | Row::Quick(_) | Row::Note(_))) {
            continue;
        }
        out.push(r);
    }
    while matches!(out.last(), Some(Row::Line | Row::Note(_))) {
        out.pop();
    }
    out
}

/// Takes the lines in `quick` (id, short name) out of the list and puts them on top as
/// buttons: at most four, and only when there are at least two.
fn with_quick(mut rows: Vec<Row>, quick: &[(u32, String)]) -> Vec<Row> {
    let at = |rows: &[Row], id: u32| rows.iter().position(|r| matches!(r, Row::Item(a) if a.cmd == id));
    let found: Vec<&(u32, String)> = quick.iter().filter(|q| at(&rows, q.0).is_some()).take(4).collect();
    if found.len() < 2 {
        return rows;
    }
    let mut buttons = Vec::new();
    for (id, name) in found {
        if let Some(Row::Item(a)) = at(&rows, *id).map(|i| rows.remove(i)) {
            buttons.push(Act { label: name.clone(), ..a });
        }
    }
    rows.insert(0, Row::Quick(buttons));
    tidy(rows)
}

fn rows_at<'a>(rows: &'a [Row], path: &[usize]) -> &'a [Row] {
    match path.split_first() {
        Some((i, rest)) => match rows.get(*i) {
            Some(Row::Sub { rows, .. }) => rows_at(rows, rest),
            _ => &[],
        },
        None => rows,
    }
}

/// Is the mouse, coming from `a` and now at `b`, on its way to the card `r`? Then it may
/// cross other lines without closing that card.
fn on_its_way(a: (f32, f32), b: (f32, f32), r: Rect) -> bool {
    let side = if b.0 < r.x { r.x } else if b.0 > r.right() { r.right() } else { return false };
    if (side - b.0).abs() >= (side - a.0).abs() {
        return false;
    }
    // Where the line from a to b meets the near side of the card.
    let y = b.1 + (b.1 - a.1) / (b.0 - a.0) * (side - b.0);
    y >= r.y - 24.0 && y <= r.bottom() + 24.0
}

/// A folder in at most `max` letters. Its end says the most: "…\\work\\client".
pub fn short_path(path: &str, max: usize) -> String {
    if path.chars().count() <= max {
        return path.to_string();
    }
    let mut end = String::new();
    for part in path.rsplit(['\\', '/']) {
        if !end.is_empty() && end.chars().count() + part.chars().count() + 3 > max {
            break;
        }
        end = if end.is_empty() { part.to_string() } else { format!("{part}\\{end}") };
    }
    format!("…\\{end}")
}

/// "Ctrl+Shift+W" for the keys that are down, the way the menus write it.
fn keys_name(vk: u16, ctrl: bool, shift: bool, alt: bool) -> Option<String> {
    let key = match vk {
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        0xBC => ",".into(),
        VK_DOWN => "↓".into(),
        _ => return None,
    };
    let on = |yes: bool, s: &str| if yes { s.to_string() } else { String::new() };
    Some(on(ctrl, "Ctrl+") + &on(shift, "Shift+") + &on(alt, "Alt+") + &key)
}

impl Menu {
    fn rows_of(&self, level: usize) -> &[Row] {
        self.cards.get(level).map_or(&[], |c| rows_at(&self.rows, &c.path))
    }

    /// The card and the thing in it at (x, y).
    fn find(&self, x: f32, y: f32) -> Option<(usize, Option<Spot>)> {
        let l = self.cards.iter().rposition(|c| c.r.contains(x, y))?;
        let c = &self.cards[l];
        let spot = c.spots.iter().find(|(r, _)| c.body.contains(x, y) && r.contains(x, y - c.body.y + c.scroll)).map(|s| s.1);
        Some((l, spot))
    }

    /// The line in card `level` whose submenu is open.
    fn via(&self, level: usize) -> Option<usize> {
        self.cards.get(level + 1).and_then(|c| c.path.last().copied())
    }

    /// Closes the submenus after card `level`.
    fn cut(&mut self, level: usize) {
        while self.cards.len() > level + 1 {
            let c = self.cards.pop().unwrap();
            self.gone.push((c, Instant::now()));
        }
        self.wait = None;
    }

    /// Highlights what is selected now; everything else fades out.
    fn light(&mut self) {
        let want: Vec<(Vec<usize>, Spot)> = self.cards.iter().filter_map(|c| c.sel.map(|s| (c.path.clone(), s))).collect();
        self.lit.retain(|l| l.on || part(l.since, LIT_MS) < 1.0);
        for l in &mut self.lit {
            let on = want.contains(&l.key);
            if on != l.on {
                (l.from, l.on, l.since) = (l.amount(), on, Instant::now());
            }
        }
        for key in want {
            if !self.lit.iter().any(|l| l.key == key) {
                self.lit.push(Lit { key, on: true, from: 0.0, since: Instant::now() });
            }
        }
    }

    fn amount(&self, path: &[usize], spot: Spot) -> f32 {
        self.lit.iter().find(|l| l.key.1 == spot && l.key.0 == path).map_or(0.0, |l| l.amount())
    }

    fn moving(&self) -> bool {
        self.closing.is_some()
            || !self.gone.is_empty()
            || self.cards.iter().any(|c| part(c.since, IN_MS) < 1.0)
            || self.lit.iter().any(|l| part(l.since, LIT_MS) < 1.0)
    }

    /// The next thing up or down from what is selected in the last card.
    fn step(&mut self, by: i32) {
        let level = self.cards.len() - 1;
        let rows = self.rows_of(level);
        let n = rows.len() as i32;
        let (mut i, col) = match self.cards[level].sel {
            Some((r, c)) => (r as i32, c),
            None => (if by > 0 { -1 } else { n }, 0),
        };
        for _ in 0..n {
            i = (i + by).rem_euclid(n);
            let row = &rows[i as usize];
            let cols = row.cols();
            // The same column when the row has it, else the first one that works.
            if let Some(c) = (cols > 0).then(|| col.min(cols - 1)).into_iter().chain(0..cols).find(|c| row.can(*c)) {
                self.pick_out(level, (i as usize, c));
                return;
            }
        }
    }

    /// Sideways inside a row of buttons or dots.
    fn sideways(&mut self, by: i32) -> bool {
        let level = self.cards.len() - 1;
        let Some((r, c)) = self.cards[level].sel else { return false };
        let row = &self.rows_of(level)[r];
        let mut to = c as i32 + by;
        while to >= 0 && (to as usize) < row.cols() {
            if row.can(to as usize) {
                self.pick_out(level, (r, to as usize));
                return true;
            }
            to += by;
        }
        // At the end of the buttons: stay, do not jump into another card.
        row.cols() > 1
    }

    /// Selects `spot` and scrolls it into view.
    fn pick_out(&mut self, level: usize, spot: Spot) {
        let c = &mut self.cards[level];
        c.sel = Some(spot);
        if let Some((r, _)) = c.spots.iter().find(|s| s.1 == spot) {
            let most = (c.full - c.body.h).max(0.0);
            if r.y < c.scroll {
                c.scroll = r.y.min(most);
            } else if r.bottom() > c.scroll + c.body.h {
                c.scroll = (r.bottom() - c.body.h).clamp(0.0, most);
            }
        }
        self.light();
    }

    /// The next line that starts with this letter.
    fn jump(&mut self, letter: char) {
        let level = self.cards.len() - 1;
        let rows = self.rows_of(level);
        let mut all: Vec<(Spot, &str)> = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            match r {
                Row::Item(a) if !a.off => all.push(((i, 0), &a.label)),
                Row::Sub { label, .. } => all.push(((i, 0), label)),
                Row::Quick(q) => all.extend(q.iter().enumerate().filter(|(_, a)| !a.off).map(|(c, a)| ((i, c), a.label.as_str()))),
                _ => {}
            }
        }
        let hits: Vec<Spot> = all.into_iter().filter(|(_, l)| l.to_uppercase().starts_with(letter)).map(|h| h.0).collect();
        let sel = self.cards[level].sel;
        if let Some(s) = hits.iter().find(|h| sel.is_some_and(|s| **h > s)).or(hits.first()) {
            self.pick_out(level, *s);
        }
    }
}

/// The shadow and the glass of a card that floats over the window (menus, the share card).
/// `surface_edge` goes on top at the end.
pub fn surface(g: &crate::gfx::Gfx, r: Rect) {
    let s = g.scale;
    g.shadow(r, RADIUS * s, 14.0 * s, 40.0 * s, 0.62);
    g.shadow(r, RADIUS * s, 3.0 * s, 9.0 * s, 0.34);
    g.blend(r, RADIUS * s, (GLASS.0, 1.0), (GLASS.1, 1.0), 1.0);
}

/// The thin light line around that card, brighter at the top.
pub fn surface_edge(g: &crate::gfx::Gfx, r: Rect) {
    g.lit_edge(r, RADIUS * g.scale, 0.22, 0.075, 1.0, 1.0);
}

impl App {
    /// A menu is open (and not on its way out).
    pub fn menu_open(&self) -> bool {
        self.ui.pop.as_ref().is_some_and(|m| m.closing.is_none())
    }

    /// Shows `lines` as a menu at a point on the screen.
    pub fn open_menu(&mut self, lines: Vec<(u32, String)>, x: i32, y: i32, ctx: MenuCtx) {
        let mut p = windows::Win32::Foundation::POINT { x, y };
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(self.hwnd, &mut p);
        }
        let mut rows = with_quick(tree(lines, &|id, label| self.menu_ink(ctx, id, label)), &self.menu_quick(ctx));
        if let MenuCtx::Pane(id) = ctx {
            // Nothing is selected: nothing to copy.
            let none = self.selection_text(id).is_none();
            for r in &mut rows {
                let acts: &mut [Act] = match r {
                    Row::Item(a) => std::slice::from_mut(a),
                    Row::Quick(q) => q,
                    _ => &mut [],
                };
                acts.iter_mut().filter(|a| a.cmd == 1).for_each(|a| a.off = none);
            }
        }
        let head = self.menu_head(ctx);
        self.show_menu(ctx, head, rows, p.x as f32, p.y as f32);
    }

    /// Shows a menu at a point in the window.
    pub fn show_menu(&mut self, ctx: MenuCtx, head: Option<Head>, rows: Vec<Row>, x: f32, y: f32) {
        self.ui.pop = None;
        self.ui.preview = None;
        if rows.is_empty() {
            return;
        }
        let card = self.lay_card(&rows, head.as_ref(), Vec::new(), |app, w, h| {
            let (cw, ch) = app.client();
            let (edge, top) = (app.s(EDGE), app.bar_h() + app.s(4.0));
            // Down and to the right of the mouse; the other way where there is no room.
            let left = if x + w > cw - edge && x - w > edge { x - w } else { x };
            let y = y.max(top);
            let up = y + h > ch - edge && y - h >= top;
            (left, if up { y - h } else { y }, up)
        });
        self.ui.pop = Some(Menu {
            ctx,
            head,
            rows,
            cards: vec![card],
            gone: Vec::new(),
            closing: None,
            lit: Vec::new(),
            press: None,
            wait: None,
            mouse: self.ui.mouse,
        });
        self.invalidate();
    }

    /// Closes the menu; it fades out.
    pub fn close_menu(&mut self) {
        if let Some(m) = self.ui.pop.as_mut().filter(|m| m.closing.is_none()) {
            m.closing = Some(Instant::now());
            m.press = None;
            m.wait = None;
            self.invalidate();
        }
    }

    /// The window changed its size: the menu's place means nothing any more.
    pub fn drop_menu(&mut self) {
        self.ui.pop = None;
    }

    // ---------------- what the lines look like ----------------

    /// The buttons on top: ids with a short name, the most important first.
    fn menu_quick(&self, ctx: MenuCtx) -> Vec<(u32, String)> {
        let named = |q: &[(u32, &str)]| q.iter().map(|(i, n)| (*i, n.to_string())).collect::<Vec<_>>();
        match ctx {
            MenuCtx::Tab(_) => named(&[(1, "Rename"), (2, "Duplicate"), (3, "Split right"), (4, "Split down")]),
            MenuCtx::Project => named(&[(1, "New chat"), (2, "Terminal"), (3, "Rename"), (6, "Explorer")]),
            MenuCtx::Pane(id) if self.is_file(id) => self.file_quick(),
            MenuCtx::Pane(_) => named(&[(1, "Copy"), (2, "Paste"), (3, "Split right"), (4, "Split down")]),
            MenuCtx::Folder(_) => named(&[(4, "Open file"), (1, "Other folder"), (2, "Explorer"), (3, "Copy path")]),
            MenuCtx::Profiles => named(&[(101, "Open folder"), (103, "Open file"), (102, "Old chats"), (crate::app::SETTINGS, "Settings")]),
            MenuCtx::Link | MenuCtx::Git(_) | MenuCtx::Setting => Vec::new(),
            MenuCtx::Port(_, port) => crate::share::quick(self.share_of(port)),
        }
    }

    fn menu_head(&self, ctx: MenuCtx) -> Option<Head> {
        let tabs = |n: usize| format!("{n} tab{}", if n == 1 { "" } else { "s" });
        match ctx {
            MenuCtx::Tab(id) => {
                let i = self.tab_by_id(id)?;
                let mem = self.tab_mem(i);
                let sub = if mem > 0 { format!("{}, {}", self.tab_says(i), crate::procmon::fmt_bytes(mem)) } else { self.tab_says(i) };
                Some(Head { tile: Tile::Project(self.tabs[i].group.clone()), title: self.tab_title(i), sub })
            }
            MenuCtx::Project => {
                let root = &self.ui.menu_project;
                let n = tabs(self.tabs_in(root).len());
                let sub = self.project_branch(root).map_or(n.clone(), |b| format!("{b}, {n}"));
                Some(Head { tile: Tile::Project(root.clone()), title: self.project_label(root), sub })
            }
            MenuCtx::Folder(id) => {
                let dir = self.pane_folder(id)?;
                let p = std::path::Path::new(&dir);
                let title = p.file_name().map_or(dir.clone(), |n| n.to_string_lossy().into_owned());
                let sub = p.parent().map_or(String::new(), |d| short_path(&d.to_string_lossy(), 40));
                let group = self.tab_of(id).map(|t| self.tabs[t].group.clone()).unwrap_or_default();
                Some(Head { tile: Tile::Project(group), title, sub })
            }
            MenuCtx::Pane(id) => {
                let path = self.file_path(id)?;
                Some(crate::linkmenu::head(&crate::links::Target::File { path, line: None, col: None }))
            }
            MenuCtx::Link => self.ui.menu_link.as_ref().map(crate::linkmenu::head),
            MenuCtx::Port(_, port) => Some(Head { tile: Tile::Glyph('\u{E774}'), title: format!("localhost:{port}"), sub: crate::share::in_short(self.share_of(port)).into() }),
            MenuCtx::Profiles | MenuCtx::Git(_) | MenuCtx::Setting => None,
        }
    }

    /// The picture for a line (`id` = SUB_START: for a submenu with this label).
    fn menu_ink(&self, ctx: MenuCtx, id: u32, label: &str) -> Ink {
        if id == SUB_START {
            return match label {
                "Move to project" => Ink::Glyph('\u{E8DE}'),
                "Split with another tab" => Ink::Split { down: false },
                "Continue with account" | "Default account" => Ink::Glyph('\u{E77B}'),
                "New chat with account" => Ink::Glyph('\u{E8BD}'),
                "Accounts" => Ink::Glyph('\u{E716}'),
                "Chrome profile" => Ink::Glyph('\u{E774}'),
                l if l.starts_with("Ask") => Ink::Glyph('\u{E8BD}'),
                _ => self.accounts.iter().find(|a| a.name == label).map_or(Ink::None, |a| Ink::Color(a.color)),
            };
        }
        if let Some(ink) = self.account_ink(id) {
            return ink;
        }
        let glyph = match ctx {
            MenuCtx::Tab(_) | MenuCtx::Pane(_) if self.menu_tab(ctx, id).is_some() => return Ink::Tab(self.menu_tab(ctx, id).unwrap()),
            MenuCtx::Tab(_) => match id {
                1 => '\u{E8AC}',
                2 => '\u{E8C8}',
                3 | 4 => return Ink::Split { down: id == 4 },
                5 => '\u{E708}',
                6 => '\u{E711}',
                7 => '\u{E711}',
                10 => '\u{E72C}',
                crate::projects::MOVE_BASE => '\u{E7A7}',
                _ => return id.checked_sub(crate::projects::MOVE_BASE + 1).and_then(|k| self.ui.menu_projects.get(k as usize)).map_or(Ink::None, |p| Ink::Project(p.clone())),
            },
            MenuCtx::Project => match id {
                1 => '\u{E8BD}',
                2 => '\u{E756}',
                3 => '\u{E8AC}',
                4 => '\u{E74A}',
                5 => '\u{E74B}',
                6 => '\u{EC50}',
                7 => '\u{E8C8}',
                8 => '\u{E708}',
                9 => '\u{E711}',
                _ => return Ink::None,
            },
            MenuCtx::Pane(p) if id >= 20 || self.is_file(p) => match self.file_glyph(id) {
                Some(g) => g,
                None => return Ink::None,
            },
            MenuCtx::Pane(_) => match id {
                1 => '\u{E8C8}',
                2 => '\u{E77F}',
                3 | 4 => return Ink::Split { down: id == 4 },
                5 => '\u{E721}',
                6 => '\u{E762}',
                7 => '\u{E711}',
                8 => '\u{E8A7}',
                _ => return Ink::None,
            },
            MenuCtx::Folder(_) => match id {
                1 => '\u{E838}',
                2 => '\u{EC50}',
                3 => '\u{E8C8}',
                4 => '\u{E8E5}',
                _ => '\u{E8B7}',
            },
            MenuCtx::Profiles => match id {
                crate::app::SETTINGS => '\u{E713}',
                crate::app::RELOAD => '\u{E72C}',
                crate::app::VIM | crate::app::VIM_KEYS | crate::app::SHORTCUTS => '\u{E765}',
                crate::app::UPDATE => '\u{E896}',
                crate::app::GIT => '\u{E71B}',
                100 => '\u{E896}',
                101 => '\u{E838}',
                102 => '\u{E81C}',
                103 => '\u{E8E5}',
                200..=299 => '\u{E8B7}',
                _ => match self.cfg.profiles.get((id as usize).wrapping_sub(1)) {
                    Some(p) if crate::config::Config::is_claude_command(&p.command) => '\u{E8BD}',
                    Some(_) => '\u{E756}',
                    None => return Ink::None,
                },
            },
            MenuCtx::Link => return Ink::None,
            MenuCtx::Git(_) => match id {
                1004 => '\u{E72C}',
                1005 => '\u{E711}',
                _ => return Ink::None,
            },
            MenuCtx::Setting => return Ink::None,
            MenuCtx::Port(..) => return crate::share::ink(id),
        };
        Ink::Glyph(glyph)
    }

    // ---------------- where things are ----------------

    /// Measures a card and finds its place with `place` (width, height -> left, top, up).
    fn lay_card(&self, rows: &[Row], head: Option<&Head>, path: Vec<usize>, place: impl Fn(&App, f32, f32) -> (f32, f32, bool)) -> Card {
        let g = &self.gfx;
        let s = g.scale;
        let hints: Vec<f32> = rows
            .iter()
            .map(|r| match r {
                Row::Item(Act { hint, .. }) | Row::Sub { hint, .. } if !hint.is_empty() => g.measure(hint, &g.ui_sub).min(180.0 * s) + 1.0,
                _ => 0.0,
            })
            .collect();
        let words = |label: &str, hint: f32, arrow: bool| {
            let hint = if hint > 0.0 { hint + 22.0 * s } else { 0.0 };
            (2.0 * PAD + WORDS_X + 10.0 + if arrow { 22.0 } else { 0.0 }) * s + g.measure(label, &g.ui) + hint
        };
        let mut w = if head.is_some() { 236.0 * s } else { 190.0 * s };
        if let Some(h) = head {
            w = w.max(((TILE + 40.0) * s + g.measure(&h.title, &g.ui_bold).max(g.measure(&h.sub, &g.ui_sub))).min(330.0 * s));
        }
        for (r, hint) in rows.iter().zip(&hints) {
            w = w.max(match r {
                Row::Line => 0.0,
                Row::Note(t) => g.measure(t, &g.ui_sub) + 34.0 * s,
                Row::Item(a) => words(&a.label, *hint, a.now),
                Row::Sub { label, .. } => words(label, *hint, true),
                Row::Quick(q) => {
                    let one = q.iter().map(|a| g.measure(&a.label, &g.ui_sub) + 12.0 * s).fold(64.0 * s, f32::max);
                    one * q.len() as f32 + ((q.len() as f32 - 1.0) * QUICK_GAP + 2.0 * (PAD + 3.0)) * s
                }
                Row::Dots { .. } => (COLORS.len() as f32 * DOT_STEP + 2.0 * PAD + 10.0) * s,
            });
        }
        let (cw, ch) = self.client();
        let edge = EDGE * s;
        let w = w.min(MAX_W * s).min(cw - 2.0 * edge).round();

        let mut spots = Vec::new();
        let mut y = 0.0;
        for (i, r) in rows.iter().enumerate() {
            let h = (r.height() * s).round();
            let left = PAD * s;
            match r {
                Row::Line | Row::Note(_) => {}
                Row::Item(_) | Row::Sub { .. } => spots.push((Rect::new(left, y, w - 2.0 * left, h), (i, 0))),
                Row::Quick(q) => {
                    let (x0, gap) = ((PAD + 3.0) * s, QUICK_GAP * s);
                    let one = (w - 2.0 * x0 - gap * (q.len() as f32 - 1.0)) / q.len() as f32;
                    spots.extend((0..q.len()).map(|c| (Rect::new(x0 + (one + gap) * c as f32, y + 2.0 * s, one, QUICK_H * s), (i, c))));
                }
                Row::Dots { .. } => spots.extend((0..COLORS.len()).map(|c| (Rect::new(left + (5.0 + DOT_STEP * c as f32) * s, y, DOT_STEP * s, h), (i, c)))),
            }
            y += h;
        }
        let full = y;
        let top = if head.is_some() { (HEAD_BOX * s).round() } else { (PAD * s).round() };
        let bottom = (PAD * s).round();
        let highest = self.bar_h() + 4.0 * s;
        let h = (top + full + bottom).min(ch - edge - highest).max(top + bottom + 24.0 * s);
        let (x, y, up) = place(self, w, h);
        let x = x.min(cw - w - edge).max(edge).round();
        let y = y.min(ch - h - edge).max(highest).round();
        for (r, _) in &mut spots {
            r.x += x;
        }
        let r = Rect::new(x, y, w, h);
        Card { path, r, body: Rect::new(x, y + top, w, h - top - bottom), full, scroll: 0.0, spots, hints, sel: None, since: Instant::now(), up }
    }

    /// Opens the submenu of line `row` in card `level`.
    fn open_sub(&mut self, level: usize, row: usize, first: bool) {
        let Some(mut m) = self.ui.pop.take() else { return };
        if m.via(level) != Some(row) {
            m.cut(level);
            let mut path = m.cards[level].path.clone();
            path.push(row);
            let from = m.cards[level].r;
            // Submenus go on in the direction of the one before, not back over it.
            let leftwards = level > 0 && from.x < m.cards[level - 1].r.x;
            let line = m.cards[level].spots.iter().find(|s| s.1 .0 == row).map_or(0.0, |s| s.0.y) + m.cards[level].body.y - m.cards[level].scroll;
            let card = self.lay_card(rows_at(&m.rows, &path), None, path, |app, w, _| {
                let (cw, over) = (app.client().0, app.s(4.0));
                let right = from.right() - over;
                let left = from.x - w + over;
                let (fits_right, fits_left) = (right + w <= cw - app.s(EDGE), left >= app.s(EDGE));
                // Beside its line; on the other side when there is no room.
                (if fits_left && (leftwards || !fits_right) { left } else { right }, line - app.s(PAD), false)
            });
            m.cards.push(card);
        }
        m.cards[level].sel = Some((row, 0));
        m.wait = None;
        if first {
            m.cards.last_mut().unwrap().sel = None;
            m.step(1);
        }
        m.light();
        self.ui.pop = Some(m);
        self.invalidate();
    }

    // ---------------- mouse and keys ----------------

    /// Something was picked: a submenu opens, everything else closes the menu and runs.
    fn menu_run(&mut self, level: usize, spot: Spot, by_key: bool) {
        let Some(m) = self.ui.pop.as_ref() else { return };
        let Some(row) = m.rows_of(level).get(spot.0).filter(|r| r.can(spot.1)) else { return };
        if let Row::Sub { .. } = row {
            return self.open_sub(level, spot.0, by_key);
        }
        let (ctx, Some(cmd)) = (m.ctx, row.cmd(spot.1)) else { return };
        self.close_menu();
        self.menu_command(ctx, cmd);
    }

    fn menu_wait(&mut self, level: usize, spot: Spot, ms: u64) {
        if let Some(m) = &mut self.ui.pop {
            m.wait = Some((level, spot, Instant::now() + Duration::from_millis(ms)));
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), TIMER_MENU, ms as u32 + 10, None);
            }
        }
    }

    /// The mouse has rested on a line: its submenu opens, another one closes.
    pub fn menu_tick(&mut self) {
        let Some(m) = self.ui.pop.as_mut().filter(|m| m.closing.is_none()) else { return };
        let Some((level, spot, due)) = m.wait else { return };
        let left = due.saturating_duration_since(Instant::now()).as_millis() as u64;
        if left > 0 {
            return self.menu_wait(level, spot, left);
        }
        m.wait = None;
        if level >= m.cards.len() {
            return;
        }
        if matches!(m.rows_of(level).get(spot.0), Some(Row::Sub { .. })) {
            return self.open_sub(level, spot.0, false);
        }
        m.cut(level);
        m.cards[level].sel = Some(spot);
        m.light();
        self.invalidate();
    }

    /// The mouse moved. True while a menu is open: nothing under it reacts.
    pub fn menu_hover(&mut self, x: f32, y: f32) -> bool {
        let Some(m) = self.ui.pop.as_mut().filter(|m| m.closing.is_none()) else { return false };
        let was = std::mem::replace(&mut m.mouse, (x, y));
        if was == (x, y) {
            return true; // Windows also sends a move when something opens under the mouse
        }
        let Some((level, spot)) = m.find(x, y) else {
            // Off the menu: the last card lets go of its line.
            m.wait = None;
            m.cards.last_mut().unwrap().sel = None;
            m.light();
            self.invalidate();
            return true;
        };
        let spot = spot.filter(|s| m.rows_of(level)[s.0].can(s.1));
        let sub = |m: &Menu, s: Spot| matches!(m.rows_of(level)[s.0], Row::Sub { .. });
        if let Some(via) = m.via(level) {
            // A submenu of this card is open.
            match spot {
                Some(s) if s.0 == via => {
                    m.wait = None;
                    m.cut(level + 1);
                    m.cards[level + 1].sel = None;
                }
                Some(s) if on_its_way(was, (x, y), m.cards[level + 1].r) => return { self.menu_wait(level, s, PATIENCE_MS); true },
                Some(s) => {
                    m.cut(level);
                    m.cards[level].sel = Some(s);
                    if sub(m, s) {
                        self.menu_wait(level, s, REST_MS);
                    }
                }
                None => {}
            }
        } else if m.cards[level].sel != spot || m.wait.is_some_and(|w| Some(w.1) != spot) {
            m.wait = None;
            m.cards[level].sel = spot;
            if let Some(s) = spot.filter(|s| sub(m, *s)) {
                self.menu_wait(level, s, REST_MS);
            }
        }
        if let Some(m) = &mut self.ui.pop {
            m.light();
        }
        self.invalidate();
        true
    }

    /// A press while a menu is open. False: this press goes on (a right click outside
    /// closes the menu and opens the next one).
    pub fn menu_mouse_down(&mut self, x: f32, y: f32, button: u8) -> bool {
        let Some(m) = self.ui.pop.as_mut().filter(|m| m.closing.is_none()) else { return false };
        match m.find(x, y) {
            Some((level, spot)) => {
                m.press = spot.filter(|s| m.rows_of(level)[s.0].can(s.1)).map(|s| (level, s));
                // A submenu opens at the press already.
                if let Some((level, s)) = m.press.filter(|(l, s)| matches!(m.rows_of(*l)[s.0], Row::Sub { .. })) {
                    m.press = None;
                    self.open_sub(level, s.0, false);
                }
                self.invalidate();
                true
            }
            None => {
                self.close_menu();
                button != 2
            }
        }
    }

    /// Let go on the line where the press was: that is a pick.
    pub fn menu_mouse_up(&mut self, x: f32, y: f32) -> bool {
        let Some(m) = self.ui.pop.as_mut().filter(|m| m.closing.is_none()) else { return false };
        let pressed = m.press.take();
        if let (Some((l, s)), Some((level, Some(spot)))) = (pressed, m.find(x, y)) {
            if (l, s) == (level, spot) {
                self.menu_run(level, spot, false);
            }
        }
        self.invalidate();
        true
    }

    pub fn menu_wheel(&mut self, x: f32, y: f32, delta: i16) -> bool {
        let by = self.s(ROW_H) * -(delta as f32) / 60.0;
        let Some(m) = self.ui.pop.as_mut().filter(|m| m.closing.is_none()) else { return false };
        if let Some((level, _)) = m.find(x, y) {
            let c = &mut m.cards[level];
            let to = (c.scroll + by).clamp(0.0, (c.full - c.body.h).max(0.0));
            if to != c.scroll {
                c.scroll = to;
                m.cut(level);
                // Another line is under the mouse now.
                let spot = m.find(x, y).and_then(|f| f.1).filter(|s| m.rows_of(level)[s.0].can(s.1));
                m.cards[level].sel = spot;
                m.light();
                self.invalidate();
            }
        }
        true
    }

    /// Keys while a menu is open. False: the menu closed and the key does its normal work.
    pub fn menu_key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> bool {
        let Some(m) = self.ui.pop.as_mut().filter(|m| m.closing.is_none()) else { return false };
        let level = m.cards.len() - 1;
        if matches!(vk, VK_SHIFT | VK_CONTROL | VK_MENU) {
            return true;
        }
        if ctrl || alt {
            // The keys written beside a line work, and for what this menu is about: Ctrl+Shift+W
            // must not close another tab than the one you right-clicked.
            let name = keys_name(vk, ctrl, shift, alt);
            let hit = m.rows.iter().enumerate().find_map(|(i, r)| {
                let acts: &[Act] = match r {
                    Row::Item(a) => std::slice::from_ref(a),
                    Row::Quick(q) => q,
                    _ => &[],
                };
                acts.iter().position(|a| !a.off && Some(&a.hint) == name.as_ref()).map(|c| (i, c))
            });
            if let Some(spot) = hit {
                self.menu_run(0, spot, true);
                return true;
            }
            self.close_menu();
            return false;
        }
        match vk {
            VK_ESCAPE if level == 0 => self.close_menu(),
            VK_ESCAPE => m.cut(level - 1),
            VK_DOWN => m.step(1),
            VK_UP => m.step(-1),
            VK_TAB => m.step(if shift { -1 } else { 1 }),
            VK_HOME | VK_END => {
                m.cards[level].sel = None;
                m.step(if vk == VK_HOME { 1 } else { -1 });
            }
            VK_LEFT => {
                if !m.sideways(-1) && level > 0 {
                    m.cut(level - 1);
                }
            }
            VK_RIGHT => {
                let sel = m.cards[level].sel;
                match sel.filter(|s| matches!(m.rows_of(level)[s.0], Row::Sub { .. })) {
                    Some(s) => self.open_sub(level, s.0, true),
                    None => {
                        m.sideways(1);
                    }
                }
            }
            VK_RETURN | VK_SPACE => match m.cards[level].sel {
                Some(s) => self.menu_run(level, s, true),
                None => m.step(1),
            },
            0x41..=0x5A => m.jump(vk as u8 as char),
            0x70..=0x87 => {
                self.close_menu(); // F1 to F24
                return false;
            }
            _ => {}
        }
        if let Some(m) = &mut self.ui.pop {
            m.light();
        }
        self.invalidate();
        true
    }

    // ---------------- drawing ----------------

    pub fn paint_menu(&mut self) {
        let Some(mut m) = self.ui.pop.take() else { return };
        let out = m.closing.map_or(1.0, |t| 1.0 - part(t, OUT_MS));
        if out <= 0.0 {
            return;
        }
        m.gone.retain(|(_, t)| part(*t, OUT_MS) < 1.0);
        for (c, t) in &m.gone {
            self.paint_menu_card(&m, c, (1.0 - part(*t, OUT_MS)) * out, 0.0);
        }
        for c in &m.cards {
            let k = ease(part(c.since, IN_MS));
            // It comes out of the place that was clicked.
            let dy = (1.0 - k) * self.s(8.0) * if c.up { 1.0 } else { -1.0 };
            self.paint_menu_card(&m, c, k * out, if c.path.is_empty() { dy } else { 0.0 });
        }
        if m.moving() {
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), TIMER_ANIM, 15, None);
            }
        }
        self.ui.pop = Some(m);
    }

    fn paint_menu_card(&self, m: &Menu, c: &Card, a: f32, dy: f32) {
        let g = &self.gfx;
        let s = g.scale;
        let r = Rect::new(c.r.x, c.r.y + dy, c.r.w, c.r.h);
        let head = m.head.as_ref().filter(|_| c.path.is_empty());
        let rows = rows_at(&m.rows, &c.path);
        let see_through = a < 1.0;
        if see_through {
            g.begin_ghost(r.inset(-60.0 * s), a);
        }
        surface(g, r);

        // A colour under the mouse is shown at once: the icon and its light take it on.
        let tried = rows.iter().enumerate().find_map(|(i, row)| match row {
            Row::Dots { .. } if head.is_some() => (0..COLORS.len()).map(|k| (k, m.amount(&c.path, (i, k)))).filter(|(_, f)| *f > 0.0).max_by(|x, y| x.1.total_cmp(&y.1)),
            _ => None,
        });
        if let Some(h) = head {
            self.paint_menu_head(h, r, tried);
        }

        let body = Rect::new(c.body.x, c.body.y + dy, c.body.w, c.body.h);
        let scrolls = c.full > c.body.h + 0.5;
        if scrolls {
            let more = |yes: bool| if yes { 20.0 * s } else { 0.0 };
            g.begin_fade(body, more(c.scroll > 0.5), more(c.scroll < c.full - c.body.h - 0.5));
        }
        let top = body.y - c.scroll;
        let mut y = top;
        for (i, row) in rows.iter().enumerate() {
            let h = (row.height() * s).round();
            if y + h >= body.y && y <= body.bottom() {
                let at = Rect::new(r.x + PAD * s, y, r.w - 2.0 * PAD * s, h);
                let lit = |col: usize| m.amount(&c.path, (i, col));
                let down = |col: usize| m.press == Some((c.path.len(), (i, col)));
                match row {
                    Row::Line => g.fill_a(Rect::new(r.x + 15.0 * s, (y + h / 2.0).round(), r.w - 30.0 * s, 1.0), WHITE, 0.08),
                    Row::Note(t) => g.text(t, &g.ui_sub, Rect::new(at.x + 10.0 * s, at.y + 4.0 * s, at.w - 16.0 * s, at.h - 4.0 * s), QUIET),
                    Row::Item(act) => self.paint_menu_row(act, at, c.hints[i], lit(0), down(0), false),
                    Row::Sub { ink, label, hint, .. } => {
                        let act = Act { cmd: 0, ink: ink.clone(), label: label.clone(), hint: hint.clone(), now: false, off: false };
                        self.paint_menu_row(&act, at, c.hints[i], lit(0), false, true)
                    }
                    Row::Quick(q) => {
                        for (col, act) in q.iter().enumerate() {
                            if let Some((b, _)) = c.spots.iter().find(|p| p.1 == (i, col)) {
                                self.paint_menu_button(act, Rect::new(b.x, b.y + top, b.w, b.h), lit(col), down(col));
                            }
                        }
                    }
                    Row::Dots { now, .. } => {
                        for (b, (_, col)) in c.spots.iter().filter(|p| p.1 .0 == i) {
                            let (cx, cy, d) = ((b.x + b.w / 2.0).round(), (b.y + top + b.h / 2.0).round(), DOT * s);
                            let (hi, lo) = SKINS[*col].icon;
                            let dot = Rect::new(cx - d / 2.0, cy - d / 2.0, d, d);
                            g.blend(dot, d / 2.0, (hi, 1.0), (lo.mix(hi, 0.35), 1.0), 1.0);
                            g.lit_edge(dot, d / 2.0, 0.28, 0.08, 1.0, 1.0);
                            let ring = if now == col { 0.78 } else { 0.40 * lit(*col) };
                            if ring > 0.0 {
                                g.ring(cx, cy, d / 2.0 + 2.8 * s, 1.5 * s, WHITE, ring);
                            }
                        }
                    }
                }
            }
            y += h;
        }
        if scrolls {
            g.end_fade();
        }
        surface_edge(g, r);
        if see_through {
            g.end_fade();
        }
    }

    /// What the menu is for: icon, name, state. `tried`: the colour under the mouse, and how much.
    fn paint_menu_head(&self, h: &Head, r: Rect, tried: Option<(usize, f32)>) {
        let g = &self.gfx;
        let s = g.scale;
        let ts = (TILE * s).round();
        let tile = Rect::new((r.x + 14.0 * s).round(), (r.y + 11.0 * s).round(), ts, ts);
        let shine = |c: Rgb, a: f32| g.glow(r, RADIUS * s, (tile.cx(), tile.cy()), (230.0 * s, 130.0 * s), c, a);
        let keep = 1.0 - tried.map_or(0.0, |t| t.1);
        match &h.tile {
            Tile::Project(root) => {
                shine(self.project_skin(root).light, 0.32 * keep);
                self.paint_menu_tile(root, tile, &g.ui_title, None, 1.0);
                if let Some((k, f)) = tried {
                    shine(SKINS[k].light, 0.32 * f);
                    self.paint_menu_tile(root, tile, &g.ui_title, Some(k), f);
                }
            }
            Tile::Glyph(c) => {
                shine(LINK_HOVER, 0.13);
                g.round(tile, 10.0 * s, LINK_HOVER, 0.13);
                g.lit_edge(tile, 10.0 * s, 0.18, 0.05, 1.0, 1.0);
                g.text(&c.to_string(), &g.icons_big, tile, Rgb::hex(0x9CCBFF));
            }
        }
        let x = tile.right() + 12.0 * s;
        let w = r.right() - x - 14.0 * s;
        g.text(&h.title, &g.ui_bold, Rect::new(x, r.y + 10.0 * s, w, 19.0 * s), HEAD_TEXT);
        // While you try a colour, its name stands here (not everybody sees it).
        let sub = Rect::new(x, r.y + 28.5 * s, w, 17.0 * s);
        g.text_a(&h.sub, &g.ui_sub, sub, SUB_TEXT, keep);
        if let Some((k, f)) = tried {
            g.text_a(COLORS[k].0, &g.ui_sub, sub, SUB_TEXT, f);
        }
    }

    /// A project's icon, in its own colour or in colour `k`.
    fn paint_menu_tile(&self, root: &str, r: Rect, fmt: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat, k: Option<usize>, a: f32) {
        let plate = k.map_or(self.project_skin(root).icon, |k| SKINS[k].icon);
        self.gfx.app_icon(&self.project_letter(root), IconLook { plate, letter: WHITE }, fmt, r.w, r, a);
    }

    /// The soft plate behind what is selected.
    fn paint_menu_lit(&self, r: Rect, rad: f32, f: f32, down: bool) {
        if f > 0.0 {
            let g = &self.gfx;
            let more = if down { 0.035 } else { 0.0 };
            g.blend(r, rad, (WHITE, 0.09 + more), (WHITE, 0.06 + more), f);
            g.lit_edge(r, rad, 0.13, 0.06, 1.0, f);
        }
    }

    fn paint_menu_row(&self, act: &Act, r: Rect, hint: f32, f: f32, down: bool, arrow: bool) {
        let g = &self.gfx;
        let s = g.scale;
        self.paint_menu_lit(r, 8.0 * s, f, down);
        let dim = if act.off { 0.40 } else { 1.0 };
        self.paint_menu_ink(&act.ink, r.x + 17.0 * s, r.cy(), INK.mix(WHITE, f), false, dim);
        let mut right = r.right() - 10.0 * s;
        if arrow || act.now {
            let (c, k) = if arrow { ("\u{E76C}", &g.icons_small) } else { ("\u{E73E}", &g.icons_small) };
            g.text_a(c, k, Rect::new(right - 11.0 * s, r.y, 12.0 * s, r.h), if act.now { WORDS } else { QUIET.mix(WHITE, 0.6 * f) }, dim);
            right -= 20.0 * s;
        }
        let x = if act.ink == Ink::None { r.x + 10.0 * s } else { r.x + WORDS_X * s };
        if hint > 0.0 {
            g.text_a(&act.hint, &g.ui_sub, Rect::new(right - hint, r.y, hint, r.h), QUIET.mix(WHITE, 0.5 * f), dim);
            right -= hint + 14.0 * s;
        }
        g.text_a(&act.label, &g.ui, Rect::new(x, r.y - 0.5 * s, right - x, r.h), WORDS.mix(WHITE, f), dim);
    }

    fn paint_menu_button(&self, act: &Act, r: Rect, f: f32, down: bool) {
        let g = &self.gfx;
        let s = g.scale;
        let rad = 10.0 * s;
        let dim = if act.off { 0.40 } else { 1.0 };
        g.round(r, rad, WHITE, 0.04 * dim);
        g.lit_edge(r, rad, 0.11, 0.05, 1.0, dim);
        self.paint_menu_lit(r, rad, f, down);
        self.paint_menu_ink(&act.ink, r.cx(), r.y + 19.0 * s, Rgb::hex(0xDDE2EA).mix(WHITE, f), true, dim);
        g.text_a(&act.label, &g.ui_sub_center, Rect::new(r.x + 2.0 * s, r.y + 31.0 * s, r.w - 4.0 * s, 16.0 * s), Rgb::hex(0xC9CED8).mix(WHITE, f), dim);
    }

    fn paint_menu_ink(&self, ink: &Ink, cx: f32, cy: f32, c: Rgb, big: bool, a: f32) {
        let g = &self.gfx;
        let s = g.scale;
        match ink {
            Ink::None => {}
            Ink::Glyph(i) => {
                let h = 11.0 * s;
                g.text_a(&i.to_string(), if big { &g.icons_big } else { &g.icons }, Rect::new(cx - h, cy - h, 2.0 * h, 2.0 * h), c, a);
            }
            Ink::Split { down } => {
                let k = if big { 1.0 } else { 0.92 } * s;
                let (x, y) = (cx.round(), cy.round());
                let (w, h) = ((6.5 * k).round() + 0.5, (5.5 * k).round() + 0.5);
                let c = GLASS.0.mix(c, a);
                g.outline(Rect::new(x - w, y - h, 2.0 * w, 2.0 * h), 2.4 * k, c, 1.15 * s);
                if *down {
                    g.line(x - w, y, x + w, y, 1.15 * s, c);
                } else {
                    g.line(x, y - h, x, y + h, 1.15 * s, c);
                }
            }
            Ink::Project(root) => {
                let t = (18.0 * s).round();
                self.paint_menu_tile(root, Rect::new((cx - t / 2.0).round(), (cy - t / 2.0).round(), t, t), &g.ui_small_center, None, a);
            }
            Ink::Tab(id) => {
                if let Some(i) = self.tab_by_id(*id) {
                    self.paint_mark(self.tab_mark(i), cx, cy, a);
                }
            }
            Ink::Share => {
                let h = if big { 9.0 } else { 8.0 } * s;
                crate::sharecard::icon(g, crate::sharecard::I_SHARE, false, Rect::new(cx - h, cy - h, 2.0 * h, 2.0 * h), GLASS.0.mix(c, a));
            }
            Ink::Color(k) => g.disc(cx, cy, 4.0 * s, SKINS[k % COLORS.len()].icon.0, a),
        }
    }

    // ---------------- tests ----------------

    /// The lines of the open link menu: (id, label, keys).
    pub fn link_lines(&self) -> Vec<(u32, String, String)> {
        let Some(m) = self.ui.pop.as_ref().filter(|m| m.closing.is_none() && matches!(m.ctx, MenuCtx::Link)) else { return Vec::new() };
        m.rows.iter().filter_map(|r| if let Row::Item(a) = r { Some((a.cmd, a.label.clone(), a.hint.clone())) } else { None }).collect()
    }

    /// {"cmd":"menu"}: what is open, where, and what is selected (window tests).
    pub fn menu_state(&self) -> serde_json::Value {
        use serde_json::json;
        let rect = |r: Rect| json!([r.x, r.y, r.w, r.h]);
        let arrow = rect(self.ui.menu);
        let Some(m) = self.ui.pop.as_ref().filter(|m| m.closing.is_none()) else { return json!({"ok": true, "open": false, "arrow": arrow}) };
        let cards: Vec<_> = (0..m.cards.len())
            .map(|l| {
                let c = &m.cards[l];
                let rows = m.rows_of(l);
                let items: Vec<_> = c
                    .spots
                    .iter()
                    .map(|(r, s)| {
                        let (kind, label, hint) = match &rows[s.0] {
                            Row::Item(a) => ("item", a.label.as_str(), a.hint.as_str()),
                            Row::Quick(q) => ("button", q[s.1].label.as_str(), q[s.1].hint.as_str()),
                            Row::Sub { label, hint, .. } => ("sub", label.as_str(), hint.as_str()),
                            _ => ("dot", COLORS[s.1].0, ""),
                        };
                        let now = matches!(&rows[s.0], Row::Item(a) if a.now) || matches!(&rows[s.0], Row::Dots { now, .. } if *now == s.1);
                        json!({"kind": kind, "label": label, "hint": hint, "now": now, "off": !rows[s.0].can(s.1), "sel": c.sel == Some(*s),
                            "at": [r.cx(), r.cy() + c.body.y - c.scroll]})
                    })
                    .collect();
                json!({"rect": rect(c.r), "body": rect(c.body), "full": c.full, "scroll": c.scroll, "items": items})
            })
            .collect();
        json!({"ok": true, "open": true, "arrow": arrow, "head": m.head.as_ref().map(|h| [h.title.clone(), h.sub.clone()]), "cards": cards, "moving": m.moving()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(l: &[(u32, &str)]) -> Vec<(u32, String)> {
        l.iter().map(|(i, t)| (*i, t.to_string())).collect()
    }

    fn plain(l: &[(u32, &str)]) -> Vec<Row> {
        tree(lines(l), &|_, _| Ink::None)
    }

    fn names(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|r| match r {
                Row::Line => "-".into(),
                Row::Note(t) => format!("# {t}"),
                Row::Item(a) => a.label.clone(),
                Row::Quick(q) => q.iter().map(|a| a.label.as_str()).collect::<Vec<_>>().join("|"),
                Row::Dots { now, .. } => format!("dots {now}"),
                Row::Sub { label, rows, .. } => format!("{label} > {}", names(rows).join(", ")),
            })
            .collect()
    }

    #[test]
    fn submenus_are_nested() {
        let rows = plain(&[(1, "Rename"), (SUB_START, "Split with another tab"), (SUB_HEAD, "On the right"), (1001, "Claude"), (0, ""), (SUB_HEAD, "Below"), (2001, "Claude"), (SUB_END, ""), (0, ""), (6, "Close\tCtrl+Shift+W")]);
        assert_eq!(names(&rows), ["Rename", "Split with another tab > # On the right, Claude, -, # Below, Claude", "-", "Close"]);
        let Row::Item(a) = &rows[3] else { panic!() };
        assert_eq!((a.cmd, a.hint.as_str()), (6, "Ctrl+Shift+W"));
        // Two deep, and one left open by mistake.
        assert_eq!(names(&plain(&[(SUB_START, "Accounts"), (SUB_START, "Work"), (7, "New chat"), (SUB_END, ""), (SUB_START, "Main"), (8, "Rename")])), ["Accounts > Work > New chat, Main > Rename"]);
    }

    #[test]
    fn the_current_choice_and_colours() {
        let rows = plain(&[(SUB_START, "Default account"), (1, "Main   (now)"), (2, "Work"), (SUB_END, ""), (SUB_START, "Colour"), (50, "Blue"), (51, "Pink   (now)"), (SUB_END, ""), (3, "None\t✓")]);
        let Row::Sub { hint, rows: sub, .. } = &rows[0] else { panic!() };
        assert_eq!(hint, "Main");
        assert!(matches!(&sub[0], Row::Item(a) if a.now && a.label == "Main" && a.hint.is_empty()));
        assert_eq!(rows[1], Row::Dots { base: 50, now: 1 });
        assert_eq!(rows[1].cmd(1), Some(51));
        assert!(matches!(&rows[2], Row::Item(a) if a.now && a.hint.is_empty()));
    }

    #[test]
    fn buttons_come_out_of_the_list() {
        let menu = [(1, "Rename tab\tCtrl+Shift+R"), (2, "Duplicate tab"), (3, "Split right"), (0, ""), (5, "Sleep"), (0, ""), (6, "Close")];
        let quick = lines(&[(1, "Rename"), (2, "Duplicate"), (3, "Split right"), (4, "Split down")]);
        let rows = with_quick(plain(&menu), &quick);
        assert_eq!(names(&rows), ["Rename|Duplicate|Split right", "Sleep", "-", "Close"]);
        assert!(matches!(&rows[0], Row::Quick(q) if q[0].hint == "Ctrl+Shift+R"), "its keys still work");
        // One button alone stays a line, and there are never more than four.
        assert_eq!(names(&with_quick(plain(&[(1, "Copy"), (9, "Other")]), &quick)), ["Copy", "Other"]);
        let many = lines(&[(1, "a"), (2, "b"), (3, "c"), (5, "d"), (6, "e")]);
        assert_eq!(names(&with_quick(plain(&menu), &many)), ["a|b|c|d", "Close"]);
    }

    #[test]
    fn no_stray_dividing_lines() {
        assert_eq!(names(&plain(&[(0, ""), (1, "a"), (0, ""), (0, ""), (2, "b"), (0, "")])), ["a", "-", "b"]);
        assert!(plain(&[(0, ""), (SUB_HEAD, "Nothing here")]).is_empty());
    }

    #[test]
    fn the_way_to_a_submenu() {
        let r = Rect::new(300.0, 100.0, 200.0, 150.0);
        assert!(on_its_way((200.0, 120.0), (210.0, 125.0), r), "down and to the right, at the card");
        assert!(!on_its_way((200.0, 120.0), (201.0, 140.0), r), "almost straight down: another line is meant");
        assert!(!on_its_way((200.0, 120.0), (190.0, 122.0), r), "away from it");
        // A card on the left side.
        assert!(on_its_way((600.0, 120.0), (590.0, 125.0), r));
        assert!(!on_its_way((600.0, 120.0), (600.0, 140.0), r));
    }

    #[test]
    fn a_long_path_keeps_its_end() {
        assert_eq!(short_path(r"A:\Projects", 28), r"A:\Projects");
        assert_eq!(short_path(r"C:\Users\someone\AppData\Local\Temp\work\client", 28), r"…\Local\Temp\work\client");
        assert_eq!(short_path(r"C:\a-very-long-name-of-a-folder-in-one-piece", 20), r"…\a-very-long-name-of-a-folder-in-one-piece", "one name is never cut here");
    }

    #[test]
    fn names_of_keys() {
        assert_eq!(keys_name(0x57, true, true, false).as_deref(), Some("Ctrl+Shift+W"));
        assert_eq!(keys_name(0xBC, true, false, false).as_deref(), Some("Ctrl+,"));
        assert_eq!(keys_name(0x5A, false, false, true).as_deref(), Some("Alt+Z"));
        assert_eq!(keys_name(VK_DOWN, false, false, true).as_deref(), Some("Alt+↓"));
        assert_eq!(keys_name(VK_RETURN, true, false, false), None);
    }
}
