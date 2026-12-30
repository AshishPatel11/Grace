//! The first page of a new Grace: is Claude Code here, choose a folder, bring in open chats.
//!
//! It is a tab like the Git page and runs no program. It goes away with the first chat you open
//! from it. Settings > Advanced shows it again.

use serde_json::json;

use crate::app::{App, Tab};
use crate::gfx::{PicSource, Rgb};
use crate::input::{VK_DOWN, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP};
use crate::keycard::caps;
use crate::layout::{Node, Rect};
use crate::settings::{plate, warm_plate, QUIET};
use crate::theme::*;

/// The hover keys of the page (fade.rs).
const KEY: u64 = 21 << 40;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Do {
    Setup,
    Folder,
    Bring,
    Start,
    Keys,
}

impl Do {
    fn name(self) -> &'static str {
        match self {
            Do::Setup => "setup",
            Do::Folder => "folder",
            Do::Bring => "bring",
            Do::Start => "start",
            Do::Keys => "keys",
        }
    }
}

pub struct Welcome {
    /// Claude Code is on this PC.
    ready: bool,
    /// Chats that run in other windows.
    chats: usize,
    /// The button that Tab picked.
    sel: Option<usize>,
    hits: Vec<(Rect, Do)>,
}

impl App {
    fn is_welcome(&self, id: u64) -> bool {
        self.panes.get(&id).is_some_and(|p| p.welcome.is_some())
    }

    fn welcome_pane(&self) -> Option<u64> {
        self.panes.iter().find(|(_, p)| p.welcome.is_some()).map(|(id, _)| *id)
    }

    /// Opens the page in a tab, or goes to it.
    pub fn welcome_open(&mut self) {
        if let Some(id) = self.welcome_pane() {
            if let Some(t) = self.tab_of(id) {
                self.activate(t);
                self.focus_pane(id);
            }
            return;
        }
        let id = self.add_pane("Welcome", None);
        if let Some(p) = self.panes.get_mut(&id) {
            p.welcome = Some(Box::new(Welcome { ready: true, chats: 0, sel: None, hits: Vec::new() }));
        }
        let tid = self.id();
        self.tabs.push(Tab::new(tid, Node::Leaf(id)));
        self.welcome_look();
        self.activate(self.tabs.len() - 1);
    }

    /// Claude Code can be installed while the page is open, so this looks again when you come back.
    pub fn welcome_look(&mut self) {
        let Some(id) = self.welcome_pane() else { return };
        let ready = crate::missing::claude_is_here(&self.cfg.profile(&self.claude_profile()).command);
        let chats = self.chats_elsewhere();
        if let Some(w) = self.panes.get_mut(&id).and_then(|p| p.welcome.as_mut()) {
            (w.ready, w.chats) = (ready, chats);
        }
        self.invalidate();
    }

    /// A chat was opened from the page: it is not needed any more.
    pub fn welcome_done(&mut self) {
        while let Some(id) = self.welcome_pane().filter(|_| self.tabs.iter().map(|t| t.root.leaves().len()).sum::<usize>() > 1) {
            self.close_pane(id, false);
            if self.is_welcome(id) {
                break;
            }
        }
    }

    fn welcome_do(&mut self, what: Do) {
        match what {
            Do::Setup => {
                crate::missing::open_setup_page();
                self.show_toast("The setup page opens in your browser. Come back here when it is done.".into());
            }
            Do::Folder => self.pick_folder_for_claude(),
            Do::Bring => {
                let first = self.tabs.len();
                if self.import_chats() == 0 {
                    self.show_toast("No other Claude chats are open right now.".into());
                    return self.welcome_look();
                }
                self.activate(first);
                self.welcome_done();
                self.show_toast("Close a chat in its other window, then press Enter here to go on with it.".into());
            }
            Do::Start => {
                let p = self.cfg.default_profile.clone();
                self.new_tab(&p, None);
                self.welcome_done();
            }
            Do::Keys => self.keycard_open(),
        }
    }

    // ---------------- keys and mouse ----------------

    /// Enter does the next step, Tab goes through the buttons.
    pub fn welcome_key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> bool {
        let Some(id) = self.focused_id().filter(|id| self.is_welcome(*id) && !ctrl && !alt) else { return false };
        let Some(w) = self.panes.get_mut(&id).and_then(|p| p.welcome.as_mut()) else { return false };
        let n = w.hits.len();
        match vk {
            VK_RETURN | VK_SPACE => {
                let next = if w.ready { Do::Folder } else { Do::Setup };
                let what = w.sel.and_then(|i| w.hits.get(i)).map_or(next, |h| h.1);
                self.welcome_do(what);
            }
            VK_TAB | VK_DOWN | VK_RIGHT | VK_UP | VK_LEFT if n > 0 => {
                let back = matches!(vk, VK_UP | VK_LEFT) || (vk == VK_TAB && shift);
                w.sel = Some(match w.sel {
                    None => if back { n - 1 } else { 0 },
                    Some(i) => (i + if back { n - 1 } else { 1 }) % n,
                });
            }
            _ => return false,
        }
        self.invalidate();
        true
    }

    fn welcome_at(&self, x: f32, y: f32) -> Option<Do> {
        let (id, _) = self.pane_at(x, y)?;
        self.panes.get(&id)?.welcome.as_ref()?.hits.iter().find(|h| h.0.contains(x, y)).map(|h| h.1)
    }

    pub fn welcome_mouse_down(&mut self, id: u64, x: f32, y: f32, button: u8) -> bool {
        if !self.is_welcome(id) {
            return false;
        }
        if let Some(what) = self.welcome_at(x, y).filter(|_| button == 0) {
            if let Some(w) = self.panes.get_mut(&id).and_then(|p| p.welcome.as_mut()) {
                w.sel = None;
            }
            self.welcome_do(what);
        }
        true
    }

    /// A right click there has no menu.
    pub fn welcome_right_click(&self, id: u64) -> bool {
        self.is_welcome(id)
    }

    pub fn welcome_hover_key(&self, x: f32, y: f32) -> Option<u64> {
        self.welcome_at(x, y).map(|d| KEY + 1 + d as u64)
    }

    pub fn welcome_cursor(&self, x: f32, y: f32) -> Option<u16> {
        self.welcome_at(x, y).map(|_| 2)
    }

    // ---------------- drawing ----------------

    pub fn paint_welcome(&mut self, id: u64, r: Rect) -> bool {
        let Some(mut w) = self.panes.get_mut(&id).and_then(|p| p.welcome.take()) else { return false };
        let g = &self.gfx;
        let s = g.scale;
        let px = |n: f32| (n * s).round();
        w.hits.clear();
        let mut n = 0usize;
        // A little warm light from above, as if the page just woke up.
        g.glow(r, 0.0, (r.cx(), r.y - px(20.0)), (r.w * 0.55, r.h * 0.62), ACCENT, 0.075);
        g.grain(r, 0.0);

        let rows = if w.chats > 0 { 3 } else { 2 };
        let wide = px(600.0).min(r.w - px(32.0));
        let (row_h, logo) = (px(66.0), px(84.0));
        let with_logo = r.h >= px(500.0) + rows as f32 * row_h - px(132.0);
        let words = px(76.0);
        let below = px(92.0);
        let all = if with_logo { logo + px(22.0) } else { 0.0 } + words + px(26.0) + rows as f32 * row_h + below;
        let mut y = (r.y + ((r.h - all) * 0.42).max(px(18.0))).round();
        if with_logo {
            let at = Rect::new((r.cx() - logo / 2.0).round(), y, logo, logo);
            if let Some((pic, ..)) = g.picture("welcome-logo", 256, || crate::win::logo_png().map(PicSource::Bytes)) {
                g.draw_picture(&pic, at);
            }
            y = at.bottom() + px(22.0);
        }
        let middle = |text: &str, fmt, y: f32, h: f32, c: Rgb| {
            let tw = g.measure(text, fmt).ceil().min(r.w - px(20.0)) + 2.0;
            g.text(text, fmt, Rect::new((r.cx() - tw / 2.0).round(), y, tw, h), c);
        };
        middle("Welcome to Grace", &g.page[0], y, px(40.0), HEAD_TEXT);
        middle("All your Claude Code chats in one calm window.", &g.page[2], y + px(44.0), px(24.0), QUIET);
        y += words + px(26.0);

        // The steps. The next one is warm.
        let card = Rect::new((r.cx() - wide / 2.0).round(), y, wide, rows as f32 * row_h);
        g.round(card, 13.0 * s, HEAD_TEXT, 0.035);
        let lit = |d: Do| self.hover_fade.amount(KEY + 1 + d as u64);
        let folder = if w.ready { "Claude starts in it, and the project shows on the left" } else { "Claude Code comes first" };
        let others = format!("{} in other windows", if w.chats == 1 { "1 chat runs".to_string() } else { format!("{} chats run", w.chats) });
        let steps: [(bool, &str, &str, Option<(Do, &str)>); 3] = [
            if w.ready {
                (false, "Claude Code is ready", "Grace found it on this PC", None)
            } else {
                (true, "Install Claude Code", "Grace is the window for it. The page shows how", Some((Do::Setup, "Open the page")))
            },
            (w.ready, "Open your project", folder, Some((Do::Folder, "Choose a folder"))),
            (false, "Bring in your open chats", &others, Some((Do::Bring, "Bring in"))),
        ];
        for (i, (next, title, about, button)) in steps.iter().take(rows).enumerate() {
            let at = Rect::new(card.x, card.y + i as f32 * row_h, card.w, row_h);
            if i > 0 {
                g.fill_a(Rect::new(at.x + px(1.0), at.y, at.w - px(2.0), 1.0), HEAD_TEXT, 0.06);
            }
            let (cx, cy) = (at.x + px(30.0), at.cy());
            if button.is_none() {
                g.disc(cx, cy, 11.0 * s, GREEN, 0.20);
                let k = 4.2 * s;
                let c = GREEN.mix(HEAD_TEXT, 0.35);
                g.line(cx - k, cy + 0.1 * k, cx - 0.25 * k, cy + 0.8 * k, 1.6 * s, c);
                g.line(cx - 0.25 * k, cy + 0.8 * k, cx + k, cy - 0.75 * k, 1.6 * s, c);
            } else {
                let ring = Rect::new((cx - 11.0 * s).round(), (cy - 11.0 * s).round(), px(22.0), px(22.0));
                g.outline(ring, ring.h / 2.0, if *next { ACCENT.mix(BG, 0.25) } else { TEXT_DIM.mix(BG, 0.45) }, 1.2 * s);
                g.text(&(i + 1).to_string(), &g.ui_small_center, ring, if *next { ACCENT } else { QUIET });
            }
            let mut end = at.right() - px(16.0);
            if let Some((what, word)) = button {
                let bw = (g.measure(word, &g.ui) + px(34.0)).round();
                let b = Rect::new(end - bw, (cy - px(17.0)).round(), bw, px(34.0));
                if *next {
                    warm_plate(g, b, lit(*what));
                } else {
                    plate(g, b, lit(*what));
                }
                g.text(word, &g.ui_center, b, if *next { HEAD_TEXT } else { TEXT.mix(HEAD_TEXT, 0.3 + 0.7 * lit(*what)) });
                if w.sel == Some(n) {
                    g.outline(b.inset(-2.0 * s), 11.0 * s, HEAD_TEXT.mix(BG, 0.35), 1.2 * s);
                }
                w.hits.push((b, *what));
                n += 1;
                end = b.x;
            }
            let tx = at.x + px(56.0);
            let room = end - tx - px(14.0);
            g.text(title, if *next { &g.ui_bold } else { &g.ui }, Rect::new(tx, cy - px(20.0), room, px(20.0)), HEAD_TEXT);
            g.text(about, &g.ui_sub, Rect::new(tx, cy + px(1.0), room, px(18.0)), QUIET);
        }
        g.lit_edge(card, 13.0 * s, 0.09, 0.05, 1.0, 1.0);
        y = card.bottom() + px(20.0);

        // Without a project, and three keys that are good to know.
        let link = |w: &mut Welcome, text: &str, what: Do, n: usize, at: Rect| {
            g.text(text, &g.ui, at, QUIET.mix(HEAD_TEXT, 0.8 * lit(what)));
            if w.sel == Some(n) {
                g.outline(at.inset(-3.0 * s), 6.0 * s, HEAD_TEXT.mix(BG, 0.35), 1.2 * s);
            }
            w.hits.push((at, what));
        };
        if w.ready {
            let text = "Start without a project";
            let tw = g.measure(text, &g.ui).ceil() + 2.0;
            link(&mut w, text, Do::Start, n, Rect::new((r.cx() - tw / 2.0).round(), y, tw, px(22.0)));
            n += 1;
        }
        y += px(46.0);
        let keys: [(&[&str], &str); 3] = [(&["Ctrl", "Shift", "T"], "New chat"), (&["Right Alt"], "Hold it and talk"), (&["F1"], "All shortcuts")];
        let keys: Vec<(Vec<String>, &str)> = keys.iter().map(|(k, t)| (k.iter().map(|x| x.to_string()).collect(), *t)).collect();
        let width = |k: &(Vec<String>, &str)| caps(g, &k.0, 0.0, 0.0, false) + px(9.0) + g.measure(k.1, &g.ui).ceil() + 2.0;
        let total: f32 = keys.iter().map(width).sum::<f32>() + px(56.0);
        // Too narrow for all three: only the one that shows the rest.
        let (keys, total) = if total <= r.w - px(24.0) { (&keys[..], total) } else { (&keys[2..], width(&keys[2])) };
        let mut x = (r.cx() - total / 2.0).round();
        if y + px(24.0) < r.bottom() {
            for (i, k) in keys.iter().enumerate() {
                let kw = width(k);
                let cy = y + px(11.0);
                let end = caps(g, &k.0, x, cy, true);
                let at = Rect::new(end + px(9.0), y, x + kw - end - px(9.0), px(22.0));
                if i + 1 == keys.len() {
                    link(&mut w, k.1, Do::Keys, n, at);
                } else {
                    g.text(k.1, &g.ui, at, QUIET);
                }
                x += kw + px(28.0);
            }
        }
        if let Some(p) = self.panes.get_mut(&id) {
            p.welcome = Some(w);
        }
        true
    }

    /// For the tests. `look`: what the page shows about this PC, for pictures.
    pub fn welcome_state(&mut self, j: &serde_json::Value) -> serde_json::Value {
        if j.get("open").is_some() {
            self.welcome_open();
        }
        let Some(id) = self.welcome_pane() else { return json!({"ok": true, "open": false}) };
        let Some(w) = self.panes.get_mut(&id).and_then(|p| p.welcome.as_mut()) else { return json!({"ok": false}) };
        if let Some(b) = j.get("ready").and_then(|v| v.as_bool()) {
            w.ready = b;
        }
        if let Some(n) = j.get("chats").and_then(|v| v.as_u64()) {
            w.chats = n as usize;
        }
        let out = json!({
            "ok": true, "open": true, "ready": w.ready, "chats": w.chats, "sel": w.sel.and_then(|i| w.hits.get(i)).map(|h| h.1.name()),
            "buttons": w.hits.iter().map(|(r, d)| json!([d.name(), r.cx(), r.cy()])).collect::<Vec<_>>(),
        });
        self.invalidate();
        out
    }
}
