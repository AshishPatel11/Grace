//! The page of a sleeping tab: the logo's ring with a moon in it, what this chat was about, and
//! how to wake it. Nothing moves on it: it is only drawn again when something changes.
//!
//! What you asked last comes from the end of the chat's log. A thread reads it once, when the page
//! is on screen for the first time. It stays in memory only: it is not saved, logged or sent.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use crate::app::{App, TIMER_ANIM};
use crate::finder::{has, texts};
use crate::gfx::Rgb;
use crate::layout::Rect;
use crate::pane::{AppEvent, Dormant};
use crate::procmon::fmt_bytes;
use crate::sidebar::{long_age, progress, I_MOON};
use crate::theme::*;

/// Hover key of the page (fade.rs), with the pane's id.
const KEY: u64 = 14 << 40;
const WHITE: Rgb = Rgb::hex(0xFFFFFF);
/// The logo's ring (assets/logo/grace.svg): the dark ring, and its two lights.
const RING_DARK: Rgb = Rgb::hex(0x242932);
const RING_BLUE: Rgb = Rgb::hex(0x8FB4E6);
const RING_TEAL: Rgb = Rgb::hex(0x62C2B9);
const MOON: Rgb = Rgb::hex(0xC3D2EA);
const WAKE_TEXT: Rgb = Rgb::hex(0xF3CFAD);
/// How long the page takes to go when the tab wakes, and what you asked to come.
const WAKE_MS: f32 = 280.0;
const COME_MS: f32 = 240.0;

// The page from top to bottom, in pixels at 100%.
const RING: (f32, f32) = (64.0, 150.0);
const RING_GAP: f32 = 32.0;
const INFO_GAP: f32 = 8.0;
const INFO_H: f32 = 18.0;
const WORDS_GAP: f32 = 22.0;
const WORDS_LINE: f32 = 22.0;
const GO_GAP: f32 = 34.0;
const GO_H: f32 = 26.0;
/// It stands a little over the middle.
const LIFT: f32 = 44.0;
const EDGE: f32 = 12.0;

/// What the chat's log says. (No text in `Debug`: this must never land in the log file.)
#[derive(Clone, Default)]
pub struct Last {
    asked: Option<Instant>,
    came: Option<Instant>,
    /// It came late: the page makes room for it instead of jumping.
    glides: bool,
    question: Option<String>,
    used: Option<SystemTime>,
}

impl std::fmt::Debug for Last {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Last")
    }
}

/// A page that fades out over the program that just started.
pub struct Waking {
    id: u64,
    since: Instant,
    /// Where the page was: the pane can get lower when it wakes (Rich input).
    r: Rect,
    d: Dormant,
    cwd: String,
    title: String,
}

/// What is shown in a pane of this height, and how big.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fit {
    /// 1 = the page as it is meant, 0 = the ring and the gaps as small as they get.
    big: f32,
    ring: bool,
    words: bool,
    info: bool,
}

impl Fit {
    fn ring(&self) -> f32 {
        if self.ring { RING.0 + (RING.1 - RING.0) * self.big } else { 0.0 }
    }
    fn air(&self, gap: f32) -> f32 {
        gap * (0.5 + 0.5 * self.big)
    }
    /// The whole column, for a title and words of this height.
    fn height(&self, title: f32, words: f32) -> f32 {
        let ring = if self.ring { self.ring() + self.air(RING_GAP) } else { 0.0 };
        let info = if self.info { INFO_GAP + INFO_H } else { 0.0 };
        let words = if self.words { self.air(WORDS_GAP) + words } else { 0.0 };
        ring + title + info + words + self.air(GO_GAP) + GO_H
    }
    fn needs(&self, title: f32, words: f32) -> f32 {
        self.height(title, words) + LIFT * self.big + 2.0 * EDGE
    }
}

/// Only the title and how to wake it.
const BARE: Fit = Fit { big: 0.0, ring: false, words: false, info: false };

/// With less and less height the ring gets smaller, then what you asked goes, then the ring, then
/// the line with the project. The title and how to wake it always stay.
fn fit(h: f32, title: f32, words: f32) -> Fit {
    let list = [(true, true, true), (true, false, true), (false, false, true), (false, false, false)];
    for (ring, w, info) in list {
        if w && words <= 0.0 {
            continue;
        }
        let small = Fit { big: 0.0, ring, words: w, info };
        let (min, max) = (small.needs(title, words), Fit { big: 1.0, ..small }.needs(title, words));
        if min <= h {
            return Fit { big: if ring { ((h - min) / (max - min)).min(1.0) } else { 0.0 }, ..small };
        }
    }
    BARE
}

/// Which parts of the info line have room, given each one's width (with its dot) and how early it
/// goes (the highest first). The project (0) always stays.
fn keep(parts: &[(f32, u8)], room: f32) -> Vec<bool> {
    let mut on = vec![true; parts.len()];
    let sum = |on: &[bool]| parts.iter().zip(on).filter(|p| *p.1).map(|p| p.0 .0).sum::<f32>();
    while sum(&on) > room {
        let Some(k) = (0..parts.len()).filter(|&k| on[k] && parts[k].1 > 0).max_by_key(|&k| parts[k].1) else { break };
        on[k] = false;
    }
    on
}

/// "just now", "5 min ago", "2 hours ago", "3 days ago", "2 weeks ago", "4 months ago".
fn ago(secs: u64) -> String {
    let many = |n: u64, what: &str| format!("{n} {what}{} ago", if n == 1 { "" } else { "s" });
    match secs / 86_400 {
        0 if secs < 60 => "just now".into(),
        0..=13 => format!("{} ago", long_age(secs)),
        d @ 14..=59 => many(d / 7, "week"),
        d @ 60..=729 => many(d / 30, "month"),
        d => many(d / 365, "year"),
    }
}

/// A folder without its first parts, when there is no room for all: "…\client-a\web".
fn short_path(path: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(path) {
        return path.into();
    }
    let ends = path.match_indices(['\\', '/']).skip(1).map(|(i, _)| format!("…{}", &path[i..]));
    let ends: Vec<String> = ends.filter(|s| s.chars().count() > 2).collect();
    ends.iter().find(|s| fits(s)).or(ends.last()).cloned().unwrap_or(path.into())
}

/// Your words without what Claude Code puts around them ("<system-reminder>…</system-reminder>"),
/// in one line. Its tags have a "-" or "_" in their name; a "<div>" is yours.
fn plain(text: &str) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(at) = rest.find('<') {
        let tag: String = rest[at + 1..].chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect();
        if !tag.contains(['-', '_']) {
            out.push_str(&rest[..at + 1]);
            rest = &rest[at + 1..];
            continue;
        }
        out.push_str(&rest[..at]);
        let end = format!("</{tag}>");
        rest = rest[at..].find(&end).map_or("", |e| &rest[at + e + end.len()..]);
    }
    out.push_str(rest);
    let line: Vec<&str> = out.split_whitespace().collect();
    line.join(" ").chars().take(400).collect()
}

/// What you asked in this line of a log; None when it is something else.
fn asked_in(line: &[u8]) -> Option<String> {
    let queued = has(line, b"\"queued_command\"");
    if !queued && !has(line, b"\"type\":\"user\"") || has(line, b"\"type\":\"tool_result\"") {
        return None;
    }
    let v: serde_json::Value = serde_json::from_slice(line).ok()?;
    let is = |k: &str| v.get(k).and_then(|b| b.as_bool()) == Some(true);
    if is("isMeta") || is("isSidechain") || is("isCompactSummary") {
        return None;
    }
    let content = match v.get("type")?.as_str()? {
        "user" => v.pointer("/message/content")?,
        // Written while Claude was at work.
        "attachment" if v.pointer("/attachment/type")? == "queued_command" => v.pointer("/attachment/prompt")?,
        _ => return None,
    };
    let said: Vec<String> = texts(content).into_iter().map(plain).filter(|t| !t.is_empty() && !t.starts_with("[Request interrupted")).collect();
    (!said.is_empty()).then(|| said.join(" "))
}

/// The newest question in the end of a log. (Its first line can be cut: then it is no JSON.)
fn last_in(end: &[u8]) -> Option<String> {
    end.split(|b| *b == b'\n').rev().find_map(asked_in)
}

/// The same for a file. After your question Claude can have read a lot, so it looks further back
/// step by step, but never through a whole big log.
fn last_question(log: &Path) -> Option<String> {
    let mut f = std::fs::File::open(log).ok()?;
    let len = f.metadata().ok()?.len();
    let mut end = Vec::new();
    for back in [256 << 10, 2 << 20, 8 << 20] {
        end.clear();
        f.seek(SeekFrom::Start(len.saturating_sub(back))).ok()?;
        (&mut f).take(back).read_to_end(&mut end).ok()?;
        let found = last_in(&end);
        if found.is_some() || back >= len {
            return found;
        }
    }
    None
}

/// Slow at both ends: for things that turn.
fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

impl App {
    /// The page of pane `id` in `r`.
    pub fn paint_sleeping(&mut self, id: u64, r: Rect, d: &Dormant, cwd: &str, title: &str) {
        if let Some(chat) = d.claude_session.clone().filter(|_| d.last.asked.is_none()) {
            self.ask_last(id, chat);
        }
        self.ui.cards.push((id, r));
        let shown = self.paint_page(id, r, d, cwd, title, 0.0);
        if crate::dev() {
            if let Some(p) = self.panes.get_mut(&id) {
                p.chat_info = Some(shown);
            }
        }
    }

    /// Reads the end of the chat's log in the background.
    fn ask_last(&mut self, id: u64, chat: String) {
        let Some(d) = self.panes.get_mut(&id).and_then(|p| p.dormant.as_mut()) else { return };
        d.last.asked = Some(Instant::now());
        let tx = self.tx.clone();
        let _ = std::thread::Builder::new().name("last-question".into()).spawn(move || {
            let Some(log) = crate::images::transcript_path(&chat) else { return };
            let used = std::fs::metadata(&log).and_then(|m| m.modified()).ok();
            let _ = tx.send(AppEvent::Asleep(id, chat, last_question(&log), used));
            crate::pane::wake();
        });
    }

    /// The answer. Returns true when it is on screen.
    pub fn on_asleep(&mut self, id: u64, chat: String, question: Option<String>, used: Option<SystemTime>) -> bool {
        let Some(d) = self.panes.get_mut(&id).and_then(|p| p.dormant.as_mut()) else { return false };
        if d.claude_session.as_ref() != Some(&chat) {
            return false;
        }
        let late = d.last.asked.is_some_and(|t| t.elapsed() > Duration::from_millis(100));
        d.last = Last { came: Some(Instant::now()), glides: late && crate::win::animations(), question, used, ..d.last };
        self.ui.panes.iter().any(|p| p.0 == id)
    }

    /// The page of a tab that is about to wake (None: it is not on screen, or Windows'
    /// "animation effects" are off).
    pub fn page_before(&self, id: u64) -> Option<Waking> {
        let r = self.ui.panes.iter().find(|p| p.0 == id)?.1;
        let p = self.panes.get(&id).filter(|_| crate::win::animations())?;
        let d = p.dormant.clone().filter(|d| !d.no_claude)?;
        Some(Waking { id, since: Instant::now(), r, d, cwd: p.cwd.clone().unwrap_or_default(), title: p.display_title() })
    }

    /// It woke: the page fades out over it.
    pub fn page_goes(&mut self, page: Option<Waking>) {
        let page = page.filter(|w| self.panes.get(&w.id).is_some_and(|p| p.live.is_some()));
        self.ui.waking.extend(page.map(|w| Waking { since: Instant::now(), ..w }));
    }

    /// Over a pane that just woke.
    pub fn paint_waking(&mut self, id: u64, r: Rect) {
        self.ui.waking.retain(|w| w.since.elapsed().as_secs_f32() * 1000.0 < WAKE_MS);
        let Some(w) = self.ui.waking.iter().find(|w| w.id == id) else { return };
        let t = (w.since.elapsed().as_secs_f32() * 1000.0 / WAKE_MS).min(1.0);
        self.gfx.see_through(1.0 - t * t);
        self.gfx.fill(r, BG);
        self.paint_page(id, w.r, &w.d, &w.cwd, &w.title, t);
        self.gfx.see_through(1.0);
        self.soon();
    }

    /// Draw again in 15 ms.
    fn soon(&self) {
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), TIMER_ANIM, 15, None);
        }
    }

    pub fn page_hover_key(&self, x: f32, y: f32) -> u64 {
        let asleep = |id: &u64| self.panes.get(id).is_some_and(|p| p.dormant.as_ref().is_some_and(|d| !d.no_claude));
        self.pane_at(x, y).map(|p| p.0).filter(asleep).map_or(0, |id| KEY | id)
    }

    /// `wake`: 0 = asleep, 1 = gone. Returns what it shows, for tests.
    fn paint_page(&self, id: u64, r: Rect, d: &Dormant, cwd: &str, title: &str, wake: f32) -> serde_json::Value {
        let g = &self.gfx;
        let s = g.scale;
        let root = self.tab_of(id).map_or("", |i| self.tabs[i].group.as_str());
        let lit = self.hover_fade.amount(KEY | id);
        let (w, h, cx) = (r.w / s, r.h / s, r.cx());
        let chat = d.claude_session.is_some();
        let [big, small, text, go, key, mono] = &g.page[..] else { return Default::default() };

        // How much is there. Words that came late get their room bit by bit.
        let (title_fmt, title_line) = if w < 340.0 || h < 190.0 { (small, 26.0) } else { (big, 36.0) };
        let title: String = title.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect();
        let tw = (w - 48.0).clamp(20.0, 640.0) * s;
        let mut head = g.block(&title, "", title_fmt, tw, 2);
        if head.as_ref().is_some_and(|b| b.1 > 1) && h < BARE.needs(2.0 * title_line, 0.0) {
            head = g.block(&title, "", title_fmt, tw, 1);
        }
        let title_h = head.as_ref().map_or(1, |b| b.1) as f32 * title_line;
        let ww = (w - 48.0).clamp(20.0, 480.0) * s;
        let folder = (!chat && !cwd.is_empty()).then(|| short_path(cwd, |p| g.measure(p, mono) <= ww));
        let words: Vec<_> = match (&d.last.question, &folder) {
            (Some(q), _) if chat => g.block(&format!("“{q}"), "”", text, ww, 2).map(|b| (b, 0.72)).into_iter().collect(),
            (_, Some(f)) => [g.block("Starts again in this folder", "", text, ww, 1).map(|b| (b, 0.72)), g.block(f, "", mono, ww, 1).map(|b| (b, 0.86))].into_iter().flatten().collect(),
            _ => Vec::new(),
        };
        let words_h = words.iter().map(|b| b.0 .1).sum::<usize>() as f32 * WORDS_LINE;
        let seen = if chat { d.last.came.map_or(0.0, |t| progress(t, COME_MS)) } else { 1.0 };
        if chat && d.last.came.is_some() && seen < 1.0 {
            self.soon();
        }
        let room = if d.last.glides { seen } else { 1.0 };
        let fit = {
            let (a, b) = (fit(h, title_h, 0.0), fit(h, title_h, words_h));
            Fit { big: a.big + (b.big - a.big) * room, ..b }
        };
        let words_h = if fit.words { (fit.air(WORDS_GAP) + words_h) * room } else { 0.0 };
        let all = Fit { words: false, ..fit }.height(title_h, 0.0) + words_h;
        let mut y = r.y + ((h - LIFT * fit.big - all) / 2.0).max(4.0) * s;

        // The project's light, then the ring.
        let ring = fit.ring() * s;
        let from = if fit.ring { y + ring / 2.0 - 18.0 * s } else { y + title_h * s / 2.0 };
        let reach = (0.6 * r.w).min(560.0 * s);
        g.glow(r, 0.0, (cx, from), (reach, 0.75 * reach), self.project_skin(root).light, 0.20);
        g.grain(r, 0.0);
        if fit.ring {
            let (cy, k) = (y + ring / 2.0, ring / RING.1);
            let (radius, width) = (62.0 * k, 10.0 * k);
            let turn = smooth(wake) / 4.0;
            let ends = [(30.0 / 360.0 + turn, RING_BLUE), (210.0 / 360.0 + turn, RING_TEAL)];
            for (at, c) in ends {
                let (sin, cos) = (at * std::f32::consts::TAU).sin_cos();
                let (x, y, far) = (cx + radius * sin, cy - radius * cos, 47.0 * k);
                g.glow(Rect::new(x - far, y - far, 2.0 * far, 2.0 * far), far, (x, y), (far, far), c, 0.29 + 0.13 * lit.max(0.0) + 0.30 * wake);
            }
            g.ring(cx, cy, radius, width, RING_DARK, 1.0);
            for (at, c) in ends {
                g.comet(cx, cy, radius, width, at, RING_DARK, RING_DARK.mix(c, 0.86));
            }
            g.icon_at(I_MOON, cx, cy, 38.0 * k, MOON);
            y += ring + fit.air(RING_GAP) * s;
        }

        if let Some((l, _)) = &head {
            g.draw_layout_a(l, (cx - tw / 2.0).round(), y.round(), WHITE, 0.96);
        }
        y += title_h * s;
        let mut line = String::new();
        if fit.info {
            y += INFO_GAP * s;
            line = self.paint_page_info(id, r, y, root, d, seen, room);
            y += INFO_H * s;
        }
        if fit.words {
            let mut at = y + fit.air(WORDS_GAP) * s;
            for ((l, n), a) in &words {
                g.draw_layout_a(l, (cx - ww / 2.0).round(), at.round(), WHITE, a * seen);
                at += *n as f32 * WORDS_LINE * s;
            }
        }
        y += (words_h + fit.air(GO_GAP)) * s;

        // "Press [Enter] or click to wake it"; without "Press" where that is too wide.
        let ink = WAKE_TEXT.mix(WHITE, 0.45 * lit);
        let end = if chat { "or click to wake it" } else { "or click to start it" };
        let (gap, row) = (9.0 * s, GO_H * s);
        let (pw, kw, ew) = (g.measure("Press", go).ceil(), (g.measure("Enter", key) + 20.0 * s).round(), g.measure(end, go).ceil());
        let press = pw + kw + ew + 2.0 * gap <= r.w - 24.0 * s;
        let mut x = (cx - (if press { pw + gap } else { 0.0 } + kw + gap + ew) / 2.0).round();
        let y = y.round();
        if press {
            g.text_a("Press", go, Rect::new(x, y, pw + 2.0, row), ink, 1.0);
            x += pw + gap;
        }
        let cap = Rect::new(x.round(), y, kw, row.round());
        g.round(cap, 7.0 * s, WHITE, 0.07 + 0.05 * lit);
        g.lit_edge(cap, 7.0 * s, 0.20 + 0.10 * lit, 0.08 + 0.05 * lit, 1.0, 1.0);
        g.text_a("Enter", key, cap, ink, 1.0);
        g.text_a(end, go, Rect::new(cap.right() + gap, y, ew + 2.0, row), ink, 1.0);
        let words = fit.words.then(|| d.last.question.clone().or(folder)).flatten();
        serde_json::json!({"title": title, "title_lines": title_h / title_line, "info": line, "words": words, "ring": fit.ring(),
            "go": format!("{}[Enter] {end}", if press { "Press " } else { "" }), "enter": [cap.x, cap.y, cap.w, cap.h], "bottom": cap.bottom()})
    }

    /// Its project, branch, how long ago, account, what sleeping gave back: as much as fits.
    #[allow(clippy::too_many_arguments)]
    fn paint_page_info(&self, id: u64, r: Rect, y: f32, root: &str, d: &Dormant, seen: f32, room: f32) -> String {
        let g = &self.gfx;
        let s = g.scale;
        let used = d.last.used.map(|t| ago(t.elapsed().unwrap_or_default().as_secs()));
        let account = self.panes.get(&id).and_then(|p| self.account_note(&p.account));
        let freed = d.freed_mb.filter(|mb| *mb > 0).map(|mb| format!("gave back {}", fmt_bytes(mb * 1_048_576)));
        // Each part: its words, how early it goes, how visible it is, how much of its room it has.
        let parts = [
            (Some(self.project_label(root)), 0, 1.0, 1.0),
            (self.project_branch(root), 3, 1.0, 1.0),
            (used, 1, seen, room),
            (account, 2, 1.0, 1.0),
            (freed, 4, 1.0, 1.0),
        ];
        let parts: Vec<_> = parts.into_iter().filter_map(|(t, rank, a, k)| Some((t?, rank, a, k))).collect();
        let (gap, dot, tile) = (8.0 * s, g.measure("·", &g.ui), (INFO_H * s).round());
        let wide = |t: &str, rank: u8| if rank == 0 { tile + gap + g.measure(t, &g.ui_bold) } else { 2.0 * gap + dot + g.measure(t, &g.ui) };
        let sizes: Vec<(f32, u8)> = parts.iter().map(|(t, rank, ..)| (wide(t, *rank), *rank)).collect();
        let most = r.w - 32.0 * s;
        let on = keep(&sizes, most);
        let shown = || parts.iter().zip(&sizes).zip(&on).filter(|p| *p.1).map(|p| p.0);
        let sum: f32 = shown().map(|((.., k), (w, _))| w * k).sum::<f32>().min(most);
        let mut x = r.cx() - sum / 2.0;
        let mut said = Vec::new();
        for ((t, rank, a, k), (w, _)) in shown() {
            let at = |x: f32, w: f32| Rect::new(x, y.round(), w + 2.0, tile);
            if *rank == 0 {
                self.paint_tile(root, Rect::new(x.round(), y.round(), tile, tile), 1.0);
                g.text_a(t, &g.ui_bold, at(x + tile + gap, w.min(most) - tile - gap), WHITE, 0.86);
            } else {
                g.text_a("·", &g.ui, at(x + gap, dot), WHITE, 0.66 * a);
                g.text_a(t, &g.ui, at(x + 2.0 * gap + dot, w - 2.0 * gap - dot), WHITE, 0.66 * a);
            }
            x += w * k;
            said.push(t.as_str());
        }
        said.join(" · ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(text: &str) -> String {
        serde_json::json!({"type": "user", "message": {"role": "user", "content": text}}).to_string()
    }

    #[test]
    fn finds_what_you_asked_last() {
        let tool = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"Which file?"}]}}"#;
        let answer = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Done. \"type\":\"user\""}]}}"#;
        let log = |lines: &[&str]| last_in(lines.join("\n").as_bytes());
        let (one, two) = (user("Fix the cart"), user("Are the  totals\nright now?"));
        assert_eq!(log(&[&one, answer, &two, tool, answer, ""]).as_deref(), Some("Are the totals right now?"));
        // What Claude Code itself writes in your name.
        for noise in [
            user("<command-name>/clear</command-name>\n<command-message>clear</command-message>"),
            user("<local-command-stdout>Bye</local-command-stdout>"),
            user("<task-notification>done</task-notification>"),
            user("[Request interrupted by user]"),
            user("  "),
            r#"{"type":"user","isMeta":true,"message":{"content":"Caveat: local commands"}}"#.into(),
            r#"{"type":"user","isCompactSummary":true,"message":{"content":"This session goes on"}}"#.into(),
            r#"{"type":"user","isSidechain":true,"message":{"content":"Search the atlas-api"}}"#.into(),
            r#"{"type":"system","content":"\"type\":\"user\""}"#.into(),
        ] {
            assert_eq!(log(&[&one, &noise]).as_deref(), Some("Fix the cart"), "{noise}");
        }
        assert_eq!(log(&[answer, tool]), None);
        // The end of a file starts in the middle of a line.
        assert_eq!(last_in(&two.as_bytes()[9..]), None);
        let parts = r#"{"type":"user","message":{"content":[{"type":"image","source":{}},{"type":"text","text":"<system-reminder>x</system-reminder>"},{"type":"text","text":"Why is the logo cut?"}]}}"#;
        assert_eq!(log(&[parts]).as_deref(), Some("Why is the logo cut?"));
        let queued = r#"{"type":"attachment","attachment":{"type":"queued_command","prompt":"And the notes too"}}"#;
        assert_eq!(log(&[&one, queued]).as_deref(), Some("And the notes too"));
    }

    #[test]
    fn only_claude_codes_own_tags_go() {
        assert_eq!(plain("Why is <div> empty when a < b?"), "Why is <div> empty when a < b?");
        assert_eq!(plain("<ide_opened_file>a.ts</ide_opened_file>Fix it<system-reminder>be nice"), "Fix it");
        assert_eq!(plain(&"long ".repeat(500)).chars().count(), 400);
    }

    #[test]
    fn reads_only_the_end_of_a_big_log() {
        let f = std::env::temp_dir().join(format!("grace-asleep-{}.jsonl", std::process::id()));
        let filler = |n: usize| format!("{}\n", r#"{"type":"assistant","message":{"content":[]}}"#).repeat(n);
        // Behind 1 MB of answers it is still found, behind 9 MB not.
        std::fs::write(&f, format!("{}\n{}", user("Where is it?"), filler(25_000))).unwrap();
        assert_eq!(last_question(&f).as_deref(), Some("Where is it?"));
        std::fs::write(&f, format!("{}\n{}", user("Where is it?"), filler(210_000))).unwrap();
        assert_eq!(last_question(&f), None);
        std::fs::remove_file(&f).unwrap();
        assert_eq!(last_question(&f), None);
    }

    #[test]
    fn says_how_long_ago() {
        let day = 86_400;
        let said = [0, 59, 60, 3 * 3600, day, 3 * day, 13 * day, 14 * day, 59 * day, 75 * day, 800 * day].map(ago);
        let want = ["just now", "just now", "1 min ago", "3 hours ago", "1 day ago", "3 days ago", "13 days ago", "2 weeks ago", "8 weeks ago", "2 months ago", "2 years ago"];
        assert_eq!(said, want);
    }

    #[test]
    fn a_low_pane_shows_less() {
        // One line of title, two lines of words.
        let at = |h: f32| fit(h, 36.0, 44.0);
        assert_eq!(at(820.0), Fit { big: 1.0, ring: true, words: true, info: true });
        assert_eq!(at(820.0).height(36.0, 44.0), 370.0, "as in the picture");
        let low = at(300.0);
        assert!(low.ring && low.words && low.ring() < 100.0, "the ring gets smaller first: {low:?}");
        // From high to low, every part goes once and in this order.
        let mut last = at(900.0);
        let mut order = Vec::new();
        for h in (60..900).rev() {
            let f = at(h as f32);
            for (what, was, is) in [("words", last.words, f.words), ("ring", last.ring, f.ring), ("info", last.info, f.info)] {
                assert!(was || !is, "{what} came back at {h}");
                if was && !is {
                    order.push(what);
                }
            }
            assert!(f.needs(36.0, 44.0) <= h as f32 + 0.01 || !f.info, "too high for {h}: {f:?}");
            last = f;
        }
        assert_eq!(order, ["words", "ring", "info"]);
        // Nothing to say: the same page without that line.
        assert!(!fit(820.0, 36.0, 0.0).words && fit(820.0, 36.0, 0.0).ring() == 150.0);
    }

    #[test]
    fn a_narrow_pane_keeps_what_counts() {
        // Project, branch, how long ago, account, memory.
        let parts = [(60.0, 0), (70.0, 3), (80.0, 1), (50.0, 2), (120.0, 4)];
        let on = |room: f32| keep(&parts, room).iter().map(|b| *b as u8).collect::<Vec<_>>();
        assert_eq!(on(400.0), [1, 1, 1, 1, 1]);
        assert_eq!(on(370.0), [1, 1, 1, 1, 0]);
        assert_eq!(on(200.0), [1, 0, 1, 1, 0]);
        assert_eq!(on(150.0), [1, 0, 1, 0, 0]);
        assert_eq!(on(10.0), [1, 0, 0, 0, 0]);
    }

    #[test]
    fn a_long_folder_keeps_its_end() {
        let fits = |n: usize| move |s: &str| s.chars().count() <= n;
        assert_eq!(short_path(r"C:\work\notes", fits(20)), r"C:\work\notes");
        assert_eq!(short_path(r"C:\work\clients\client-a\web", fits(15)), r"…\client-a\web");
        assert_eq!(short_path(r"C:\work\a-very-long-name", fits(5)), r"…\a-very-long-name");
    }
}
