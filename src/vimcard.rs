//! The list of all Vim keys, and the place to change them: pick a line, press the new keys, Enter.
//! What you change lands in `[vim_keys]` of config.toml, and nothing else in that file moves.

use std::time::Instant;

use serde_json::json;

use crate::app::App;
use crate::gfx::{Gfx, Rgb};
use crate::input::*;
use crate::layout::Rect;
use crate::theme::*;
use crate::vimkeys::{caps, parse, text_of, Act, Group, Key, Map, ACTS, K};

const GLIDE_MS: f32 = 260.0;
const FADE_MS: f32 = 170.0;
const SCROLL_MS: f32 = 180.0;
/// The hover keys of the lines (fade.rs).
const KEY: u64 = 16 << 40;
const QUIET: Rgb = Rgb::hex(0x9AA1AD);
const ROW: f32 = 31.0;
const HEAD: f32 = 34.0;

#[derive(Clone, Copy, PartialEq)]
enum Item {
    Head(Group),
    Row(Act),
}

/// The new keys of one action, while you press them.
struct Record {
    act: Act,
    keys: Vec<Key>,
    /// Backspace with nothing pressed: this action gets no key.
    none: bool,
}

pub struct Card {
    query: String,
    items: Vec<Item>,
    /// The picked line (an index in `items`).
    sel: usize,
    record: Option<Record>,
    /// What was changed last, in words.
    note: String,
    /// Pixels scrolled, from where, and since when.
    scroll: f32,
    from: f32,
    moved: Instant,
    since: Instant,
    rect: Rect,
    list: Rect,
    hits: Vec<(Rect, usize)>,
    /// Bring the picked line into view at the next frame.
    show: bool,
}

fn ease(since: Instant, ms: f32) -> f32 {
    if !crate::win::animations() {
        return 1.0;
    }
    1.0 - (1.0 - (since.elapsed().as_secs_f32() * 1000.0 / ms).clamp(0.0, 1.0)).powi(3)
}

/// The lines that fit the words you typed: what an action does, its name, or its keys.
fn list(map: &Map, query: &str) -> Vec<Item> {
    let q = query.trim().to_lowercase();
    let fits = |a: Act| {
        let keys = |k: &[Key]| text_of(k).contains(query.trim()) || caps(k).join(" ").to_lowercase().contains(&q);
        q.is_empty() || a.words().to_lowercase().contains(&q) || a.name().replace('_', " ").contains(&q) || map.of(a).any(keys)
    };
    let mut out = Vec::new();
    for g in Group::ALL {
        let rows: Vec<Item> = ACTS.iter().filter(|a| a.2 == g && fits(a.0)).map(|a| Item::Row(a.0)).collect();
        if !rows.is_empty() {
            out.push(Item::Head(g));
            out.extend(rows);
        }
    }
    out
}

/// What is to say about new keys for an action. False: they cannot be used.
fn check(map: &Map, act: Act, keys: &[Key]) -> (bool, String) {
    let Some(first) = keys.first() else { return (false, String::new()) };
    let letter = |k: &Key| matches!(k.k, K::Char(_)) && !k.ctrl && !k.alt;
    let quote = |k: &[Key]| caps(k).join(" ");
    match act {
        Act::Normal if keys.len() > 1 || letter(first) => return (false, "This needs one key with Ctrl or Alt: it must work while you type".into()),
        // These two are looked for while you type, so they do not meet the commands.
        Act::LeaveInsert if keys.len() == 2 && keys.iter().all(letter) => return (true, format!("Typing {} fast ends typing. Esc still does, too", quote(keys))),
        Act::LeaveInsert if letter(first) || keys.len() > 1 => return (false, "Two letters like jk, or one key with Ctrl or Alt".into()),
        _ => {}
    }
    if matches!(first.k, K::Char('1'..='9')) && letter(first) {
        return (false, "Numbers say how many times, like 3j".into());
    }
    for n in 1..keys.len() {
        if let Some(a) = map.who(&keys[..n]).filter(|a| *a != act) {
            return (false, format!("{} already means “{}”, so longer keys never get their turn", quote(&keys[..n]), a.words()));
        }
    }
    if let Some(a) = map.who(keys).filter(|a| *a != act) {
        return (true, format!("Now it is “{}”, which loses it", a.words()));
    }
    let longer: Vec<Act> = ACTS.iter().map(|a| a.0).filter(|a| *a != act && *a != Act::LeaveInsert && map.of(*a).any(|k| k.len() > keys.len() && k.starts_with(keys))).collect();
    match longer[..] {
        [] => (true, String::new()),
        [a] => (true, format!("“{}” starts with it and will not work", a.words())),
        [a, ..] => (true, format!("“{}” and {} more start with it and will not work", a.words(), longer.len() - 1)),
    }
}

/// How the keys of an action are written in the settings. None: they are Vim's own.
fn value(act: Act, keys: &[String]) -> Option<toml_edit::Value> {
    let own = ACTS[act as usize].4;
    if keys.len() == own.len() && own.iter().all(|k| keys.iter().any(|x| x == k)) {
        return None;
    }
    Some(match keys {
        [] => "".into(),
        [k] => k.as_str().into(),
        many => many.iter().map(|k| k.as_str()).collect::<toml_edit::Array>().into(),
    })
}

/// The lines to change in `[vim_keys]` when `act` gets `new` (None: no key at all).
fn changes(map: &Map, own: &toml::Table, act: Act, new: Option<&[Key]>) -> Vec<(&'static str, Option<toml_edit::Value>)> {
    let Some(new) = new else { return vec![(act.name(), value(act, &[]))] };
    // The arrows and other named keys of an action stay next to its new letter.
    let named = |k: &&[Key]| k.len() == 1 && matches!(k[0].k, K::Named(_)) && !k[0].ctrl && !k[0].alt && *k != new;
    let mut keys = vec![text_of(new)];
    keys.extend(map.of(act).filter(named).map(text_of));
    let mut out = vec![(act.name(), value(act, &keys))];
    // An action that you gave this key before.
    for (a, name, ..) in ACTS.iter().filter(|a| a.0 != act) {
        let texts: Vec<&str> = match own.get(*name) {
            Some(toml::Value::String(s)) => vec![s],
            Some(toml::Value::Array(l)) => l.iter().filter_map(|v| v.as_str()).collect(),
            _ => continue,
        };
        let left: Vec<String> = texts.iter().filter(|t| parse(t).is_ok_and(|k| k != new)).map(|t| t.to_string()).collect();
        if left.len() < texts.len() {
            out.push((name, value(*a, &left)));
        }
    }
    out
}

impl Card {
    fn drawn(&self) -> f32 {
        self.scroll + (self.from - self.scroll) * (1.0 - ease(self.moved, SCROLL_MS))
    }

    fn high(&self, s: f32) -> f32 {
        self.items.iter().map(|i| if matches!(i, Item::Head(_)) { HEAD } else { ROW }).sum::<f32>() * s
    }

    fn go(&mut self, to: f32, s: f32) {
        let to = to.clamp(0.0, (self.high(s) - self.list.h).max(0.0));
        if (to - self.scroll).abs() > 0.5 {
            self.from = self.drawn();
            self.moved = Instant::now();
            self.scroll = to;
        }
    }

    /// The next line that is no heading.
    fn step(&mut self, by: i64) {
        let rows: Vec<usize> = (0..self.items.len()).filter(|i| matches!(self.items[*i], Item::Row(_))).collect();
        if rows.is_empty() {
            return;
        }
        let at = rows.iter().position(|i| *i >= self.sel).unwrap_or(0) as i64;
        self.sel = rows[(at + by).clamp(0, rows.len() as i64 - 1) as usize];
        self.show = true;
    }

    fn act(&self) -> Option<Act> {
        match self.items.get(self.sel) {
            Some(Item::Row(a)) => Some(*a),
            _ => None,
        }
    }
}

/// One key as a small cap. Returns its width.
fn cap(g: &Gfx, text: &str, x: f32, cy: f32, warm: bool, draw: bool) -> f32 {
    let s = g.scale;
    let w = (g.measure(text, &g.ui_small) + 13.0 * s).max(22.0 * s).round();
    if draw {
        let r = Rect::new(x.round(), (cy - 10.5 * s).round(), w, (21.0 * s).round());
        let tint = if warm { ACCENT } else { HEAD_TEXT };
        g.round(r, 5.5 * s, tint, if warm { 0.13 } else { 0.07 });
        g.lit_edge(r, 5.5 * s, 0.16, 0.05, 1.0, 1.0);
        g.text(text, &g.ui_small_center, r, if warm { ACCENT.mix(HEAD_TEXT, 0.25) } else { TEXT });
    }
    w
}

/// Several ways to press the same, from the right edge to the left. Returns the left end.
fn ways(g: &Gfx, all: &[Vec<Key>], right: f32, cy: f32, warm: bool) -> f32 {
    let s = g.scale;
    let mut x = right;
    for keys in all.iter().rev() {
        let texts = caps(keys);
        let w: f32 = texts.iter().map(|t| cap(g, t, 0.0, cy, warm, false) + 4.0 * s).sum::<f32>() - 4.0 * s;
        let mut at = x - w;
        for t in &texts {
            at += cap(g, t, at, cy, warm, true) + 4.0 * s;
        }
        x -= w + 12.0 * s;
    }
    x
}

impl App {
    pub fn vim_card_open(&mut self) {
        self.close_menu();
        self.hover_fade.set(0);
        let now = Instant::now();
        self.ui.vim.card = Some(Card {
            query: String::new(),
            items: list(&self.ui.vim.map, ""),
            sel: 1,
            record: None,
            note: String::new(),
            scroll: 0.0,
            from: 0.0,
            moved: now,
            since: now,
            rect: Rect::default(),
            list: Rect::default(),
            hits: Vec::new(),
            show: false,
        });
        self.invalidate();
    }

    fn vim_card_search(&mut self) {
        let Some(c) = &mut self.ui.vim.card else { return };
        c.items = list(&self.ui.vim.map, &c.query);
        (c.sel, c.scroll, c.from) = (1, 0.0, 0.0);
        c.note.clear();
        c.hits.clear();
    }

    /// Some(true): used. Some(false): it makes a letter (`vim_card_char`). None: no card is open.
    pub fn vim_card_key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> Option<bool> {
        let s = self.gfx.scale;
        self.ui.vim.card.as_ref()?;
        self.invalidate();
        let c = self.ui.vim.card.as_mut()?;
        if let Some(r) = &mut c.record {
            match vk {
                VK_ESCAPE => c.record = None,
                VK_RETURN => self.vim_card_save(),
                VK_BACK if !ctrl && !alt => r.none = r.keys.pop().is_none(),
                _ => {
                    let Some(k) = Key::pressed(vk, ctrl, shift, alt) else { return Some(false) };
                    self.vim_card_press(k);
                }
            }
            return Some(true);
        }
        let page = ((c.list.h / (ROW * s)) as i64 - 1).max(1);
        match vk {
            VK_ESCAPE if !c.query.is_empty() => {
                c.query.clear();
                self.vim_card_search();
            }
            VK_ESCAPE => self.ui.vim.card = None,
            VK_DOWN => c.step(1),
            VK_UP => c.step(-1),
            VK_NEXT => c.step(page),
            VK_PRIOR => c.step(-page),
            VK_HOME => c.step(-9999),
            VK_END => c.step(9999),
            VK_RETURN => self.vim_card_record(),
            VK_DELETE => {
                if let Some(a) = c.act() {
                    if self.vim_write(vec![("vim_keys", a.name(), None)]) {
                        self.vim_card_said(format!("“{}” has Vim's own keys again", a.words()));
                    }
                }
            }
            VK_BACK => {
                if ctrl {
                    c.query.clear();
                } else {
                    c.query.pop();
                }
                self.vim_card_search();
            }
            _ if ctrl != alt => {}
            _ => return Some(false),
        }
        Some(true)
    }

    pub fn vim_card_char(&mut self, s: &str) -> bool {
        let Some(c) = &mut self.ui.vim.card else { return false };
        if s.chars().any(|c| c.is_control()) {
            return true;
        }
        if c.record.is_some() {
            s.chars().for_each(|ch| self.vim_card_press(Key::char(ch)));
        } else {
            c.query.push_str(s);
            self.vim_card_search();
        }
        self.invalidate();
        true
    }

    fn vim_card_press(&mut self, k: Key) {
        if let Some(r) = self.ui.vim.card.as_mut().and_then(|c| c.record.as_mut()) {
            r.none = false;
            if r.keys.len() < 4 {
                r.keys.push(k);
            }
        }
    }

    fn vim_card_record(&mut self) {
        let Some(c) = &mut self.ui.vim.card else { return };
        c.note.clear();
        c.show = true;
        c.record = c.act().map(|act| Record { act, keys: Vec::new(), none: false });
    }

    pub fn vim_card_said(&mut self, note: String) {
        let Some(c) = &mut self.ui.vim.card else { return };
        c.items = list(&self.ui.vim.map, &c.query);
        c.sel = c.sel.min(c.items.len().saturating_sub(1));
        c.note = note;
    }

    fn vim_card_save(&mut self) {
        let Some(r) = self.ui.vim.card.as_ref().and_then(|c| c.record.as_ref()) else { return };
        let (act, keys) = (r.act, r.keys.clone());
        let map = &self.ui.vim.map;
        if !r.none && !check(map, act, &keys).0 {
            return; // the line at the bottom says why
        }
        let lost = map.who(&keys).filter(|a| *a != act && !r.none);
        let empty = toml::Table::new();
        let list = changes(map, self.cfg.vim_keys.as_table().unwrap_or(&empty), act, (!r.none).then_some(&keys[..]));
        if !self.vim_write(list.into_iter().map(|(n, v)| ("vim_keys", n, v)).collect()) {
            return;
        }
        if let Some(c) = &mut self.ui.vim.card {
            c.record = None;
        }
        let gone = lost.map_or(String::new(), |a| format!(". “{}” has {}", a.words(), if self.ui.vim.map.of(a).next().is_some() { "only its other keys" } else { "no key now" }));
        let now = if keys.is_empty() { "no key".to_string() } else { caps(&keys).join(" ") };
        self.vim_card_said(format!("“{}” is {now}{gone}", act.words()));
    }

    pub fn vim_card_mouse(&mut self, x: f32, y: f32, button: u8) -> bool {
        let Some(c) = &mut self.ui.vim.card else { return false };
        let hit = c.hits.iter().find(|h| h.0.contains(x, y)).map(|h| h.1);
        if !c.rect.contains(x, y) {
            self.ui.vim.card = None;
        } else if let Some(i) = hit.filter(|_| button == 0) {
            c.sel = i;
            self.vim_card_record();
        }
        self.invalidate();
        true
    }

    pub fn vim_card_wheel(&mut self, delta: i16) -> bool {
        let s = self.gfx.scale;
        let Some(c) = &mut self.ui.vim.card else { return false };
        c.go(c.scroll - delta as f32 / 120.0 * 3.0 * ROW * s, s);
        self.invalidate();
        true
    }

    /// The line under the mouse lights up. True while the card is open.
    pub fn vim_card_hover(&mut self, x: f32, y: f32) -> bool {
        let Some(c) = &self.ui.vim.card else { return false };
        let key = c.hits.iter().find(|h| h.0.contains(x, y)).map_or(0, |h| KEY + 1 + h.1 as u64);
        if !self.hover_fade.on(key) {
            self.hover_fade.set(key);
            self.invalidate();
        }
        true
    }

    pub fn vim_card_cursor(&self, x: f32, y: f32) -> Option<u16> {
        let c = self.ui.vim.card.as_ref()?;
        Some(if c.hits.iter().any(|h| h.0.contains(x, y)) { 2 } else { 0 })
    }

    pub fn paint_vim_card(&mut self) {
        let Some(mut c) = self.ui.vim.card.take() else { return };
        let (g, map) = (&self.gfx, &self.ui.vim.map);
        let s = g.scale;
        let px = |n: f32| (n * s).round();
        let (w, h) = self.client();
        let (up, seen) = (ease(c.since, GLIDE_MS), ease(c.since, FADE_MS));
        g.fill_a(Rect::new(0.0, 0.0, w, h), BAR, 0.55 * seen);
        let wide = px(640.0).min(w - px(24.0));
        let high = px(620.0).min(h - self.bar_h() - px(24.0)).max(px(260.0));
        let at = Rect::new(((w - wide) / 2.0).round(), (((h - high) * 0.45).max(self.bar_h() + px(8.0)) + (1.0 - up) * 8.0 * s).round(), wide, high);
        c.rect = at;
        if seen < 1.0 {
            g.begin_layer(at.inset(-40.0 * s), seen);
        }
        crate::menu::surface(g, at);

        // What this is, and where the keys work.
        let pad = px(22.0);
        let tile = Rect::new(at.x + pad, at.y + pad, px(36.0), px(36.0));
        g.blend(tile, 9.0 * s, (ACCENT, 0.20), (ACCENT, 0.08), 1.0);
        g.text("\u{E765}", &g.icons_big, tile, ACCENT.mix(HEAD_TEXT, 0.12));
        let x = tile.right() + px(14.0);
        g.text("Vim keys", &g.ui_title, Rect::new(x, tile.y - px(3.0), at.right() - pad - x, px(22.0)), HEAD_TEXT);
        let read = map.of(Act::Normal).next().map_or(String::new(), |k| format!("{} to read a chat  ·  ", caps(k).join(" ")));
        let sub = format!("{read}Esc in Rich input  ·  always on in files");
        g.text(&sub, &g.ui_sub, Rect::new(x, tile.y + px(19.0), at.right() - pad - x, px(18.0)), QUIET);

        // The search line.
        let field = Rect::new(at.x + pad, tile.bottom() + px(14.0), at.w - 2.0 * pad, px(34.0));
        g.round(field, 8.0 * s, BG, 0.75);
        g.text("\u{E721}", &g.icons_small, Rect::new(field.x + px(8.0), field.y, px(20.0), field.h), TEXT_DIM);
        let q = if c.query.is_empty() { "Type to find a key or what it does".to_string() } else { format!("{}\u{200A}▏", c.query) };
        g.text(&q, &g.ui, Rect::new(field.x + px(34.0), field.y, field.w - px(44.0), field.h), if c.query.is_empty() { TEXT_DIM } else { TEXT });

        // The list.
        let foot = px(44.0);
        c.list = Rect::new(at.x + px(10.0), field.bottom() + px(8.0), at.w - px(20.0), at.bottom() - foot - field.bottom() - px(8.0));
        if std::mem::take(&mut c.show) {
            let top: f32 = c.items[..c.sel.min(c.items.len())].iter().map(|i| if matches!(i, Item::Head(_)) { HEAD } else { ROW } * s).sum();
            // With the heading over the first line of a group.
            let head = if c.sel > 0 && matches!(c.items.get(c.sel - 1), Some(Item::Head(_))) { HEAD * s } else { 0.0 };
            if top - head < c.scroll {
                c.go(top - head, s);
            } else if top + ROW * s > c.scroll + c.list.h {
                c.go(top + ROW * s - c.list.h, s);
            }
        }
        c.scroll = c.scroll.clamp(0.0, (c.high(s) - c.list.h).max(0.0));
        let area = c.list;
        g.clip(area);
        c.hits.clear();
        let mut y = area.y - c.drawn();
        for (i, item) in c.items.iter().enumerate() {
            let r = Rect::new(area.x, y.round(), area.w, if matches!(item, Item::Head(_)) { HEAD } else { ROW } * s);
            y += r.h;
            if r.bottom() < area.y || r.y > area.bottom() {
                continue;
            }
            let act = match item {
                Item::Head(gr) => {
                    g.text(gr.title(), &g.ui_sub_bold, Rect::new(r.x + px(12.0), r.y + px(10.0), r.w - px(24.0), r.h - px(10.0)), ACCENT.mix(BG, 0.12));
                    continue;
                }
                Item::Row(a) => *a,
            };
            let line = Rect::new(r.x, r.y + 1.0, r.w, r.h - 2.0);
            let seen_part = Rect::new(line.x, line.y.max(area.y), line.w, line.bottom().min(area.bottom()) - line.y.max(area.y));
            c.hits.push((seen_part, i));
            let rec = c.record.as_ref().filter(|x| x.act == act);
            let lit = self.hover_fade.amount(KEY + 1 + i as u64);
            g.round(line, 7.0 * s, HEAD_TEXT, if i == c.sel { 0.065 } else { 0.04 * lit });
            let right = line.right() - px(12.0);
            let left = if let Some(x) = rec {
                g.blend_edge(line, 7.0 * s, (ACCENT, 0.50), (ACCENT, 0.24), 1.0, 1.0);
                if x.keys.is_empty() {
                    let t = if x.none { "no key" } else { "press the new keys" };
                    let tw = g.measure(t, &g.ui_small);
                    g.text(t, &g.ui_small, Rect::new(right - tw, line.y, tw + 2.0, line.h), ACCENT);
                    right - tw
                } else {
                    ways(g, std::slice::from_ref(&x.keys), right, line.cy(), true)
                }
            } else {
                let all: Vec<Vec<Key>> = map.of(act).map(|k| k.to_vec()).collect();
                if all.is_empty() {
                    let tw = g.measure("no key", &g.ui_small);
                    g.text("no key", &g.ui_small, Rect::new(right - tw, line.y, tw + 2.0, line.h), TEXT_DIM);
                }
                ways(g, &all, right, line.cy(), self.cfg.vim_keys.get(act.name()).is_some())
            };
            g.text(act.words(), &g.ui, Rect::new(line.x + px(12.0), line.y, (left - line.x - px(24.0)).max(0.0), line.h), TEXT.mix(HEAD_TEXT, if i == c.sel { 0.7 } else { 0.7 * lit }));
        }
        if c.items.is_empty() {
            g.text("Nothing has these words.", &g.ui, Rect::new(area.x + px(12.0), area.y, area.w, px(40.0)), TEXT_DIM);
        }
        g.unclip();
        let all = c.high(s);
        if all > area.h + 1.0 {
            let bar = (area.h * area.h / all).max(24.0 * s);
            let by = area.y + (area.h - bar) * (c.drawn() / (all - area.h)).clamp(0.0, 1.0);
            g.round(Rect::new(at.right() - px(8.0), by, px(4.0), bar), 2.0 * s, TEXT_DIM, 0.4);
        }

        // What the keys do here, or what is to say about the new ones.
        let line = Rect::new(at.x + pad, at.bottom() - foot, at.w - 2.0 * pad, foot);
        g.fill_a(Rect::new(at.x + 1.0, line.y, at.w - 2.0, 1.0), HEAD_TEXT, 0.07);
        let (text, col) = match &c.record {
            Some(r) if r.keys.is_empty() && r.none => ("Enter: this gets no key  ·  Esc stops".to_string(), QUIET),
            Some(r) if r.keys.is_empty() => ("Press them one after the other  ·  Backspace: no key  ·  Esc stops".to_string(), QUIET),
            Some(r) => match check(map, r.act, &r.keys) {
                (false, why) => (why, AMBER),
                (true, why) if why.is_empty() => ("Enter saves  ·  Backspace goes back  ·  Esc stops".to_string(), QUIET),
                (true, why) => (format!("{why}  ·  Enter saves"), TEXT),
            },
            None if !c.note.is_empty() => (c.note.clone(), ACCENT),
            None => ("Enter or a click changes the keys  ·  Del: Vim's own again  ·  Esc closes".to_string(), QUIET),
        };
        g.text(&text, &g.ui_small, line, col);
        crate::menu::surface_edge(g, at);
        if seen < 1.0 {
            g.end_fade();
        }
        if seen < 1.0 || up < 1.0 || (c.drawn() - c.scroll).abs() > 0.3 {
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), crate::app::TIMER_ANIM, 15, None);
            }
        }
        self.ui.vim.card = Some(c);
    }

    /// For the tests.
    pub fn vim_card_state(&self) -> serde_json::Value {
        let Some(c) = &self.ui.vim.card else { return json!(null) };
        let rows: Vec<_> = c.hits.iter().filter_map(|(r, i)| match c.items[*i] {
            Item::Row(a) => Some(json!([a.name(), r.cx(), r.cy(), self.ui.vim.map.of(a).map(text_of).collect::<Vec<_>>()])),
            _ => None,
        }).collect();
        json!({
            "query": c.query, "picked": c.act().map(|a| a.name()), "rows": rows, "lines": c.items.len(), "note": c.note, "scroll": c.scroll,
            "record": c.record.as_ref().map(|r| json!({"act": r.act.name(), "keys": text_of(&r.keys), "none": r.none, "says": check(&self.ui.vim.map, r.act, &r.keys)})),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(own: &str) -> (Map, toml::Table) {
        let t: toml::Table = own.parse().unwrap();
        (Map::new(&t), t)
    }

    #[test]
    fn finds_by_words_and_by_keys() {
        let (m, _) = map("");
        let acts = |q: &str| list(&m, q).into_iter().filter_map(|i| if let Item::Row(a) = i { Some(a) } else { None }).collect::<Vec<_>>();
        assert_eq!(acts("").len(), ACTS.len());
        assert!(acts("half a page").contains(&Act::HalfDown));
        assert_eq!(acts("gg"), [Act::Top]);
        assert!(acts("ctrl+w h").contains(&Act::PaneLeft));
        assert!(acts("nothing like this").is_empty());
    }

    #[test]
    fn says_what_new_keys_do() {
        let (m, _) = map("");
        let c = |a, k: &str| check(&m, a, &parse(k).unwrap());
        assert_eq!(c(Act::Down, "<C-j>"), (true, String::new()));
        assert!(c(Act::Down, "e").1.contains("End of the word"));
        assert!(c(Act::Down, "g").1.contains("more start with it"));
        assert!(!c(Act::Down, "wx").0 && !c(Act::Down, "3").0);
        assert!(c(Act::LeaveInsert, "jk").0 && !c(Act::LeaveInsert, "j").0);
        assert!(!c(Act::Normal, "x").0 && c(Act::Normal, "<F2>").0);
        // Its own old key is no reason against a longer one.
        assert!(c(Act::Word, "wx").0);
    }

    #[test]
    fn what_is_written() {
        let show = |own: &str, act, k: Option<&str>| {
            let (m, t) = map(own);
            let k = k.map(|k| parse(k).unwrap());
            changes(&m, &t, act, k.as_deref()).into_iter().map(|(n, v)| format!("{n} = {}", v.map_or("-".into(), |v| v.to_string()))).collect::<Vec<_>>()
        };
        // The arrow stays.
        assert_eq!(show("", Act::Down, Some("n")), ["down = [\"n\", \"<Down>\"]"]);
        assert_eq!(show("", Act::Word, Some("q")), ["word = \"q\""]);
        assert_eq!(show("", Act::Word, None), ["word = \"\""]);
        // Back to Vim's own: the line goes away.
        assert_eq!(show("word = \"q\"", Act::Word, Some("w")), ["word = -"]);
        // Taken from another action of yours.
        assert_eq!(show("up = [\"n\", \"<Up>\"]\nword = \"q\"", Act::Down, Some("n")), ["down = [\"n\", \"<Down>\"]", "up = \"<Up>\""]);
        assert_eq!(show("word = \"q\"", Act::BigWord, Some("q")), ["big_word = \"q\"", "word = \"\""]);
    }
}
