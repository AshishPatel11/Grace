//! The card of a shared port: the link with a Copy button, a QR code for the phone, who can
//! open it, and "Stop sharing". It opens above the port's button in the toolbar.
//!
//! Esc or a click outside closes the card; sharing goes on. Tab or the arrows go through the
//! buttons, Enter presses one, Ctrl+C copies the link. What happens is in `share.rs`.

use std::time::{Duration, Instant};

use qrcodegen::{QrCode, QrCodeEcc};
use serde_json::{json, Value};

use crate::app::App;
use crate::gfx::{Gfx, Rgb};
use crate::layout::Rect;
use crate::share::{Share, State, Who, INSTALL};
use crate::theme::*;

/// Not a letter of the icon font: `share_icon` draws it.
pub const I_SHARE: &str = "share";
pub const I_LOCK: &str = "\u{E72E}";
pub const I_GLOBE: &str = "\u{E774}";
pub const I_WARN: &str = "\u{E7BA}";
const I_CHECK: &str = "\u{E73E}";

/// How long the card takes to come up or to change its height, and new words to appear.
const GLIDE_MS: f32 = 260.0;
const FADE_MS: f32 = 170.0;
/// "Copied" goes back to "Copy" after this time.
const COPIED: Duration = Duration::from_secs(2);
/// Quiet words: TEXT_DIM is too dark on a card (4.1 to 1), this is 6 to 1.
const QUIET: Rgb = Rgb::hex(0x9AA1AD);
/// The hover keys of the buttons (fade.rs).
const KEY: u64 = 12 << 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Copy,
    Open,
    Stop,
    Private,
    Public,
    MakePublic,
    Back,
    Install,
    GitHub,
    Microsoft,
    Cancel,
    Retry,
}

impl Btn {
    #[cfg(test)]
    const ALL: [Btn; 12] = [
        Btn::Copy,
        Btn::Open,
        Btn::Stop,
        Btn::Private,
        Btn::Public,
        Btn::MakePublic,
        Btn::Back,
        Btn::Install,
        Btn::GitHub,
        Btn::Microsoft,
        Btn::Cancel,
        Btn::Retry,
    ];

    fn label(self) -> &'static str {
        match self {
            Btn::Copy => "Copy",
            Btn::Open => "Open link",
            Btn::Stop => "Stop sharing",
            Btn::Private => "Only me",
            Btn::Public => "Anyone with the link",
            Btn::MakePublic => "Make public",
            Btn::Back => "Keep private",
            Btn::Install => "Install in a new tab",
            Btn::GitHub => "Sign in with GitHub",
            Btn::Microsoft => "Sign in with Microsoft",
            Btn::Cancel => "Cancel",
            Btn::Retry => "Try again",
        }
    }
}

pub struct Card {
    pub pane: u64,
    pub port: u16,
    /// "Anyone with the link" was clicked: the warning shows.
    warn: bool,
    copied: Option<Instant>,
    /// The button picked with the keyboard.
    sel: Option<Btn>,
    /// Drawn last: the card and its buttons (for clicks).
    rect: Rect,
    btns: Vec<(Btn, Rect)>,
    opened: Instant,
    /// Its height glides: from, to, since.
    h: (f32, f32, Instant),
    /// What it shows now, and since when (new words fade in).
    shows: (u64, Instant),
    /// The link in the QR code, and the code.
    qr: Option<(String, QrCode)>,
}

/// Everything about sharing that the window keeps for drawing.
#[derive(Default)]
pub struct ShareUi {
    pub card: Option<Card>,
    /// Test copy: what "Copy" and "Open" would have done.
    pub did: Vec<String>,
}

impl ShareUi {
    pub fn card_for(&self, port: u16) -> Option<&Card> {
        self.card.as_ref().filter(|c| c.port == port)
    }
}

/// Draws an icon in the middle of `r`. The share icon is three dots with two lines: the one
/// of the icon font is an arrow out of a box, and next to it is already the arrow of "open".
pub fn icon(g: &Gfx, name: &str, small: bool, r: Rect, c: Rgb) {
    if name != I_SHARE {
        return g.text(name, if small { &g.icons_small } else { &g.icons }, r, c);
    }
    let u = if small { 1.0 } else { 1.5 } * g.scale;
    let at = |x: f32, y: f32| (r.cx() + x * u, r.cy() + y * u);
    let (hub, up, down) = (at(-3.1, 0.0), at(2.8, -3.3), at(2.8, 3.3));
    for end in [up, down] {
        g.stroke(&[hub, end], 1.0 * u, c, 0.85);
    }
    for (x, y) in [hub, up, down] {
        g.disc(x, y, 1.75 * u, c, 1.0);
    }
}

/// 0 -> 1, fast first then slow.
fn ease(ms: f32, all: f32) -> f32 {
    1.0 - (1.0 - (ms / all).clamp(0.0, 1.0)).powi(3)
}

fn ms(t: Instant) -> f32 {
    t.elapsed().as_secs_f32() * 1000.0
}

/// How a share looks on its chip and card: icon, colour. Private and public differ in the
/// icon and the words too, not only in the colour.
pub fn look(s: &Share) -> (&'static str, Rgb) {
    match &s.state {
        State::On(_) if s.public => (I_GLOBE, AMBER),
        State::On(_) => (I_LOCK, LINK_HOVER),
        State::Failed(_) => (I_WARN, AMBER),
        _ => (I_SHARE, LINK_HOVER),
    }
}

/// The word on the chip next to the icon ("" = only the icon).
pub fn chip_word(s: &Share) -> &'static str {
    match &s.state {
        State::On(_) if s.public => "Public",
        State::On(_) => "Only me",
        State::Starting => "Starting…",
        State::SigningIn => "Sign in…",
        _ => "",
    }
}

/// The line under the address, and the tip of the share icon.
pub fn status(s: Option<&Share>) -> &'static str {
    let Some(s) = s else { return "Share this site" };
    match &s.state {
        State::On(_) if s.gone.is_some() => "The site is off right now. The link waits 30 seconds.",
        State::On(_) if s.public => "Shared. Anyone with the link can open it.",
        State::On(_) => "Shared. Only you can open the link.",
        State::Starting => "Making a link…",
        State::SigningIn => "Waiting for your sign-in…",
        State::Missing | State::SignedOut { .. } => "Not shared yet",
        State::Failed(_) => "Not shared",
    }
}

/// The dark squares of a QR code as few wide boxes, `m` pixels for each square, around it a
/// white border of 4 squares (phones need it).
fn squares(q: &QrCode, m: f32) -> Vec<Rect> {
    let n = q.size();
    let mut out = Vec::new();
    for y in 0..n {
        let mut x = 0;
        while x < n {
            let from = x;
            while x < n && q.get_module(x, y) {
                x += 1;
            }
            if x > from {
                out.push(Rect::new((from + 4) as f32 * m, (y + 4) as f32 * m, (x - from) as f32 * m, m));
            }
            x += 1;
        }
    }
    out
}

/// A part of the card, from top to bottom.
enum Part {
    Gap(f32),
    /// Lines of text, and whether they are quiet.
    Text(Vec<String>, bool),
    /// A command, as you would type it.
    Command(&'static str),
    Link(String),
    Qr(Vec<String>),
    Who,
    Warn(Vec<String>),
    /// Buttons from left to right; the first one is the main one.
    Buttons(&'static [Btn]),
}

impl App {
    /// Opens the card of a port. Nothing shared yet: it starts, private. Sharing that failed
    /// while the card was closed: it says why first.
    pub fn share_open(&mut self, pane: u64, port: u16, ask_public: bool) {
        self.share_close();
        if self.share_of(port).is_none() {
            self.share_start(pane, port, false, None);
        }
        let now = Instant::now();
        let warn = ask_public && self.share_of(port).is_some_and(|s| s.url().is_some() && !s.public);
        self.ui.share.card = Some(Card {
            pane,
            port,
            warn,
            copied: None,
            sel: None,
            rect: Rect::default(),
            btns: Vec::new(),
            opened: now,
            h: (0.0, 0.0, now),
            shows: (0, now),
            qr: None,
        });
        // An old message would cover it.
        self.toast = None;
        self.ui.link = None;
        self.ui.link_cell = None;
        self.ui.preview = None;
        self.invalidate();
    }

    /// Closes the card. Sharing goes on; what was not shared (not installed, not signed in,
    /// failed) is forgotten, so the chip looks normal again.
    pub fn share_close(&mut self) {
        let Some(c) = self.ui.share.card.take() else { return };
        self.hover_fade.set(0);
        if self.share_of(c.port).is_some_and(|s| !s.working()) {
            self.share_stop(c.port);
        }
        self.invalidate();
    }

    pub fn share_card_open(&self) -> bool {
        self.ui.share.card.is_some()
    }

    /// Once a second: "Copied" goes back to "Copy".
    pub fn share_card_tick(&mut self) {
        let Some(c) = &mut self.ui.share.card else { return };
        if c.copied.is_some_and(|t| t.elapsed() >= COPIED) {
            c.copied = None;
            self.invalidate();
        }
    }

    fn share_press(&mut self, b: Btn) {
        let Some((pane, port)) = self.ui.share.card.as_ref().map(|c| (c.pane, c.port)) else { return };
        let link = self.share_of(port).and_then(|s| s.url()).map(String::from);
        let public = self.share_of(port).is_some_and(|s| s.public);
        let warn = |app: &mut App, on: bool| {
            if let Some(c) = &mut app.ui.share.card {
                c.warn = on;
                c.sel = None;
            }
        };
        match b {
            Btn::Copy => {
                if let Some(l) = link {
                    self.share_copy(&l);
                    if let Some(c) = &mut self.ui.share.card {
                        c.copied = Some(Instant::now());
                    }
                }
            }
            Btn::Open => {
                if let Some(l) = link {
                    self.share_browse(&l);
                }
            }
            Btn::Stop | Btn::Cancel => {
                self.share_close();
                self.share_stop(port);
                if b == Btn::Stop {
                    self.show_toast(format!("localhost:{port} is not shared any more."));
                }
            }
            Btn::Public => warn(self, !public),
            Btn::Back => warn(self, false),
            Btn::Private => {
                warn(self, false);
                if public {
                    self.share_start(pane, port, false, None);
                }
            }
            Btn::MakePublic => {
                warn(self, false);
                self.share_start(pane, port, true, None);
            }
            Btn::Install => {
                self.share_close();
                self.share_install(pane);
            }
            Btn::GitHub => self.share_start(pane, port, false, Some(Who::GitHub)),
            Btn::Microsoft => self.share_start(pane, port, false, Some(Who::Microsoft)),
            Btn::Retry => self.share_start(pane, port, public, None),
        }
        self.invalidate();
    }

    /// Tests press a button by the words on it.
    pub fn share_click_named(&mut self, name: &str) -> bool {
        let b = self.ui.share.card.as_ref().and_then(|c| c.btns.iter().find(|(b, _)| b.label() == name).map(|x| x.0));
        if let Some(b) = b {
            self.share_press(b);
        }
        b.is_some()
    }

    pub fn share_card_state(&self) -> Value {
        let Some(c) = &self.ui.share.card else { return Value::Null };
        let r = |r: &Rect| json!([r.x, r.y, r.w, r.h]);
        json!({"port": c.port, "rect": r(&c.rect), "warn": c.warn, "copied": c.copied.is_some(), "qr": c.qr.as_ref().map(|q| q.0.clone()),
               "picked": c.sel.map(Btn::label), "moving": self.share_card_moving(c),
               "buttons": c.btns.iter().map(|(b, x)| (b.label().to_string(), r(x))).collect::<serde_json::Map<_, _>>()})
    }

    fn share_card_moving(&self, c: &Card) -> bool {
        ms(c.opened) < GLIDE_MS || ms(c.h.2) < GLIDE_MS || ms(c.shows.1) < FADE_MS
    }

    /// Keys while the card is open. Others close it and do what they normally do.
    pub fn share_card_key(&mut self, vk: u16, ctrl: bool, shift: bool) -> bool {
        use crate::input::*;
        let Some(c) = &mut self.ui.share.card else { return false };
        let n = c.btns.len();
        let at = c.sel.and_then(|s| c.btns.iter().position(|(b, _)| *b == s));
        let step = match vk {
            VK_TAB if !ctrl => Some(!shift),
            VK_DOWN | VK_RIGHT => Some(true),
            VK_UP | VK_LEFT => Some(false),
            _ => None,
        };
        if let Some(on) = step {
            if n > 0 {
                let i = match (at, on) {
                    (None, true) => 0,
                    (None, false) => n - 1,
                    (Some(i), true) => (i + 1) % n,
                    (Some(i), false) => (i + n - 1) % n,
                };
                c.sel = Some(c.btns[i].0);
            }
            self.invalidate();
            return true;
        }
        match vk {
            // The warning first, then the card.
            VK_ESCAPE if c.warn => self.share_press(Btn::Back),
            VK_ESCAPE => self.share_close(),
            VK_RETURN => {
                // Without a picked button: the main one. Never "Make public" by accident.
                let b = c.sel.or(c.btns.iter().map(|x| x.0).find(|b| matches!(b, Btn::Copy | Btn::Install | Btn::Retry)));
                if let Some(b) = b {
                    self.share_press(b);
                }
            }
            // Space presses a picked button too.
            0x20 if c.sel.is_some() => {
                let b = c.sel.unwrap();
                self.share_press(b);
            }
            0x43 if ctrl => self.share_press(Btn::Copy),
            _ => {
                self.share_close();
                return false;
            }
        }
        true
    }

    /// The mouse moved while the card is open: its buttons light up, nothing under it does.
    pub fn share_card_hover(&mut self, x: f32, y: f32) -> bool {
        let Some(c) = &self.ui.share.card else { return false };
        let key = c.btns.iter().find(|(_, r)| r.contains(x, y)).map_or(0, |(b, _)| KEY + 1 + *b as u64);
        if !self.hover_fade.on(key) {
            self.hover_fade.set(key);
            self.invalidate();
        }
        true
    }

    /// A press while the card is open: a button, or outside to close it.
    pub fn share_card_mouse_down(&mut self, x: f32, y: f32, button: u8) -> bool {
        let Some(c) = &self.ui.share.card else { return false };
        let hit = c.btns.iter().find(|(_, r)| r.contains(x, y)).map(|(b, _)| *b);
        if !c.rect.contains(x, y) {
            self.share_close();
        } else if let (Some(b), 0) = (hit, button) {
            self.share_press(b);
        }
        true
    }

    pub fn share_card_cursor(&self, x: f32, y: f32) -> Option<u16> {
        let c = self.ui.share.card.as_ref()?;
        Some(if c.btns.iter().any(|(_, r)| r.contains(x, y)) { 2 } else { 0 })
    }

    /// The tip of the share icon under the mouse.
    pub fn paint_share_tip(&self) {
        let (x, y) = self.ui.mouse;
        if self.share_card_open() || self.menu_open() || self.side_covered() || !matches!(self.ui.drag, crate::app::Drag::None) {
            return;
        }
        let Some(t) = self.toolbar_at(x, y) else { return };
        let Some(i) = (0..t.n_ports).find(|i| t.share[*i].contains(x, y)) else { return };
        let g = &self.gfx;
        let s = g.scale;
        let words = match self.share_of(t.ports[i].1) {
            Some(s) if matches!(s.state, State::Failed(_)) => "Sharing stopped. Click to see why.",
            s => status(s),
        };
        let (w, h) = ((g.measure(words, &g.ui) + 24.0 * s).round(), (30.0 * s).round());
        let (cw, _) = self.client();
        let x = (t.share[i].cx() - w / 2.0).min(cw - w - 6.0 * s).max(6.0 * s).round();
        let r = Rect::new(x, (t.share[i].y - h - 8.0 * s).round(), w, h);
        g.float(r, 8.0 * s, CARD, BORDER);
        g.text(words, &g.ui_center, r, TEXT);
    }

    /// The parts of the card for the state it shows.
    fn share_parts(&self, sh: &Share, c: &Card, width: f32, with_qr: bool) -> Vec<Part> {
        let g = &self.gfx;
        let s = g.scale;
        let wrap = |t: &str, w: f32| crate::chrome::wrap(t, w, |l| g.measure(l, &g.ui));
        let small = |t: &str, w: f32| crate::chrome::wrap(t, w, |l| g.measure(l, &g.ui_sub));
        let text = |t: &str| Part::Text(wrap(t, width), false);
        let quiet = |t: &str| Part::Text(small(t, width), true);
        let (gap, wide) = (Part::Gap(8.0), Part::Gap(16.0));
        match &sh.state {
            State::Starting => vec![quiet("This takes a few seconds."), Part::Gap(14.0), Part::Buttons(&[Btn::Cancel])],
            State::Missing => vec![
                text("Microsoft's free dev tunnels tool makes the link. It is not on this PC yet."),
                gap,
                quiet("A new tab opens and runs this. Read what it says and accept it there. Then click the share icon again."),
                Part::Gap(12.0),
                Part::Command(INSTALL),
                wide,
                Part::Buttons(&[Btn::Install]),
            ],
            State::SignedOut { tried } => vec![
                text(if *tried { "The sign-in did not finish. Try it again." } else { "Sign in once, so that the link is yours and only you can open it." }),
                gap,
                quiet("Your browser opens for it. Grace never sees your password. The link goes through Microsoft's servers to this PC."),
                wide,
                Part::Buttons(&[Btn::GitHub, Btn::Microsoft]),
            ],
            State::SigningIn => vec![text("Finish the sign-in in your browser. Then the link comes up here."), wide, Part::Buttons(&[Btn::Cancel])],
            State::Failed(why) => vec![text(why), wide, Part::Buttons(&[Btn::Retry])],
            State::On(url) => {
                let mut v = vec![Part::Link(url.clone()), Part::Gap(14.0)];
                if with_qr && c.qr.is_some() {
                    let w = width - self.share_qr_size(c) - 16.0 * s;
                    let mut words = small(if sh.public { "Scan it with any phone." } else { "Scan it with your phone, and sign in there with the same account." }, w);
                    words.push(String::new());
                    words.extend(small("The first time, Microsoft shows a warning page. Press Continue.", w));
                    v.extend([Part::Qr(words), Part::Gap(16.0)]);
                }
                v.push(Part::Who);
                if c.warn {
                    v.extend([Part::Gap(8.0), Part::Warn(wrap("Anyone who has this link can open your local site until you stop sharing. You get a new link.", width - 50.0 * s))]);
                }
                v.extend([Part::Gap(16.0), Part::Buttons(&[Btn::Open, Btn::Stop])]);
                v
            }
        }
    }

    /// Pixels for one square of the QR code (whole ones, so that it is sharp), and its width.
    fn share_qr_module(&self) -> f32 {
        (4.0 * self.gfx.scale).round().max(3.0)
    }

    fn share_qr_size(&self, c: &Card) -> f32 {
        c.qr.as_ref().map_or(0.0, |(_, q)| (q.size() + 8) as f32 * self.share_qr_module())
    }

    pub fn paint_share_card(&mut self) {
        let Some(mut c) = self.ui.share.card.take() else { return };
        // Its button is gone (another tab, a narrow window) or sharing stopped: no card.
        let chip = self.ui.tools.iter().find(|t| t.id == c.pane).and_then(|t| (0..t.n_ports).find(|i| t.ports[*i].1 == c.port).map(|i| t.share[i]));
        let (Some(chip), Some(sh)) = (chip, self.share_of(c.port)) else {
            self.ui.share.card = Some(c);
            self.share_close();
            return;
        };
        let g = &self.gfx;
        let s = g.scale;
        let (cw, ch) = self.client();
        if c.qr.as_ref().map(|q| q.0.as_str()) != sh.url() {
            c.qr = sh.url().and_then(|u| Some((u.to_string(), QrCode::encode_text(u, QrCodeEcc::Low).ok()?)));
            c.copied = None;
        }
        c.warn &= sh.url().is_some() && !sh.public;

        // How big: the parts decide. Without room for the QR code, the card does without it.
        let pad = (16.0 * s).round();
        let head = (54.0 * s).round();
        let w = (364.0 * s).min(cw - 16.0 * s).round();
        let inner = w - 2.0 * pad;
        let (line, small) = ((19.0 * s).round(), (17.0 * s).round());
        let (row, button) = ((34.0 * s).round(), (32.0 * s).round());
        let warn_pad = (10.0 * s).round();
        let qr = self.share_qr_size(&c);
        let tall = |p: &Part| match p {
            Part::Gap(h) => (h * s).round(),
            Part::Text(l, quiet) => l.len() as f32 * if *quiet { small } else { line },
            Part::Command(_) | Part::Link(_) => row,
            Part::Qr(_) => qr,
            Part::Who => small + (6.0 * s).round() + row,
            Part::Warn(l) => l.len() as f32 * line + 3.0 * warn_pad + button,
            Part::Buttons(_) => button,
        };
        let all = |p: &[Part]| head + 1.0 + pad + p.iter().map(tall).sum::<f32>() + pad;
        let top = self.bar_h() + 6.0 * s;
        let bottom = chip.y - (8.0 * s).round();
        let mut parts = self.share_parts(sh, &c, inner, true);
        if all(&parts) > bottom - top {
            parts = self.share_parts(sh, &c, inner, false);
        }
        let want = all(&parts);

        // Movement: it comes up 8 pixels, and its height glides when it shows something else.
        let shows = {
            let kind = match &sh.state {
                State::Starting => 1,
                State::Missing => 2,
                State::SignedOut { tried } => 3 + *tried as u64,
                State::SigningIn => 5,
                State::On(_) => 6 + sh.public as u64,
                State::Failed(_) => 8,
            };
            kind | (c.warn as u64) << 8
        };
        let now = Instant::now();
        if c.h.1 == 0.0 {
            c.h = (want, want, now - Duration::from_secs(1));
            c.shows = (shows, now - Duration::from_secs(1));
        }
        let at = |h: (f32, f32, Instant)| h.0 + (h.1 - h.0) * ease(ms(h.2), GLIDE_MS);
        if c.h.1 != want {
            c.h = (at(c.h), want, now);
        }
        // Only the warning opened or closed: the words above it stay as they are.
        if c.shows.0 != shows {
            c.shows = (shows, if c.shows.0 & 0xFF == shows & 0xFF { c.shows.1 } else { now });
        }
        let h = at(c.h).round();
        let (up, seen) = (ease(ms(c.opened), GLIDE_MS), ease(ms(c.opened), FADE_MS));
        let x = (chip.cx() - w / 2.0).min(cw - w - 8.0 * s).max(8.0 * s).round();
        // Its lower edge stays above the button. In a window that is too low, the top wins.
        let y = (bottom - h).max(top.min(ch - h)).round() + ((1.0 - up) * 8.0 * s).round();
        let card = Rect::new(x, y, w, h);
        c.rect = card;
        c.btns.clear();
        let layer = seen < 1.0;
        if layer {
            g.begin_layer(card.inset(-40.0 * s), seen);
        }
        crate::menu::surface(g, card);
        g.clip(card);

        // The top: what it is and how it is shared.
        let (what, tint) = look(sh);
        let tile = Rect::new(x + 12.0 * s, y + (head - 32.0 * s) / 2.0, 32.0 * s, 32.0 * s);
        g.blend(tile, 8.0 * s, (tint, 0.20), (tint, 0.08), 1.0);
        icon(g, what, false, tile, tint);
        let tx = tile.right() + 12.0 * s;
        let tw = card.right() - tx - 14.0 * s;
        g.text(&format!("localhost:{}", c.port), &g.ui_bold, Rect::new(tx, y + 9.0 * s, tw, 19.0 * s), HEAD_TEXT);
        g.text(status(Some(sh)), &g.ui_sub, Rect::new(tx, y + 28.0 * s, tw, 17.0 * s), QUIET);
        g.fill_a(Rect::new(x + 15.0 * s, y + head, w - 30.0 * s, 1.0), HEAD_TEXT, 0.08);

        let fresh = ease(ms(c.shows.1), FADE_MS);
        let body = fresh < 1.0;
        if body {
            g.begin_layer(Rect::new(x, y + head + 1.0, w, h - head - 1.0), fresh);
        }
        let lit = |b: Btn| self.hover_fade.amount(KEY + 1 + b as u64);
        let sel = c.sel;
        // A thin light line around the button picked with the keyboard.
        let ring = |b: Btn, r: Rect| {
            if sel == Some(b) {
                g.outline(r, 7.0 * s, LINK_HOVER, (1.5 * s).round().max(1.0));
            }
        };
        let push = |b: Btn, r: Rect, main: bool, c: Rgb| {
            let base = if main { 0.10 } else { 0.05 };
            g.round(r, 7.0 * s, HEAD_TEXT, base + 0.06 * lit(b));
            ring(b, r);
            g.text(b.label(), &g.ui_center, r, c.mix(HEAD_TEXT, 0.5 * lit(b)));
        };
        let lx = x + pad;
        let mut btns = Vec::new();
        let mut y = y + head + 1.0 + pad;
        for p in &parts {
            let h = tall(p);
            match p {
                Part::Gap(_) => {}
                Part::Text(lines, quiet) => {
                    let (step, fmt, col) = if *quiet { (small, &g.ui_sub, QUIET) } else { (line, &g.ui, TEXT) };
                    for (i, l) in lines.iter().enumerate() {
                        g.text(l, fmt, Rect::new(lx, y + i as f32 * step, inner + 2.0 * s, step), col);
                    }
                }
                Part::Command(t) => {
                    let r = Rect::new(lx, y, inner, h);
                    g.round(r, 7.0 * s, BG, 0.75);
                    g.text(t, &g.ui_sub, Rect::new(lx + 10.0 * s, y, inner - 16.0 * s, h), TEXT);
                }
                Part::Link(url) => {
                    let r = Rect::new(lx, y, inner, h);
                    g.round(r, 7.0 * s, BG, 0.75);
                    let done = c.copied.is_some();
                    let word = if done { "Copied" } else { Btn::Copy.label() };
                    let bw = (g.measure("Copied", &g.ui) + 40.0 * s).round();
                    let b = Rect::new(r.right() - bw - 3.0 * s, y + 3.0 * s, bw, h - 6.0 * s);
                    // Without "https://": the part that differs fits then.
                    let shown = url.strip_prefix("https://").unwrap_or(url);
                    g.text(shown, &g.ui_sub, Rect::new(lx + 10.0 * s, y, b.x - lx - 16.0 * s, h), LINK_HOVER);
                    g.round(b, 5.0 * s, HEAD_TEXT, 0.10 + 0.06 * lit(Btn::Copy));
                    ring(Btn::Copy, b);
                    let (icon, col) = if done { (I_CHECK, GREEN) } else { ("\u{E8C8}", TEXT) };
                    g.text(icon, &g.icons_small, Rect::new(b.x + 9.0 * s, b.y, 14.0 * s, b.h), col);
                    g.text(word, &g.ui, Rect::new(b.x + 28.0 * s, b.y, b.w - 30.0 * s, b.h), TEXT.mix(HEAD_TEXT, lit(Btn::Copy)));
                    btns.push((Btn::Copy, b));
                }
                Part::Qr(words) => {
                    if let Some((url, q)) = &c.qr {
                        // White, so that every phone reads it: the only bright thing here.
                        let r = Rect::new(lx, y.round(), qr, qr);
                        g.round(r, 8.0 * s, Rgb::hex(0xF4F5F7), 1.0);
                        let m = self.share_qr_module();
                        g.boxes(&format!("{m} {url}"), (r.x, r.y), Rgb::hex(0x14161B), || squares(q, m));
                    }
                    let tx = lx + qr + 16.0 * s;
                    let ty = y + ((h - words.len() as f32 * small - 26.0 * s) / 2.0).round();
                    g.text("On your phone", &g.ui_bold, Rect::new(tx, ty, lx + inner - tx, line), HEAD_TEXT);
                    for (i, l) in words.iter().enumerate() {
                        g.text(l, &g.ui_sub, Rect::new(tx, ty + 26.0 * s + i as f32 * small, lx + inner - tx + 4.0 * s, small), QUIET);
                    }
                }
                Part::Who => {
                    g.text("Who can open it", &g.ui_sub, Rect::new(lx, y, inner, small), QUIET);
                    let r = Rect::new(lx, y + h - row, inner, row);
                    g.round(r, 8.0 * s, BG, 0.75);
                    let split = (inner * 0.40).round();
                    let gap = (3.0 * s).round();
                    for (b, bx, bw, icon, tint) in [(Btn::Private, r.x, split, I_LOCK, LINK_HOVER), (Btn::Public, r.x + split, r.w - split, I_GLOBE, AMBER)] {
                        let r = Rect::new(bx + gap, r.y + gap, bw - 2.0 * gap, r.h - 2.0 * gap);
                        let on = sh.public == (b == Btn::Public);
                        if on {
                            g.blend(r, 6.0 * s, (tint, 0.22), (tint, 0.10), 1.0);
                        } else {
                            g.round(r, 6.0 * s, HEAD_TEXT, 0.06 * lit(b));
                        }
                        ring(b, r);
                        let col = if on { HEAD_TEXT } else { QUIET.mix(TEXT, lit(b)) };
                        let tw = g.measure(b.label(), &g.ui);
                        let ix = (r.cx() - (tw + 20.0 * s) / 2.0).round();
                        g.text(icon, &g.icons_small, Rect::new(ix, r.y, 14.0 * s, r.h), if on { tint } else { col });
                        g.text(b.label(), &g.ui, Rect::new(ix + 20.0 * s, r.y, tw + 4.0 * s, r.h), col);
                        btns.push((b, r));
                    }
                }
                Part::Warn(lines) => {
                    let r = Rect::new(lx, y, inner, h);
                    g.blend(r, 8.0 * s, (AMBER, 0.13), (AMBER, 0.06), 1.0);
                    g.text(I_WARN, &g.icons, Rect::new(lx + 10.0 * s, y + warn_pad, 18.0 * s, line), AMBER);
                    for (i, l) in lines.iter().enumerate() {
                        g.text(l, &g.ui, Rect::new(lx + 38.0 * s, y + warn_pad + i as f32 * line, inner - 44.0 * s, line), TEXT);
                    }
                    let mut bx = lx + 38.0 * s;
                    for (b, main) in [(Btn::MakePublic, true), (Btn::Back, false)] {
                        let r = Rect::new(bx, y + h - warn_pad - button, (g.measure(b.label(), &g.ui) + 28.0 * s).round(), button);
                        push(b, r, main, if main { HEAD_TEXT } else { TEXT });
                        btns.push((b, r));
                        bx = r.right() + 8.0 * s;
                    }
                }
                Part::Buttons(list) => {
                    // Equal widths over the whole card; one alone is as wide as its words.
                    let n = list.len() as f32;
                    let gap = 8.0 * s;
                    for (i, b) in list.iter().enumerate() {
                        let bw = if list.len() == 1 { g.measure(b.label(), &g.ui) + 36.0 * s } else { (inner - gap * (n - 1.0)) / n };
                        let r = Rect::new((lx + i as f32 * (bw + gap)).round(), y, bw.round(), h);
                        let col = if *b == Btn::Stop { RED.mix(HEAD_TEXT, 0.35) } else { TEXT };
                        push(*b, r, i == 0, col);
                        btns.push((*b, r));
                    }
                }
            }
            y += h;
        }
        if body {
            g.end_fade();
        }
        g.unclip();
        crate::menu::surface_edge(g, card);
        if layer {
            g.end_fade();
        }
        c.btns = btns;
        if self.share_card_moving(&c) {
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), crate::app::TIMER_ANIM, 15, None);
            }
        }
        self.ui.share.card = Some(c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_squares_are_the_code() {
        let q = QrCode::encode_text("https://9k5n9v0j-3000.inc1.devtunnels.ms", QrCodeEcc::Low).unwrap();
        // A link of this length stays small enough for big squares.
        assert!(q.size() <= 33, "{}", q.size());
        let m = 5.0;
        let boxes = squares(&q, m);
        for y in -4..q.size() + 4 {
            for x in -4..q.size() + 4 {
                let (px, py) = ((x + 4) as f32 * m + 2.5, (y + 4) as f32 * m + 2.5);
                assert_eq!(boxes.iter().filter(|b| b.contains(px, py)).count(), q.get_module(x, y) as usize, "{x},{y}");
            }
        }
    }

    #[test]
    fn every_button_has_its_own_words() {
        for (i, a) in Btn::ALL.iter().enumerate() {
            assert_eq!(*a as usize, i);
            assert!(Btn::ALL[i + 1..].iter().all(|b| b.label() != a.label()));
        }
    }
}
