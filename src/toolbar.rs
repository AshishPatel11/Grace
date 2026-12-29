//! The thin bar under every tab (like Warp's): a mic button and a "Rich input" button.
//!
//! - Mic: listens and types what you say into the tab: Claude's own input line, a shell's
//!   command line, or the Rich input box when it is open. It turns red while it listens,
//!   and the words heard so far show next to the buttons. See `voice.rs`.
//! - Rich input: opens or closes the Word-like typing box for this tab (Ctrl+Shift+I).
//! - Folder: shows the folder this tab works in. Click it to open Claude in another
//!   folder (in a new tab), or to show this folder in Explorer. See `folders.rs`.
//! - Changes (only in a git folder): opens the diff viewer inside Grace, with every
//!   changed file. See `diffview.rs`.
//! - Ports: "localhost:3000 ↗" for each port a program in the tab listens on (a dev
//!   server). Click to open it in the browser. Found by the process watcher (procmon.rs).
//!   Its right end shares the site with a link, and says how it is shared (share.rs).
//!
//! - First, at the left end: the chat's model, its effort and how full its context is.
//! - Last, at the right end, quiet: the pace of the 5-hour limit, the network speed and the last
//!   commit (all in limits.rs).
//!
//! On a sleeping tab, the mic and Rich input buttons wake the chat first.

use windows::Win32::UI::Input::KeyboardAndMouse::SetCapture;

use crate::app::App;
use crate::gfx::Rgb;
use crate::layout::Rect;
use crate::theme::*;

/// Height of the bar (before DPI scaling).
pub const TOOL_H: f32 = 30.0;
const CHIP_H: f32 = 22.0;

/// Port buttons shown at most.
pub const MAX_PORTS: usize = 4;

#[derive(Clone, Copy, Debug)]
pub struct ToolHit {
    pub id: u64,
    pub rect: Rect,
    pub mic: Rect,
    pub rich: Rect,
    pub folder: Rect,
    /// Width 0 when the tab is not in a git folder (or there is no room).
    pub changes: Rect,
    pub ports: [(Rect, u16); MAX_PORTS],
    /// The part of each port button that shares the site.
    pub share: [Rect; MAX_PORTS],
    /// No room for "localhost:3000": a shared port shows as ":3000" and its icon.
    pub small: bool,
    pub n_ports: usize,
    /// The chat's status (width 0 = none, or no room), and how much of it (`status_width`).
    pub status: Rect,
    pub form: u8,
    /// Pace, network and last commit, and how much of them (`info_width`).
    pub info: Rect,
    pub more: u8,
}

/// Windows' own icons, the same set as in the menus and the sidebar.
pub const I_MIC: &str = "\u{E720}";
const I_PEN: &str = "\u{E70F}";
const I_FOLDER: &str = "\u{E8B7}";

const RICH_LABEL: &str = "Rich input";
const RICH_KEYS: &str = "Ctrl+Shift+I";
const CHANGES_LABEL: &str = "Changes";

/// The hover key of the status (see `tool_key`): after the ports and their share ends.
const STATUS_SLOT: u64 = 5 + 2 * MAX_PORTS as u64;
const INFO_SLOT: u64 = STATUS_SLOT + 1;
/// The two buttons in the typing box above the bar (composebox.rs).
pub const MIC_SLOT: u64 = STATUS_SLOT + 2;
pub const SEND_SLOT: u64 = STATUS_SLOT + 3;

/// Between the status and the buttons, with a thin line in the middle.
const STATUS_GAP: f32 = 13.0;
/// With less and less room: how much of the status, how much of pace, network and commit, and
/// whether "Rich input" still says its keys. The buttons themselves stay whole.
const LEVELS: [(u8, u8, bool); 8] = [(1, 4, true), (1, 4, false), (2, 4, false), (2, 3, false), (2, 2, false), (2, 1, false), (2, 0, false), (3, 0, false)];

/// The colour of its keys on the "Rich input" button: `f` = the mouse is on it.
fn keys_ink(f: f32, open: bool) -> Rgb {
    TEXT_DIM.mix(TEXT, if open { 0.25 } else { 0.15 * f })
}

fn port_label(p: u16) -> String {
    format!("localhost:{p}")
}

/// The ports to show, in order. A shared one always stays, also while its server is off.
/// `all_fit`: false when there is no room for every button: the shared ones come first then.
fn port_list(ports: &[u16], shared: &[u16], all_fit: bool) -> Vec<u16> {
    let mut list: Vec<u16> = ports.iter().chain(shared).copied().collect();
    list.sort_unstable();
    list.dedup();
    if !all_fit || list.len() > MAX_PORTS {
        list.sort_by_key(|p| !shared.contains(p));
    }
    list
}

impl App {
    /// Should this pane have the bar? Every pane does: Claude, a shell, or a sleeping chat.
    pub fn toolbar_wanted(&self, id: u64) -> bool {
        self.cfg.toolbar && self.panes.get(&id).is_some_and(|p| !p.shows())
    }

    /// The bar at the bottom of pane rect `r`.
    pub fn toolbar_geometry(&self, id: u64, r: Rect) -> ToolHit {
        let g = &self.gfx;
        let h = self.s(TOOL_H).round();
        let rect = Rect::new(r.x, r.bottom() - h, r.w, h);
        let ch = self.s(CHIP_H).round();
        let y = (rect.y + (h - ch) / 2.0).round();
        let x0 = (r.x + self.s(10.0)).round();
        let pad = self.s(8.0);
        let w = pad + self.s(14.0) + self.s(6.0) + g.measure(RICH_LABEL, &g.ui_small) + self.s(8.0) + g.measure(RICH_KEYS, &g.ui_sub) + pad;
        let name = self.folder_label(id);
        let fw = pad + self.s(14.0) + self.s(6.0) + g.measure(&name, &g.ui_small) + pad;
        // A shared port must be seen: it gets its room before the folder and "Changes" do.
        let shared: Vec<u16> = self.shares.iter().filter(|s| s.pane == id).map(|s| s.port).collect();
        let need = |small: bool| shared.iter().map(|p| self.port_widths(*p, small).0 + self.s(6.0)).sum::<f32>();
        let keys = (g.measure(RICH_KEYS, &g.ui_sub) + self.s(8.0)).round();
        let list = self.panes.get(&id).filter(|p| p.live.is_some()).map(|p| p.stats.ports.clone()).unwrap_or_default();
        let repo = self.pane_repo(id).is_some();
        let changes_w = (pad + self.s(12.0) + self.s(6.0) + g.measure(CHANGES_LABEL, &g.ui_small) + pad).round();
        let mut buttons = ch + self.s(6.0) + w.round() + self.s(6.0) + fw.round() + self.s(6.0);
        if repo {
            buttons += changes_w + self.s(6.0);
        }
        buttons += port_list(&list, &shared, true).iter().take(MAX_PORTS).map(|p| self.port_widths(*p, false).0 + self.s(6.0)).sum::<f32>();
        let right = r.right() - self.s(10.0);
        // Its text starts where the text of the chat above it starts.
        let left = x0 - self.s(4.0).round();
        let has_status = self.chat_status(id).is_some();
        let status_w = |form: u8| if has_status && form > 0 { self.status_width(id, form) + self.s(STATUS_GAP) - (x0 - left) } else { 0.0 };
        let info_w: [f32; 5] = std::array::from_fn(|m| self.info_width(m as u8));
        // The most that leaves all buttons whole. In a very narrow pane the context still goes
        // before the folder and "Changes".
        let (form, more, with_keys) = if !has_status && info_w[1] <= 0.0 {
            (0, 0, true)
        } else {
            let fits = |l: &&(u8, u8, bool)| {
                let info = info_w[l.1 as usize];
                x0 + status_w(l.0) + buttons - if l.2 { 0.0 } else { keys } + if info > 0.0 { info + self.s(8.0) } else { 0.0 } <= right
            };
            let least = x0 + status_w(3) + ch + self.s(12.0) + w.round() - keys + need(true) <= right;
            LEVELS.iter().find(fits).copied().unwrap_or(if has_status && least { (3, 0, false) } else { (0, 0, true) })
        };
        let form = if has_status { form } else { 0 };
        let status = if form > 0 { Rect::new(left, y, self.status_width(id, form), ch) } else { Rect::new(left, y, 0.0, ch) };
        let info = Rect::new(right - info_w[more as usize], y, info_w[more as usize], ch);
        let mic = Rect::new((x0 + status_w(form)).round(), y, ch, ch);
        let mut rich = Rect::new(mic.right() + self.s(6.0), y, w.round() - if with_keys { 0.0 } else { keys }, ch);
        // The buttons end here.
        let edge = if info.w > 0.0 { info.x - self.s(8.0) } else { right };
        let no_keys = rich.w < w.round();
        let mut free = edge - rich.right() - self.s(6.0);
        if !shared.is_empty() && need(true) > free && !no_keys {
            // Then "Rich input" goes without its keys.
            rich.w -= keys;
            free += keys;
        }
        let free = free.max(0.0);
        let small = need(false) > free;
        let kept = need(small);
        let mut folder = Rect::new(rich.right() + self.s(6.0), y, fw.round().min((free - kept).max(0.0)), ch);
        if !shared.is_empty() && folder.w <= self.s(40.0) {
            // Not drawn this narrow, so it takes no room.
            folder.w = 0.0;
        }
        // The next chips only when they fit whole.
        let mut x = if folder.w > 0.0 { folder.right() + self.s(6.0) } else { folder.x };
        let room = |x: f32, w: f32| x + w <= edge;
        let mut changes = Rect::new(x, y, 0.0, ch);
        if repo {
            let w = changes_w;
            if room(x, w + kept) {
                changes.w = w;
                x += w + self.s(6.0);
            }
        }
        let mut ports = [(Rect::default(), 0u16); MAX_PORTS];
        let mut n_ports = 0;
        let mut share = [Rect::default(); MAX_PORTS];
        let wide = |l: &[u16]| l.iter().map(|p| self.port_widths(*p, small).0 + self.s(6.0)).sum::<f32>() - self.s(6.0);
        let in_order = port_list(&list, &shared, true);
        let list = if room(x, wide(&in_order)) { in_order } else { port_list(&list, &shared, false) };
        for p in list.into_iter().take(MAX_PORTS) {
            let (w, end) = self.port_widths(p, small);
            if !room(x, w) || small && !shared.contains(&p) {
                break;
            }
            let r = Rect::new(x, y, w, ch);
            ports[n_ports] = (r, p);
            share[n_ports] = Rect::new(r.right() - end, y, end, ch);
            n_ports += 1;
            x += w + self.s(6.0);
        }
        ToolHit { id, rect, mic, rich, folder, changes, ports, share, small, n_ports, status, form, info, more }
    }

    /// How wide the button of a port is, and how wide its share end is.
    fn port_widths(&self, p: u16, small: bool) -> (f32, f32) {
        let g = &self.gfx;
        if small {
            let end = self.s(24.0).round();
            return ((self.s(24.0) + g.measure(&format!(":{p}"), &g.ui_small)).round() + end, end);
        }
        let word = self.share_of(p).map_or("", crate::sharecard::chip_word);
        let end = if word.is_empty() { self.s(24.0) } else { self.s(24.0) + g.measure(word, &g.ui_small) + self.s(6.0) }.round();
        let front = self.s(8.0) + self.s(12.0) + g.measure(&port_label(p), &g.ui_small) + self.s(5.0) + self.s(12.0) + self.s(4.0);
        (front.round() + end, end)
    }

    /// The folder button's text: the last part of the tab's folder ("Harbor").
    fn folder_label(&self, id: u64) -> String {
        self.pane_folder(id).map(|d| crate::folders::short_name(&d)).unwrap_or_else(|| "Folder".into())
    }

    pub fn toolbar_at(&self, x: f32, y: f32) -> Option<ToolHit> {
        self.ui.tools.iter().find(|t| t.rect.contains(x, y)).copied()
    }

    /// Mouse press on a bar. Returns true when it was on one.
    pub fn toolbar_mouse_down(&mut self, x: f32, y: f32) -> bool {
        let Some(t) = self.toolbar_at(x, y) else { return false };
        self.focus_pane(t.id);
        let wants_live = t.mic.contains(x, y) || t.rich.contains(x, y);
        if wants_live && self.panes.get(&t.id).is_some_and(|p| p.dormant.is_some()) {
            // A sleeping tab: wake the chat first. If it did not start (it is open in
            // another window and Grace asks first), stop here.
            self.resume(t.id);
            if self.panes.get(&t.id).is_none_or(|p| p.live.is_none()) {
                return true;
            }
            self.relayout();
        }
        if t.mic.contains(x, y) {
            self.guess_clear();
            self.toggle_voice();
        } else if t.rich.contains(x, y) {
            self.box_toggle();
        } else if t.folder.contains(x, y) {
            let (sx, sy) = self.to_screen(t.folder.x, t.folder.bottom());
            self.folder_menu(t.id, sx, sy);
            return true;
        } else if t.changes.contains(x, y) {
            self.open_diff_view(t.id);
            return true;
        } else if t.info.contains(x, y) && x > t.info.right() - self.commit_width(t.more) {
            self.open_git();
            return true;
        } else if let Some(i) = (0..t.n_ports).find(|i| t.share[*i].contains(x, y)) {
            self.share_open(t.id, t.ports[i].1, false);
            return true;
        } else if let Some((_, p)) = t.ports[..t.n_ports].iter().find(|(r, _)| r.contains(x, y)) {
            let p = *p;
            self.share_browse(&format!("http://localhost:{p}/"));
            self.show_toast(format!("Opening localhost:{p} in your browser."));
            return true;
        }
        unsafe {
            SetCapture(self.hwnd);
        }
        self.invalidate();
        true
    }

    /// The mic button's colors: (background, icon). Red while it listens.
    pub fn mic_colors(&self, id: u64, hot: bool) -> (Option<Rgb>, Rgb) {
        match self.voice_on(id) {
            Some(v) if v.stopping => (Some(TEXT_DIM.mix(BG, 0.5)), TEXT),
            Some(v) if v.engine.is_none() => (Some(RED.mix(BG, 0.5)), CURSOR),
            Some(_) => (Some(RED), CURSOR),
            None if hot => (Some(TAB_HOVER), TEXT),
            None => (None, TEXT_DIM),
        }
    }

    /// Next to the buttons while the mic listens: "Listening" and the words so far.
    fn paint_voice_status(&self, t: &ToolHit) {
        let Some(v) = self.voice_on(t.id) else { return };
        let g = &self.gfx;
        let mut after = if t.folder.w > self.s(40.0) { t.folder.right() } else { t.rich.right() };
        if t.changes.w > 0.0 {
            after = after.max(t.changes.right());
        }
        if t.n_ports > 0 {
            after = after.max(t.ports[t.n_ports - 1].0.right());
        }
        let x0 = after + self.s(12.0);
        let right = t.rect.right() - self.s(10.0);
        if right - x0 < self.s(60.0) {
            return;
        }
        let live = v.engine.is_some() && !v.stopping;
        let label = match (v.stopping, v.engine) {
            (true, Some(crate::voice::Engine::Whisper)) => "Turning speech into text…",
            (true, _) => "Finishing…",
            (false, Some(crate::voice::Engine::Whisper)) => "Listening",
            (false, None) => "Starting the mic…",
            (false, Some(crate::voice::Engine::Modern)) => "Listening",
            (false, Some(crate::voice::Engine::Offline)) => "Listening (offline)",
        };
        let dot = self.s(3.5);
        g.circle(x0 + dot, t.rect.cy(), dot, if live { RED } else { AMBER });
        let lx = x0 + dot * 2.0 + self.s(6.0);
        let lw = g.measure(label, &g.ui_small);
        g.text(label, &g.ui_small, Rect::new(lx, t.rect.y, lw + 2.0, t.rect.h), TEXT);
        let px = lx + lw + self.s(10.0);
        let room = right - px;
        if room < self.s(30.0) {
            return;
        }
        // The text box is as wide as the text, so it starts right after the label.
        let (s, c) = if !v.partial.is_empty() {
            (crate::voice::tail_that_fits(&v.partial, room, |s| g.measure(s, &g.ui_small)), FG)
        } else if live {
            let hint = if v.hold.is_some() { "talk now · let go of Right Alt to type it" } else { "talk now · click the mic or press Esc to stop" };
            (hint.to_string(), TEXT_DIM)
        } else {
            return;
        };
        let w = (g.measure(&s, &g.ui_small) + 2.0).min(room);
        g.text(&s, &g.ui_small, Rect::new(px, t.rect.y, w, t.rect.h), c);
    }

    /// The hover key of a toolbar button (fade.rs): 1 mic, 2 Rich input, 3 folder,
    /// 4 Changes, 5.. ports, then the share end of each port.
    pub fn tool_key(id: u64, slot: u64) -> u64 {
        5 << 40 | id << 8 | slot
    }

    /// Which toolbar button is at (x, y), as a hover key (0 = none).
    pub fn tool_hover_key(&self, x: f32, y: f32) -> u64 {
        if let Some(b) = self.box_at(x, y) {
            return if b.mic.contains(x, y) {
                Self::tool_key(b.id, MIC_SLOT)
            } else if b.send.contains(x, y) {
                Self::tool_key(b.id, SEND_SLOT)
            } else {
                0
            };
        }
        let Some(t) = self.toolbar_at(x, y) else { return 0 };
        let slot = if t.mic.contains(x, y) {
            1
        } else if t.rich.contains(x, y) {
            2
        } else if t.folder.w > self.s(40.0) && t.folder.contains(x, y) {
            3
        } else if t.changes.w > 0.0 && t.changes.contains(x, y) {
            4
        } else if let Some(i) = (0..t.n_ports).find(|i| t.share[*i].contains(x, y)) {
            (5 + MAX_PORTS + i) as u64
        } else if let Some(i) = t.ports[..t.n_ports].iter().position(|(r, _)| r.contains(x, y)) {
            5 + i as u64
        } else if t.status.contains(x, y) {
            STATUS_SLOT
        } else if t.info.contains(x, y) {
            INFO_SLOT
        } else {
            return 0;
        };
        Self::tool_key(t.id, slot)
    }

    pub fn paint_toolbars(&self) {
        let g = &self.gfx;
        let r = self.s(7.0);
        // How lit a button is (0 = resting, 1 = mouse on it), easing in and out.
        let lit = |id: u64, slot: u64| self.hover_fade.amount(Self::tool_key(id, slot));
        let chip_fill = |t: f32| BG.mix(TAB_HOVER, t);
        for t in &self.ui.tools {
            let open = self.ui.boxes.iter().any(|b| b.id == t.id);
            // Mic: an icon-only chip. Red while it listens.
            let hot = lit(t.id, 1) > 0.5;
            let (fill, icon) = self.mic_colors(t.id, hot);
            g.round(t.mic, r, fill.unwrap_or(chip_fill(lit(t.id, 1))), 1.0);
            g.icon(I_MIC, t.mic, icon);
            self.paint_voice_status(t);
            if t.status.w > 0.0 {
                self.paint_status(t.id, t.status, t.form, lit(t.id, STATUS_SLOT));
                g.fill_a(Rect::new((t.status.right() + self.s(STATUS_GAP / 2.0)).round(), t.rect.cy() - self.s(7.0), 1.0, self.s(14.0)), Rgb::hex(0xFFFFFF), 0.12);
            }
            if self.voice_on(t.id).is_none() {
                // While you talk, the words you say have this place.
                self.paint_info(t.info, t.more);
            }

            // Rich input: a pen, the label, and its keys (thinner).
            let f = lit(t.id, 2);
            g.round(t.rich, r, if open { TAB_ON } else { chip_fill(f) }, 1.0);
            let fg = if open { TEXT } else { TEXT_DIM.mix(TEXT, f) };
            let pad = self.s(8.0);
            let icon = Rect::new((t.rich.x + pad).round(), t.rich.y, self.s(14.0).round(), t.rich.h);
            g.icon(I_PEN, icon, fg);
            let tx = icon.right() + self.s(6.0);
            let lw = g.measure(RICH_LABEL, &g.ui_small);
            g.text(RICH_LABEL, &g.ui_small, Rect::new(tx, t.rich.y, lw + 2.0, t.rich.h), fg);
            let kx = tx + lw + self.s(8.0);
            if t.rich.right() - kx > self.s(20.0) {
                g.text(RICH_KEYS, &g.ui_sub, Rect::new(kx, t.rich.y, t.rich.right() - kx, t.rich.h), keys_ink(f, open));
            }

            // Folder: a folder icon and the folder's name.
            if t.folder.w > self.s(40.0) {
                let f = lit(t.id, 3);
                g.round(t.folder, r, chip_fill(f), 1.0);
                let fg = TEXT_DIM.mix(TEXT, f);
                let icon = Rect::new((t.folder.x + pad).round(), t.folder.y, self.s(14.0).round(), t.folder.h);
                g.icon(I_FOLDER, icon, fg);
                let tx = icon.right() + self.s(6.0);
                g.text(&self.folder_label(t.id), &g.ui_small, Rect::new(tx, t.folder.y, t.folder.right() - tx - pad / 2.0, t.folder.h), fg);
            }

            // Changes: a box with "+" and "−", like a diff, and the label.
            if t.changes.w > 0.0 {
                let c = t.changes;
                let f = lit(t.id, 4);
                g.round(c, r, chip_fill(f), 1.0);
                let fg = TEXT_DIM.mix(TEXT, f);
                let icon = Rect::new((c.x + pad).round(), c.y, self.s(12.0).round(), c.h);
                g.icon_diff(icon, fg, GREEN, RED);
                let tx = icon.right() + self.s(6.0);
                g.text(CHANGES_LABEL, &g.ui_small, Rect::new(tx, c.y, c.right() - tx, c.h), fg);
            }

            // Ports: a green dot, "localhost:3000" and an arrow (opens the browser). Then the
            // share end: an icon, and once it is shared who can open it, on a soft light.
            for (k, (pr, p)) in t.ports[..t.n_ports].iter().enumerate() {
                let end = t.share[k];
                let e = lit(t.id, (5 + MAX_PORTS + k) as u64);
                let shared = self.share_of(*p);
                let f = lit(t.id, 5 + k as u64);
                g.round(*pr, r, chip_fill(f.max(e)), 1.0);
                let fg = TEXT_DIM.mix(TEXT, f);
                let dot = self.s(3.0);
                let off = shared.is_some_and(|s| s.gone.is_some());
                g.circle(pr.x + pad + dot, pr.cy(), dot, if off { TEXT_DIM } else { GREEN });
                let tx = pr.x + pad + self.s(12.0);
                let label = if t.small { format!(":{p}") } else { port_label(*p) };
                let lw = g.measure(&label, &g.ui_small);
                g.text(&label, &g.ui_small, Rect::new(tx, pr.y, lw + 2.0, pr.h), fg);
                if !t.small {
                    g.text(crate::linkmenu::I_OPEN_SMALL, &g.icons_small, Rect::new(tx + lw + self.s(5.0), pr.y, self.s(11.0), pr.h), fg);
                }

                let (icon, tint) = shared.map_or((crate::sharecard::I_SHARE, LINK_HOVER), crate::sharecard::look);
                let word = shared.filter(|_| !t.small).map_or("", crate::sharecard::chip_word);
                let on = shared.is_some_and(|s| s.url().is_some());
                let open = self.ui.share.card_for(*p).is_some_and(|c| c.pane == t.id);
                let col = if on || icon == crate::sharecard::I_WARN { tint.mix(HEAD_TEXT, 0.15 + 0.35 * e) } else { TEXT_DIM.mix(TEXT, if open { 1.0 } else { e }) };
                if on {
                    g.blend(end, r, (tint, 0.20), (tint, 0.08), 1.0);
                } else if e > 0.0 || open {
                    g.round(end, r, HEAD_TEXT, 0.07 * if open { 1.0 } else { e });
                }
                crate::sharecard::icon(g, icon, true, Rect::new(end.x + self.s(6.0), end.y, self.s(12.0), end.h), col);
                if !word.is_empty() {
                    g.text(word, &g.ui_small, Rect::new(end.x + self.s(23.0), end.y, end.w - self.s(24.0), end.h), col);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_can_be_read() {
        for (ink, on) in [(keys_ink(0.0, false), BG), (keys_ink(1.0, false), TAB_HOVER), (keys_ink(0.0, true), TAB_ON)] {
            assert!(contrast(ink, on) >= 4.5, "{ink:?} on {on:?}: {}", contrast(ink, on));
        }
    }

    #[test]
    fn a_shared_port_always_has_its_button() {
        assert_eq!(port_list(&[3000, 5173], &[], true), [3000, 5173]);
        // Its server is off for a moment (a restart).
        assert_eq!(port_list(&[], &[3000], true), [3000]);
        assert_eq!(port_list(&[3000, 5173], &[5173], true), [3000, 5173]);
        // No room for all, or too many: the shared one comes first.
        assert_eq!(port_list(&[3000, 5173], &[5173], false), [5173, 3000]);
        assert_eq!(port_list(&[1, 2, 3, 4, 5], &[5], true), [5, 1, 2, 3, 4]);
    }
}
