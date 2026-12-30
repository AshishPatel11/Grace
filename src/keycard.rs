//! All keyboard shortcuts on one card: F1, or the ☰ menu > Keyboard shortcuts.
//!
//! A drawn keyboard shows what each key does together with Ctrl, Ctrl+Shift and so on. Hold these
//! keys and the picture follows. A pressed shortcut only tells what it does. "All" and the search
//! show the same as a list. `ALL` is the one place for it: a new shortcut in `App::on_key` needs a
//! line here.

use std::time::Instant;

use serde_json::json;

use crate::app::App;
use crate::gfx::Gfx;
use crate::input::*;
use crate::layout::Rect;
use crate::settings::{close_x, ease, plate, search_field, warm_plate, QUIET};
use crate::theme::*;

const GLIDE_MS: f32 = 260.0;
const FADE_MS: f32 = 170.0;
const SCROLL_MS: f32 = 180.0;
/// The hover keys of the card (fade.rs).
const KEY: u64 = 20 << 40;
const ROW: f32 = 30.0;
const HEAD: f32 = 34.0;
/// How wide the keyboard is, in keys: 15, a gap, and the 3 next to Enter.
const UNITS: f32 = 18.3;
/// How high it is, in keys: the row of F1 is lower.
const ROWS: f32 = 5.68;

const VK_F5: u16 = 0x74;
const VK_RMENU: u16 = 0xA5;
/// The key above Tab is another one on each keyboard, so it is looked up.
const OVER_TAB: u16 = 0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum On {
    Ctrl,
    CtrlShift,
    CtrlAlt,
    /// Shift, Alt, or a key by itself.
    Other,
    All,
}

const LAYERS: [(On, &str); 5] = [(On::CtrlShift, "Ctrl + Shift"), (On::Ctrl, "Ctrl"), (On::CtrlAlt, "Ctrl + Alt"), (On::Other, "Other"), (On::All, "All")];

const GROUPS: [&str; 6] = ["Tabs and projects", "Chats", "Panes", "Text", "In an open file", "Grace"];
const TABS: usize = 0;
const CHATS: usize = 1;
const PANES: usize = 2;
const TEXTS: usize = 3;
const FILES: usize = 4;
const GRACE: usize = 5;

struct Shortcut {
    on: On,
    /// For `On::Other`: the key you hold.
    with: &'static str,
    vk: u16,
    /// The last one of a row of keys like 1 to 9.
    to: u16,
    /// On the drawn key, `|` starts the second line. # is the number of the key.
    short: &'static str,
    group: usize,
    what: &'static str,
    more: &'static str,
}

const fn many(on: On, vk: u16, to: u16, short: &'static str, group: usize, what: &'static str, more: &'static str) -> Shortcut {
    Shortcut { on, with: "", vk, to, short, group, what, more }
}

const fn cs(vk: u16, short: &'static str, group: usize, what: &'static str, more: &'static str) -> Shortcut {
    many(On::CtrlShift, vk, vk, short, group, what, more)
}

const fn c(vk: u16, short: &'static str, group: usize, what: &'static str, more: &'static str) -> Shortcut {
    many(On::Ctrl, vk, vk, short, group, what, more)
}

const fn ca(vk: u16, short: &'static str, group: usize, what: &'static str, more: &'static str) -> Shortcut {
    many(On::CtrlAlt, vk, vk, short, group, what, more)
}

const fn other(with: &'static str, vk: u16, short: &'static str, group: usize, what: &'static str, more: &'static str) -> Shortcut {
    Shortcut { on: On::Other, with, vk, to: vk, short, group, what, more }
}

const T_: u16 = b'T' as u16;

static ALL: [Shortcut; 57] = [
    cs(T_, "New tab", TABS, "New tab", "Settings > New tabs says what it opens"),
    cs(VK_SPACE, "Menu", TABS, "Open the menu next to +", "PowerShell and other tabs, your accounts, Git and the settings"),
    cs(b'W' as u16, "Close", TABS, "Close the pane, or the tab", "Closing a chat does not delete it. Ctrl+Shift+P finds it again"),
    c(VK_TAB, "Next tab", TABS, "Next tab", "Of this project"),
    cs(VK_TAB, "Tab|before", TABS, "The tab before", "Of this project"),
    many(On::Ctrl, 0x31, 0x38, "Tab #", TABS, "Go to a tab by its number", "The place it has at the top"),
    c(0x39, "Last tab", TABS, "Go to the last tab", ""),
    cs(VK_PRIOR, "Tab to|left", TABS, "Move the tab to the left", ""),
    cs(VK_NEXT, "Tab to|right", TABS, "Move the tab to the right", ""),
    cs(b'R' as u16, "Rename", TABS, "Rename the tab", "A double click on it does the same"),
    c(OVER_TAB, "Next|project", TABS, "Next project", ""),
    cs(OVER_TAB, "Project|before", TABS, "The project before", ""),
    many(On::CtrlShift, 0x31, 0x39, "Project|#", TABS, "Go to a project by its number", "The place it has in the sidebar"),
    cs(b'B' as u16, "Sidebar", TABS, "Show or hide the sidebar", ""),
    cs(b'A' as u16, "Needs|you", CHATS, "Go to the next chat that needs you", "Claude asks something there, or it is done. Press it again for the one after it"),
    cs(b'O' as u16, "Other|folder", CHATS, "Claude in another folder", "In a new tab"),
    cs(b'P' as u16, "Old|chats", CHATS, "Find an old chat", "It searches all Claude Code chats on this PC"),
    cs(b'I' as u16, "Rich|input", CHATS, "Open or close Rich input", "A box under the chat where you write like in a text editor"),
    cs(b'M' as u16, "Mic", CHATS, "Mic on or off", "You talk, and Grace types. Esc stops it, too"),
    other("Hold", VK_RMENU, "Hold|Talk", CHATS, "Talk while you hold it", "Let go, and Grace types what you said"),
    other("Shift", VK_RETURN, "Shift|New line", CHATS, "New line in your message", "Enter alone sends it"),
    c(VK_UP, "Older|text", CHATS, "What you sent before", "In Rich input"),
    c(VK_DOWN, "Newer|text", CHATS, "Back to what you sent later", "In Rich input"),
    cs(b'D' as u16, "Split|right", PANES, "Split to the right", "Two panes next to each other in one tab"),
    cs(b'E' as u16, "Split|down", PANES, "Split down", "Two panes, one under the other"),
    cs(b'Z' as u16, "Full|size", PANES, "One pane in full size, and back", ""),
    ca(VK_LEFT, "Pane|left", PANES, "Go to the pane on the left", ""),
    ca(VK_RIGHT, "Pane|right", PANES, "Go to the pane on the right", ""),
    ca(VK_UP, "Pane|above", PANES, "Go to the pane above", ""),
    ca(VK_DOWN, "Pane|below", PANES, "Go to the pane below", ""),
    c(b'C' as u16, "Copy", TEXTS, "Copy what you selected", "With nothing selected it goes to the program, and stops what runs there"),
    cs(b'C' as u16, "Copy", TEXTS, "Copy what you selected", ""),
    c(b'V' as u16, "Paste", TEXTS, "Paste", "A picture, too"),
    cs(b'V' as u16, "Paste", TEXTS, "Paste", ""),
    other("Shift", VK_INSERT, "Shift|Paste", TEXTS, "Paste", ""),
    cs(b'F' as u16, "Find", TEXTS, "Find a word in this tab", "Enter goes to the match before, Shift+Enter to the next one"),
    other("Shift", VK_PRIOR, "Shift|Scroll", TEXTS, "Scroll one page up", ""),
    other("Shift", VK_NEXT, "Shift|Scroll", TEXTS, "Scroll one page down", ""),
    cs(VK_HOME, "To the|top", TEXTS, "Scroll to the top", ""),
    cs(VK_END, "To the|end", TEXTS, "Scroll to the end", ""),
    c(VK_OEM_PLUS, "Bigger", TEXTS, "Bigger text", "Until you close Grace. Settings > Look changes it for good"),
    c(VK_OEM_MINUS, "Smaller", TEXTS, "Smaller text", "Until you close Grace. Settings > Look changes it for good"),
    c(0x30, "Normal|size", TEXTS, "Text in its normal size", ""),
    c(b'F' as u16, "Find", FILES, "Find a word in the file", ""),
    c(b'G' as u16, "Go to|line", FILES, "Go to a line", ""),
    c(b'L' as u16, "Into|chat", FILES, "Put the selected lines into the chat", ""),
    c(b'W' as u16, "Close", FILES, "Close the file", ""),
    c(VK_NEXT, "Next|file", FILES, "Next file", ""),
    c(VK_PRIOR, "File|before", FILES, "The file before", ""),
    other("Alt", VK_DOWN, "Alt|Change", FILES, "Next change since the last commit", ""),
    other("Alt", VK_UP, "Alt|Change", FILES, "The change before", "Since the last commit"),
    other("Alt", b'Z' as u16, "Alt|Wrap", FILES, "Wrap long lines, or not", ""),
    c(b'P' as u16, "Open|a file", GRACE, "Open a file of this project", "Type a part of its name"),
    cs(b'G' as u16, "Git", GRACE, "Git", "Commits and branches. You can commit and push there, too"),
    other("", VK_F5, "Look", GRACE, "Look again for changes", "On the Git page"),
    c(VK_OEM_COMMA, "Settings", GRACE, "Settings", ""),
    other("", VK_F1, "Keys", GRACE, "This page", ""),
];

impl Shortcut {
    fn at(&self) -> (u16, u16) {
        if self.vk == OVER_TAB { (key_over_tab(), key_over_tab()) } else { (self.vk, self.to) }
    }

    fn is(&self, vk: u16) -> bool {
        let (a, b) = self.at();
        (a..=b).contains(&vk)
    }

    /// The keys as they are printed on a keyboard.
    fn caps(&self) -> Vec<String> {
        let hold: &[&str] = match self.on {
            On::Ctrl => &["Ctrl"],
            On::CtrlShift => &["Ctrl", "Shift"],
            On::CtrlAlt => &["Ctrl", "Alt"],
            _ if self.with.is_empty() => &[],
            _ => &[self.with],
        };
        let (a, b) = self.at();
        let last = if a == b { name(a) } else { format!("{} to {}", name(a), name(b)) };
        hold.iter().map(|s| s.to_string()).chain([last]).collect()
    }

    fn fits(&self, q: &str) -> bool {
        let keys = self.caps().join("+").to_lowercase();
        let say = format!("{} {} {}", self.what, self.more, GROUPS[self.group]).to_lowercase();
        say.contains(q) || keys.contains(&q.replace(' ', "+")) || keys.contains(q)
    }
}

fn name(vk: u16) -> String {
    let named = match vk {
        VK_TAB => "Tab",
        VK_RETURN => "Enter",
        VK_SPACE => "Space",
        VK_ESCAPE => "Esc",
        VK_BACK => "Back",
        VK_PRIOR => "PgUp",
        VK_NEXT => "PgDn",
        VK_HOME => "Home",
        VK_END => "End",
        VK_INSERT => "Ins",
        VK_DELETE => "Del",
        VK_LEFT => "←",
        VK_RIGHT => "→",
        VK_UP => "↑",
        VK_DOWN => "↓",
        VK_RMENU => "Right Alt",
        VK_F1..=VK_F12 => return format!("F{}", vk - VK_F1 + 1),
        _ => return key_letter(vk).map_or(String::new(), |c| c.to_uppercase().collect()),
    };
    named.into()
}

fn find(on: On, vk: u16, with: &str) -> Option<usize> {
    ALL.iter().position(|s| s.on == on && s.is(vk) && (on != On::Other || s.with == with))
}

/// One key of the drawn keyboard: where it stands (in keys), and which one it is.
struct Cap {
    r: Rect,
    vk: u16,
    /// Shift, Ctrl and the like have a name and no shortcut of their own.
    name: &'static str,
}

fn keyboard() -> Vec<Cap> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{MapVirtualKeyW, MAPVK_VSC_TO_VK};
    let vk = |scan: u32| unsafe { MapVirtualKeyW(scan, MAPVK_VSC_TO_VK) as u16 };
    let mut out = Vec::new();
    let mut put = |row: f32, x: f32, w: f32, vk: u16, name: &'static str| {
        let (y, h) = if row == 0.0 { (0.0, 0.62) } else { (row - 0.32, 1.0) };
        out.push(Cap { r: Rect::new(x, y, w, h), vk, name });
    };
    put(0.0, 0.0, 1.0, VK_ESCAPE, "");
    for i in 0..12u16 {
        put(0.0, 2.0 + i as f32 + (i / 4) as f32 * 0.5, 1.0, VK_F1 + i, "");
    }
    // Which letter a place has depends on your keyboard, so Windows says it.
    let mut line = |row: f32, start: f32, scans: std::ops::RangeInclusive<u32>| {
        for (i, s) in scans.enumerate() {
            put(row, start + i as f32, 1.0, vk(s), "");
        }
    };
    line(1.0, 0.0, 0x29..=0x29);
    line(1.0, 1.0, 0x02..=0x0D);
    line(2.0, 1.5, 0x10..=0x1B);
    line(3.0, 1.75, 0x1E..=0x28);
    line(4.0, 2.25, 0x2C..=0x35);
    put(1.0, 13.0, 2.0, VK_BACK, "");
    put(2.0, 0.0, 1.5, VK_TAB, "");
    put(2.0, 13.5, 1.5, vk(0x2B), "");
    put(3.0, 0.0, 1.75, 0, "Caps");
    put(3.0, 12.75, 2.25, VK_RETURN, "");
    put(4.0, 0.0, 2.25, 0, "Shift");
    put(4.0, 12.25, 2.75, 0, "Shift");
    for (x, w, vk, name) in [
        (0.0, 1.5, 0, "Ctrl"),
        (1.5, 1.25, 0, "Win"),
        (2.75, 1.25, 0, "Alt"),
        (4.0, 6.25, VK_SPACE, ""),
        (10.25, 1.5, VK_RMENU, "Right Alt"),
        (11.75, 1.25, 0, "Win"),
        (13.0, 2.0, 0, "Ctrl"),
    ] {
        put(5.0, x, w, vk, name);
    }
    for (i, (a, b)) in [(VK_INSERT, VK_DELETE), (VK_HOME, VK_END), (VK_PRIOR, VK_NEXT)].into_iter().enumerate() {
        put(1.0, 15.3 + i as f32, 1.0, a, "");
        put(2.0, 15.3 + i as f32, 1.0, b, "");
    }
    put(4.0, 16.3, 1.0, VK_UP, "");
    for (i, v) in [VK_LEFT, VK_DOWN, VK_RIGHT].into_iter().enumerate() {
        put(5.0, 15.3 + i as f32, 1.0, v, "");
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Layer(usize),
    Close,
    Key(usize),
}

impl Hit {
    fn id(self) -> u64 {
        KEY + match self {
            Hit::Close => 1,
            Hit::Layer(i) => 10 + i as u64,
            Hit::Key(i) => 100 + i as u64,
        }
    }
}

pub struct Card {
    on: On,
    query: String,
    /// The shortcut you pressed, or the one under the mouse.
    pressed: Option<usize>,
    over: Option<usize>,
    keys: Vec<Cap>,
    /// Is there room for the keyboard.
    board: bool,
    scroll: f32,
    from: f32,
    moved: Instant,
    since: Instant,
    rect: Rect,
    area: Rect,
    high: f32,
    hits: Vec<(Rect, Hit)>,
}

impl Card {
    fn drawn(&self) -> f32 {
        self.scroll + (self.from - self.scroll) * (1.0 - ease(self.moved, SCROLL_MS))
    }

    fn go(&mut self, to: f32) {
        let to = to.clamp(0.0, (self.high - self.area.h).max(0.0));
        if (to - self.scroll).abs() > 0.5 {
            self.from = self.drawn();
            self.moved = Instant::now();
            self.scroll = to;
        }
    }

    fn show(&mut self, on: On) {
        if self.on != on {
            self.on = on;
            (self.scroll, self.from) = (0.0, 0.0);
            (self.pressed, self.over) = (None, None);
            self.hits.clear();
        }
    }

    fn is_list(&self) -> bool {
        !self.board || self.on == On::All || !self.query.is_empty()
    }

    fn search(&mut self) {
        (self.scroll, self.from) = (0.0, 0.0);
        (self.pressed, self.over) = (None, None);
        self.hits.clear();
    }
}

/// Keys as small caps, from `x` on. Returns where they end.
pub fn caps(g: &Gfx, keys: &[String], x: f32, cy: f32, draw: bool) -> f32 {
    let s = g.scale;
    let mut x = x;
    for k in keys {
        let w = (g.measure(k, &g.ui_small) + 13.0 * s).max(22.0 * s).round();
        if draw {
            let r = Rect::new(x.round(), (cy - 10.5 * s).round(), w, (21.0 * s).round());
            g.round(r, 5.5 * s, HEAD_TEXT, 0.07);
            g.lit_edge(r, 5.5 * s, 0.16, 0.05, 1.0, 1.0);
            g.text(k, &g.ui_small_center, r, TEXT);
        }
        x += w + 4.0 * s;
    }
    x - 4.0 * s
}

impl App {
    /// Opens the card, or closes it.
    pub fn keycard_open(&mut self) {
        if self.ui.keycard.take().is_some() {
            self.invalidate();
            return;
        }
        self.close_menu();
        self.hover_fade.set(0);
        let now = Instant::now();
        self.ui.keycard = Some(Card {
            on: On::CtrlShift,
            query: String::new(),
            pressed: None,
            over: None,
            keys: keyboard(),
            board: true,
            scroll: 0.0,
            from: 0.0,
            moved: now,
            since: now,
            rect: Rect::default(),
            area: Rect::default(),
            high: 0.0,
            hits: Vec::new(),
        });
        self.invalidate();
    }

    /// Ctrl, Shift or Alt goes down: the picture follows.
    pub fn keycard_hold(&mut self, ctrl: bool, shift: bool, alt: bool) {
        let Some(c) = self.ui.keycard.as_mut().filter(|c| !c.is_list()) else { return };
        if ctrl {
            c.show(if alt { On::CtrlAlt } else if shift { On::CtrlShift } else { On::Ctrl });
            self.invalidate();
        }
    }

    /// Some(true): used. Some(false): it makes a letter (`keycard_char`). None: the card is not open.
    pub fn keycard_key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> Option<bool> {
        self.ui.keycard.as_ref()?;
        self.invalidate();
        let c = self.ui.keycard.as_mut()?;
        // A shortcut says what it does, and does nothing.
        let on = match (ctrl, shift, alt) {
            (true, true, false) => Some(On::CtrlShift),
            (true, false, false) => Some(On::Ctrl),
            (true, false, true) => Some(On::CtrlAlt),
            (false, true, false) | (false, false, true) => Some(On::Other),
            _ => None,
        };
        let known = on.and_then(|on| Some((on, find(on, vk, if shift { "Shift" } else { "Alt" })?)));
        if let Some((on, i)) = known {
            if c.is_list() {
                c.pressed = Some(i);
            } else {
                c.show(on);
                (c.pressed, c.over) = (Some(i), None);
            }
            return Some(true);
        }
        let page = c.area.h * 0.85;
        let step = |by: usize, c: &Card| LAYERS[(LAYERS.iter().position(|l| l.0 == c.on).unwrap_or(0) + by) % LAYERS.len()].0;
        match vk {
            VK_ESCAPE if !c.query.is_empty() => {
                c.query.clear();
                c.search();
            }
            VK_ESCAPE | VK_F1 => self.ui.keycard = None,
            VK_BACK => {
                if ctrl {
                    c.query.clear();
                } else {
                    c.query.pop();
                }
                c.search();
            }
            VK_TAB | VK_RIGHT if c.query.is_empty() => c.show(step(1, c)),
            VK_LEFT if c.query.is_empty() => c.show(step(LAYERS.len() - 1, c)),
            VK_DOWN => c.go(c.scroll + 60.0 * self.gfx.scale),
            VK_UP => c.go(c.scroll - 60.0 * self.gfx.scale),
            VK_NEXT => c.go(c.scroll + page),
            VK_PRIOR => c.go(c.scroll - page),
            // AltGr comes as Ctrl+Alt, and types letters.
            _ if ctrl != alt => {}
            _ => return Some(false),
        }
        Some(true)
    }

    pub fn keycard_char(&mut self, s: &str) -> bool {
        let Some(c) = &mut self.ui.keycard else { return false };
        // A space at the start would turn the page into a list for nothing.
        if !s.chars().any(|c| c.is_control()) && !(c.query.is_empty() && s == " ") {
            c.query.push_str(s);
            c.search();
            self.invalidate();
        }
        true
    }

    pub fn keycard_mouse(&mut self, x: f32, y: f32, button: u8) -> bool {
        let Some(c) = &mut self.ui.keycard else { return false };
        let hit = c.hits.iter().find(|h| h.0.contains(x, y)).map(|h| h.1);
        if !c.rect.contains(x, y) || (button == 0 && hit == Some(Hit::Close)) {
            self.ui.keycard = None;
        } else if button == 0 {
            match hit {
                Some(Hit::Layer(i)) => {
                    c.query.clear();
                    c.show(LAYERS[i].0);
                }
                Some(Hit::Key(i)) => c.pressed = Some(i),
                _ => {}
            }
        }
        self.invalidate();
        true
    }

    pub fn keycard_wheel(&mut self, delta: i16) -> bool {
        let s = self.gfx.scale;
        let Some(c) = &mut self.ui.keycard else { return false };
        if c.is_list() {
            c.go(c.scroll - delta as f32 / 120.0 * 3.0 * ROW * s);
        }
        self.invalidate();
        true
    }

    /// The key under the mouse is explained at the bottom. True while the card is open.
    pub fn keycard_hover(&mut self, x: f32, y: f32) -> bool {
        let Some(c) = &mut self.ui.keycard else { return false };
        let hit = c.hits.iter().find(|h| h.0.contains(x, y)).map(|h| h.1);
        let over = if let Some(Hit::Key(i)) = hit { Some(i) } else { None };
        let key = hit.map_or(0, |h| h.id());
        if over != c.over || !self.hover_fade.on(key) {
            c.over = over;
            self.hover_fade.set(key);
            self.invalidate();
        }
        true
    }

    pub fn keycard_cursor(&self, x: f32, y: f32) -> Option<u16> {
        let c = self.ui.keycard.as_ref()?;
        Some(if c.hits.iter().any(|h| h.0.contains(x, y) && !matches!(h.1, Hit::Key(_))) { 2 } else { 0 })
    }

    pub fn paint_keycard(&mut self) {
        let Some(mut c) = self.ui.keycard.take() else { return };
        let g = &self.gfx;
        let s = g.scale;
        let px = |n: f32| (n * s).round();
        let (w, h) = self.client();
        let (up, seen) = (ease(c.since, GLIDE_MS), ease(c.since, FADE_MS));
        g.fill_a(Rect::new(0.0, 0.0, w, h), BAR, 0.55 * seen);
        let pad = px(24.0);
        let (head, foot) = (px(66.0), px(84.0));
        let (room_w, room_h) = (w - px(24.0), h - self.bar_h() - px(20.0));
        // As big as a key can be here (width, height). Too small for its words: then only the list.
        let u = (60.0 * s).min((room_w - 2.0 * pad) / UNITS).floor();
        let v = (60.0 * s).min((room_h - head - foot - px(16.0)) / ROWS).floor();
        c.board = u >= 54.0 * s && v >= 55.0 * s;
        let (wide, high) = if c.board {
            ((UNITS * u).round() + 2.0 * pad, head + (ROWS * v).round() + px(16.0) + foot)
        } else {
            (px(640.0).min(room_w), px(610.0).min(room_h).max(px(240.0)))
        };
        let at = Rect::new(((w - wide) / 2.0).round(), (((h - high) * 0.45).max(self.bar_h() + px(8.0)) + (1.0 - up) * 8.0 * s).round(), wide, high);
        c.rect = at;
        if seen < 1.0 {
            g.begin_layer(at.inset(-40.0 * s), seen);
        }
        crate::menu::surface(g, at);
        c.hits.clear();
        let lit = |h: Hit| self.hover_fade.amount(h.id());

        // The heading, which keys you hold, the search and the ×.
        let x = Rect::new(at.right() - pad - px(24.0), at.y + px(18.0), px(28.0), px(28.0));
        close_x(g, x, lit(Hit::Close));
        c.hits.push((x, Hit::Close));
        let title = "Keyboard shortcuts";
        let tw = g.measure(title, &g.ui_title).ceil();
        g.text(title, &g.ui_title, Rect::new(at.x + pad, at.y + px(18.0), tw + 2.0, px(28.0)), HEAD_TEXT);
        let mut end = at.x + pad + tw + px(20.0);
        if c.board {
            let ws: Vec<f32> = LAYERS.iter().map(|l| (g.measure(l.1, &g.ui) + px(24.0)).round()).collect();
            let all = Rect::new(end, at.y + px(16.0), ws.iter().sum::<f32>() + px(6.0), px(32.0));
            g.round(all, 9.0 * s, BG, 0.6);
            g.lit_edge(all, 9.0 * s, 0.05, 0.08, 1.0, 1.0);
            let mut sx = all.x + px(3.0);
            for (i, (on, name)) in LAYERS.iter().enumerate() {
                let r = Rect::new(sx, all.y + px(3.0), ws[i], all.h - px(6.0));
                sx += ws[i];
                let now = if c.query.is_empty() { c.on == *on } else { *on == On::All };
                g.round(r, 7.0 * s, HEAD_TEXT, if now { 0.11 } else { 0.05 * lit(Hit::Layer(i)) });
                g.text(name, &g.ui_center, r, if now { HEAD_TEXT } else { QUIET.mix(HEAD_TEXT, 0.7 * lit(Hit::Layer(i))) });
                c.hits.push((r, Hit::Layer(i)));
            }
            end = all.right() + px(14.0);
        }
        let fw = px(210.0).min(x.x - px(10.0) - end);
        if fw > px(80.0) {
            search_field(g, Rect::new(x.x - px(10.0) - fw, at.y + px(16.0), fw, px(32.0)), &c.query, "Search");
        }

        let area = Rect::new(at.x + pad, at.y + head, at.w - 2.0 * pad, at.h - head - foot - px(8.0));
        c.area = area;
        if c.is_list() {
            self.paint_key_list(&mut c, area);
        } else {
            self.paint_keyboard(&mut c, area, u, v);
        }
        self.paint_key_words(&c, Rect::new(at.x + pad, at.bottom() - foot + px(2.0), at.w - 2.0 * pad, foot - px(22.0)));
        crate::menu::surface_edge(g, at);
        if seen < 1.0 {
            g.end_fade();
        }
        if seen < 1.0 || up < 1.0 || (c.drawn() - c.scroll).abs() > 0.3 {
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), crate::app::TIMER_ANIM, 15, None);
            }
        }
        self.ui.keycard = Some(c);
    }

    fn paint_keyboard(&self, c: &mut Card, area: Rect, u: f32, v: f32) {
        let g = &self.gfx;
        let s = g.scale;
        let px = |n: f32| (n * s).round();
        let gap = px(5.0);
        for k in &c.keys {
            let (x, y) = ((area.x + k.r.x * u).round(), (area.y + k.r.y * v).round());
            let r = Rect::new(x, y, ((k.r.x + k.r.w) * u + area.x - gap).round() - x, ((k.r.y + k.r.h) * v + area.y - gap).round() - y);
            let held = match k.name {
                "Ctrl" => matches!(c.on, On::Ctrl | On::CtrlShift | On::CtrlAlt),
                "Shift" => c.on == On::CtrlShift,
                "Alt" => c.on == On::CtrlAlt,
                _ => false,
            };
            let does = if k.vk == 0 { None } else { ALL.iter().position(|a| a.on == c.on && a.is(k.vk)) };
            let name = if k.name.is_empty() { name(k.vk) } else { k.name.to_string() };
            let low = k.r.h < 1.0;
            let label = Rect::new(r.x + px(7.0), r.y + if low { px(2.0) } else { px(4.0) }, r.w - px(9.0), px(if low { 14.0 } else { 18.0 }));
            let Some(i) = does else {
                if held {
                    warm_plate(g, r, 0.0);
                    g.text(&name, &g.ui_sub_bold, label, HEAD_TEXT);
                } else {
                    g.round(r, 8.0 * s, HEAD_TEXT, 0.012);
                    g.lit_edge(r, 8.0 * s, 0.035, 0.025, 1.0, 1.0);
                    g.text(&name, if low { &g.ui_small } else { &g.ui_sub }, label, TEXT_DIM.mix(BG, 0.42));
                }
                continue;
            };
            let glow = self.hover_fade.amount(Hit::Key(i).id());
            if c.pressed == Some(i) && c.over.is_none() {
                warm_plate(g, r, 0.0);
            } else {
                plate(g, r, 0.35 + glow);
            }
            g.text(&name, if low { &g.ui_small } else { &g.ui_sub_bold }, label, HEAD_TEXT);
            let sc = &ALL[i];
            let short = sc.short.replace('#', &name);
            let lines: Vec<&str> = short.split('|').collect();
            // What works only in a file is quieter.
            let ink = if sc.group == FILES { QUIET } else { ACCENT };
            for (n, l) in lines.iter().enumerate() {
                let up = (lines.len() - n) as f32 * 13.0 + if low { 2.0 } else { 5.0 };
                let hold = c.on == On::Other && lines.len() > 1 && n == 0;
                g.text(l, &g.ui_small, Rect::new(label.x, r.bottom() - px(up), label.w + px(1.0), px(13.0)), if hold { TEXT_DIM } else { ink });
            }
            c.hits.push((r, Hit::Key(i)));
        }
        c.high = 0.0;
    }

    fn paint_key_list(&self, c: &mut Card, area: Rect) {
        let g = &self.gfx;
        let s = g.scale;
        let px = |n: f32| (n * s).round();
        let q = c.query.trim().to_lowercase();
        let groups: Vec<(usize, Vec<usize>)> =
            (0..GROUPS.len()).map(|n| (n, (0..ALL.len()).filter(|i| ALL[*i].group == n && ALL[*i].fits(&q)).collect::<Vec<_>>())).filter(|x| !x.1.is_empty()).collect();
        let cols = if area.w >= px(760.0) { 2 } else { 1 };
        let gap = px(36.0);
        let cw = ((area.w - gap * (cols - 1) as f32) / cols as f32).floor();
        // Each group goes where there is less so far.
        let mut ends = vec![0.0f32; cols];
        let top = (area.y - c.drawn()).round();
        g.clip(area);
        let mut hits = Vec::new();
        for (n, rows) in &groups {
            let col = (0..cols).min_by(|a, b| ends[*a].total_cmp(&ends[*b])).unwrap_or(0);
            let x = area.x + col as f32 * (cw + gap);
            let mut y = top + ends[col];
            ends[col] += px(HEAD) + rows.len() as f32 * px(ROW) + px(10.0);
            g.text(GROUPS[*n], &g.ui_sub_bold, Rect::new(x + px(8.0), y + px(8.0), cw, px(HEAD) - px(10.0)), ACCENT.mix(BG, 0.12));
            y += px(HEAD);
            for i in rows {
                let r = Rect::new(x, y, cw, px(ROW));
                y += r.h;
                if r.bottom() < area.y || r.y > area.bottom() {
                    continue;
                }
                let glow = self.hover_fade.amount(Hit::Key(*i).id());
                let light = if c.pressed == Some(*i) { 0.07 } else { 0.05 * glow };
                g.round(r, 7.0 * s, HEAD_TEXT, light);
                let keys = ALL[*i].caps();
                let kw = caps(g, &keys, 0.0, 0.0, false);
                caps(g, &keys, r.right() - px(8.0) - kw, r.cy(), true);
                g.text(ALL[*i].what, &g.ui, Rect::new(r.x + px(8.0), r.y, r.w - kw - px(28.0), r.h), TEXT.mix(HEAD_TEXT, 0.5 * glow));
                let part = Rect::new(r.x, r.y.max(area.y), r.w, r.bottom().min(area.bottom()) - r.y.max(area.y));
                hits.push((part, Hit::Key(*i)));
            }
        }
        if groups.is_empty() {
            g.text("No shortcut has these words.", &g.ui, Rect::new(area.x, area.y, area.w, px(40.0)), TEXT_DIM);
        }
        g.unclip();
        c.hits.extend(hits);
        c.high = ends.iter().fold(0.0, |a, b| a.max(*b));
        c.scroll = c.scroll.clamp(0.0, (c.high - area.h).max(0.0));
        if c.high > area.h + 1.0 {
            let bar = (area.h * area.h / c.high).max(24.0 * s);
            let y = area.y + (area.h - bar) * (c.drawn() / (c.high - area.h)).clamp(0.0, 1.0);
            g.round(Rect::new(area.right() + px(10.0), y, px(4.0), bar), 2.0 * s, TEXT_DIM, 0.4);
        }
    }

    /// What the shortcut under the mouse does, or the one you pressed.
    fn paint_key_words(&self, c: &Card, r: Rect) {
        let g = &self.gfx;
        let s = g.scale;
        let px = |n: f32| (n * s).round();
        g.round(r, 11.0 * s, HEAD_TEXT, 0.028);
        g.lit_edge(r, 11.0 * s, 0.075, 0.05, 1.0, 1.0);
        let (x, what, more) = match c.over.or(c.pressed).map(|i| &ALL[i]) {
            Some(a) => {
                let end = caps(g, &a.caps(), r.x + px(18.0), r.cy(), true);
                let more = if a.group == FILES { ["In an open file", a.more].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(". ") } else { a.more.to_string() };
                (end + px(18.0), a.what, more)
            }
            None if c.is_list() => (r.x + px(18.0), "Press a shortcut, and it is explained here", "It does nothing while this page is open".to_string()),
            None => (r.x + px(18.0), "Hold Ctrl or Shift, or point at a key", "A shortcut you press is explained here. It does nothing while this page is open".to_string()),
        };
        let line = |y: f32, h: f32| Rect::new(x, y, r.right() - x - px(14.0), h);
        if more.is_empty() {
            g.text(what, &g.ui_bold, line(r.y, r.h), HEAD_TEXT);
        } else {
            g.text(what, &g.ui_bold, line(r.cy() - px(20.0), px(20.0)), HEAD_TEXT);
            g.text(&more, &g.ui_sub, line(r.cy() + px(1.0), px(18.0)), QUIET);
        }
    }

    /// For the tests.
    pub fn keycard_state(&self) -> serde_json::Value {
        let Some(c) = &self.ui.keycard else { return json!({"ok": true, "open": false}) };
        json!({
            "ok": true, "open": true, "layer": LAYERS.iter().find(|l| l.0 == c.on).map(|l| l.1), "list": c.is_list(), "board": c.board, "query": c.query,
            "says": c.over.or(c.pressed).map(|i| ALL[i].what),
            "keys": c.hits.iter().filter_map(|(r, h)| if let Hit::Key(i) = h { Some(json!([ALL[*i].what, r.cx(), r.cy()])) } else { None }).collect::<Vec<_>>(),
            "layers": c.hits.iter().filter_map(|(r, h)| if let Hit::Layer(i) = h { Some(json!([LAYERS[*i].1, r.cx(), r.cy()])) } else { None }).collect::<Vec<_>>(),
            "close": c.hits.iter().find(|h| h.1 == Hit::Close).map(|h| [h.0.cx(), h.0.cy()]),
            "scroll": c.scroll, "high": c.high, "rect": [c.rect.x, c.rect.y, c.rect.w, c.rect.h],
            "moving": ease(c.since, GLIDE_MS) < 1.0 || (c.drawn() - c.scroll).abs() > 0.3,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_key_stands_twice() {
        for (i, a) in ALL.iter().enumerate() {
            assert!(!a.what.is_empty() && !a.short.is_empty() && a.on != On::All);
            assert!(a.short.split('|').count() <= 2 && a.short.split('|').all(|l| l.len() <= 9), "{}", a.short);
            // In a file the same keys can do something else, and only there.
            let same = ALL[i + 1..].iter().find(|b| b.on == a.on && b.with == a.with && b.vk <= a.to && a.vk <= b.to);
            assert!(same.is_none(), "{} and {}", a.what, same.map_or("", |b| b.what));
        }
    }

    /// Each one is in the guide, too, and the other way round nothing there is missing here.
    #[test]
    fn the_guide_has_the_same() {
        let guide = include_str!("../docs/GUIDE.md").split("\n## Shortcuts").nth(1).unwrap().split("\n## ").next().unwrap();
        for a in ALL.iter().filter(|a| a.on != On::Other && a.vk != OVER_TAB && a.at().0 == a.at().1) {
            let keys = a.caps();
            let last = keys.last().unwrap();
            let hold = keys[..keys.len() - 1].join("+");
            let line = guide.lines().find(|l| l.contains(&hold) && (l.contains(&format!("+{last}")) || l.contains("+arrow") && "←→↑↓".contains(last.as_str()) || l.contains(&format!(", {last}"))));
            assert!(line.is_some(), "{hold}+{last}: {}", a.what);
        }
    }

    #[test]
    fn finds_by_words_and_by_keys() {
        let hits = |q: &str| ALL.iter().filter(|a| a.fits(q)).map(|a| a.what).collect::<Vec<_>>();
        assert!(hits("rename").contains(&"Rename the tab"));
        assert_eq!(hits("ctrl+shift+a"), ["Go to the next chat that needs you"]);
        assert_eq!(hits("ctrl shift a"), hits("ctrl+shift+a"));
        assert!(hits("no such thing").is_empty());
    }

    #[test]
    fn the_keyboard_has_every_key_once() {
        let keys = keyboard();
        for (i, a) in keys.iter().enumerate() {
            assert!(a.r.right() <= UNITS + 0.01 && a.r.bottom() <= ROWS + 0.01);
            for b in &keys[i + 1..] {
                let apart = a.r.right() <= b.r.x + 0.01 || b.r.right() <= a.r.x + 0.01 || a.r.bottom() <= b.r.y + 0.01 || b.r.bottom() <= a.r.y + 0.01;
                assert!(apart, "{:?} {:?}", (a.vk, a.name), (b.vk, b.name));
            }
        }
        for a in &ALL {
            let (vk, to) = a.at();
            assert!((vk..=to).all(|v| keys.iter().filter(|k| k.vk == v).count() == 1), "{}", a.what);
        }
    }
}
