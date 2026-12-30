//! The project sidebar: every tab, grouped by project (projects.rs decides the groups).
//!
//! - Each project is a card, washed with its colour at the top; the one you are in is
//!   brighter. Its header says the git branch and how many tabs it has (folded: whether one
//!   needs you). Click folds it, drag moves it, right-click has its menu, + starts a new
//!   Claude chat in that folder.
//! - A tab's row shows its status dot and its name; "needs you" when it waits for you, and
//!   its RAM only when that is high.
//! - While it is open, the strip at the top shows only the current project's tabs.
//! - "2 need you" at the top jumps to the next chat that waits for you (Ctrl+Shift+A).
//! - Ctrl+Shift+B, or the button at the top left, opens and closes it. Drag its right edge
//!   to resize. In a narrow window it hides by itself.
//!
//! Motion: rows glide to their new place and the whole panel slides. The terminals get
//! their new size once, not on every frame. Nothing is drawn while it is still.

use std::time::Instant;

use windows::Win32::UI::Input::KeyboardAndMouse::{GetDoubleClickTime, SetCapture};

use crate::app::{Alert, App, Drag, Rename};
use crate::gfx::{IconLook, Rgb};
use crate::layout::Rect;
use crate::procmon::fmt_bytes;
use crate::theme::*;

const WIDTH: f32 = 296.0;
const MIN_W: f32 = 248.0;
const MAX_W: f32 = 440.0;
/// A window narrower than this has no room for the sidebar.
const MIN_WINDOW: f32 = 680.0;
/// The glass panel: air around it, its corners, and its own first and last line.
const AIR: f32 = 8.0;
const PANEL_R: f32 = 18.0;
const PANEL_HEAD: f32 = 50.0;
const PANEL_FOOT: f32 = 46.0;
/// From the panel's edge to a card's.
const INSET: f32 = 10.0;
/// Sizes in a card: (while you are in another project, in the project you are in).
type Pair = (f32, f32);
const HEAD_H: Pair = (44.0, 58.0);
const ROW_H: Pair = (30.0, 48.0);
const TILE: Pair = (28.0, 38.0);
/// Icons are centred on `MARK_X`, names start at `NAME_X`.
const MARK_X: Pair = (26.0, 31.0);
const NAME_X: Pair = (51.0, 62.0);
/// Between two cards, and under the last row inside one.
const GAP: f32 = 8.0;
const CARD_PAD: f32 = 5.0;
const CARD_R: f32 = 14.0;
const PANEL_BG: (Rgb, Rgb) = (Rgb::hex(0x181B21), Rgb::hex(0x13151A));
const WHITE: Rgb = Rgb::hex(0xFFFFFF);
/// Quiet words on the panel itself.
const PANEL_DIM: Rgb = Rgb::hex(0xA5ACBA);
/// What asks for you: a soft red, and the words on it. (Status colours are as strong as the
/// projects' own, not stronger.)
const ASK: Rgb = Rgb::hex(0xD36C66);
const ASK_TEXT: Rgb = Rgb::hex(0xF9C1BC);
const ASK_LINE: Rgb = Rgb::hex(0xF0A9A2);
const BUSY: Rgb = Rgb::hex(0xDBB87E);
const DONE: Rgb = Rgb::hex(0x72AE87);
/// The list fades out over this height where there is more of it.
const FADE_H: f32 = 22.0;
const SLIDE_MS: f32 = 260.0;
const GLIDE_MS: f32 = 280.0;

fn at(p: Pair, b: f32) -> f32 {
    p.0 + (p.1 - p.0) * b
}

/// How visible a card's second lines are while it grows: they come when there is room.
fn late(b: f32) -> f32 {
    ((b - 0.55) / 0.45).clamp(0.0, 1.0)
}

/// What a tab is doing, as its small icon says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Working,
    Asking,
    /// It finished, and you have not looked yet.
    Done,
    Idle,
    Asleep,
    /// A Claude that has not said anything yet.
    New,
    Terminal,
    File,
    Git,
}

/// "2m", "3h", "4d"; nothing in the first minute.
fn short_age(secs: u64) -> String {
    match secs / 60 {
        0 => String::new(),
        m @ 1..=59 => format!("{m}m"),
        m @ 60..=1439 => format!("{}h", m / 60),
        m => format!("{}d", m / 1440),
    }
}

/// "2 min", "1 hour", "3 days"; nothing in the first minute.
pub fn long_age(secs: u64) -> String {
    let many = |n: u64, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    match secs / 60 {
        0 => String::new(),
        m @ 1..=59 => format!("{m} min"),
        m @ 60..=1439 => many(m / 60, "hour"),
        m => many(m / 1440, "day"),
    }
}

#[derive(Clone, Debug)]
pub enum Item {
    Project(String),
    Tab(u64),
}

#[derive(Clone, Debug)]
pub struct Row {
    pub id: u64,
    pub item: Item,
    /// Where it is on screen (its place, not where a glide has it now).
    pub rect: Rect,
    /// A tab's ×, or a project's +.
    pub button: Rect,
}

/// A project's card: its header and its rows.
#[derive(Clone, Debug)]
pub struct ProjectCard {
    /// Its header's row id; the glide list knows the card's bottom as `id ^ BOTTOM`.
    id: u64,
    root: String,
    rect: Rect,
}
const BOTTOM: u64 = 1 << 62;

/// What the background thread found out about the projects.
pub struct ProjectNews {
    /// The git branch of each open project.
    branches: Vec<(String, String)>,
    /// Folder -> project, for the folders asked about.
    roots: Vec<(String, String)>,
    /// The last commit of the project asked about: its folder, short id and time.
    commit: Option<(String, String, i64)>,
}
/// The question: the open projects, folders to look up again, and the project whose last
/// commit is on screen (limits.rs).
type Ask = (Vec<String>, Vec<String>, Option<String>);

/// Reads tiny files of git's, away from the window: a folder on a network drive that went
/// away can take many seconds to say so.
fn look(rx: std::sync::mpsc::Receiver<Ask>, tx: std::sync::mpsc::Sender<crate::pane::AppEvent>) {
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let mut commit = Commit::default();
    for (projects, dirs, wanted) in rx {
        let branches = projects.into_iter().filter_map(|p| branch_of(&p).map(|b| (p, b))).collect();
        let roots = dirs.into_iter().map(|d| (d.clone(), crate::projects::find_root(&d, &home))).collect();
        if tx.send(crate::pane::AppEvent::Projects(ProjectNews { branches, roots, commit: wanted.and_then(|p| commit.of(p)) })).is_err() {
            return;
        }
        crate::pane::wake();
    }
}

/// A row that just went away because its project was folded: it fades out in its card.
#[derive(Clone, Debug)]
struct Leaving {
    head: u64,
    tab: u64,
    /// Its place under the card's top.
    dy: f32,
    h: f32,
}

pub struct Side {
    pub open: bool,
    /// Width before DPI scaling.
    pub width: f32,
    pub rows: Vec<Row>,
    pub cards: Vec<ProjectCard>,
    /// The git branch each open project is on (see `look_at_projects`).
    branches: Vec<(String, String)>,
    /// The background thread that looks, and whether it still owes an answer.
    looker: Option<std::sync::mpsc::Sender<Ask>>,
    looking: bool,
    /// Rows fading out during a glide.
    leaving: Vec<Leaving>,
    pub toggle: Rect,
    /// "2 need you" (width 0 = nobody does).
    pub pill: Rect,
    pub foot: Rect,
    /// Where the cards are, between the panel's first and last line.
    list: Rect,
    /// The project whose card is big: the one you are in (while the button is still down on
    /// a row, the one before, so nothing moves away under the mouse).
    big: String,
    /// Cards are growing or shrinking since then, from these sizes (card id, 0 to 1).
    grow: Option<(Instant, Vec<(u64, f32)>)>,
    /// Keep this row (id, y on screen) where it is at the next layout, if the list can scroll.
    anchor: Option<(u64, f32)>,
    /// The mouse took the edge this far from it.
    grab: f32,
    /// The ages of the tabs, as they are on screen.
    ages: String,
    scroll: f32,
    max_scroll: f32,
    /// Scroll the active tab's row into view at the next layout.
    pub reveal: bool,
    /// The panel is sliding in or out since then.
    slide: Option<Instant>,
    /// Rows are gliding since then, from these places (row id, y without scrolling).
    glide: Option<(Instant, Vec<(u64, f32)>)>,
}

impl Default for Side {
    fn default() -> Self {
        Side {
            open: true,
            width: WIDTH,
            rows: Vec::new(),
            cards: Vec::new(),
            branches: Vec::new(),
            looker: None,
            looking: false,
            leaving: Vec::new(),
            toggle: Rect::default(),
            pill: Rect::default(),
            foot: Rect::default(),
            list: Rect::default(),
            big: String::new(),
            grow: None,
            anchor: None,
            grab: 0.0,
            ages: String::new(),
            scroll: 0.0,
            max_scroll: 0.0,
            reveal: false,
            slide: None,
            glide: None,
        }
    }
}

/// 0 at the start, 1 when done; fast first, then slow.
pub fn progress(since: Instant, ms: f32) -> f32 {
    1.0 - (1.0 - (since.elapsed().as_secs_f32() * 1000.0 / ms).min(1.0)).powi(3)
}

impl Side {
    fn slide_p(&self) -> f32 {
        self.slide.map_or(1.0, |t| progress(t, SLIDE_MS))
    }

    /// How far the list is scrolled down.
    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    pub fn moving(&self) -> bool {
        let going = |t: Option<Instant>| t.is_some_and(|t| progress(t, GLIDE_MS) < 1.0);
        self.slide_p() < 1.0 || going(self.glide.as_ref().map(|g| g.0)) || going(self.grow.as_ref().map(|g| g.0))
    }

    /// How much of the big card's look the card of `root` has now: 0 (calm) to 1 (big).
    fn bigness(&self, root: &str) -> f32 {
        let to = if crate::projects::same(root, &self.big) { 1.0 } else { 0.0 };
        let Some((t, from)) = &self.grow else { return to };
        let id = head_id(root);
        let f = from.iter().find(|(i, _)| *i == id).map_or(to, |f| f.1);
        f + (to - f) * progress(*t, GLIDE_MS)
    }

    /// Where row `id` (whose place is `y`) is drawn now, and how visible it is (new rows
    /// fade in).
    fn drawn(&self, id: u64, y: f32) -> (f32, f32) {
        let Some((t, old)) = &self.glide else { return (y, 1.0) };
        let p = progress(*t, GLIDE_MS);
        match old.iter().find(|(i, _)| *i == id) {
            Some((_, from)) => (y + (from - y) * (1.0 - p), 1.0),
            None => (y, p),
        }
    }
}

/// A row id (also its hover key) for a project header. Tab rows use `TAB_ROW | tab id`.
fn head_id(root: &str) -> u64 {
    let h = root.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b.to_ascii_lowercase() as u64).wrapping_mul(0x100000001b3));
    h | 1 << 63
}
const TAB_ROW: u64 = 6 << 40;
const KEY_TOGGLE: u64 = 8 << 40;
const KEY_PILL: u64 = 9 << 40;
const KEY_FOOT: u64 = 10 << 40;

impl App {
    fn side_px(&self) -> f32 {
        self.s(self.side.width.clamp(MIN_W, MAX_W))
    }

    /// How much of the window's left side the sidebar takes (0 = closed, or no room).
    pub fn side_w(&self) -> f32 {
        if self.side.open && self.client().0 >= self.s(MIN_WINDOW) { self.side_px() } else { 0.0 }
    }

    pub fn toggle_side(&mut self) {
        if self.client().0 < self.s(MIN_WINDOW) {
            self.show_toast("The window is too narrow for the sidebar. Make it wider first.".into());
            return;
        }
        // The strip's tabs glide to their new places too.
        let old_x: Vec<(u64, f32)> = (0..self.tabs.len()).filter_map(|i| Some((self.tabs[i].id, self.tab_draw_rect(i)?.x))).collect();
        self.ui.tab_slide = Some(crate::app::TabSlide { start: Instant::now(), old_x, gone: Rect::default(), plus_x: self.ui.plus.x });
        self.side.open = !self.side.open;
        self.side.slide = Some(Instant::now());
        self.side.glide = None;
        self.relayout();
        self.invalidate();
    }

    /// Places the header button, the rows and the footer. Called with every strip layout.
    pub fn layout_side(&mut self) {
        let (cw, ch) = self.client();
        let bs = self.s(28.0);
        let shown = self.side_w() > 0.0;
        // Over the cards' icons; with the sidebar closed, in line with the tabs.
        self.side.toggle = if shown {
            Rect::new(self.s(AIR + INSET + MARK_X.0 - 14.0).round(), self.s(AIR + PANEL_HEAD / 2.0 - 14.0).round(), bs, bs)
        } else {
            Rect::new(self.s(16.0).round(), self.s(6.0).round(), bs, bs)
        };
        let here = self.tabs.get(self.active).map(|t| t.group.clone()).unwrap_or_default();
        if !shown && self.side.slide_p() >= 1.0 {
            self.side.rows.clear();
            self.side.cards.clear();
            self.side.pill = Rect::default();
            self.side.foot = Rect::default();
            self.side.list = Rect::default();
            self.limits.rect = Rect::default();
            self.ui.update.row = Rect::default();
            self.side.big = here;
            self.side.grow = None;
            return;
        }
        let w = self.side_px().min(cw);
        let asking = self.asking_count();
        self.side.pill = if asking == 0 {
            Rect::default()
        } else {
            let pw = self.gfx.measure(&pill_label(asking), &self.gfx.ui_sub_bold) + self.s(20.0);
            let ph = self.s(22.0);
            Rect::new((w - pw - self.s(AIR + INSET)).round(), (self.side.toggle.cy() - ph / 2.0).round(), pw.round(), ph)
        };
        let top = self.side_top();
        let end = (ch - self.s(AIR + PANEL_FOOT)).round();
        let foot = end;
        let end = self.layout_limits(end, top, self.s(AIR), w - 2.0 * self.s(AIR));
        self.side.foot = Rect::new(self.s(AIR + INSET), foot + self.s(5.0), w - 2.0 * self.s(AIR + INSET), self.s(PANEL_FOOT - 10.0));
        let end = self.layout_update(end, top, self.s(AIR + INSET), w - 2.0 * self.s(AIR + INSET));
        self.side.list = Rect::new(0.0, top, w, (end - top).max(0.0));

        // Another project is open now: its card grows, the one before gets calm again.
        if !crate::projects::same(&here, &self.side.big) && !matches!(self.ui.drag, Drag::SideTab { .. }) {
            let from = self.side.cards.iter().map(|c| (c.id, self.side.bigness(&c.root))).collect::<Vec<_>>();
            self.side.grow = (!from.is_empty()).then(|| (Instant::now(), from));
            self.side.big = here;
        }

        // The rows, from 0 down, without scrolling.
        let (gap, inset, pad) = (self.s(GAP), self.s(AIR + INSET), self.s(CARD_PAD));
        let mut rows: Vec<Row> = Vec::with_capacity(self.tabs.len() * 2);
        let mut cards: Vec<ProjectCard> = Vec::new();
        let mut y = 0.0;
        for (k, root) in self.open_projects().into_iter().enumerate() {
            if k > 0 {
                y += gap;
            }
            let b = if crate::projects::same(&root, &self.side.big) { 1.0 } else { 0.0 };
            let (hh, rh) = (self.s(at(HEAD_H, b)), self.s(at(ROW_H, b)));
            let bw = self.s(24.0);
            let r = Rect::new(inset, y, w - 2.0 * inset, hh);
            // A tab's × is at the end; a project's + stands before its fold arrow.
            let button = |r: Rect, from_end: f32| Rect::new(r.right() - bw - self.s(from_end), (r.cy() - bw / 2.0).round(), bw, bw);
            rows.push(Row { id: head_id(&root), rect: r, button: button(r, 34.0), item: Item::Project(root.clone()) });
            y += hh;
            if !self.project(&root).is_some_and(|p| p.collapsed) {
                for i in self.tabs_in(&root) {
                    let r = Rect::new(inset, y, w - 2.0 * inset, rh);
                    let id = self.tabs[i].id;
                    rows.push(Row { id: TAB_ROW | id, rect: r, button: button(r, 9.0), item: Item::Tab(id) });
                    y += rh;
                }
                y += pad;
            }
            cards.push(ProjectCard { id: head_id(&root), root, rect: Rect::new(r.x, r.y, r.w, y - r.y) });
        }
        let content = y + self.s(8.0);

        // Something moved, came or went: glide from where each row is drawn now.
        let before = self.side.scroll;
        let bottoms = |cards: &[ProjectCard]| cards.iter().map(|c| (c.id ^ BOTTOM, c.rect.bottom())).collect::<Vec<_>>();
        let mut was: Vec<(u64, f32)> = self.side.rows.iter().map(|r| (r.id, r.rect.y)).chain(bottoms(&self.side.cards)).collect();
        was.iter_mut().for_each(|w| w.1 += before - top);
        let now: Vec<(u64, f32)> = rows.iter().map(|r| (r.id, r.rect.y)).chain(bottoms(&cards)).collect();
        let same = was.len() == now.len() && was.iter().zip(&now).all(|(a, b)| a.0 == b.0 && (a.1 - b.1).abs() < 0.5);

        let view = self.side.list.h;
        self.side.max_scroll = (content - view).max(0.0);
        // The row you clicked stays under the mouse while the cards change size, if it can.
        if let Some((id, y)) = self.side.anchor.take() {
            if let Some(r) = rows.iter().find(|r| r.id == id) {
                self.side.scroll = r.rect.y + top - y;
            }
        }
        // A row you clicked is in view already: moving the list then would put another row
        // under the mouse, in the middle of a double click.
        let reveal = std::mem::take(&mut self.side.reveal) && !matches!(self.ui.drag, Drag::SideTab { .. });
        if reveal {
            let at = self.tabs.get(self.active).map(|t| (TAB_ROW | t.id, head_id(&t.group)));
            if let Some(r) = at.and_then(|(tab, head)| rows.iter().find(|r| r.id == tab).or(rows.iter().find(|r| r.id == head))) {
                // Clear of the fades at the top and the bottom.
                let air = self.s(FADE_H + 4.0);
                let low = (r.rect.bottom() + air - view).max(0.0);
                self.side.scroll = self.side.scroll.clamp(low, (r.rect.y - air).max(low));
            }
        }
        self.side.scroll = self.side.scroll.clamp(0.0, self.side.max_scroll).round();
        let scrolled = self.side.scroll - before;
        if (!same || scrolled != 0.0) && !was.is_empty() && !matches!(self.ui.drag, Drag::Sidebar) {
            // Scrolling is part of the glide: every row starts where it is on screen now.
            let from = was.iter().map(|&(id, y)| (id, self.side.drawn(id, y).0 + scrolled)).collect();
            self.side.leaving = self.rows_leaving(&rows);
            self.side.glide = Some((Instant::now(), from));
        }
        for r in &mut rows {
            let dy = top - self.side.scroll;
            r.rect.y += dy;
            r.button.y += dy;
        }
        for c in &mut cards {
            c.rect.y += top - self.side.scroll;
        }
        self.side.rows = rows;
        self.side.cards = cards;
        // Other rows are under the mouse now: the highlight (and its ×) belongs to the row a
        // click would hit.
        let (mx, my) = self.ui.mouse;
        if (!same || scrolled != 0.0) && matches!(self.ui.drag, Drag::None) && self.side_w() > mx && mx >= 0.0 {
            self.hover_fade.set(self.side_hover_key(mx, my));
        }
    }

    /// The rows that are in their cards now but not in `new` (their project was folded).
    fn rows_leaving(&self, new: &[Row]) -> Vec<Leaving> {
        let mut out = Vec::new();
        let mut head = (0, 0.0);
        for r in &self.side.rows {
            match r.item {
                Item::Project(_) => head = (r.id, r.rect.y),
                Item::Tab(tab) if new.iter().any(|n| n.id == head.0) && !new.iter().any(|n| n.id == r.id) && self.tab_by_id(tab).is_some() => {
                    out.push(Leaving { head: head.0, tab, dy: r.rect.y - head.1, h: r.rect.h })
                }
                _ => {}
            }
        }
        out
    }

    /// Ask the background thread for the git branch of every open project (from its
    /// `.git/HEAD`, a tiny file; git itself is started only for a new last commit, while that
    /// is on screen). `folders`: also look up again which project each folder belongs to, as
    /// one may have become a repo.
    pub fn look_at_projects(&mut self, folders: bool) {
        // The last commit is in the bar under a tab, also without the sidebar.
        let hidden = self.side_w() <= 0.0 && self.commit_wanted().is_none() || self.client().0 < 50.0;
        // One question at a time, so a slow drive never piles them up.
        if self.side.looking || hidden && !folders {
            return;
        }
        let q: Ask = (self.open_projects(), if folders { self.roots.keys().cloned().collect() } else { Vec::new() }, self.commit_wanted());
        let tx = self.tx.clone();
        let to = self.side.looker.get_or_insert_with(|| {
            let (ask, rx) = std::sync::mpsc::channel();
            let _ = std::thread::Builder::new().name("projects".into()).spawn(move || look(rx, tx));
            ask
        });
        self.side.looking = to.send(q).is_ok();
        if !self.side.looking {
            self.side.looker = None;
        }
    }

    /// The answer. Returns true when something on screen changed.
    pub fn on_project_news(&mut self, news: ProjectNews) -> bool {
        self.side.looking = false;
        let mut moved = false;
        for (dir, root) in news.roots {
            moved |= self.roots.insert(dir, root.clone()).is_some_and(|old| !crate::projects::same(&old, &root));
        }
        if moved {
            self.relayout();
        }
        let new = news.branches != self.side.branches;
        self.side.branches = news.branches;
        if let Some(c) = news.commit {
            self.on_commit(c);
        }
        moved || new
    }

    /// The second line of a project's header, as it reads now (for tests).
    pub fn side_head_line(&self, root: &str) -> String {
        self.head_line(root, self.project(root).is_some_and(|p| p.collapsed))
    }

    /// The second line of a project's header: what needs you when it is folded (its
    /// rows cannot say it then), else the branch, or how many tabs there are.
    fn head_line(&self, root: &str, folded: bool) -> String {
        let tabs = self.tabs_in(root);
        // Folded with the open tab inside: say which one that is, unless another one waits.
        if folded && tabs.contains(&self.active) && !tabs.iter().any(|&i| i != self.active && self.tab_status(i) == "asking") {
            return self.tab_title(self.active);
        }
        let count = |s: &str| tabs.iter().filter(|&&i| self.tab_status(i) == s).count();
        if folded {
            let done = tabs.iter().filter(|&&i| self.tabs[i].alert == Alert::Done).count();
            match (count("asking"), done, count("busy")) {
                (0, 0, 0) => {}
                (0, 0, n) => return format!("{n} working"),
                (0, n, _) => return format!("{n} done"),
                (n, _, _) => return pill_label(n),
            }
        }
        let n = tabs.len();
        let tabs = format!("{n} tab{}", if n == 1 { "" } else { "s" });
        self.project_branch(root).unwrap_or(tabs)
    }

    /// The git branch a project is on.
    pub fn project_branch(&self, root: &str) -> Option<String> {
        self.side.branches.iter().find(|(p, _)| crate::projects::same(p, root)).map(|(_, b)| b.clone())
    }

    /// Each open project's place in the sidebar: (folder, top, height), headers and rows.
    pub fn side_spans(&self) -> Vec<(String, f32, f32)> {
        self.side.cards.iter().map(|c| (c.root.clone(), c.rect.y, c.rect.h)).collect()
    }

    /// The row at (x, y), when the list is not covered by the strip's height or the footer.
    pub fn side_row(&self, x: f32, y: f32) -> Option<&Row> {
        if x >= self.side_w() || y < self.side.list.y || y >= self.side.list.bottom() {
            return None;
        }
        self.side.rows.iter().find(|r| r.rect.contains(x, y))
    }

    pub fn side_tab(&self, x: f32, y: f32) -> Option<usize> {
        match self.side_row(x, y)?.item {
            Item::Tab(id) => self.tab_by_id(id),
            _ => None,
        }
    }

    /// Something is open on top of the window (chat finder, file box, account name, Chrome note, changes, a big picture).
    pub fn side_covered(&self) -> bool {
        self.asking() || self.update_card_open() || self.ui.settings.is_some() || self.ui.keycard.is_some() || self.ui.vim.card.is_some() || self.chrome_note_open() || self.ui.name_box.is_some() || self.ui.finder.is_some() || self.ui.find_file.is_some() || self.ui.diff.is_some() || self.ui.modal.is_some()
    }

    fn on_side_edge(&self, x: f32, y: f32) -> bool {
        let w = self.side_w();
        // The air between the panel and the page.
        w > 0.0 && !self.side_covered() && y >= self.bar_h() && x >= w - self.s(AIR - 1.0) && x <= w + self.s(2.0)
    }

    /// Buttons in the title bar's height (the rest of it drags the window).
    pub fn side_control(&self, x: f32, y: f32) -> bool {
        self.side.toggle.contains(x, y) || self.side.pill.contains(x, y)
    }

    pub fn side_hover_key(&self, x: f32, y: f32) -> u64 {
        if self.side_covered() {
            return 0;
        }
        if self.side.toggle.contains(x, y) {
            return KEY_TOGGLE;
        }
        if self.side_w() <= 0.0 || x >= self.side_w() {
            return 0;
        }
        if self.side.pill.contains(x, y) {
            KEY_PILL
        } else if self.side.foot.contains(x, y) {
            KEY_FOOT
        } else if self.limits.rect.contains(x, y) {
            self.limits_hover_key(x, y)
        } else if self.update_hover_key(x, y) != 0 {
            self.update_hover_key(x, y)
        } else {
            self.side_row(x, y).map_or(0, |r| r.id)
        }
    }

    /// A press in the sidebar. Returns true when it was on it.
    pub fn side_mouse_down(&mut self, x: f32, y: f32, button: u8) -> bool {
        if self.side.toggle.contains(x, y) {
            if button == 0 {
                self.toggle_side();
            }
            return true;
        }
        if button == 0 && self.on_side_edge(x, y) {
            self.ui.drag = Drag::Sidebar;
            self.side.grab = self.side_w() - x;
            unsafe { SetCapture(self.hwnd) };
            return true;
        }
        if self.side_w() <= 0.0 || x >= self.side_w() {
            return false;
        }
        if button == 0 && self.side.pill.contains(x, y) {
            self.go_to_needing();
            return true;
        }
        if button == 0 && self.side.foot.contains(x, y) {
            self.pick_folder_for_claude();
            return true;
        }
        if self.limits_mouse_down(x, y, button) || self.update_mouse_down(x, y, button) {
            return true;
        }
        let now = unsafe { windows::Win32::System::SystemInformation::GetTickCount() };
        let (last, lx, ly, _) = self.ui.clicks;
        // A double click on a tab renames it, also when its row moved after the first click.
        // (The first click opened it. A second one somewhere else is a new click.)
        let again = now.wrapping_sub(last) <= unsafe { GetDoubleClickTime() } && (ly - y).abs() < 5.0 && (lx - x).abs() < 5.0;
        if button == 0 && again && self.side.rows.iter().any(|r| r.id == TAB_ROW | self.tabs[self.active].id) {
            self.ui.clicks = (0, 0.0, 0.0, 0);
            self.side.reveal = true;
            self.layout_side();
            self.ui.rename = Some((Rename::Row(self.tabs[self.active].id), self.tab_title(self.active)));
            self.invalidate();
            return true;
        }
        let Some(row) = self.side_row(x, y).cloned() else { return true };
        match (&row.item, button) {
            (Item::Project(root), 0) if row.button.contains(x, y) => self.new_chat_in(root),
            (Item::Project(root), 0) => {
                self.ui.drag = Drag::Project { root: root.clone(), start_y: y, moved: false };
                unsafe { SetCapture(self.hwnd) };
            }
            (Item::Tab(id), 0 | 1) => {
                let Some(i) = self.tab_by_id(*id) else { return true };
                if button == 1 || row.button.contains(x, y) && !self.shows_answer(i) {
                    self.press_close(i, button == 1);
                    return true;
                }
                self.ui.clicks = (now, x, y, 1);
                self.ui.drag = Drag::SideTab { tab: *id, start_y: y, moved: false };
                self.activate(i);
                unsafe { SetCapture(self.hwnd) };
            }
            _ => {}
        }
        self.invalidate();
        true
    }

    /// The mouse moves while something in the sidebar is dragged. Returns true when it was.
    pub fn side_drag(&mut self, x: f32, y: f32) -> bool {
        match self.ui.drag.clone() {
            Drag::Sidebar => {
                self.side.width = ((x + self.side.grab) / self.gfx.scale).clamp(MIN_W, MAX_W);
                self.relayout();
            }
            Drag::Project { root, start_y, moved } => {
                if !moved && (y - start_y).abs() < self.s(6.0) {
                    return true;
                }
                self.ui.drag = Drag::Project { root: root.clone(), start_y, moved: true };
                self.drag_project(&root, y);
            }
            Drag::SideTab { tab, start_y, moved } => {
                if !moved && (y - start_y).abs() < self.s(6.0) {
                    return true;
                }
                self.ui.drag = Drag::SideTab { tab, start_y, moved: true };
                // Inside its own project only: another project is one menu away, not one slip.
                if let (Some(i), Some(to)) = (self.tab_by_id(tab), self.side_tab(self.s(40.0), y)) {
                    if i != to && self.tabs[i].group == self.tabs[to].group {
                        let t = self.tabs.remove(i);
                        self.tabs.insert(to, t);
                        self.active = to;
                        self.layout_bar();
                    }
                }
            }
            _ => return false,
        }
        self.invalidate();
        true
    }

    /// The button came up over the sidebar. Returns true when that is all there is to do.
    pub fn side_mouse_up(&mut self, x: f32, y: f32, button: u8, drag: &Drag) -> bool {
        if let Drag::Project { root, moved: false, .. } = drag {
            self.toggle_project(root);
            return true;
        }
        if let Drag::SideTab { tab, moved, .. } = drag {
            // Now the card of its project may grow.
            let id = TAB_ROW | tab;
            if self.tabs.get(self.active).is_some_and(|t| !crate::projects::same(&t.group, &self.side.big)) {
                self.side.anchor = self.side.rows.iter().find(|r| r.id == id && !moved).map(|r| (id, r.rect.y));
                self.side.reveal = true;
                self.layout_side();
            }
        }
        if matches!(drag, Drag::Project { .. } | Drag::SideTab { .. } | Drag::Sidebar) {
            self.invalidate();
            return true;
        }
        if button == 2 && x < self.side_w() && !self.side_covered() {
            let (sx, sy) = self.to_screen(x, y);
            match self.side_row(x, y).map(|r| r.item.clone()) {
                Some(Item::Project(root)) => self.project_menu(&root, sx, sy),
                Some(Item::Tab(id)) => {
                    if let Some(i) = self.tab_by_id(id) {
                        self.tab_menu(i, sx, sy);
                    }
                }
                None => {}
            }
            return true;
        }
        false
    }

    pub fn side_wheel(&mut self, x: f32, delta: i16) -> bool {
        if x >= self.side_w() {
            return false;
        }
        if self.limits_wheel(delta) {
            return true;
        }
        self.side.scroll = (self.side.scroll - delta as f32 / 120.0 * self.s(30.0) * 2.0).clamp(0.0, self.side.max_scroll).round();
        // Scrolling follows the wheel at once; only rows that change place glide.
        self.side.glide = None;
        let old = std::mem::take(&mut self.side.rows);
        let old_cards = std::mem::take(&mut self.side.cards);
        self.layout_side();
        if self.side.rows.is_empty() {
            self.side.rows = old;
            self.side.cards = old_cards;
        }
        self.invalidate();
        true
    }

    pub fn side_cursor(&self, x: f32, y: f32) -> Option<u16> {
        if self.on_side_edge(x, y) || matches!(self.ui.drag, Drag::Sidebar) {
            return Some(3);
        }
        (x < self.side_w()).then_some(0)
    }

    // ---------------- drawing ----------------

    pub fn tab_mark(&self, i: usize) -> Mark {
        let t = &self.tabs[i];
        match (t.alert, self.tab_status(i)) {
            (Alert::Asking, _) | (_, "asking") => Mark::Asking,
            (_, "busy") => Mark::Working,
            (Alert::Done, _) => Mark::Done,
            (_, "idle") => Mark::Idle,
            (_, "sleeping") => Mark::Asleep,
            _ => {
                let panes = || t.root.leaves().into_iter().filter_map(|id| self.panes.get(&id));
                if panes().any(|p| p.is_claude()) {
                    Mark::New
                } else if panes().all(|p| p.git.is_some()) {
                    Mark::Git
                } else if panes().all(|p| p.shows()) {
                    Mark::File
                } else {
                    Mark::Terminal
                }
            }
        }
    }

    /// Notes since when each tab does what it does. Returns true when a time on screen is
    /// not right any more (at most once a minute for each tab).
    pub fn marks_tick(&mut self) -> bool {
        let mut ages = String::new();
        for i in 0..self.tabs.len() {
            let m = self.tab_mark(i);
            let t = &mut self.tabs[i];
            if t.mark.0 != m {
                t.mark = (m, Instant::now());
            }
            if matches!(m, Mark::Working | Mark::Done | Mark::Idle) {
                ages.push_str(&short_age(t.mark.1.elapsed().as_secs()));
            }
            ages.push('|');
        }
        let new = self.side.ages != ages;
        self.side.ages = ages;
        new && self.side_w() > 0.0
    }

    /// The second line of a tab's row: what it is doing, in words.
    pub fn tab_says(&self, i: usize) -> String {
        // An open door comes first: the tab's own toolbar is not in sight from another tab.
        if self.tab_mark(i) != Mark::Asking {
            if let Some(say) = self.shared_word(|pane| self.tab_of(pane) == Some(i)) {
                return say.into();
            }
        }
        let (m, since) = self.tabs[i].mark;
        let age = long_age(since.elapsed().as_secs());
        let with = |word: &str, age: String| if age.is_empty() { word.to_string() } else { age };
        match m {
            Mark::Asking => "Waiting for your answer".into(),
            Mark::Working => with("Working", if age.is_empty() { age } else { format!("Working for {age}") }),
            Mark::Done => with("Done", if age.is_empty() { age } else { format!("Done {age} ago") }),
            Mark::Idle => with("Idle", if age.is_empty() { age } else { format!("Idle for {age}") }),
            Mark::Asleep => "Asleep".into(),
            Mark::New => "New chat".into(),
            Mark::Terminal => "Terminal".into(),
            Mark::File if self.tabs[i].root.leaves().iter().any(|id| self.panes.get(id).is_some_and(|p| p.welcome.is_some())) => "First steps".into(),
            Mark::File => "File".into(),
            Mark::Git => "Commits and branches".into(),
        }
    }

    /// A tab's small icon, centred on (cx, cy).
    pub fn paint_mark(&self, m: Mark, cx: f32, cy: f32, a: f32) {
        let g = &self.gfx;
        let s = g.scale;
        let quiet = Rgb::hex(0x8E95A3);
        let p = |x: f32, y: f32| (cx + x * s, cy + y * s);
        match m {
            Mark::Working => {
                g.ring(cx, cy, 5.0 * s, 2.0 * s, WHITE, 0.15 * a);
                g.quarter(cx, cy, 5.0 * s, 2.0 * s, BUSY, a);
            }
            Mark::Asking => {
                g.disc(cx, cy, 6.0 * s, Rgb::hex(0xCB615C), a);
                g.stroke(&[p(0.0, -3.1), p(0.0, 0.5)], 1.6 * s, WHITE, a);
                g.disc(cx, cy + 3.1 * s, 1.0 * s, WHITE, a);
            }
            Mark::Done => {
                g.disc(cx, cy, 6.0 * s, DONE, a);
                g.stroke(&[p(-2.6, 0.2), p(-0.8, 2.0), p(2.6, -1.7)], 1.6 * s, Rgb::hex(0x08200F), a);
            }
            Mark::Idle => g.ring(cx, cy, 4.2 * s, 1.4 * s, quiet, a),
            Mark::Asleep => g.text_a(I_MOON, &g.icons_small, Rect::new(cx - 9.0 * s, cy - 9.0 * s, 18.0 * s, 18.0 * s), Rgb::hex(0x8FA3C4), a),
            Mark::New => g.disc(cx, cy, 2.5 * s, quiet, a),
            Mark::Terminal => {
                g.stroke(&[p(-4.5, -3.0), p(-1.5, 0.0), p(-4.5, 3.0)], 1.4 * s, quiet, a);
                g.stroke(&[p(0.5, 3.2), p(4.5, 3.2)], 1.4 * s, quiet, a);
            }
            Mark::Git => {
                g.stroke(&[p(-2.6, -2.6), p(-2.6, 2.6)], 1.2 * s, quiet, a);
                g.stroke(&[p(3.0, -1.4), p(2.6, 0.6), p(0.6, 1.6), p(-2.0, 2.4)], 1.2 * s, quiet, a);
                for (x, y) in [p(-2.6, -4.2), p(-2.6, 4.2), p(3.0, -3.0)] {
                    g.ring(x, y, 1.6 * s, 1.2 * s, quiet, a);
                }
            }
            Mark::File => {
                g.stroke(&[p(-3.8, -5.0), p(1.2, -5.0), p(3.8, -2.4), p(3.8, 5.0), p(-3.8, 5.0), p(-3.8, -5.0)], 1.2 * s, quiet, a);
                g.stroke(&[p(-1.6, 0.0), p(1.6, 0.0)], 1.2 * s, quiet, a);
                g.stroke(&[p(-1.6, 2.4), p(1.6, 2.4)], 1.2 * s, quiet, a);
            }
        }
    }

    /// A project's tile, like a small app icon: its first letter on its colour.
    pub fn paint_tile(&self, root: &str, r: Rect, a: f32) {
        self.paint_app_icon(root, r, 0.0, a);
    }

    /// The letter on a project's icon.
    pub fn project_letter(&self, root: &str) -> String {
        self.project_label(root).chars().find(|c| c.is_alphanumeric()).map_or("·".into(), |c| c.to_uppercase().to_string())
    }

    /// The same; `b` = 1 is the bigger one of the project you are in.
    fn paint_app_icon(&self, root: &str, r: Rect, b: f32, a: f32) {
        let g = &self.gfx;
        let k = self.project_skin(root);
        let letter = self.project_letter(root);
        let small = r.w < 22.0 * g.scale;
        let look = IconLook { plate: k.icon, letter: WHITE };
        // While it grows, the small picture goes over into the big one.
        if b < 1.0 {
            let (fmt, size) = if small { (&g.ui_small_center, r.w) } else { (&g.ui_bold, TILE.0 * g.scale) };
            g.app_icon(&letter, look, fmt, size, r, a);
        }
        if b > 0.0 {
            g.app_icon(&letter, look, &g.ui_title, TILE.1 * g.scale, r, a * b);
        }
    }

    /// The box you type a new name in.
    pub fn paint_rename(&self, text: &str, r: Rect) {
        let g = &self.gfx;
        let s = g.scale;
        g.round(r, 6.0 * s, BAR, 1.0);
        g.outline(r, 6.0 * s, ACCENT.mix(BG, 0.35), 1.0);
        // Longer than the box: show its end, where you type.
        let line = format!("{text}▏");
        let (inner, w) = (Rect::new(r.x + 7.0 * s, r.y, r.w - 9.0 * s, r.h), g.measure(&line, &g.ui) + 2.0 * s);
        g.clip(inner);
        g.text(&line, &g.ui, Rect::new(inner.x - (w - inner.w).max(0.0), r.y, w.max(inner.w), r.h), HEAD_TEXT);
        g.unclip();
    }

    /// The button that opens and closes the sidebar: a window with a side panel.
    fn paint_side_toggle(&self) {
        let g = &self.gfx;
        let s = g.scale;
        let mut r = self.side.toggle;
        if self.side.slide_p() < 1.0 {
            // On its way between its two places.
            let k = 1.0 - self.side.slide_p();
            let k = if self.side_w() > 0.0 { k } else { -k };
            let (dx, dy) = (AIR + INSET + MARK_X.0 - 30.0, AIR + PANEL_HEAD / 2.0 - 20.0);
            r = Rect::new(r.x - dx * k * s, r.y - dy * k * s, r.w, r.h);
        }
        let f = self.hover_fade.amount(KEY_TOGGLE);
        if f > 0.0 {
            g.round(r, 8.0 * s, WHITE, 0.09 * f);
        }
        let c = PANEL_DIM.mix(HEAD_TEXT, f);
        let (w, h) = ((15.0 * s).round(), (12.0 * s).round());
        let i = Rect::new((r.cx() - w / 2.0).round() + 0.5, (r.cy() - h / 2.0).round() + 0.5, w, h);
        g.outline(i, 2.5 * s, c, 1.2 * s);
        let x = i.x + (5.0 * s).round();
        g.line(x, i.y, x, i.bottom(), 1.2 * s, c);
        self.paint_update_dot(r);
    }

    /// Where the cards start: under the panel's first line.
    pub fn side_top(&self) -> f32 {
        self.s(AIR + PANEL_HEAD).round()
    }

    pub fn paint_side(&mut self) {
        let p = self.side.slide_p();
        let open = self.side_w() > 0.0;
        if !open && p >= 1.0 {
            self.paint_side_toggle();
            return;
        }
        let g = &self.gfx;
        let s = g.scale;
        let (_, ch) = self.client();
        let w = self.side_px();
        let (mx, my) = self.ui.mouse;
        // Sliding: the whole panel is drawn shifted to the left.
        let dx = -(w * if open { 1.0 - p } else { p }).round();
        g.shift(dx);
        g.fill(Rect::new(0.0, 0.0, w, ch), BAR);
        let air = (AIR * s).round();
        let panel = Rect::new(air, air, w - 2.0 * air, ch - 2.0 * air);
        if matches!(self.ui.drag, Drag::Sidebar) || self.on_side_edge(mx, my) && matches!(self.ui.drag, Drag::None) {
            // The edge can be dragged: a soft handle in the air before the page.
            g.round(Rect::new(w - 5.5 * s, panel.y + 18.0 * s, 3.0 * s, panel.h - 36.0 * s), 1.5 * s, WHITE, 0.28);
        }

        let rad = PANEL_R * s;
        g.blend(panel, rad, (PANEL_BG.0, 1.0), (PANEL_BG.1, 1.0), 1.0);
        g.lit_edge(panel, rad, 0.17, 0.06, 1.0, 1.0);

        let head = self.side.toggle;
        let line = Rect::new((AIR + INSET + NAME_X.0) * s, panel.y, w, PANEL_HEAD * s);
        let pill = self.side.pill;
        let room = if pill.w > 0.0 { pill.x - 6.0 * s } else { panel.right() - INSET * s } - line.x;
        // (While the panel slides, the button crosses this word's place.)
        g.text_a("Projects", &g.ui_title, Rect::new(line.x, head.y - 1.0 * s, room, head.h), HEAD_TEXT, (1.0 + dx / (12.0 * s)).max(0.0));
        if pill.w > 0.0 {
            let f = self.hover_fade.amount(KEY_PILL);
            self.paint_ask(pill, f, 1.0);
            let label = pill_label(self.asking_count());
            let lw = g.measure(&label, &g.ui_sub_bold);
            g.text(&label, &g.ui_sub_bold, Rect::new(pill.cx() - lw / 2.0, pill.y - 0.5 * s, lw + 2.0, pill.h), ASK_TEXT);
        }

        // While the limits open or close, the list ends where they are drawn now.
        let mut list = self.side.list;
        if self.limits.moving() {
            list.h = (self.limits.top() - list.y).max(0.0);
        }
        let top = list.y;
        // More above or below: the list fades out there instead of being cut.
        let more = |yes: bool| if yes { FADE_H * s } else { 0.0 };
        let (above, below) = (more(self.side.scroll > 0.5), more(self.side.scroll < self.side.max_scroll - 0.5));
        let fades = above + below > 0.0;
        if fades {
            g.begin_fade(list, above, below);
        } else {
            g.clip(list);
        }
        let scroll_top = top - self.side.scroll;
        // The project cards, and where each one is drawn now (its rows stay inside it).
        let mut card;
        let mut big = 0.0;
        let mut clipped = false;
        for row in &self.side.rows {
            if let Item::Project(root) = &row.item {
                if std::mem::take(&mut clipped) {
                    g.unclip();
                }
                if let Some(c) = self.side.cards.iter().find(|c| c.id == row.id) {
                    let (y0, a) = self.side.drawn(c.id, c.rect.y - scroll_top);
                    let (y1, _) = self.side.drawn(c.id ^ BOTTOM, c.rect.bottom() - scroll_top);
                    big = self.side.bigness(root);
                    card = Rect::new(c.rect.x, y0 + scroll_top, c.rect.w, (y1 - y0).max(self.s(HEAD_H.0)));
                    if card.bottom() >= top && card.y <= list.bottom() {
                        self.paint_project_card(root, card, a, big);
                    }
                    g.clip(card);
                    clipped = true;
                    let fade = self.side.glide.as_ref().map_or(0.0, |(t, _)| 1.0 - progress(*t, GLIDE_MS));
                    if fade > 0.0 && card.bottom() >= top && card.y <= list.bottom() {
                        for l in self.side.leaving.iter().filter(|l| l.head == row.id) {
                            if let Some(i) = self.tab_by_id(l.tab) {
                                self.paint_side_tab(i, Rect::new(card.x, card.y + l.dy, card.w, l.h), Rect::default(), fade, 0, big);
                            }
                        }
                    }
                }
            }
            let (y, a) = self.side.drawn(row.id, row.rect.y - scroll_top);
            let dy = y + scroll_top - row.rect.y;
            let head = matches!(row.item, Item::Project(_));
            // While its card changes size, so does the row.
            let h = at(if head { HEAD_H } else { ROW_H }, big) * s;
            let r = Rect::new(row.rect.x, row.rect.y + dy, row.rect.w, h);
            let b = Rect::new(row.button.x, (r.cy() - row.button.h / 2.0).round(), row.button.w, row.button.h);
            if r.bottom() < top || r.y > list.bottom() {
                continue;
            }
            match &row.item {
                Item::Project(root) => self.paint_side_head(root, r, b, a, row.id, big),
                Item::Tab(id) => {
                    if let Some(i) = self.tab_by_id(*id) {
                        self.paint_side_tab(i, r, b, a, row.id, big)
                    }
                }
            }
        }
        if clipped {
            g.unclip();
        }
        if fades {
            g.end_fade();
        } else {
            g.unclip();
        }

        self.paint_limits();
        self.paint_update_row(MARK_X.0, NAME_X.0);
        // The panel's last line: open another folder.
        let foot = self.side.foot;
        g.fill_a(Rect::new(panel.x + 1.0, foot.y - 5.0 * s, panel.w - 2.0, 1.0), WHITE, 0.07);
        let f = self.hover_fade.amount(KEY_FOOT);
        if f > 0.0 {
            g.round(foot, 10.0 * s, WHITE, 0.08 * f);
        }
        let ink = PANEL_DIM.mix(HEAD_TEXT, f);
        g.text(I_FOLDER, &g.icons, Rect::new(foot.x + (MARK_X.0 - 9.0) * s, foot.y, 18.0 * s, foot.h), ink);
        g.text("Open a folder…", &g.ui, Rect::new(foot.x + NAME_X.0 * s, foot.y - 0.5 * s, foot.w - (NAME_X.0 + 6.0) * s, foot.h), ink);
        g.grain(panel, rad);
        g.shift(0.0);
        self.paint_side_toggle();
        if self.side.moving() || self.limits.moving() {
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), crate::app::TIMER_ANIM, 15, None);
            }
        }
    }

    /// The plate of a button that asks for you; `f` = how much the mouse is on it.
    fn paint_ask(&self, r: Rect, f: f32, a: f32) {
        let g = &self.gfx;
        g.round(r, r.h / 2.0, ASK, (0.20 + 0.12 * f) * a);
        g.blend_edge(r, r.h / 2.0, (ASK_LINE, 0.42), (ASK_LINE, 0.22), 1.0, a);
    }

    /// A project's card: clear dark glass. Its colour is a light that comes from its icon
    /// and fades out. `b`: 1 = the project you are in, with more light.
    fn paint_project_card(&self, root: &str, r: Rect, a: f32, b: f32) {
        let g = &self.gfx;
        let s = g.scale;
        let rad = CARD_R * s;
        let held = self.dragging_project() == Some(root);
        if b > 0.0 || held {
            // It lies on top of the others; higher still while it is in your hand.
            let (drop, blur, dark) = if held { (12.0, 34.0, 0.75) } else { (7.0, 20.0, 0.36 * b) };
            g.shadow(r, rad, drop * s, blur * s, dark * a);
            // The shadow must not shine through the glass.
            g.round(r, rad, PANEL_BG.0, a);
        }
        g.round(r, rad, WHITE, at((0.03, 0.055), b) * a);
        let from = (r.x + at((24.0, 30.0), b) * s, r.y + at((14.0, 18.0), b) * s);
        g.glow(r, rad, from, (at((180.0, 225.0), b) * s, at((108.0, 170.0), b) * s), self.project_skin(root).light, at((0.24, 0.36), b) * a);
        g.lit_edge(r, rad, at((0.15, 0.26), b), at((0.055, 0.09), b), 1.0, a);
    }

    fn paint_side_head(&self, root: &str, r: Rect, plus: Rect, a: f32, key: u64, b: f32) {
        let g = &self.gfx;
        let s = g.scale;
        let f = if self.dragging_project() == Some(root) { 0.0 } else { self.hover_fade.amount(key) };
        let folded = self.project(root).is_some_and(|p| p.collapsed);

        let ts = (at(TILE, b) * s).round();
        // A little lower than the middle when big: its first row follows closely.
        let cy = r.cy() + 0.5 * b * s;
        self.paint_app_icon(root, Rect::new((r.x + at(MARK_X, b) * s - ts / 2.0).round(), (cy - ts / 2.0).round(), ts, ts), b, a);
        let x = r.x + at(NAME_X, b) * s;
        if let Some((Rename::Project(p), text)) = &self.ui.rename {
            if p == root {
                self.paint_rename(text, Rect::new(x - 7.0 * s, r.cy() - 13.0 * s, r.right() - x - 1.0 * s, 26.0 * s));
                return;
            }
        }

        // Under the mouse: + for a new chat, and the arrow that folds the card.
        let mut end = r.right() - 14.0 * s;
        if f > 0.0 {
            let hot = plus.contains(self.ui.mouse.0, self.ui.mouse.1);
            if hot {
                g.round(plus, 7.0 * s, WHITE, 0.12 * f * a);
            }
            let k = 4.5 * s;
            let o = if hot { 1.0 } else { 0.8 } * f * a;
            g.stroke(&[(plus.cx() - k, plus.cy()), (plus.cx() + k, plus.cy())], 1.5 * s, WHITE, o);
            g.stroke(&[(plus.cx(), plus.cy() - k), (plus.cx(), plus.cy() + k)], 1.5 * s, WHITE, o);
            let (cx, cy, k) = (r.right() - 21.0 * s, r.cy(), 3.6 * s);
            let turn = [(-k, -k / 2.0), (0.0, k / 2.0), (k, -k / 2.0)].map(|(x, y)| if folded { (cx + y, cy + x) } else { (cx + x, cy + y) });
            g.stroke(&turn, 1.5 * s, WHITE, 0.8 * f * a);
        }
        // Otherwise, at the end: what each tab of a folded project does, or the branch.
        let rest = 1.0 - f;
        if folded {
            let tabs = self.tabs_in(root);
            let shown = tabs.len().min(if tabs.len() > 5 { 4 } else { 5 });
            let mut cx = end - 6.0 * s;
            if tabs.len() > shown {
                let more = format!("+{}", tabs.len() - shown);
                let w = g.measure(&more, &g.ui_sub) + 2.0;
                g.text_a(&more, &g.ui_sub, Rect::new(end - w, r.y, w, r.h), WHITE, 0.75 * rest * a);
                cx -= w + 6.0 * s;
            }
            // The ones that want something from you come first.
            let mut marks: Vec<Mark> = tabs.iter().map(|&i| self.tab_mark(i)).collect();
            marks.sort_by_key(|m| match m { Mark::Asking => 0, Mark::Done => 1, Mark::Working => 2, Mark::Idle => 3, Mark::New => 4, Mark::Asleep => 5, _ => 6 });
            for &m in marks[..shown].iter().rev() {
                self.paint_mark(m, cx, r.cy(), rest * a);
                cx -= 20.0 * s;
            }
            end = cx;
        } else if b < 1.0 {
            let line = self.head_line(root, false);
            let w = (g.measure(&line, &g.ui_sub) + 2.0).min(0.5 * (end - x));
            g.text_a(&line, &g.ui_sub, Rect::new(end - w, r.y, w, r.h), WHITE, 0.54 * rest * a * (1.0 - b));
            if b < 0.5 {
                end -= w + 8.0 * s;
            }
        }
        if f > 0.0 {
            end = end.min(plus.x - 4.0 * s);
        }
        let w = (end - x).max(10.0);
        let name = self.project_label(root);
        if b == 0.0 {
            g.text_a(&name, &g.ui_bold, Rect::new(x, r.y - 0.5 * s, w, r.h), WHITE, 0.92 * a);
        } else {
            // It grows with its card, from the middle of the header to the first of two lines.
            g.text_grow(&name, &g.ui_title, x, r.cy() + at((-0.5, -8.5), b) * s, w, at((13.0 / 16.0, 1.0), b), WHITE, 0.95 * a);
            g.text_a(&self.head_line(root, folded), &g.ui_sub, Rect::new(x, r.cy() + (10.0 * b - 9.0) * s, w, 18.0 * s), WHITE, 0.72 * a * late(b));
        }
    }

    /// A tab that waits for you in a calm card shows a button that says so, in the place
    /// of the ×.
    fn shows_answer(&self, i: usize) -> bool {
        self.tab_mark(i) == Mark::Asking && !crate::projects::same(&self.tabs[i].group, &self.side.big)
    }

    fn paint_side_tab(&self, i: usize, r: Rect, close: Rect, a: f32, key: u64, b: f32) {
        let g = &self.gfx;
        let s = g.scale;
        let active = i == self.active;
        let f = self.hover_fade.amount(key);
        // Inside the card's edge, with a little air between two rows' boxes.
        let lit = Rect::new(r.x + 6.0 * s, r.y + 0.5 * s, r.w - 12.0 * s, r.h - s);
        let rad = (8.0 + 2.0 * b) * s;
        if active {
            g.round(lit, rad, WHITE, 0.07 * a);
            g.lit_edge(lit, rad, 0.17, 0.07, 1.0, a);
        } else if f > 0.0 {
            g.round(lit, rad, WHITE, 0.05 * f * a);
        }
        let mark = self.tab_mark(i);
        let cx = r.x + at(MARK_X, b) * s;
        self.paint_mark(mark, cx, r.cy(), a);

        let x = r.x + at(NAME_X, b) * s;
        if let Some((Rename::Row(id), text)) = &self.ui.rename {
            if *id == self.tabs[i].id {
                self.paint_rename(text, Rect::new(x - 7.0 * s, r.cy() - 13.0 * s, r.right() - x - 3.0 * s, 26.0 * s));
                return;
            }
        }

        // At the end: × under the mouse, else (in a calm card) what else there is to know.
        let mut end = r.right() - 14.0 * s;
        let closing = matches!(self.ui.drag, Drag::TabClose { tab, .. } if tab == self.tabs[i].id);
        let mem = self.tab_mem(i);
        let warn = self.cfg.ram_warn_mb * 1_048_576;
        let answer = self.shows_answer(i);
        let x_shows = if answer { 0.0 } else { f.max(closing as u8 as f32) };
        if x_shows > 0.0 {
            let hot = close.contains(self.ui.mouse.0, self.ui.mouse.1);
            if closing {
                g.round(close, 7.0 * s, ASK, 0.45 * a);
            } else if hot {
                g.round(close, 7.0 * s, WHITE, 0.12 * a);
            }
            let k = 3.8 * s;
            let o = if hot { 1.0 } else { 0.78 } * x_shows * a;
            g.stroke(&[(close.cx() - k, close.cy() - k), (close.cx() + k, close.cy() + k)], 1.4 * s, WHITE, o);
            g.stroke(&[(close.cx() + k, close.cy() - k), (close.cx() - k, close.cy() + k)], 1.4 * s, WHITE, o);
        }
        let rest = (1.0 - x_shows) * a;
        let mut taken = 0.0;
        if answer && b < 1.0 {
            let w = g.measure("Answer", &g.ui_sub_bold);
            let p = Rect::new((end + 6.0 * s - w - 20.0 * s).round(), (r.cy() - 10.0 * s).round(), (w + 20.0 * s).round(), 20.0 * s);
            self.paint_ask(p, f, a * (1.0 - b));
            g.text_a("Answer", &g.ui_sub_bold, Rect::new(p.cx() - w / 2.0, p.y - 0.5 * s, w + 2.0, p.h), ASK_TEXT, a * (1.0 - b));
            taken = end - p.x + 8.0 * s;
        } else if mem >= warn {
            // A lot of RAM: amber, then red, on a dark plate that works on every colour.
            let label = fmt_bytes(mem);
            let w = g.measure(&label, &g.ui_sub_bold);
            let p = Rect::new((end + 4.0 * s - w - 14.0 * s).round(), (r.cy() - 9.0 * s).round(), (w + 14.0 * s).round(), 18.0 * s);
            g.round(p, 6.0 * s, BAR, 0.55 * rest);
            let ink = if mem >= warn * 2 { ASK_LINE } else { BUSY };
            g.text_a(&label, &g.ui_sub_bold, Rect::new(p.cx() - w / 2.0, p.y - 0.5 * s, w + 2.0, p.h), ink, rest);
            taken = end - p.x + 8.0 * s;
        } else if b < 1.0 {
            let age = short_age(self.tabs[i].mark.1.elapsed().as_secs());
            let label = match mark {
                Mark::Done if age.is_empty() => "now".into(),
                Mark::Working | Mark::Idle | Mark::Done => age,
                _ => String::new(),
            };
            if !label.is_empty() {
                let w = g.measure(&label, &g.ui_sub) + 2.0;
                g.text_a(&label, &g.ui_sub, Rect::new(end - w, r.y, w, r.h), WHITE, 0.54 * rest * (1.0 - b));
                taken = w + 10.0 * s;
            }
        }
        if b < 0.5 && x_shows < 0.5 {
            taken += self.paint_account(i, x, end - taken, r.cy(), 90.0 * s, PANEL_BG.0, rest * (1.0 - 2.0 * b));
        }
        end -= taken;
        if x_shows > 0.0 {
            end = end.min(close.x - 4.0 * s);
        }

        let w = (end - x).max(10.0);
        let ink = if active { 0.96 } else { at((0.76, 0.86), b.max(f)) };
        // Heavier: the tab you are in, and one with something new for you, like unread mail.
        let fmt = if active || self.tabs[i].alert != Alert::None { &g.ui_bold } else { &g.ui };
        let line = |y: f32, h: f32| Rect::new(x, r.cy() + (y * b - h / 2.0 - 0.5) * s, w, h * s);
        g.text_a(&self.tab_title(i), fmt, line(-7.5, 20.0), WHITE, ink * a);
        if b > 0.0 {
            let mut says = self.tab_says(i);
            if let Some(acc) = self.account_word(i) {
                says = format!("{says}  ·  {acc}");
            }
            let fmt = if mark == Mark::Asking { &g.ui_sub_bold } else { &g.ui_sub };
            let (c, o) = if mark == Mark::Asking { (ASK_LINE, 1.0) } else { (WHITE, if active { 0.72 } else { 0.62 }) };
            g.text_a(&says, fmt, line(9.0, 18.0), c, o * a * late(b));
        }
    }
}

/// The branch in a repo's `.git/HEAD`: "ref: refs/heads/fix/login" -> "fix/login"; a plain
/// commit id (no branch) -> its first letters.
fn branch_in(head: &str) -> Option<String> {
    let h = head.trim();
    match h.strip_prefix("ref: refs/heads/") {
        Some(b) => Some(b.to_string()),
        None => (h.len() >= 40 && h.bytes().all(|c| c.is_ascii_hexdigit())).then(|| h[..7].to_string()),
    }
}

/// The folder where git keeps this checkout's state, and what its `HEAD` says.
fn head_of(root: &str) -> Option<(std::path::PathBuf, String)> {
    let git = std::path::Path::new(root).join(".git");
    if let Ok(head) = std::fs::read_to_string(git.join("HEAD")) {
        return Some((git, head));
    }
    // A submodule or worktree: `.git` is a small file that says where the real one is.
    let at = std::fs::read_to_string(&git).ok()?;
    let dir = std::path::Path::new(root).join(at.trim().strip_prefix("gitdir:")?.trim());
    let head = std::fs::read_to_string(dir.join("HEAD")).ok()?;
    Some((dir, head))
}

fn branch_of(root: &str) -> Option<String> {
    branch_in(&head_of(root)?.1)
}

/// The last commit of the project on screen. git is asked once for each new commit: its own
/// log of moves (`logs/HEAD`) grows with every commit, checkout and pull.
#[derive(Default)]
struct Commit {
    /// For each project: its HEAD, how long that log was, and the answer.
    seen: std::collections::HashMap<String, ((String, u64), Option<(String, i64)>)>,
}

impl Commit {
    fn of(&mut self, root: String) -> Option<(String, String, i64)> {
        let (dir, head) = head_of(&root)?;
        let log = std::fs::metadata(dir.join("logs").join("HEAD")).map_or(0, |m| m.len());
        let key = (head, log);
        if self.seen.get(&root).is_none_or(|s| s.0 != key) {
            self.seen.insert(root.clone(), (key, ask_git(&root)));
        }
        let (id, at) = self.seen[&root].1.clone()?;
        Some((root, id, at))
    }
}

/// The short id and the time of the last commit.
fn ask_git(root: &str) -> Option<(String, i64)> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("git").args(["-C", root, "log", "-1", "--format=%h %ct"]).creation_flags(0x0800_0000).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let (id, at) = text.trim().split_once(' ')?;
    Some((id.to_string(), at.parse().ok()?))
}

const I_FOLDER: &str = "\u{E8B7}";
pub const I_MOON: &str = "\u{E708}";

fn pill_label(n: usize) -> String {
    if n == 1 { "1 needs you".into() } else { format!("{n} need you") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_glide_from_their_old_place_and_new_ones_fade_in() {
        let mut side = Side::default();
        assert_eq!(side.drawn(1, 50.0), (50.0, 1.0));
        side.glide = Some((Instant::now(), vec![(1, 10.0)]));
        let (y, a) = side.drawn(1, 50.0);
        assert!(y < 30.0 && a == 1.0, "starts near the old place: {y}");
        assert!(side.drawn(2, 80.0).1 < 0.5, "a new row starts faint");
        assert!(side.moving());
        std::thread::sleep(std::time::Duration::from_millis(320));
        assert_eq!(side.drawn(1, 50.0).0, 50.0);
        assert!(!side.moving(), "nothing keeps drawing afterwards");
    }

    #[test]
    fn ages_are_short_and_quiet_at_first() {
        assert_eq!((short_age(59), long_age(59)), (String::new(), String::new()));
        assert_eq!((short_age(125).as_str(), long_age(125).as_str()), ("2m", "2 min"));
        assert_eq!((short_age(3600).as_str(), long_age(3600).as_str()), ("1h", "1 hour"));
        assert_eq!((short_age(200_000).as_str(), long_age(200_000).as_str()), ("2d", "2 days"));
    }

    #[test]
    fn a_card_grows_from_the_size_it_has() {
        let mut side = Side { big: "b".into(), ..Side::default() };
        assert_eq!((side.bigness("a"), side.bigness("B")), (0.0, 1.0));
        side.grow = Some((Instant::now(), vec![(head_id("a"), 1.0), (head_id("b"), 0.0)]));
        assert!(side.bigness("a") > 0.7 && side.bigness("b") < 0.3 && side.moving());
        std::thread::sleep(std::time::Duration::from_millis(320));
        assert_eq!((side.bigness("a"), side.bigness("b"), side.moving()), (0.0, 1.0, false));
    }

    #[test]
    fn reads_the_branch() {
        assert_eq!(branch_in("ref: refs/heads/fix/login\n").as_deref(), Some("fix/login"));
        assert_eq!(branch_in("0123456789abcdef0123456789abcdef01234567\n").as_deref(), Some("0123456"));
        assert_eq!(branch_in(""), None);
    }

    #[test]
    fn header_ids_ignore_case_and_never_match_a_tab() {
        assert_eq!(head_id("J:\\Work\\App"), head_id("j:\\work\\app"));
        assert_ne!(head_id("a"), head_id("b"));
        assert_ne!(head_id("a") & 1 << 63, 0);
        assert_eq!((TAB_ROW | 12345) & 1 << 63, 0);
    }
}
