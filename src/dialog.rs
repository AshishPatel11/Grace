//! Grace's own question box: a title, a few words, and buttons that say what they do. Two places
//! use it, and both draw it with `Laid::draw`, so they look the same:
//!
//! - in the window, it floats over the page ("Close this tab?"). It is `App::ask`; the answer goes
//!   to `App::after_confirm`.
//! - the installer (setup.rs) has no window yet, so there the box is a small window of its own:
//!   `window()`.
//!
//! Enter presses the main button and Esc cancels. Tab and the arrows go through the buttons, Space
//! presses the picked one. Y and N answer too, like in Windows' own boxes.

use std::time::Instant;

use crate::app::{App, Confirmed};
use crate::gfx::{Gfx, Rgb};
use crate::input::*;
use crate::layout::Rect;
use crate::theme::*;

/// The answer "no": the button on the left, Esc, or the window's close button.
pub const CANCEL: i32 = 2;
const TICK: i32 = 3;
/// The only button of a question in the window.
const YES: i32 = 1;

const GLIDE_MS: f32 = 260.0;
const FADE_MS: f32 = 170.0;
/// It goes away faster than it comes: you have answered already.
const LEAVE_MS: f32 = 130.0;
/// The hover keys of the buttons (fade.rs).
const KEY: u64 = 15 << 40;
/// Quiet words on a card (the share card has the same).
const QUIET: Rgb = Rgb::hex(0x9AA1AD);

pub enum Part {
    Text(String),
    /// Lines of code, a folder, a setting: in the terminal's letters, in a darker field.
    Code(Vec<String>),
}

pub struct Button {
    pub id: i32,
    pub label: String,
    /// A second line that says what happens. Buttons with one are as wide as the box.
    pub more: String,
}

pub struct Question {
    /// A letter of the icon font.
    pub icon: &'static str,
    /// It stops or removes something: red, not copper.
    pub stops: bool,
    pub title: String,
    pub parts: Vec<Part>,
    /// The first one is the main button.
    pub buttons: Vec<Button>,
    pub cancel: String,
    pub tick: Option<(String, bool)>,
}

impl Question {
    /// `text`: a blank line starts a new part. A part whose lines start with a tab is code.
    pub fn new(icon: &'static str, title: impl Into<String>, text: &str, yes: &str) -> Question {
        let part = |t: &str| match t.lines().all(|l| l.starts_with('\t')) {
            true => Part::Code(t.lines().map(|l| l[1..].to_string()).collect()),
            false => Part::Text(t.to_string()),
        };
        Question {
            icon,
            stops: false,
            title: title.into(),
            parts: text.split("\n\n").filter(|t| !t.trim().is_empty()).map(part).collect(),
            buttons: vec![Button { id: YES, label: yes.into(), more: String::new() }],
            cancel: "Cancel".into(),
            tick: None,
        }
    }

    /// The same, for something that stops work or takes something away.
    pub fn stop(icon: &'static str, title: impl Into<String>, text: &str, yes: &str) -> Question {
        Question { stops: true, ..Question::new(icon, title, text, yes) }
    }

    /// Everything that can be picked, in the order of the Tab key.
    fn stops_at(&self) -> Vec<i32> {
        let tick = self.tick.iter().map(|_| TICK);
        let list = self.buttons.iter().map(|b| b.id);
        // "Cancel" stands before the main button, but after a list of wide ones.
        match self.wide() {
            true => tick.chain(list).chain([CANCEL]).collect(),
            false => tick.chain([CANCEL]).chain(list).collect(),
        }
    }

    fn wide(&self) -> bool {
        self.buttons.iter().any(|b| !b.more.is_empty())
    }

    fn main(&self) -> i32 {
        self.buttons.first().map_or(CANCEL, |b| b.id)
    }
}

/// Text in lines that fit. A word that is too long (a folder) is cut where the line is full.
fn wrap(text: &str, width: f32, measure: impl Fn(&str) -> f32) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        for l in crate::chrome::wrap(line, width, &measure) {
            let mut l = l.as_str();
            while measure(l) > width && l.chars().count() > 1 {
                let fits = |n: &usize| measure(&l[..*n]) <= width;
                let ends: Vec<usize> = l.char_indices().skip(1).map(|c| c.0).collect();
                let cut = ends[ends.partition_point(fits).saturating_sub(1)];
                out.push(l[..cut].to_string());
                l = &l[cut..];
            }
            out.push(l.to_string());
        }
    }
    out
}

/// Where everything is, counted from the box's own corner.
#[derive(Default)]
pub struct Laid {
    pub w: f32,
    pub h: f32,
    title: Vec<(String, Rect)>,
    /// Lines of text, and lines of code.
    lines: Vec<(String, Rect, bool)>,
    fields: Vec<Rect>,
    /// The buttons and the tick.
    hits: Vec<(i32, Rect)>,
}

impl Laid {
    pub fn new(g: &Gfx, q: &Question, w: f32) -> Laid {
        let s = g.scale;
        let px = |n: f32| (n * s).round();
        let (pad, tile, line) = (px(22.0), px(36.0), px(20.0));
        let x = pad + tile + px(14.0);
        let inner = w - x - pad;
        let mut o = Laid { w, ..Default::default() };

        let title = wrap(&q.title, inner, |t| g.measure(t, &g.ui_title));
        let step = px(23.0);
        // One line stands in the middle of the icon's height.
        let mut y = pad + if title.len() == 1 { ((tile - step) / 2.0).round() } else { 0.0 };
        for t in title {
            o.title.push((t, Rect::new(x, y, inner + 2.0 * s, step)));
            y += step;
        }
        y = y.max(pad + tile) + px(4.0);
        for p in &q.parts {
            match p {
                Part::Text(t) => {
                    for l in wrap(t, inner, |t| g.measure(t, &g.ui)) {
                        o.lines.push((l, Rect::new(x, y, inner + 2.0 * s, line), false));
                        y += line;
                    }
                }
                Part::Code(t) => {
                    let (air, step) = (px(9.0), px(19.0));
                    let r = Rect::new(x, y + px(2.0), inner, t.len() as f32 * step + 2.0 * air);
                    for (i, l) in t.iter().enumerate() {
                        let at = Rect::new(r.x + px(11.0), r.y + air + i as f32 * step, r.w - px(20.0), step);
                        o.lines.push((l.clone(), at, true));
                    }
                    o.fields.push(r);
                    y = r.bottom() + px(2.0);
                }
            }
            y += px(10.0);
        }
        y += px(6.0);
        if q.wide() {
            for b in &q.buttons {
                let more = wrap(&b.more, inner - px(28.0), |t| g.measure(t, &g.ui_sub)).len() as f32;
                let r = Rect::new(x, y, inner, px(12.0) + line + more * px(17.0) + px(11.0));
                o.hits.push((b.id, r));
                y = r.bottom() + px(8.0);
            }
            y += px(6.0);
        }
        if let Some((t, _)) = &q.tick {
            let r = Rect::new(x, y, (g.measure(t, &g.ui) + px(28.0)).min(inner), px(26.0));
            o.hits.push((TICK, r));
            y = r.bottom() + px(12.0);
        }
        let high = px(32.0);
        let mut right = w - pad;
        let mut button = |id: i32, label: &str, o: &mut Laid| {
            let bw = (g.measure(label, &g.ui).round() + px(32.0)).max(px(76.0));
            let r = Rect::new(right - bw, y, bw, high);
            right = r.x - px(8.0);
            o.hits.push((id, r));
        };
        if !q.wide() {
            for b in &q.buttons {
                button(b.id, &b.label, &mut o);
            }
        }
        button(CANCEL, &q.cancel, &mut o);
        o.h = y + high + px(18.0);
        o
    }

    fn at(&self, x: f32, y: f32) -> i32 {
        self.hits.iter().find(|(_, r)| r.contains(x, y)).map_or(0, |h| h.0)
    }

    /// `lit`: how much of its highlight a button shows. `ring`: the one picked with the keyboard.
    fn draw(&self, g: &Gfx, q: &Question, at: (f32, f32), ring: i32, lit: impl Fn(i32) -> f32) {
        let s = g.scale;
        let px = |n: f32| (n * s).round();
        let to = |r: Rect| Rect::new(r.x + at.0, r.y + at.1, r.w, r.h);
        let tint = if q.stops { RED } else { ACCENT };
        let tile = to(Rect::new(px(22.0), px(22.0), px(36.0), px(36.0)));
        g.blend(tile, 9.0 * s, (tint, 0.20), (tint, 0.08), 1.0);
        g.text(q.icon, &g.icons_big, tile, tint.mix(HEAD_TEXT, 0.12));
        for (t, r) in &self.title {
            g.text(t, &g.ui_title, to(*r), HEAD_TEXT);
        }
        for r in &self.fields {
            g.round(to(*r), 7.0 * s, BG, 0.75);
        }
        for (t, r, code) in &self.lines {
            g.text(t, if *code { &g.code_line } else { &g.ui }, to(*r), if *code { FG } else { TEXT });
        }
        for (id, r) in &self.hits {
            let (r, lit) = (to(*r), lit(*id));
            let main = *id == q.main() && !q.buttons.is_empty();
            let col = if main { tint.mix(HEAD_TEXT, 0.45 + 0.35 * lit) } else { TEXT.mix(HEAD_TEXT, 0.7 * lit) };
            if *id == TICK {
                let (t, on) = q.tick.as_ref().map_or(("", false), |t| (t.0.as_str(), t.1));
                let b = Rect::new(r.x, (r.cy() - px(8.0)).round(), px(16.0), px(16.0));
                g.round(b, 4.0 * s, HEAD_TEXT, 0.06 + 0.06 * lit);
                g.outline(b, 4.0 * s, CARD.mix(HEAD_TEXT, 0.30 + 0.15 * lit), 1.0);
                if on {
                    g.round(b, 4.0 * s, ACCENT, 0.22);
                    g.text("\u{E73E}", &g.icons_small, b, ACCENT);
                }
                g.text(t, &g.ui, Rect::new(b.right() + px(10.0), r.y, r.w, r.h), col);
            } else {
                match main {
                    true => g.blend(r, 8.0 * s, (tint, 0.20 + 0.09 * lit), (tint, 0.13 + 0.09 * lit), 1.0),
                    false => g.round(r, 8.0 * s, HEAD_TEXT, 0.05 + 0.06 * lit),
                }
                let b = q.buttons.iter().find(|b| b.id == *id);
                match b.filter(|b| !b.more.is_empty()) {
                    None => g.text(b.map_or(&q.cancel, |b| &b.label), &g.ui_center, r, col),
                    Some(b) => {
                        let (x, w) = (r.x + px(14.0), r.w - px(28.0));
                        g.text(&b.label, &g.ui_bold, Rect::new(x, r.y + px(12.0), w, px(20.0)), col);
                        for (i, l) in wrap(&b.more, w, |t| g.measure(t, &g.ui_sub)).iter().enumerate() {
                            let y = r.y + px(12.0) + px(20.0) + i as f32 * px(17.0);
                            g.text(l, &g.ui_sub, Rect::new(x, y, w + 2.0 * s, px(17.0)), QUIET);
                        }
                    }
                }
            }
            if ring == *id {
                let r = if *id == TICK { Rect::new(r.x - px(6.0), r.y, r.w + px(12.0), r.h) } else { r };
                g.outline(r, 8.0 * s, LINK_HOVER, (1.5 * s).round().max(1.0));
            }
        }
    }
}

/// A question that is open: what is picked, and what the mouse holds down.
pub struct Open {
    pub q: Question,
    laid: Laid,
    /// Where the box is drawn (its left top corner).
    at: (f32, f32),
    pick: i32,
    /// Picked with the keyboard: it has a thin light line around it.
    ring: bool,
    down: i32,
}

impl Open {
    fn new(q: Question) -> Open {
        Open { pick: q.main(), q, laid: Laid::default(), at: (0.0, 0.0), ring: false, down: 0 }
    }

    /// A key. Some: the question is answered with this button.
    fn key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> Option<i32> {
        let list = self.q.stops_at();
        let i = list.iter().position(|b| *b == self.pick).unwrap_or(0);
        let go = |n: usize| list[(i + n) % list.len()];
        match vk {
            _ if alt => return None,
            VK_ESCAPE => return Some(CANCEL),
            VK_RETURN if self.pick == TICK => return Some(self.q.main()),
            VK_RETURN => return Some(self.pick),
            VK_SPACE if self.pick != TICK => return Some(self.pick),
            VK_SPACE => self.press(TICK),
            VK_TAB | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => {
                let back = vk == VK_LEFT || vk == VK_UP || (vk == VK_TAB && shift);
                self.pick = go(if back { list.len() - 1 } else { 1 });
                self.ring = true;
            }
            // Y and N, for a question with one answer.
            0x59 if !ctrl && self.q.buttons.len() == 1 => return Some(self.q.main()),
            0x4E if !ctrl => return Some(CANCEL),
            _ => {}
        }
        None
    }

    fn press(&mut self, id: i32) {
        if let (TICK, Some(t)) = (id, &mut self.q.tick) {
            t.1 = !t.1;
        }
    }

    /// The mouse goes down (`down`) or up on the box. Up on the button where it went down: pressed.
    fn mouse(&mut self, x: f32, y: f32, down: bool) -> Option<i32> {
        let id = self.over(x, y);
        if down {
            self.down = id;
            self.ring = false;
            return None;
        }
        match std::mem::take(&mut self.down) {
            0 => None,
            held if held != id => None,
            TICK => {
                self.press(TICK);
                None
            }
            id => Some(id),
        }
    }

    fn over(&self, x: f32, y: f32) -> i32 {
        self.laid.at(x - self.at.0, y - self.at.1)
    }

    fn draw(&self, g: &Gfx, at: (f32, f32), fade: &crate::fade::HoverFade) {
        let ring = if self.ring { self.pick } else { 0 };
        self.laid.draw(g, &self.q, at, ring, |id| if id == 0 { 0.0 } else { fade.amount(KEY + id as u64) });
    }
}

fn ease(since: Instant, ms: f32) -> f32 {
    if !crate::win::animations() {
        return 1.0;
    }
    1.0 - (1.0 - (since.elapsed().as_secs_f32() * 1000.0 / ms).clamp(0.0, 1.0)).powi(3)
}

// ---------------- in the window ----------------

pub struct Asked {
    open: Open,
    then: Option<Confirmed>,
    since: Instant,
}

/// The questions of the window.
#[derive(Default)]
pub struct Asks {
    /// The last one is shown. The others wait until it is answered.
    list: Vec<Asked>,
    /// The one that was just answered fades away.
    gone: Option<(Asked, Instant)>,
    /// Since when the page behind them is dark.
    dark: Option<Instant>,
}

impl App {
    pub fn asking(&self) -> bool {
        !self.ui.asks.list.is_empty()
    }

    /// Asks. When the answer is yes, `after_confirm(then)` runs.
    pub fn ask(&mut self, q: Question, then: Confirmed) {
        self.bring_up();
        // Asked already (the window's close button, pressed twice).
        if self.ui.asks.list.iter().any(|a| a.then.as_ref() == Some(&then)) {
            return;
        }
        self.close_menu();
        self.stop_voice();
        self.ui.drag = crate::app::Drag::None;
        self.hover_fade.set(0);
        let a = &mut self.ui.asks;
        if a.list.is_empty() && a.gone.is_none() {
            a.dark = Some(Instant::now());
        }
        a.list.push(Asked { open: Open::new(q), then: Some(then), since: Instant::now() });
        self.invalidate();
    }

    fn answer(&mut self, id: i32) {
        let Some(mut a) = self.ui.asks.list.pop() else { return };
        let then = a.then.take();
        self.ui.asks.gone = Some((a, Instant::now()));
        self.hover_fade.set(0);
        self.invalidate();
        if let Some(then) = then {
            if id != CANCEL {
                self.after_confirm(then);
            }
        }
    }

    /// Every key goes to the open question.
    pub fn ask_key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> bool {
        let Some(a) = self.ui.asks.list.last_mut() else { return false };
        let done = a.open.key(vk, ctrl, shift, alt);
        self.invalidate();
        if let Some(id) = done {
            self.answer(id);
        }
        true
    }

    /// A click on the page does nothing: only a button answers.
    pub fn ask_mouse(&mut self, x: f32, y: f32, button: u8, down: bool) -> bool {
        let Some(a) = self.ui.asks.list.last_mut() else { return false };
        let done = if button == 0 { a.open.mouse(x, y, down) } else { None };
        self.invalidate();
        if let Some(id) = done {
            self.answer(id);
        }
        true
    }

    pub fn ask_hover(&mut self, x: f32, y: f32) -> bool {
        let Some(a) = self.ui.asks.list.last() else { return false };
        let key = match a.open.over(x, y) {
            0 => 0,
            id => KEY + id as u64,
        };
        if !self.hover_fade.on(key) {
            self.hover_fade.set(key);
            self.invalidate();
        }
        true
    }

    pub fn ask_cursor(&self, x: f32, y: f32) -> Option<u16> {
        let a = self.ui.asks.list.last()?;
        Some(if a.open.over(x, y) != 0 { 2 } else { 0 })
    }

    pub fn paint_asks(&mut self) {
        let mut asks = std::mem::take(&mut self.ui.asks);
        if asks.gone.as_ref().is_some_and(|g| ease(g.1, LEAVE_MS) >= 1.0) {
            asks.gone = None;
        }
        if asks.list.is_empty() && asks.gone.is_none() {
            asks.dark = None;
            self.ui.asks = asks;
            return;
        }
        let g = &self.gfx;
        let s = g.scale;
        let (w, h) = self.client();
        let left = asks.gone.as_ref().map_or(0.0, |g| 1.0 - ease(g.1, LEAVE_MS));
        let dark = asks.dark.map_or(1.0, |t| ease(t, FADE_MS)) * if asks.list.is_empty() { left } else { 1.0 };
        g.fill_a(Rect::new(0.0, 0.0, w, h), BAR, 0.55 * dark);
        let mut busy = left > 0.0;
        let fade = &self.hover_fade;
        let mut show = |a: &mut Asked, up: f32, seen: f32| {
            let wide = (448.0 * s).min(w - 24.0 * s).round();
            if a.open.laid.w != wide || a.open.laid.h == 0.0 {
                a.open.laid = Laid::new(g, &a.open.q, wide);
            }
            // A little above the middle, where the eye rests.
            let high = a.open.laid.h;
            let y = ((h - high) * 0.42).max(8.0 * s).round();
            a.open.at = (((w - wide) / 2.0).round(), y);
            let at = (a.open.at.0, y + ((1.0 - up) * 8.0 * s).round());
            let card = Rect::new(at.0, at.1, wide, high);
            if seen < 1.0 {
                g.begin_layer(card.inset(-40.0 * s), seen);
            }
            crate::menu::surface(g, card);
            a.open.draw(g, at, fade);
            crate::menu::surface_edge(g, card);
            if seen < 1.0 {
                g.end_fade();
            }
            busy |= seen < 1.0 || up < 1.0;
        };
        if let Some((a, _)) = &mut asks.gone {
            show(a, 1.0, left);
        }
        if let Some(a) = asks.list.last_mut() {
            let (up, seen) = (ease(a.since, GLIDE_MS), ease(a.since, FADE_MS));
            show(a, up, seen);
        }
        self.ui.asks = asks;
        if busy {
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), crate::app::TIMER_ANIM, 15, None);
            }
        }
    }

    /// The size of the letters or the screen changed: the box is measured again.
    pub fn asks_again(&mut self) {
        self.ui.asks.list.iter_mut().for_each(|a| a.open.laid = Laid::default());
    }

    /// For the tests: what is asked, and where the buttons are.
    pub fn ask_state(&self) -> serde_json::Value {
        let Some(a) = self.ui.asks.list.last() else { return serde_json::json!({"ok": true, "open": false}) };
        let (o, q) = (&a.open, &a.open.q);
        let text: Vec<String> = q.parts.iter().map(|p| match p {
            Part::Text(t) => t.clone(),
            Part::Code(l) => l.join("\n"),
        }).collect();
        let hits: Vec<_> = o.laid.hits.iter().map(|(id, r)| {
            let label = q.buttons.iter().find(|b| b.id == *id).map_or(&q.cancel, |b| &b.label);
            serde_json::json!({"id": id, "label": label, "x": r.cx() + o.at.0, "y": r.cy() + o.at.1})
        }).collect();
        serde_json::json!({"ok": true, "open": true, "title": q.title, "text": text, "stops": q.stops, "picked": o.pick,
            "buttons": hits, "waiting": self.ui.asks.list.len() - 1})
    }
}

// ---------------- a window of its own ----------------

mod own {
    use super::*;
    use std::cell::RefCell;

    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY, PAINTSTRUCT,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::HiDpi::{GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
    use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
    use windows::Win32::UI::WindowsAndMessaging::*;

    struct Win {
        gfx: Gfx,
        open: Open,
        fade: crate::fade::HoverFade,
        done: Option<i32>,
    }

    thread_local! {
        static WIN: RefCell<Option<Win>> = const { RefCell::new(None) };
    }

    /// Nothing happens when the window is in use already: Windows sends some messages in the
    /// middle of others.
    fn with<R>(f: impl FnOnce(&mut Win) -> R) -> Option<R> {
        WIN.with(|w| w.try_borrow_mut().ok()?.as_mut().map(f))
    }

    fn class() -> PCWSTR {
        if crate::dev() { w!("GraceDevAskWindow") } else { w!("GraceAskWindow") }
    }

    /// How big the box is on a screen `scale`.
    fn lay(w: &mut Win, scale: f32) -> (i32, i32) {
        w.open.laid = Laid::new(&w.gfx, &w.open.q, (468.0 * scale).round());
        (w.open.laid.w as i32, w.open.laid.h as i32)
    }

    fn paint(hwnd: HWND, w: &mut Win) {
        if w.gfx.ensure_target(hwnd).is_err() {
            return;
        }
        let g = &w.gfx;
        g.begin(CARD);
        g.blend(Rect::new(0.0, 0.0, w.open.laid.w, w.open.laid.h), 0.0, (crate::menu::GLASS.0, 1.0), (crate::menu::GLASS.1, 1.0), 1.0);
        w.open.draw(g, (0.0, 0.0), &w.fade);
        if !g.end() {
            w.gfx.drop_target();
        }
        if w.fade.busy() {
            unsafe { SetTimer(Some(hwnd), 1, 15, None) };
        }
    }

    fn point(lp: LPARAM) -> (f32, f32) {
        ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32)
    }

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        let again = || {
            let _ = InvalidateRect(Some(hwnd), None, false);
        };
        let hover = |key: u64| {
            with(|w| w.fade.set(key));
            again();
        };
        let answer = |id: Option<i32>| {
            with(|w| w.done = w.done.or(id));
            again();
        };
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                with(|w| paint(hwnd, w));
                let _ = EndPaint(hwnd, &ps);
            }
            WM_ERASEBKGND => return LRESULT(1),
            // No title bar: the box is the whole window. Windows still gives it round corners and
            // a shadow.
            WM_NCCALCSIZE if wp.0 != 0 => {}
            WM_NCHITTEST => {
                let mut p = POINT { x: point(lp).0 as i32, y: point(lp).1 as i32 };
                let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut p);
                let on = with(|w| w.open.over(p.x as f32, p.y as f32)).unwrap_or(0);
                // Everywhere else, the mouse moves the window.
                return LRESULT(if on != 0 { HTCLIENT } else { HTCAPTION } as isize);
            }
            WM_MOUSEMOVE => {
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
                let (x, y) = point(lp);
                let on = with(|w| w.open.over(x, y)).unwrap_or(0);
                hover(if on == 0 { 0 } else { KEY + on as u64 });
            }
            // WM_MOUSELEAVE
            0x02A3 | WM_NCMOUSEMOVE => hover(0),
            WM_SETCURSOR if lp.0 & 0xFFFF == HTCLIENT as isize => {
                SetCursor(LoadCursorW(None, IDC_HAND).ok());
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP => {
                let (x, y) = point(lp);
                if msg == WM_LBUTTONDOWN {
                    SetCapture(hwnd);
                } else {
                    let _ = ReleaseCapture();
                }
                answer(with(|w| w.open.mouse(x, y, msg == WM_LBUTTONDOWN)).flatten());
            }
            WM_KEYDOWN => answer(with(|w| w.open.key(wp.0 as u16, down(VK_CONTROL), down(VK_SHIFT), false)).flatten()),
            // The tests press a button by its number.
            WM_COMMAND if crate::dev() && wp.0 as i32 == TICK => {
                with(|w| w.open.press(TICK));
                again();
            }
            WM_COMMAND if crate::dev() => answer(Some(wp.0 as i32)),
            WM_CLOSE => answer(Some(CANCEL)),
            WM_TIMER => {
                let _ = KillTimer(Some(hwnd), wp.0);
                again();
            }
            WM_DPICHANGED => {
                let scale = (wp.0 & 0xFFFF) as f32 / 96.0;
                let r = &*(lp.0 as *const RECT);
                let size = with(|w| {
                    let _ = w.gfx.set_font("Cascadia Mono", 11.0, scale);
                    let size = lay(w, scale);
                    w.gfx.resize(size.0 as u32, size.1 as u32);
                    size
                });
                if let Some((w, h)) = size {
                    let _ = SetWindowPos(hwnd, None, r.left, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                again();
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        LRESULT(0)
    }

    fn down(vk: u16) -> bool {
        unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(vk as i32) < 0 }
    }

    /// Shows the question and waits. Returns the number of the button, and if the box is ticked.
    /// None: it could not be shown.
    pub fn window(name: &str, q: Question) -> Option<(i32, bool)> {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let instance = GetModuleHandleW(None).ok()?;
            let icon = |i| crate::win::app_icon(GetSystemMetrics(i));
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(proc),
                hInstance: instance.into(),
                hIcon: icon(SM_CXICON),
                hIconSm: icon(SM_CXSMICON),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: class(),
                ..Default::default()
            };
            RegisterClassExW(&wc);
            // On the screen where the mouse is. The title is for the taskbar and for screen readers.
            let mut mouse = POINT::default();
            let _ = GetCursorPos(&mut mouse);
            let mut screen = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromPoint(mouse, MONITOR_DEFAULTTOPRIMARY), &mut screen);
            let r = screen.rcWork;
            let title = HSTRING::from(format!("{name}: {}", q.title));
            let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
            let hwnd = CreateWindowExW(WS_EX_APPWINDOW, class(), &title, style, r.left, r.top, 10, 10, None, None, Some(instance.into()), None).ok()?;
            let scale = (GetDpiForWindow(hwnd) as f32 / 96.0).max(1.0);
            let Ok(gfx) = Gfx::new("Cascadia Mono", 11.0, scale) else {
                let _ = DestroyWindow(hwnd);
                return None;
            };
            let mut win = Win { gfx, open: Open::new(q), fade: Default::default(), done: None };
            let (w, h) = lay(&mut win, scale);
            WIN.with(|v| *v.borrow_mut() = Some(win));
            crate::win::style_title_bar(hwnd, BAR.bgr(), TEXT.bgr());
            let (x, y) = (r.left + (r.right - r.left - w) / 2, r.top + (r.bottom - r.top - h) * 42 / 100);
            // The test copy opens behind the other windows and never takes the keyboard.
            let quiet = if crate::dev() { SWP_NOACTIVATE } else { SET_WINDOW_POS_FLAGS(0) };
            let _ = SetWindowPos(hwnd, Some(if crate::dev() { HWND_BOTTOM } else { HWND_TOP }), x, y.max(r.top), w, h, SWP_FRAMECHANGED | SWP_SHOWWINDOW | quiet);
            if !crate::dev() {
                let _ = SetForegroundWindow(hwnd);
            }
            let mut msg = MSG::default();
            while with(|w| w.done.is_none()) != Some(false) && GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let win = WIN.with(|v| v.borrow_mut().take())?;
            let _ = DestroyWindow(hwnd);
            Some((win.done.unwrap_or(CANCEL), win.open.q.tick.is_some_and(|t| t.1)))
        }
    }
}

pub use own::window;

#[cfg(test)]
mod tests {
    use super::*;

    fn question() -> Question {
        Question::stop("", "Close it?", "One part.\n\n\ta line of code\n\tand one more", "Close")
    }

    #[test]
    fn text_becomes_parts() {
        let q = question();
        assert!(matches!(&q.parts[0], Part::Text(t) if t == "One part."));
        assert!(matches!(&q.parts[1], Part::Code(l) if l == &["a line of code", "and one more"]));
        assert_eq!(q.parts.len(), 2);
    }

    #[test]
    fn keys_answer() {
        let mut o = Open::new(question());
        assert_eq!(o.key(VK_RETURN, false, false, false), Some(YES));
        assert_eq!(o.key(VK_ESCAPE, false, false, false), Some(CANCEL));
        assert_eq!((o.key(0x59, false, false, false), o.key(0x4E, false, false, false)), (Some(YES), Some(CANCEL)));
        // Any other key does nothing: it was meant for the chat.
        assert_eq!(o.key(0x41, false, false, false), None);
        // Tab goes to "Cancel", Tab again back to the main button.
        assert_eq!(o.key(VK_TAB, false, false, false), None);
        assert_eq!(o.key(VK_RETURN, false, false, false), Some(CANCEL));
        o.key(VK_TAB, false, false, false);
        assert_eq!(o.key(VK_SPACE, false, false, false), Some(YES));
    }

    #[test]
    fn the_tick_is_not_an_answer() {
        let mut q = question();
        q.tick = Some(("Also this".into(), false));
        let mut o = Open::new(q);
        // The main button is picked first. Its right neighbour is the tick again (it goes around).
        o.key(VK_RIGHT, false, false, false);
        assert_eq!(o.pick, TICK);
        assert_eq!(o.key(VK_SPACE, false, false, false), None);
        assert_eq!(o.q.tick.as_ref().unwrap().1, true);
        // Enter on the tick presses the main button.
        assert_eq!(o.key(VK_RETURN, false, false, false), Some(YES));
    }

    #[test]
    fn a_button_needs_down_and_up_on_it() {
        let mut o = Open::new(question());
        o.laid.hits = vec![(YES, Rect::new(10.0, 10.0, 20.0, 10.0)), (CANCEL, Rect::new(40.0, 10.0, 20.0, 10.0))];
        o.at = (100.0, 0.0);
        assert_eq!(o.mouse(115.0, 15.0, true), None);
        assert_eq!(o.mouse(145.0, 15.0, false), None, "moved to another button");
        assert_eq!(o.mouse(115.0, 15.0, false), None, "up without down");
        o.mouse(115.0, 15.0, true);
        assert_eq!(o.mouse(116.0, 15.0, false), Some(YES));
    }

    #[test]
    fn long_words_are_cut() {
        let w = |t: &str| t.chars().count() as f32;
        assert_eq!(wrap("in C:\\one\\two\\three now", 8.0, w), ["in", "C:\\one\\t", "wo\\three", "now"]);
        assert_eq!(wrap("é", 0.5, w), ["é"]);
    }
}
