//! The settings, inside Grace: Ctrl+, or the ☰ menu > Settings.
//!
//! A card with the parts on the left and their lines on the right. A change counts at once and
//! goes into config.toml, where only that one line moves: comments and your own order stay.
//! `PARTS` says what there is. A new setting needs a field in config.rs and a line there.

use std::time::{Instant, SystemTime};

use serde_json::json;
use toml_edit::Value;

use crate::app::{App, Deferred, MenuCtx};
use crate::compose::Compose;
use crate::config::{self, Config};
use crate::gfx::{Gfx, Rgb};
use crate::input::*;
use crate::layout::Rect;
use crate::theme::*;

const GLIDE_MS: f32 = 260.0;
const FADE_MS: f32 = 170.0;
const SCROLL_MS: f32 = 180.0;
const FLIP_MS: f32 = 170.0;
/// The hover keys of the card (fade.rs).
const KEY: u64 = 19 << 40;
pub const QUIET: Rgb = Rgb::hex(0x9AA1AD);
const BLACK: Rgb = Rgb::hex(0x000000);
const ROW: f32 = 56.0;
const HEAD: f32 = 36.0;

/// Fonts where all letters have the same width. The list shows the ones that are on this PC.
const FONTS: [&str; 12] = [
    "Cascadia Mono", "Cascadia Code", "Consolas", "JetBrains Mono", "Fira Code", "Fira Mono", "Hack", "Source Code Pro", "IBM Plex Mono", "Iosevka",
    "Lucida Console", "Courier New",
];

#[derive(Clone, Copy, PartialEq)]
enum Go {
    VimKeys,
    File,
    Welcome,
}

enum Kind {
    Switch,
    /// A value as it stands in the file, and its words.
    Pick(&'static [(&'static str, &'static str)]),
    Font,
    Profile,
    Size,
    /// Words you type. What an empty field shows.
    Text(&'static str),
    Button(Go, &'static str),
}

struct Line {
    /// The name in config.toml.
    key: &'static str,
    title: &'static str,
    about: &'static str,
    kind: Kind,
    /// When the change does not count at once: said after it.
    after: &'static str,
}

struct Part {
    icon: &'static str,
    name: &'static str,
    lines: &'static [Line],
}

const fn line(key: &'static str, title: &'static str, about: &'static str, kind: Kind) -> Line {
    Line { key, title, about, kind, after: "" }
}

const fn later(key: &'static str, title: &'static str, about: &'static str, kind: Kind, after: &'static str) -> Line {
    Line { key, title, about, kind, after }
}

const NEW_CHATS: &str = "Saved. It counts for chats you open from now on";
const NEW_TABS: usize = 2;

static PARTS: [Part; 7] = [
    Part {
        icon: "\u{E790}",
        name: "Look",
        lines: &[
            line("font_family", "Font", "For chats, shells and files", Kind::Font),
            line("font_size", "Text size", "Ctrl+= and Ctrl+- change it only for now", Kind::Size),
            line("chat_style", "Chat like a chat app", "Code in boxes, bigger headings, quieter tool calls", Kind::Switch),
            line("thumbnails", "Small pictures at the edge", "Next to a line with a picture. A click shows it big", Kind::Switch),
            line("toolbar", "The bar under a chat", "The mic, Rich input, the folder, changes and your last commit", Kind::Switch),
            line("cursor_blink", "Blinking cursor", "It stops after some seconds without typing", Kind::Switch),
        ],
    },
    Part {
        icon: "\u{E8BD}",
        name: "Chats",
        lines: &[
            line("restore_tabs", "Bring my tabs back", "At the next start. The chats sleep until you need them", Kind::Switch),
            line("notify_popup", "Tell me when Claude needs me", "A message from Windows, while you look at something else", Kind::Switch),
            later("status_in_grace", "Limits, model and context in Grace", "Off: your own status line stands in the chat", Kind::Switch, NEW_CHATS),
            line(
                "limits_every",
                "Look for new limits",
                "For each account, without a chat. It takes nothing from your plan",
                Kind::Pick(&[("0", "Never"), ("5", "Every 5 minutes"), ("10", "Every 10 minutes"), ("15", "Every 15 minutes"), ("30", "Every 30 minutes"), ("60", "Every hour")]),
            ),
            line(
                "ram_warn_mb",
                "Warn about memory",
                "The number on a tab gets amber above this, red above twice this",
                Kind::Pick(&[("512", "Above 512 MB"), ("1024", "Above 1 GB"), ("2048", "Above 2 GB"), ("4096", "Above 4 GB")]),
            ),
        ],
    },
    Part {
        icon: "\u{E8A7}",
        name: "New tabs",
        // Under these: what each kind of tab runs (`Row::Command`).
        lines: &[
            line("default_profile", "The + button opens", "Ctrl+Shift+T, too", Kind::Profile),
            line("claude_command", "To go on with a chat", "Grace adds which chat it is", Kind::Text("claude")),
            line("fallback_shell", "After a chat has ended", "This shell starts in its tab", Kind::Text("powershell.exe -NoLogo")),
        ],
    },
    Part {
        icon: "\u{E70F}",
        name: "Typing and mouse",
        lines: &[
            line("input_box", "Rich input in every chat", "Write like in a text editor, and send it with Enter", Kind::Switch),
            line("instant_typing", "Show letters at once", "Before Claude draws them. In a long chat that takes a moment", Kind::Switch),
            line("confirm_multiline_paste", "Ask before I paste several lines", "In a shell, each line runs as a command", Kind::Switch),
            line("copy_on_select", "Copy what I select", "Without Ctrl+C", Kind::Switch),
            line("mouse_select", "Select with the mouse everywhere", "Also in programs that use the mouse themselves", Kind::Switch),
            line("vim", "Vim keys", "In chats, in files and in Rich input", Kind::Switch),
            line("", "Change the Vim keys", "See all of them, and set your own", Kind::Button(Go::VimKeys, "Open")),
        ],
    },
    Part {
        icon: "\u{E720}",
        name: "Voice",
        lines: &[
            line("voice_hold", "Hold Right Alt to talk", "Let go, and the words are typed", Kind::Switch),
            line(
                "voice_engine",
                "Speech to text",
                "Whisper runs on your PC. “Online” sends your voice to Microsoft",
                Kind::Pick(&[
                    ("\"auto\"", "Whisper, on this PC"),
                    ("\"offline\"", "Windows, on this PC"),
                    ("\"modern\"", "Windows, online"),
                    ("\"windows\"", "Windows, online or on this PC"),
                    ("\"win+h\"", "Windows' own voice window"),
                ]),
            ),
            line(
                "voice_model",
                "Whisper's model",
                "Better: for accents and noise, but about 3 times slower",
                Kind::Pick(&[("\"base.en\"", "Fast, 148 MB"), ("\"small.en\"", "Better, 488 MB")]),
            ),
            line("voice_language", "Language", "Only for Windows' online engine, like en-IN or de-DE", Kind::Text("As in Windows")),
        ],
    },
    Part {
        icon: "\u{E8A5}",
        name: "Files",
        lines: &[
            line("open_files_in", "Ctrl+click on a file opens it", "A path in a chat or a shell", Kind::Pick(&[("\"grace\"", "In Grace"), ("\"editor\"", "In my editor")])),
            line("editor", "My editor", "“code” is VS Code. Empty: as in Windows", Kind::Text("The app of Windows")),
        ],
    },
    Part {
        icon: "\u{E90F}",
        name: "Advanced",
        lines: &[
            line("check_updates", "Look for a new Grace", "Once a day. Nothing is installed without you", Kind::Switch),
            later(
                "scrollback_lines",
                "Old lines to keep",
                "In each pane. More lines use more memory",
                Kind::Pick(&[("2000", "2,000"), ("10000", "10,000"), ("50000", "50,000"), ("100000", "100,000")]),
                "Saved. It counts for tabs you open from now on",
            ),
            line("fast_symbols", "Fast symbols", "Switch it off if symbols or emoji look wrong", Kind::Switch),
            later(
                "own_console",
                "Microsoft's newer console",
                "Off: the one of your Windows. It is worse with Hindi, and on Windows 10",
                Kind::Switch,
                "Saved. It counts after you close Grace and start it again",
            ),
            line("devtunnel", "Where devtunnel.exe is", "For sharing a dev server with a link", Kind::Text("Grace looks for it")),
            line("", "The settings file", "For more, like a new kind of tab. Come back, and it counts", Kind::Button(Go::File, "Open")),
            line("", "The welcome page", "The first steps once more", Kind::Button(Go::Welcome, "Show")),
        ],
    },
];

/// One line of the card.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Row {
    /// Part and line.
    Set(usize, usize),
    /// What the tab of this profile runs.
    Command(usize),
}

impl Row {
    fn line(self) -> Option<&'static Line> {
        match self {
            Row::Set(p, i) => Some(&PARTS[p].lines[i]),
            Row::Command(_) => None,
        }
    }

    fn id(self) -> u64 {
        KEY + match self {
            Row::Set(p, i) => 100 + (p * 50 + i) as u64,
            Row::Command(n) => 1000 + n as u64,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Item {
    Head(usize),
    /// Three lines of a chat in your font.
    Sample,
    Row(Row),
}

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Part(usize),
    Keys,
    Close,
    Row(Row),
    Less,
    More,
}

impl Hit {
    fn id(self) -> u64 {
        match self {
            Hit::Part(i) => KEY + 1 + i as u64,
            Hit::Keys => KEY + 30,
            Hit::Close => KEY + 31,
            Hit::Less => KEY + 32,
            Hit::More => KEY + 33,
            Hit::Row(r) => r.id(),
        }
    }
}

/// A field you type in.
struct Edit {
    row: Row,
    text: Compose,
    /// Where its words start, and the field itself (set when it is drawn).
    x: f32,
    field: Rect,
}

pub struct Card {
    part: usize,
    query: String,
    items: Vec<Item>,
    /// The line that the arrow keys picked.
    sel: Option<Row>,
    edit: Option<Edit>,
    /// The open list belongs to this line, and what each entry writes.
    list_of: Option<Row>,
    choices: Vec<Value>,
    /// The settings as they are now.
    now: toml::Table,
    note: (String, bool),
    /// The switch that just moved.
    flip: (u64, Instant),
    scroll: f32,
    from: f32,
    moved: Instant,
    since: Instant,
    rect: Rect,
    area: Rect,
    high: f32,
    hits: Vec<(Rect, Hit)>,
    show: bool,
}

pub fn ease(since: Instant, ms: f32) -> f32 {
    if !crate::win::animations() {
        return 1.0;
    }
    1.0 - (1.0 - (since.elapsed().as_secs_f32() * 1000.0 / ms).clamp(0.0, 1.0)).powi(3)
}

fn values(cfg: &Config) -> toml::Table {
    toml::Table::try_from(cfg).unwrap_or_default()
}

fn literal(v: &str) -> Value {
    v.parse().unwrap_or_else(|_| v.into())
}

/// The lines of a part, or of all parts that have the words you typed.
fn list(part: usize, query: &str, cfg: &Config) -> Vec<Item> {
    let q = query.trim().to_lowercase();
    let mut out = Vec::new();
    for (p, info) in PARTS.iter().enumerate() {
        if q.is_empty() && p != part {
            continue;
        }
        let fits = |words: &[&str]| words.iter().any(|w| w.to_lowercase().contains(&q));
        let mut rows: Vec<Item> = (0..info.lines.len())
            .filter(|i| {
                let l = &info.lines[*i];
                fits(&[l.title, l.about, info.name, &l.key.replace('_', " "), l.key])
            })
            .map(|i| Item::Row(Row::Set(p, i)))
            .collect();
        if p == NEW_TABS {
            let own = (0..cfg.profiles.len()).filter(|n| fits(&[&cfg.profiles[*n].name, &cfg.profiles[*n].command, info.name, "command"]));
            rows.extend(own.map(|n| Item::Row(Row::Command(n))));
        }
        if rows.is_empty() {
            continue;
        }
        if !q.is_empty() {
            out.push(Item::Head(p));
        } else if p == 0 {
            out.push(Item::Sample);
        }
        out.extend(rows);
    }
    out
}

/// config.toml with another command for the tab `n`. Only that line moves.
fn change_command(file: &str, n: usize, all: &[config::Profile], command: &str) -> Result<String, String> {
    let (bom, text) = file.strip_prefix('\u{FEFF}').map_or(("", file), |t| ("\u{FEFF}", t));
    let crlf = text.contains("\r\n");
    let mut doc: toml_edit::DocumentMut = text.replace("\r\n", "\n").parse().map_err(|e: toml_edit::TomlError| e.message().to_string())?;
    if !doc.contains_key("profiles") {
        // The file does not name them, so Grace uses its own: they get written down.
        let mut list = toml_edit::ArrayOfTables::new();
        for p in all {
            let mut t = toml_edit::Table::new();
            t.insert("name", toml_edit::value(p.name.as_str()));
            t.insert("command", toml_edit::value(p.command.as_str()));
            if let Some(d) = &p.cwd {
                t.insert("cwd", toml_edit::value(d.as_str()));
            }
            list.push(t);
        }
        doc.insert("profiles", toml_edit::Item::ArrayOfTables(list));
    }
    let tab = doc.get_mut("profiles").and_then(|p| p.as_array_of_tables_mut()).and_then(|l| l.get_mut(n));
    let tab = tab.ok_or("Grace cannot change how the tabs are written there. Open the file to do it")?;
    let mut new = Value::from(command);
    if let Some(old) = tab.get("command").and_then(|i| i.as_value()) {
        *new.decor_mut() = old.decor().clone();
    }
    tab.insert("command", toml_edit::Item::Value(new));
    let out = doc.to_string();
    Ok(format!("{bom}{}", if crlf { out.replace('\n', "\r\n") } else { out }))
}

/// Changes config.toml with `make`, and gives back what it says then. A file that would not work is
/// never written.
pub fn rewrite(make: impl FnOnce(&str) -> Result<String, String>) -> Result<Config, String> {
    let new = make(&config::read_text()?)?;
    let cfg = config::parse(&new)?;
    std::fs::write(config::config_path(), &new).map_err(|e| e.to_string())?;
    Ok(cfg)
}

// ---------------- parts that the other cards use, too ----------------

/// The search line of a card.
pub fn search_field(g: &Gfx, r: Rect, query: &str, empty: &str) {
    let px = |n: f32| (n * g.scale).round();
    g.round(r, 8.0 * g.scale, BG, 0.75);
    g.lit_edge(r, 8.0 * g.scale, 0.05, 0.08, 1.0, 1.0);
    g.text("\u{E721}", &g.icons_small, Rect::new(r.x + px(8.0), r.y, px(20.0), r.h), TEXT_DIM);
    let words = Rect::new(r.x + px(33.0), r.y, r.w - px(42.0), r.h);
    if query.is_empty() {
        g.text(empty, &g.ui, words, TEXT_DIM);
    } else {
        g.text(&format!("{query}\u{200A}▏"), &g.ui, words, TEXT);
    }
}

/// The × of a card.
pub fn close_x(g: &Gfx, r: Rect, lit: f32) {
    g.round(r, 8.0 * g.scale, HEAD_TEXT, 0.08 * lit);
    let k = 5.0 * g.scale;
    let c = QUIET.mix(HEAD_TEXT, lit);
    g.line(r.cx() - k, r.cy() - k, r.cx() + k, r.cy() + k, 1.3 * g.scale, c);
    g.line(r.cx() + k, r.cy() - k, r.cx() - k, r.cy() + k, 1.3 * g.scale, c);
}

/// The plate of a button or a field.
pub fn plate(g: &Gfx, r: Rect, lit: f32) {
    let k = 8.0 * g.scale;
    g.round(r, k, HEAD_TEXT, 0.055 + 0.045 * lit);
    g.lit_edge(r, k, 0.13, 0.05, 1.0, 1.0);
}

/// The one button that matters: a soft copper light.
pub fn warm_plate(g: &Gfx, r: Rect, lit: f32) {
    let k = 9.0 * g.scale;
    g.blend(r, k, (ACCENT, 0.32 + 0.08 * lit), (ACCENT, 0.18 + 0.06 * lit), 1.0);
    g.blend_edge(r, k, (ACCENT, 0.50), (ACCENT, 0.22), 1.0, 1.0);
}

fn switch(g: &Gfx, r: Rect, on: f32, lit: f32) {
    let k = r.h / 2.0;
    g.round(r, k, HEAD_TEXT, (0.075 + 0.03 * lit) * (1.0 - on));
    g.blend(r, k, (ACCENT, 0.52), (ACCENT, 0.36), on);
    g.lit_edge(r, k, 0.12, 0.08, 1.0, 1.0);
    let (a, b) = (r.x + k, r.right() - k);
    g.disc(a + (b - a) * on, r.cy(), k - 3.0 * g.scale, QUIET.mix(Rgb::hex(0xFFF4EA), on), 1.0);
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

    fn fill(&mut self, cfg: &Config) {
        self.items = list(self.part, &self.query, cfg);
        self.now = values(cfg);
        (self.scroll, self.from) = (0.0, 0.0);
        self.sel = None;
        self.hits.clear();
    }

    /// The value as it stands in the file.
    fn value(&self, key: &str) -> String {
        self.now.get(key).map(|v| v.to_string()).unwrap_or_default()
    }

    fn words(&self, l: &Line) -> String {
        let v = self.value(l.key);
        match &l.kind {
            Kind::Pick(all) => all.iter().find(|(x, _)| *x == v).map_or(v.trim_matches('"').to_string(), |(_, w)| w.to_string()),
            _ => self.now.get(l.key).and_then(|v| v.as_str()).unwrap_or_default().to_string(),
        }
    }

    fn on(&self, key: &str) -> bool {
        self.now.get(key).and_then(|v| v.as_bool()).unwrap_or(false)
    }

    fn step(&mut self, by: i64) {
        let rows: Vec<Row> = self.items.iter().filter_map(|i| if let Item::Row(r) = i { Some(*r) } else { None }).collect();
        if rows.is_empty() {
            return;
        }
        let at = self.sel.and_then(|r| rows.iter().position(|x| *x == r));
        let to = at.map_or(if by > 0 { 0 } else { rows.len() as i64 - 1 }, |a| (a as i64 + by).clamp(0, rows.len() as i64 - 1));
        self.sel = Some(rows[to as usize]);
        self.show = true;
    }
}

impl App {
    /// Opens the card, or closes it.
    pub fn settings_open(&mut self) {
        if self.ui.settings.take().is_some() {
            self.invalidate();
            return;
        }
        self.close_menu();
        self.settings_look();
        self.ui.keycard = None;
        self.hover_fade.set(0);
        let now = Instant::now();
        let mut c = Card {
            part: 0,
            query: String::new(),
            items: Vec::new(),
            sel: None,
            edit: None,
            list_of: None,
            choices: Vec::new(),
            now: toml::Table::new(),
            note: Default::default(),
            flip: (0, now),
            scroll: 0.0,
            from: 0.0,
            moved: now,
            since: now,
            rect: Rect::default(),
            area: Rect::default(),
            high: 0.0,
            hits: Vec::new(),
            show: false,
        };
        c.fill(&self.cfg);
        // Then every line here shows what counts now, and none can change.
        if let Err(e) = config::read_text().and_then(|t| config::parse(&t)) {
            c.note = (format!("The settings file has a mistake: {e}. Open it under Advanced"), true);
        }
        self.ui.settings = Some(c);
        self.invalidate();
    }

    /// config.toml was changed outside of Grace: use it. (A file with a mistake waits.)
    pub fn settings_look(&mut self) {
        let path = config::config_path();
        let at: Option<SystemTime> = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let before = self.ui.settings_seen.replace(at);
        if before.is_none_or(|b| b == at) {
            return;
        }
        let Ok(text) = std::fs::read_to_string(&path) else { return };
        if let Ok(cfg) = config::parse(&text) {
            self.settings_use(cfg);
        }
    }

    /// ☰ > Reload settings. With a mistake in the file, the settings of before go on.
    pub fn settings_reload(&mut self) {
        match config::read_text().and_then(|t| config::parse(&t)) {
            Ok(cfg) => {
                self.settings_use(cfg);
                self.zoom(0.0);
            }
            Err(e) => self.show_toast(format!("The settings file has a mistake: {e}. Nothing changed.")),
        }
    }

    /// Takes new settings, and brings the window in line with them.
    fn settings_use(&mut self, cfg: Config) {
        let old = std::mem::replace(&mut self.cfg, cfg);
        if (old.vim, &old.vim_keys) != (self.cfg.vim, &self.cfg.vim_keys) {
            self.vim_load();
        }
        if (&old.font_family, old.font_size) != (&self.cfg.font_family, self.cfg.font_size) {
            self.zoom(0.0);
        } else {
            self.panes.values_mut().for_each(|p| p.cache.clear());
            self.relayout();
        }
        if let Some(c) = &mut self.ui.settings {
            c.now = values(&self.cfg);
        }
        self.invalidate();
    }

    /// Writes config.toml with `make` and uses it. The card says how it went.
    fn settings_write(&mut self, after: &str, make: impl FnOnce(&str) -> Result<String, String>) -> bool {
        let (ok, note) = match rewrite(make) {
            Ok(cfg) => {
                self.settings_use(cfg);
                (true, if after.is_empty() { "Saved".to_string() } else { after.to_string() })
            }
            Err(e) => (false, format!("Not saved: {}", e.lines().next().unwrap_or("the file could not be written"))),
        };
        if let Some(c) = &mut self.ui.settings {
            c.note = (note, !ok);
        }
        self.invalidate();
        ok
    }

    fn settings_set(&mut self, l: &'static Line, v: Option<Value>) -> bool {
        self.settings_write(l.after, |t| crate::vimkeys::change_settings(t, "", l.key, v))
    }

    fn settings_part(&mut self, p: usize) {
        let Some(c) = &mut self.ui.settings else { return };
        c.part = p;
        c.query.clear();
        c.note = Default::default();
        c.fill(&self.cfg);
        self.invalidate();
    }

    /// A click on a line, or Enter.
    fn settings_act(&mut self, row: Row, at: Option<(f32, f32)>) {
        let Some(c) = &mut self.ui.settings else { return };
        let Some(l) = row.line() else { return self.settings_edit(row, at) };
        match &l.kind {
            Kind::Switch => {
                let on = !c.on(l.key);
                if self.settings_set(l, Some(on.into())) {
                    if let Some(c) = &mut self.ui.settings {
                        c.flip = (row.id(), Instant::now());
                    }
                }
            }
            Kind::Size => {}
            Kind::Text(_) => self.settings_edit(row, at),
            Kind::Button(go, _) => self.settings_go(*go),
            Kind::Pick(_) | Kind::Font | Kind::Profile => self.settings_choose(row, l),
        }
    }

    /// The list of what this line can be, as a menu.
    fn settings_choose(&mut self, row: Row, l: &'static Line) {
        let all: Vec<(Value, String)> = match &l.kind {
            Kind::Pick(all) => all.iter().map(|(v, w)| (literal(v), w.to_string())).collect(),
            Kind::Font => FONTS.iter().filter(|f| self.gfx.has_family(f)).map(|f| (Value::from(*f), f.to_string())).collect(),
            _ => self.cfg.profiles.iter().map(|p| (Value::from(p.name.as_str()), p.name.clone())).collect(),
        };
        let Some(c) = &mut self.ui.settings else { return };
        let now = c.words(l);
        let items = all.iter().enumerate().map(|(i, (_, w))| (i as u32 + 1, if *w == now { format!("{w}   (now)") } else { w.clone() })).collect();
        c.choices = all.into_iter().map(|a| a.0).collect();
        c.list_of = Some(row);
        let place = c.hits.iter().find(|h| h.1 == Hit::Row(row)).map_or(c.area, |h| h.0);
        let (x, y) = self.to_screen(place.right() - self.s(236.0), place.bottom() - self.s(8.0));
        self.pending.push(Deferred::Menu { items, x, y, ctx: MenuCtx::Setting });
    }

    /// A pick from that menu.
    pub fn settings_pick(&mut self, cmd: u32) {
        let Some(c) = &mut self.ui.settings else { return };
        let v = c.choices.get((cmd as usize).wrapping_sub(1)).cloned();
        if let (Some(l), Some(v)) = (c.list_of.take().and_then(|r| r.line()), v) {
            self.settings_set(l, Some(v));
        }
    }

    fn settings_size(&mut self, by: f32) {
        let to = (self.cfg.font_size + by).round().clamp(6.0, 40.0);
        if to != self.cfg.font_size {
            let l = PARTS[0].lines.iter().find(|l| matches!(l.kind, Kind::Size)).unwrap();
            self.settings_set(l, Some((to as f64).into()));
        }
    }

    fn settings_go(&mut self, go: Go) {
        self.ui.settings = None;
        match go {
            Go::VimKeys => self.vim_card_open(),
            Go::Welcome => self.welcome_open(),
            Go::File => crate::win::open_in_editor(&self.cfg.editor, &config::config_path().to_string_lossy(), None, None),
        }
        self.invalidate();
    }

    // ---------------- typing in a line ----------------

    fn settings_edit(&mut self, row: Row, at: Option<(f32, f32)>) {
        let text = match row {
            Row::Command(n) => self.cfg.profiles.get(n).map(|p| p.command.clone()).unwrap_or_default(),
            Row::Set(..) => self.ui.settings.as_ref().zip(row.line()).map(|(c, l)| c.words(l)).unwrap_or_default(),
        };
        let g = &self.gfx;
        let Some(c) = &mut self.ui.settings else { return };
        c.sel = Some(row);
        if let Some(e) = c.edit.as_mut().filter(|e| e.row == row) {
            // A click inside puts the caret there.
            if let Some((x, _)) = at.filter(|(x, y)| e.field.contains(*x, *y)) {
                let near = (0..=e.text.text.len()).min_by(|a, b| {
                    let d = |i: usize| (e.x + g.measure(&String::from_utf16_lossy(&e.text.text[..i]), &g.ui) - x).abs();
                    d(*a).total_cmp(&d(*b))
                });
                e.text.move_to(near.unwrap_or(0), false);
            }
            return;
        }
        let mut t = Compose::default();
        t.insert(&text);
        t.select_all();
        c.edit = Some(Edit { row, text: t, x: 0.0, field: Rect::default() });
        c.note = ("Enter saves  ·  Esc leaves it as it was".into(), false);
        self.invalidate();
    }

    /// Ends typing. `keep`: what stands there counts.
    fn settings_edit_end(&mut self, keep: bool) {
        let Some(e) = self.ui.settings.as_mut().and_then(|c| c.edit.take()) else { return };
        if let Some(c) = &mut self.ui.settings {
            c.note = Default::default();
        }
        self.invalidate();
        if !keep {
            return;
        }
        let new = e.text.string().trim().to_string();
        match (e.row, e.row.line()) {
            (Row::Command(n), _) => {
                let all = self.cfg.profiles.clone();
                if all.get(n).is_some_and(|p| p.command != new && !new.is_empty()) {
                    self.settings_write("Saved. It counts for tabs you open from now on", |t| change_command(t, n, &all, &new));
                }
            }
            (_, Some(l)) if self.ui.settings.as_ref().is_some_and(|c| c.words(l) != new) => {
                // Without these two Grace cannot work, so an empty field is the normal value again.
                let normal = new.is_empty() && matches!(l.key, "claude_command" | "fallback_shell");
                self.settings_set(l, (!normal).then(|| new.into()));
            }
            _ => {}
        }
    }

    fn settings_edit_key(&mut self, vk: u16, ctrl: bool, shift: bool) -> bool {
        let hwnd = self.hwnd;
        let Some(e) = self.ui.settings.as_mut().and_then(|c| c.edit.as_mut()) else { return false };
        let t = &mut e.text;
        match vk {
            VK_ESCAPE => self.settings_edit_end(false),
            VK_RETURN | VK_TAB => self.settings_edit_end(true),
            VK_LEFT => t.left(ctrl, shift),
            VK_RIGHT => t.right(ctrl, shift),
            VK_HOME => t.move_to(0, shift),
            VK_END => t.move_to(t.text.len(), shift),
            VK_BACK => t.backspace(ctrl),
            VK_DELETE => t.delete(ctrl),
            0x41 if ctrl => t.select_all(),
            0x43 | 0x58 if ctrl => {
                if let Some(s) = if vk == 0x43 { t.selected_text() } else { t.cut() } {
                    crate::win::set_clipboard_text(hwnd, &s);
                }
            }
            0x56 if ctrl => {
                if let Some(s) = crate::win::clipboard_text(hwnd) {
                    t.insert(s.lines().next().unwrap_or(""));
                }
            }
            0x5A if ctrl => t.undo(),
            0x59 if ctrl => t.redo(),
            _ if ctrl => {}
            _ => return false,
        }
        true
    }

    // ---------------- keys and mouse ----------------

    /// Some(true): used. Some(false): it makes a letter (`settings_char`). None: the card is not open.
    pub fn settings_key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> Option<bool> {
        let c = self.ui.settings.as_mut()?;
        // AltGr comes as Ctrl+Alt, and types letters.
        let ctrl = ctrl && !alt;
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(self.hwnd), None, false);
        }
        if c.edit.is_some() {
            return Some(self.settings_edit_key(vk, ctrl, shift));
        }
        let page = c.area.h * 0.85;
        match vk {
            VK_ESCAPE if !c.query.is_empty() => {
                c.query.clear();
                c.fill(&self.cfg);
            }
            VK_ESCAPE => self.ui.settings = None,
            VK_F1 => self.keycard_open(),
            VK_OEM_COMMA if ctrl => self.ui.settings = None,
            VK_TAB => {
                let n = PARTS.len();
                let to = (c.part + if shift { n - 1 } else { 1 }) % n;
                self.settings_part(to);
            }
            VK_DOWN => c.step(1),
            VK_UP => c.step(-1),
            VK_NEXT => c.go(c.scroll + page),
            VK_PRIOR => c.go(c.scroll - page),
            VK_LEFT | VK_RIGHT if c.sel.and_then(|r| r.line()).is_some_and(|l| matches!(l.kind, Kind::Size)) => {
                self.settings_size(if vk == VK_LEFT { -1.0 } else { 1.0 })
            }
            VK_RETURN | VK_SPACE if c.sel.is_some() && (vk == VK_RETURN || c.query.is_empty()) => {
                let row = c.sel.unwrap();
                self.settings_act(row, None);
            }
            VK_BACK => {
                if ctrl {
                    c.query.clear();
                } else {
                    c.query.pop();
                }
                c.fill(&self.cfg);
            }
            0x56 if ctrl => {
                if let Some(s) = crate::win::clipboard_text(self.hwnd) {
                    self.settings_char(s.lines().next().unwrap_or(""));
                }
            }
            _ if ctrl || alt => {}
            _ => return Some(false),
        }
        Some(true)
    }

    pub fn settings_char(&mut self, s: &str) -> bool {
        let Some(c) = &mut self.ui.settings else { return false };
        if s.chars().any(|c| c.is_control()) {
            return true;
        }
        if let Some(e) = &mut c.edit {
            e.text.insert(s);
        } else {
            c.query.push_str(s);
            c.fill(&self.cfg);
        }
        self.invalidate();
        true
    }

    pub fn settings_mouse(&mut self, x: f32, y: f32, button: u8) -> bool {
        let Some(c) = &self.ui.settings else { return false };
        let hit = c.hits.iter().find(|h| h.0.contains(x, y)).map(|h| h.1);
        let inside = c.rect.contains(x, y);
        // A press beside the field ends typing, and what stands there counts.
        if c.edit.as_ref().is_some_and(|e| hit != Some(Hit::Row(e.row))) {
            self.settings_edit_end(true);
        }
        if button == 0 && inside {
            match hit {
                Some(Hit::Part(p)) => self.settings_part(p),
                Some(Hit::Keys) => self.keycard_open(),
                Some(Hit::Close) => self.ui.settings = None,
                Some(Hit::Less) => self.settings_size(-1.0),
                Some(Hit::More) => self.settings_size(1.0),
                Some(Hit::Row(r)) => {
                    if let Some(c) = &mut self.ui.settings {
                        c.sel = None;
                    }
                    self.settings_act(r, Some((x, y)));
                }
                None => {}
            }
        } else if !inside {
            self.ui.settings = None;
        }
        self.invalidate();
        true
    }

    pub fn settings_wheel(&mut self, delta: i16) -> bool {
        let s = self.gfx.scale;
        let Some(c) = &mut self.ui.settings else { return false };
        c.go(c.scroll - delta as f32 / 120.0 * 90.0 * s);
        self.invalidate();
        true
    }

    /// What is under the mouse lights up. True while the card is open.
    pub fn settings_hover(&mut self, x: f32, y: f32) -> bool {
        let Some(c) = &self.ui.settings else { return false };
        let key = c.hits.iter().find(|h| h.0.contains(x, y)).map_or(0, |h| h.1.id());
        if !self.hover_fade.on(key) {
            self.hover_fade.set(key);
            self.invalidate();
        }
        true
    }

    pub fn settings_cursor(&self, x: f32, y: f32) -> Option<u16> {
        let c = self.ui.settings.as_ref()?;
        if c.edit.as_ref().is_some_and(|e| e.field.contains(x, y)) {
            return Some(1);
        }
        let row = |r: Row| !matches!(r.line().map(|l| &l.kind), Some(Kind::Size));
        Some(match c.hits.iter().find(|h| h.0.contains(x, y)).map(|h| h.1) {
            Some(Hit::Row(r)) if !row(r) => 0,
            Some(_) => 2,
            None => 0,
        })
    }

    // ---------------- drawing ----------------

    pub fn paint_settings(&mut self) {
        let Some(mut c) = self.ui.settings.take() else { return };
        let g = &self.gfx;
        let s = g.scale;
        let px = |n: f32| (n * s).round();
        let (w, h) = self.client();
        let (up, seen) = (ease(c.since, GLIDE_MS), ease(c.since, FADE_MS));
        g.fill_a(Rect::new(0.0, 0.0, w, h), BAR, 0.55 * seen);
        let wide = px(880.0).min(w - px(24.0));
        let high = px(610.0).min(h - self.bar_h() - px(24.0)).max(px(240.0));
        let at = Rect::new(((w - wide) / 2.0).round(), (((h - high) * 0.45).max(self.bar_h() + px(8.0)) + (1.0 - up) * 8.0 * s).round(), wide, high);
        c.rect = at;
        if seen < 1.0 {
            g.begin_layer(at.inset(-40.0 * s), seen);
        }
        crate::menu::surface(g, at);
        c.hits.clear();
        let lit = |h: Hit| self.hover_fade.amount(h.id());

        // The parts, a little darker. In a narrow window only their pictures.
        let slim = wide < px(640.0);
        let nav = if slim { px(56.0) } else { px(204.0) };
        g.clip(Rect::new(at.x, at.y, nav, at.h));
        g.round(at, 14.0 * s, BLACK, 0.17);
        g.unclip();
        if !slim {
            g.text("Settings", &g.ui_title, Rect::new(at.x + px(22.0), at.y + px(15.0), nav - px(30.0), px(26.0)), HEAD_TEXT);
        }
        let entry = |r: Rect, icon: &str, name: &str, hint: &str, on: bool, lit: f32| {
            g.round(r, 8.0 * s, HEAD_TEXT, if on { 0.085 } else { 0.045 * lit });
            let ink = if on { ACCENT } else { QUIET.mix(HEAD_TEXT, 0.7 * lit) };
            g.icon(icon, Rect::new(r.x + px(8.0), r.y, px(20.0), r.h), ink);
            if !slim {
                let c = if on { HEAD_TEXT } else { TEXT.mix(HEAD_TEXT, 0.7 * lit) };
                g.text(name, if on { &g.ui_bold } else { &g.ui }, Rect::new(r.x + px(38.0), r.y, r.w - px(44.0), r.h), c);
                if !hint.is_empty() {
                    let hw = g.measure(hint, &g.ui_sub) + 2.0;
                    g.text(hint, &g.ui_sub, Rect::new(r.right() - hw - px(10.0), r.y, hw, r.h), TEXT_DIM);
                }
            }
        };
        let place = |y: f32| Rect::new(at.x + px(10.0), y, nav - px(20.0), px(34.0));
        for (i, p) in PARTS.iter().enumerate() {
            let r = place(at.y + px(54.0) + i as f32 * px(37.0));
            if r.bottom() > at.bottom() - px(50.0) {
                break;
            }
            entry(r, p.icon, p.name, "", c.query.is_empty() && c.part == i, lit(Hit::Part(i)));
            c.hits.push((r, Hit::Part(i)));
        }
        let r = place(at.bottom() - px(44.0));
        entry(r, "\u{E765}", "Shortcuts", "F1", false, lit(Hit::Keys));
        c.hits.push((r, Hit::Keys));

        // The heading, the search and the ×.
        let (left, right) = (at.x + nav + px(22.0), at.right() - px(22.0));
        let x = Rect::new(right - px(26.0), at.y + px(15.0), px(28.0), px(28.0));
        close_x(g, x, lit(Hit::Close));
        c.hits.push((x, Hit::Close));
        let fw = px(210.0).min((right - left) * 0.45);
        let field = Rect::new(x.x - px(10.0) - fw, at.y + px(13.0), fw, px(32.0));
        search_field(g, field, &c.query, "Search");
        let title = if c.query.is_empty() { PARTS[c.part].name } else { "Found" };
        g.text(title, &g.ui_title, Rect::new(left, at.y + px(15.0), field.x - left - px(10.0), px(26.0)), HEAD_TEXT);

        // The lines.
        let foot = px(38.0);
        let area = Rect::new(left, at.y + px(58.0), right - left, at.bottom() - foot - at.y - px(58.0));
        c.area = area;
        let sample = (g.cell_h * 3.0 + px(42.0)).round();
        let tall = |i: &Item| match i {
            Item::Head(_) => px(HEAD),
            Item::Sample => sample,
            Item::Row(_) => px(ROW),
        };
        c.high = c.items.iter().map(tall).sum();
        if std::mem::take(&mut c.show) {
            if let Some(i) = c.sel.and_then(|r| c.items.iter().position(|x| *x == Item::Row(r))) {
                let y: f32 = c.items[..i].iter().map(tall).sum();
                if y < c.scroll || i == 0 {
                    c.go(y);
                } else if y + px(ROW) > c.scroll + area.h {
                    c.go(y + px(ROW) - area.h);
                }
            }
        }
        c.scroll = c.scroll.clamp(0.0, (c.high - area.h).max(0.0));
        g.clip(area);
        let mut y = (area.y - c.drawn()).round();
        let mut hits = Vec::new();
        let items = std::mem::take(&mut c.items);
        for (i, item) in items.iter().enumerate() {
            let r = Rect::new(area.x, y, area.w, tall(item));
            y += r.h;
            // The first line of a group draws the plate for all of them.
            let first = !matches!(i.checked_sub(1).map(|k| items[k]), Some(Item::Row(_)));
            if first && matches!(item, Item::Row(_)) {
                let n = items[i..].iter().take_while(|x| matches!(x, Item::Row(_))).count();
                let all = Rect::new(r.x, r.y, r.w, n as f32 * px(ROW));
                g.round(all, 11.0 * s, HEAD_TEXT, 0.028);
                g.lit_edge(all, 11.0 * s, 0.075, 0.05, 1.0, 1.0);
            }
            if r.bottom() < area.y || r.y > area.bottom() {
                continue;
            }
            let row = match item {
                Item::Head(p) => {
                    g.text(PARTS[*p].name, &g.ui_sub_bold, Rect::new(r.x + px(4.0), r.y + px(10.0), r.w, r.h - px(12.0)), ACCENT.mix(BG, 0.12));
                    continue;
                }
                Item::Sample => {
                    self.paint_sample(Rect::new(r.x, r.y, r.w, r.h - px(12.0)));
                    continue;
                }
                Item::Row(row) => *row,
            };
            if !first {
                g.fill_a(Rect::new(r.x + px(16.0), r.y, r.w - px(32.0), 1.0), HEAD_TEXT, 0.055);
            }
            let glow = self.hover_fade.amount(row.id());
            if c.sel == Some(row) {
                g.round(r.inset(px(3.0)), 9.0 * s, HEAD_TEXT, 0.05);
            }
            let control = self.paint_control(&mut c, row, r, glow, &mut hits, area);
            let words = Rect::new(r.x + px(16.0), r.y + px(9.0), (control - r.x - px(32.0)).max(0.0), px(20.0));
            let (title, about) = match row.line() {
                Some(l) => (l.title.to_string(), l.about),
                None => {
                    let Row::Command(n) = row else { continue };
                    (self.cfg.profiles.get(n).map(|p| format!("{} runs", p.name)).unwrap_or_default(), "The command of a new tab")
                }
            };
            g.text(&title, &g.ui, words, TEXT.mix(HEAD_TEXT, 0.45 + 0.55 * glow));
            g.text(about, &g.ui_sub, Rect::new(words.x, r.y + px(28.0), words.w, px(18.0)), QUIET.mix(BG, 0.12));
            let part = Rect::new(r.x, r.y.max(area.y), r.w, r.bottom().min(area.bottom()) - r.y.max(area.y));
            hits.push((part, Hit::Row(row)));
        }
        c.hits.extend(hits);
        c.items = items;
        if c.items.is_empty() {
            g.text("No setting has these words.", &g.ui, Rect::new(area.x + px(4.0), area.y, area.w, px(40.0)), TEXT_DIM);
        }
        g.unclip();
        if c.high > area.h + 1.0 {
            let bar = (area.h * area.h / c.high).max(24.0 * s);
            let by = area.y + (area.h - bar) * (c.drawn() / (c.high - area.h)).clamp(0.0, 1.0);
            g.round(Rect::new(at.right() - px(10.0), by, px(4.0), bar), 2.0 * s, TEXT_DIM, 0.4);
        }

        // How it went, or how it works.
        let line = Rect::new(left + px(2.0), at.bottom() - foot, right - left, foot);
        let (text, ink) = match &c.note {
            (t, _) if t.is_empty() => ("A change counts at once, and Grace saves it", QUIET.mix(BG, 0.2)),
            (t, true) => (t.as_str(), AMBER),
            (t, false) => (t.as_str(), ACCENT),
        };
        g.text(text, &g.ui_sub, line, ink);
        crate::menu::surface_edge(g, at);
        if seen < 1.0 {
            g.end_fade();
        }
        if seen < 1.0 || up < 1.0 || (c.drawn() - c.scroll).abs() > 0.3 || ease(c.flip.1, FLIP_MS) < 1.0 {
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), crate::app::TIMER_ANIM, 15, None);
            }
        }
        self.ui.settings = Some(c);
    }

    /// A few words of a chat, in the font and size that you have now.
    fn paint_sample(&self, r: Rect) {
        let g = &self.gfx;
        let px = |n: f32| (n * g.scale).round();
        g.round(r, 11.0 * g.scale, BG, 0.9);
        g.lit_edge(r, 11.0 * g.scale, 0.05, 0.075, 1.0, 1.0);
        g.clip(r.inset(px(4.0)));
        let rows: [&[(&str, usize, Rgb)]; 3] = [
            &[("> ", 1, ACCENT), ("The login page sends me back to the start", 1, HEAD_TEXT)],
            &[("● ", 0, TEXT_DIM), ("Fixed in ", 0, FG), ("src/auth/redirect.ts", 0, ACCENT)],
            &[("  14 tests passed, 0 failed", 0, TEXT_DIM)],
        ];
        for (i, parts) in rows.iter().enumerate() {
            let mut x = r.x + px(18.0);
            let y = (r.y + (r.h - 3.0 * g.cell_h) / 2.0 + i as f32 * g.cell_h).round();
            for (text, fmt, c) in *parts {
                let t: Vec<u16> = text.encode_utf16().collect();
                if let Some(l) = g.make_layout(&t, *fmt, false, false) {
                    g.draw_layout(&l, x, y, *c);
                }
                x += text.chars().count() as f32 * g.cell_w;
            }
        }
        g.unclip();
    }

    /// The right side of a line. Returns where it starts.
    fn paint_control(&self, c: &mut Card, row: Row, r: Rect, lit: f32, hits: &mut Vec<(Rect, Hit)>, area: Rect) -> f32 {
        let g = &self.gfx;
        let s = g.scale;
        let px = |n: f32| (n * s).round();
        let right = r.right() - px(16.0);
        let top = |h: f32| (r.cy() - h / 2.0).round();
        let l = row.line();
        let text = match row {
            Row::Command(n) => self.cfg.profiles.get(n).map(|p| p.command.clone()).unwrap_or_default(),
            Row::Set(..) => l.map(|l| c.words(l)).unwrap_or_default(),
        };
        let field = |hint: &str, c: &mut Card| {
            let w = px(300.0).min(r.w * 0.5);
            let f = Rect::new(right - w, top(px(32.0)), w, px(32.0));
            g.round(f, 8.0 * s, BG, 0.75);
            let words = Rect::new(f.x + px(11.0), f.y, f.w - px(22.0), f.h);
            let Some(e) = c.edit.as_mut().filter(|e| e.row == row) else {
                g.lit_edge(f, 8.0 * s, 0.05 + 0.08 * lit, 0.08 + 0.05 * lit, 1.0, 1.0);
                g.text(if text.is_empty() { hint } else { &text }, &g.ui, words, if text.is_empty() { TEXT_DIM } else { TEXT });
                return f.x;
            };
            g.blend_edge(f, 8.0 * s, (ACCENT, 0.55), (ACCENT, 0.28), 1.0, 1.0);
            let wide = |n: usize| g.measure(&String::from_utf16_lossy(&e.text.text[..n]), &g.ui);
            let caret = wide(e.text.caret);
            // A long text moves, so that the caret stays in the field.
            e.x = words.x - (caret - words.w + px(2.0)).max(0.0);
            e.field = f;
            g.clip(words.inset(-1.0));
            if let Some((a, b)) = e.text.selection() {
                let (a, b) = (wide(a), wide(b));
                g.round(Rect::new(e.x + a, f.y + px(6.0), b - a, f.h - px(12.0)), 3.0 * s, SELECTION, 1.0);
            }
            let all = e.text.string();
            g.text(&all, &g.ui, Rect::new(e.x, f.y, wide(e.text.text.len()) + px(4.0), f.h), HEAD_TEXT);
            g.fill(Rect::new((e.x + caret).round(), f.y + px(7.0), s.max(1.0).round(), f.h - px(14.0)), CURSOR);
            g.unclip();
            // `unclip` takes the last clip away, so the list's own is set again.
            f.x
        };
        match l.map(|l| &l.kind) {
            Some(Kind::Switch) => {
                let sw = Rect::new(right - px(38.0), top(px(22.0)), px(38.0), px(22.0));
                let on = if c.on(l.unwrap().key) { 1.0 } else { 0.0 };
                let k = if c.flip.0 == row.id() { ease(c.flip.1, FLIP_MS) } else { 1.0 };
                switch(g, sw, on * k + (1.0 - on) * (1.0 - k), lit);
                sw.x
            }
            Some(Kind::Pick(_) | Kind::Font | Kind::Profile) => {
                // Not `clamp`: it crashes when a tiny window makes the biggest width smaller than 90.
                let w = (g.measure(&text, &g.ui) + px(42.0)).max(px(90.0)).min(r.w * 0.55);
                let b = Rect::new((right - w).round(), top(px(32.0)), w.round(), px(32.0));
                plate(g, b, lit);
                g.text(&text, &g.ui, Rect::new(b.x + px(13.0), b.y, b.w - px(36.0), b.h), TEXT.mix(HEAD_TEXT, 0.4));
                let (x, y, k) = (b.right() - px(17.0), b.cy(), 3.5 * s);
                g.line(x - k, y - k / 2.0, x, y + k / 2.0, 1.3 * s, QUIET);
                g.line(x, y + k / 2.0, x + k, y - k / 2.0, 1.3 * s, QUIET);
                b.x
            }
            Some(Kind::Size) => {
                let b = Rect::new(right - px(112.0), top(px(32.0)), px(112.0), px(32.0));
                plate(g, b, 0.0);
                for (hit, x) in [(Hit::Less, b.x), (Hit::More, b.right() - px(36.0))] {
                    let z = Rect::new(x, b.y, px(36.0), b.h);
                    let glow = self.hover_fade.amount(hit.id());
                    g.round(z.inset(px(3.0)), 6.0 * s, HEAD_TEXT, 0.08 * glow);
                    let k = 4.5 * s;
                    let ink = QUIET.mix(HEAD_TEXT, glow);
                    g.line(z.cx() - k, z.cy(), z.cx() + k, z.cy(), 1.4 * s, ink);
                    if hit == Hit::More {
                        g.line(z.cx(), z.cy() - k, z.cx(), z.cy() + k, 1.4 * s, ink);
                    }
                    if z.y >= area.y && z.bottom() <= area.bottom() {
                        hits.push((z, hit));
                    }
                }
                let n = self.cfg.font_size;
                g.text(&if n.fract() == 0.0 { format!("{n:.0}") } else { format!("{n:.1}") }, &g.ui_center, b, HEAD_TEXT);
                b.x
            }
            Some(Kind::Button(_, word)) => {
                let w = (g.measure(word, &g.ui) + px(32.0)).max(px(74.0));
                let b = Rect::new((right - w).round(), top(px(32.0)), w.round(), px(32.0));
                plate(g, b, lit);
                g.text(word, &g.ui_center, b, TEXT.mix(HEAD_TEXT, 0.4 + 0.6 * lit));
                b.x
            }
            Some(Kind::Text(hint)) => field(hint, c),
            None => field("", c),
        }
    }

    /// For the tests.
    pub fn settings_state(&self) -> serde_json::Value {
        let Some(c) = &self.ui.settings else { return json!({"ok": true, "open": false}) };
        let at = |f: &dyn Fn(Hit) -> Option<String>| c.hits.iter().filter_map(|(r, h)| Some(json!([f(*h)?, r.cx(), r.cy(), r.x, r.right()]))).collect::<Vec<_>>();
        let name = |r: Row| match (r, r.line()) {
            (Row::Command(n), _) => format!("command {n}"),
            (_, Some(l)) => if l.key.is_empty() { l.title.to_string() } else { l.key.to_string() },
            _ => String::new(),
        };
        let shows = |r: Row| r.line().map(|l| if matches!(l.kind, Kind::Switch) { c.on(l.key).to_string() } else { c.words(l) });
        json!({
            "ok": true, "open": true, "part": PARTS[c.part].name, "query": c.query, "note": c.note.0, "bad": c.note.1,
            "parts": at(&|h| if let Hit::Part(p) = h { Some(PARTS[p].name.to_string()) } else { None }),
            "rows": at(&|h| if let Hit::Row(r) = h { Some(name(r)) } else { None }),
            "other": at(&|h| Some(match h { Hit::Keys => "keys", Hit::Close => "close", Hit::Less => "less", Hit::More => "more", _ => return None }.to_string())),
            "values": c.items.iter().filter_map(|i| if let Item::Row(r) = i { Some((name(*r), shows(*r).into())) } else { None }).collect::<serde_json::Map<String, serde_json::Value>>(),
            "sel": c.sel.map(name), "edit": c.edit.as_ref().map(|e| json!([name(e.row), e.text.string(), e.text.caret])),
            "scroll": c.scroll, "high": c.high, "rect": [c.rect.x, c.rect.y, c.rect.w, c.rect.h], "area": [c.area.x, c.area.y, c.area.w, c.area.h],
            "moving": ease(c.since, GLIDE_MS) < 1.0 || (c.drawn() - c.scroll).abs() > 0.3 || ease(c.flip.1, FLIP_MS) < 1.0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each line belongs to a field in config.rs, has the right kind, and can be the normal value.
    #[test]
    fn every_line_has_its_setting() {
        let now = values(&Config::default());
        let mut seen = Vec::new();
        for l in PARTS.iter().flat_map(|p| p.lines).filter(|l| !l.key.is_empty()) {
            let v = now.get(l.key).unwrap_or_else(|| panic!("no setting {}", l.key));
            let fits = match &l.kind {
                Kind::Switch => v.is_bool(),
                Kind::Pick(all) => all.iter().any(|(x, _)| *x == v.to_string()) && all.iter().all(|(x, _)| literal(x).type_name() == literal(&v.to_string()).type_name()),
                Kind::Size => v.is_float(),
                Kind::Font | Kind::Profile | Kind::Text(_) => v.is_str(),
                Kind::Button(..) => false,
            };
            assert!(fits, "{} = {v}", l.key);
            seen.push(l.key);
        }
        // The other way round: a new setting must not be forgotten here.
        let elsewhere = ["profiles", "vim_keys"];
        for key in now.keys().filter(|k| !elsewhere.contains(&k.as_str())) {
            assert_eq!(seen.iter().filter(|s| *s == key).count(), 1, "{key}");
        }
    }

    #[test]
    fn finds_by_words() {
        let cfg = Config::default();
        let keys = |q: &str| list(0, q, &cfg).into_iter().filter_map(|i| if let Item::Row(r) = i { r.line().map(|l| l.key) } else { None }).collect::<Vec<_>>();
        assert_eq!(keys("").len(), PARTS[0].lines.len());
        assert_eq!(keys("right alt"), ["voice_hold"]);
        assert!(keys("scrollback").contains(&"scrollback_lines"));
        assert!(keys("nothing like this").is_empty());
        // What a tab runs is found by the name of the tab.
        assert!(list(0, "powershell", &cfg).iter().any(|i| matches!(i, Item::Row(Row::Command(_)))));
    }

    #[test]
    fn changes_the_command_of_one_tab() {
        let all = Config::default().profiles;
        let file = "# mine\r\nfont_size = 12.0\r\n\r\n[[profiles]]\r\nname = \"Claude\"\r\ncommand = \"claude\" # normal\r\n\r\n[[profiles]]\r\nname = \"Shell\"\r\ncommand = \"pwsh\"\r\n";
        let new = change_command(file, 0, &all, "claude --model \"opus\"").unwrap();
        assert_eq!(new, file.replace("command = \"claude\" # normal", "command = 'claude --model \"opus\"' # normal"));
        // Without any in the file, all of Grace's own get written.
        let new = change_command("font_size = 12.0\n", 1, &all, "pwsh").unwrap();
        let cfg: Config = toml::from_str(&new).unwrap();
        assert_eq!((cfg.profiles.len(), cfg.profiles[1].command.as_str(), cfg.font_size), (all.len(), "pwsh", 12.0));
        assert!(change_command("profiles = []\n", 0, &all, "x").is_err());
        assert!(change_command("font_size = \n", 0, &all, "x").is_err());
    }
}
