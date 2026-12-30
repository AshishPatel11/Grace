//! What Claude's status line knows, shown by Grace itself, so the chat gets that room back.
//!
//! - Under the projects in the sidebar: the limits of every account. Closed it is a line of
//!   rings (outside = 5 hours, inside = week). Open it has the numbers, when they start again,
//!   your pace, the network speed and the last commit.
//! - In the bar under each chat: its model, its effort and how full its context is.
//!
//! Where the numbers come from: Claude Code gives them to its status line command, and only
//! there. So Grace starts Claude with a small settings file of its own (`--settings`, your own
//! settings stay as they are) that names `grace --status` as that command. It sends the numbers
//! to the window through the pipe, prints nothing and ends. Claude runs it when something
//! happens in the chat, not on a timer.
//!
//! An account without an open chat tells nothing. For those `usage.rs` asks Claude every few
//! minutes. When that brings nothing, the last numbers show, and their age. Grace never reads a
//! login to ask for more.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::app::{App, Drag};
use crate::gfx::Rgb;
use crate::layout::Rect;
use crate::projects::SKINS;
use crate::theme::*;
use crate::usage::Asked;

const FIVE_HOURS: i64 = 5 * 3600;
/// Two reset times closer than this belong to the same window.
const SAME: i64 = 600;
/// Numbers older than this may be too low: the account can be in use somewhere else.
const OLD: i64 = 30 * 60;

/// Sizes before DPI scaling: the closed line, the open panel's header, and an account.
const CLOSED_H: f32 = 50.0;
const HEAD_H: f32 = 38.0;
const ROW_H: f32 = 48.0;
const RING: (f32, f32) = (34.0, 36.0);
const PAD: f32 = 16.0;
const GLIDE_MS: f32 = 280.0;
/// In the bar under a tab: between pace, network and commit, and the room for an icon.
const INFO_GAP: f32 = 16.0;
const ICON_W: f32 = 18.0;
const I_GAUGE: &str = "\u{EC4A}";

const WHITE: Rgb = Rgb::hex(0xFFFFFF);
const QUIET: Rgb = Rgb::hex(0xA5ACBA);
/// A ring's line and the words next to it, by how much is used.
const LOW: (Rgb, Rgb) = (Rgb::hex(0x72AE87), Rgb::hex(0x8FC6A1));
const MID: (Rgb, Rgb) = (Rgb::hex(0xDBB87E), Rgb::hex(0xDBB87E));
const HIGH: (Rgb, Rgb) = (Rgb::hex(0xD36C66), Rgb::hex(0xF0A9A2));

/// Hover keys (fade.rs): the panel, then one for each account.
pub const KEY: u64 = 13 << 40;

/// Measure the network speed? Only while somebody can see it (procmon.rs).
pub static NET_ON: AtomicBool = AtomicBool::new(false);

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn tone(used: f32) -> (Rgb, Rgb) {
    match used {
        u if u >= 85.0 => HIGH,
        u if u >= 60.0 => MID,
        _ => LOW,
    }
}

// ---------------- the command Claude runs ----------------

/// `grace --status`: Claude's JSON comes in, the window gets the part it shows.
pub fn run_status() {
    let mut data = Vec::new();
    let _ = std::io::stdin().lock().take(4 << 20).read_to_end(&mut data);
    let Ok(all) = serde_json::from_slice::<Value>(&data) else { return };
    let part: serde_json::Map<String, Value> = ["session_id", "model", "effort", "thinking", "fast_mode", "context_window", "prompt_cache", "rate_limits", "cost"]
        .iter()
        .filter_map(|k| Some((k.to_string(), all.get(*k)?.clone())))
        .collect();
    let pane = std::env::var("GRACE_PANE").ok().and_then(|p| p.parse::<u64>().ok());
    let dir = std::env::var("CLAUDE_CONFIG_DIR").unwrap_or_default();
    crate::ipc::send(&json!({"cmd": "status", "pane": pane, "dir": dir, "data": part}).to_string());
}

/// The path of this program as every shell reads it without quotes: Claude can use Git Bash or
/// PowerShell, and a quoted path starts a program only in the first one.
fn plain_path(exe: &Path) -> String {
    let ok = |p: &str| p.chars().all(|c| c.is_alphanumeric() || ":/._-~".contains(c));
    let long = exe.to_string_lossy().replace('\\', "/");
    if ok(&long) {
        return long;
    }
    let mut buf = [0u16; 1024];
    let n = unsafe { windows::Win32::Storage::FileSystem::GetShortPathNameW(&windows::core::HSTRING::from(exe), Some(&mut buf)) } as usize;
    let short = String::from_utf16_lossy(&buf[..n.min(buf.len())]).replace('\\', "/");
    if n > 0 && n < buf.len() && ok(&short) { short } else { format!("\"{long}\"") }
}

/// Grace's settings file for Claude. Looked at before every start: Claude does not start at all
/// when a file it is told to read is missing.
fn settings_file(status: bool, vim: Option<Vec<String>>) -> Option<PathBuf> {
    let exe = crate::store::alias().or_else(|| std::env::current_exe().ok())?;
    let command = format!("{}{} --status", plain_path(&exe), if crate::dev() { " --dev" } else { "" });
    // Claude mixes this with your own settings key by key. So a timer you set there for your own
    // status line would run this too, every few seconds in every chat: once an hour wins.
    let mut all = json!({});
    if status {
        all["statusLine"] = json!({"type": "command", "command": command, "padding": 0, "refreshInterval": 3600});
    }
    // Vim keys in Claude's own line, only in the chats that Grace starts. With a name of its own,
    // so a chat that runs keeps the keys it was started with.
    let name = if vim.is_some() { "claude-vim.json" } else { "claude-status.json" };
    if let Some(ends) = vim {
        all["editorMode"] = json!("vim");
        let ends: serde_json::Map<String, Value> = ends.into_iter().map(|k| (k, json!("<Esc>"))).collect();
        if !ends.is_empty() {
            all["vimInsertModeRemaps"] = json!(ends);
        }
    }
    let text = all.to_string();
    let file = crate::config::data_dir().join(name);
    if std::fs::read_to_string(&file).is_ok_and(|t| t == text) || std::fs::write(&file, &text).is_ok() { Some(file) } else { None }
}

/// The command that starts Claude, with that file. One that names a settings file itself stays
/// as it is.
fn add_settings(cmd: &str, file: &str) -> String {
    if cmd.contains("--settings") {
        return cmd.into();
    }
    let t = cmd.trim_start();
    let end = match t.strip_prefix('"') {
        Some(rest) => rest.find('"').map(|i| i + 2),
        None => t.find(' '),
    };
    let (exe, args) = t.split_at(end.unwrap_or(t.len()));
    format!("{exe} --settings \"{file}\"{args}")
}

// ---------------- the numbers ----------------

/// One limit: how much of it is used (0 to 100), and when it starts again (Unix seconds).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window {
    used: f32,
    resets: i64,
}

impl Window {
    pub fn new(used: f32, resets: i64) -> Window {
        Window { used: used.clamp(0.0, 100.0), resets }
    }

    fn read(v: Option<&Value>) -> Option<Window> {
        let used = v?.get("used_percentage")?.as_f64()? as f32;
        Some(Window::new(used, v?.get("resets_at")?.as_f64()? as i64))
    }

    fn used_at(&self, now: i64) -> f32 {
        if now >= self.resets { 0.0 } else { self.used }
    }
}

/// What is known about an account's limits, and since when.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    five: Option<Window>,
    week: Option<Window>,
    seen: i64,
}

/// `fresh`: the chat that says this just had an answer from the server. Else it can be an old
/// chat that repeats what it heard hours ago: then only a later window or more use counts.
fn newer(old: Option<Window>, new: Option<Window>, fresh: bool) -> Option<Window> {
    let (Some(o), Some(n)) = (old, new) else { return new.or(old) };
    let later = n.resets > o.resets + SAME || (n.resets - o.resets).abs() <= SAME && n.used > o.used;
    Some(if fresh || later { n } else { o })
}

#[derive(Debug, PartialEq)]
enum Pace {
    TooEarly,
    /// How much will be used when the 5 hours are over.
    Fine(f32),
    /// Full in this many seconds, before the 5 hours are over.
    Full(i64),
}

/// Goes on like until now: does the 5-hour limit last?
fn pace(w: &Window, now: i64) -> Option<Pace> {
    let left = w.resets - now;
    if left <= 0 {
        return None;
    }
    let gone = FIVE_HOURS - left;
    if gone < 600 || w.used < 1.0 {
        return Some(Pace::TooEarly);
    }
    let rate = w.used as f64 / gone as f64;
    let full = ((100.0 - w.used as f64) / rate) as i64;
    Some(if full < left { Pace::Full(full) } else { Pace::Fine((w.used as f64 + rate * left as f64).min(100.0) as f32) })
}

/// "52m", "1h 43m", "2d 3h".
fn span(secs: i64) -> String {
    match (secs.max(0) + 30) / 60 {
        m @ 0..=59 => format!("{}m", m.max(1)),
        m @ 60..=1439 => format!("{}h {:02}m", m / 60, m % 60),
        m => format!("{}d {}h", m / 1440, m % 1440 / 60),
    }
}

fn ago(secs: i64) -> String {
    match secs / 60 {
        ..=0 => "just now".into(),
        m @ 1..=59 => format!("{m}m ago"),
        m @ 60..=1439 => format!("{}h ago", m / 60),
        m => format!("{}d ago", m / 1440),
    }
}

/// "959 KB/s", "1.2 MB/s".
fn speed(bytes: u64) -> String {
    match bytes as f64 / 1024.0 {
        k if k >= 1000.0 => format!("{:.1} MB/s", k / 1024.0),
        k => format!("{k:.0} KB/s"),
    }
}

/// "900k", "1.0M".
fn tokens(n: u64) -> String {
    match n {
        n if n >= 1_000_000 => format!("{:.1}M", n as f64 / 1e6),
        n if n >= 1000 => format!("{}k", (n + 500) / 1000),
        n => n.to_string(),
    }
}

impl Limits {
    fn five_now(&self, now: i64) -> f32 {
        self.five.map_or(0.0, |w| w.used_at(now))
    }

    fn week_now(&self, now: i64) -> f32 {
        self.week.map_or(0.0, |w| w.used_at(now))
    }

    /// The line under an account's name, and its colour when it is bad news.
    fn says(&self, now: i64) -> (String, Option<Rgb>) {
        let full = [self.five, self.week].into_iter().flatten().filter(|w| w.used_at(now) >= 99.5).map(|w| w.resets).max();
        if let Some(until) = full {
            return (format!("full for {}", span(until - now)), Some(HIGH.1));
        }
        match self.five.filter(|w| w.resets > now) {
            Some(w) => match pace(&w, now) {
                Some(Pace::Full(secs)) => (format!("full in {}", span(secs)), Some(MID.1)),
                _ => (format!("resets in {}", span(w.resets - now)), None),
            },
            None if now - self.seen > OLD => (format!("seen {}", ago(now - self.seen)), None),
            None => ("ready".into(), None),
        }
    }
}

/// What the chat of a pane says about itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatStatus {
    session: String,
    model: String,
    effort: String,
    thinking: bool,
    /// How full its context is (0 to 100), and how much goes in. None = no answer yet.
    context: Option<f32>,
    size: u64,
    /// How much of the last message came from the cache, and until when the cache is warm.
    cache: Option<(f32, Option<i64>)>,
    /// Time spent waiting for the server: it grows with every answer.
    api_ms: u64,
}

impl ChatStatus {
    fn read(v: &Value) -> ChatStatus {
        let text = |p: &str| v.pointer(p).and_then(|t| t.as_str()).unwrap_or_default().to_string();
        let name = text("/model/display_name");
        let mut effort = text("/effort/level");
        if v.get("fast_mode").and_then(|f| f.as_bool()) == Some(true) {
            effort = format!("{effort} fast").trim_start().to_string();
        }
        let cache = v.pointer("/prompt_cache/hit_ratio").and_then(|h| h.as_f64()).map(|h| {
            let warm = v.pointer("/prompt_cache/warm").and_then(|w| w.as_bool()) == Some(true);
            (h as f32 * 100.0, v.pointer("/prompt_cache/expires_at").and_then(|t| t.as_f64()).filter(|_| warm).map(|t| t as i64))
        });
        ChatStatus {
            session: text("/session_id"),
            // "Opus 5.6 (1M context)": how much goes in shows next to it.
            model: name.split(" (").next().unwrap_or_default().to_string(),
            effort,
            thinking: v.pointer("/thinking/enabled").and_then(|t| t.as_bool()) == Some(true),
            context: v.pointer("/context_window/used_percentage").and_then(|p| p.as_f64()).map(|p| p.clamp(0.0, 100.0) as f32),
            size: v.pointer("/context_window/context_window_size").and_then(|s| s.as_u64()).unwrap_or(0),
            cache,
            api_ms: v.pointer("/cost/total_api_duration_ms").and_then(|t| t.as_f64()).unwrap_or(0.0) as u64,
        }
    }

    fn used_tokens(&self) -> u64 {
        (self.size as f64 * self.context.unwrap_or(0.0) as f64 / 100.0) as u64
    }

    fn percent(&self) -> String {
        self.context.map_or(String::new(), |c| format!("{c:.0}%"))
    }

    fn free(&self) -> String {
        if self.size == 0 || self.context.is_none() { String::new() } else { format!(" · {} free", tokens(self.size - self.used_tokens())) }
    }
}

fn load() -> HashMap<String, Limits> {
    std::fs::read_to_string(crate::config::data_dir().join("limits.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

// ---------------- the panel ----------------

pub struct Panel {
    pub open: bool,
    /// Its place when nothing moves.
    pub rect: Rect,
    /// It grows or shrinks since then, from this height and from this much open.
    glide: Option<(Instant, f32, f32)>,
    scroll: f32,
    max_scroll: f32,
    /// Account id -> its limits, and as they are on disk.
    known: HashMap<String, Limits>,
    saved: HashMap<String, Limits>,
    /// Bytes a second, down and up.
    pub net: Option<(u64, u64)>,
    /// The last commit of each project seen: its folder, short id and time.
    commits: Vec<(String, String, i64)>,
    /// What it shows, as words: drawn again only when this changes.
    shown: String,
    /// How often a chat told its status (for tests).
    told: u64,
    /// Account id -> the last question without a chat (usage.rs).
    pub asked: HashMap<String, Asked>,
    /// A Claude without a window is being asked now.
    pub asking: bool,
    /// The list was just opened: ask sooner.
    pub soon: bool,
    /// Since when this window runs.
    pub since: Instant,
}

impl Default for Panel {
    fn default() -> Self {
        let known = load();
        Panel { open: false, rect: Rect::default(), glide: None, scroll: 0.0, max_scroll: 0.0, saved: known.clone(), known, net: None, commits: Vec::new(), shown: String::new(), told: 0, asked: HashMap::new(), asking: false, soon: false, since: Instant::now() }
    }
}

impl Panel {
    /// When an account's numbers were surely right the last time. 0: never.
    pub fn seen(&self, account: &str) -> i64 {
        self.known.get(account).map_or(0, |l| l.seen)
    }

    /// Numbers straight from the server.
    pub fn sure(&mut self, account: &str, five: Option<Window>, week: Option<Window>) {
        let l = self.known.entry(account.into()).or_default();
        *l = Limits { five: newer(l.five, five, true), week: newer(l.week, week, true), seen: now() };
    }

    /// The last question for an account, when no chat had newer numbers since then.
    fn last_word(&self, account: &str) -> Option<&Asked> {
        self.asked.get(account).filter(|a| a.at >= self.seen(account))
    }

    /// The line under an account's name, and its colour when it is bad news.
    fn says(&self, account: &str, now: i64) -> (String, Option<Rgb>) {
        if self.last_word(account).is_some_and(|a| a.no_plan) {
            return ("not signed in?".into(), None);
        }
        self.known.get(account).map_or(("no numbers yet".into(), None), |l| l.says(now))
    }

    /// 0 to 1 while it moves, None at rest.
    fn going(&self) -> Option<f32> {
        self.glide.map(|(t, ..)| 1.0 - (1.0 - (t.elapsed().as_secs_f32() * 1000.0 / GLIDE_MS).min(1.0)).powi(3)).filter(|p| *p < 1.0)
    }

    pub fn moving(&self) -> bool {
        self.going().is_some()
    }

    fn between(&self, from: impl Fn(&(Instant, f32, f32)) -> f32, to: f32) -> f32 {
        match (self.going(), &self.glide) {
            (Some(p), Some(g)) => from(g) + (to - from(g)) * p,
            _ => to,
        }
    }

    /// How open it is drawn now.
    fn openness(&self) -> f32 {
        self.between(|g| g.2, if self.open { 1.0 } else { 0.0 })
    }

    /// Where its top is drawn now.
    pub fn top(&self) -> f32 {
        self.rect.bottom() - self.between(|g| g.1, self.rect.h)
    }
}

impl App {
    /// The command for a pane, so that a Claude in it tells Grace its status, and has Vim keys
    /// when they are on.
    pub fn with_status(&self, cmd: &str) -> String {
        let (status, vim) = (self.cfg.status_in_grace, self.cfg.vim.then(|| self.ui.vim.map.typing_ends()));
        if !(status || vim.is_some()) || !crate::config::Config::is_claude_command(cmd) {
            return cmd.into();
        }
        match settings_file(status, vim) {
            Some(f) => add_settings(cmd, &f.to_string_lossy()),
            None => cmd.into(),
        }
    }

    /// `grace --status` has something to say.
    pub fn on_status(&mut self, j: &Value) {
        let Some(data) = j.get("data") else { return };
        self.limits.told += 1;
        let new = ChatStatus::read(data);
        let pane = j.get("pane").and_then(|p| p.as_u64()).filter(|id| self.panes.contains_key(id));
        let old = pane.and_then(|id| self.panes[&id].status.clone()).filter(|o| o.session == new.session);
        let fresh = new.api_ms > old.as_ref().map_or(0, |o| o.api_ms);

        let account = crate::accounts::id_of(Path::new(j.get("dir").and_then(|d| d.as_str()).unwrap_or_default()));
        let window = |name: &str| Window::read(data.pointer(&format!("/rate_limits/{name}")));
        let (five, week) = (window("five_hour"), window("seven_day"));
        if let Some(i) = self.account_ix(&account).filter(|_| five.is_some() || week.is_some()) {
            let l = self.limits.known.entry(self.accounts[i].dir.clone()).or_default();
            l.five = newer(l.five, five, fresh);
            l.week = newer(l.week, week, fresh);
            if fresh || l.seen == 0 {
                l.seen = now();
            }
            self.save_limits();
        }
        if let Some(id) = pane {
            let words = |s: Option<&ChatStatus>| s.map(|s| (s.model.clone(), s.effort.clone(), s.percent(), s.free()));
            let changed = words(self.panes[&id].status.as_ref()) != words(Some(&new));
            self.panes.get_mut(&id).unwrap().status = Some(new);
            if changed {
                self.relayout();
                self.invalidate();
            }
        }
        if self.limits_changed() {
            self.invalidate();
        }
    }

    /// Written when a number changed, or when the last look on disk is five minutes older.
    pub fn save_limits(&mut self) {
        let p = &mut self.limits;
        let same = p.known.len() == p.saved.len()
            && p.known.iter().all(|(k, l)| p.saved.get(k).is_some_and(|s| s.five == l.five && s.week == l.week && l.seen - s.seen < 300));
        if !same && crate::saver::only_one() {
            crate::accounts::write_json("limits.json", &p.known);
            p.saved = p.known.clone();
        }
    }

    /// The account of the chat you look at, else the one a new chat here would use.
    fn open_account(&self) -> String {
        let Some(t) = self.tabs.get(self.active) else { return String::new() };
        self.tab_account_id(self.active).unwrap_or_else(|| self.project_account(&t.group))
    }

    /// How much of pace, network and commit is on screen (see `info_pieces`).
    fn info_shown(&self) -> u8 {
        if self.cfg.status_in_grace { self.ui.tools.iter().map(|t| t.more.max(1)).max().unwrap_or(0) } else { 0 }
    }

    /// Is the last commit on screen? Then the thread that reads branches looks for it too.
    pub fn commit_wanted(&self) -> Option<String> {
        self.tabs.get(self.active).map(|t| t.group.clone()).filter(|g| self.info_shown() > 0 && !g.is_empty())
    }

    /// Once a second. Returns true when something it shows is different now.
    pub fn limits_tick(&mut self, net: Option<(u64, u64)>) -> bool {
        let hidden = unsafe { windows::Win32::UI::WindowsAndMessaging::IsIconic(self.hwnd) }.as_bool();
        NET_ON.store(self.info_shown() > 0 && !hidden, Ordering::Relaxed);
        self.limits.net = net;
        self.usage_tick(hidden);
        self.limits_changed()
    }

    /// Do the panel and the bar show something else than the last time this was asked?
    pub fn limits_changed(&mut self) -> bool {
        let rows = if self.cfg.status_in_grace && self.side_w() > 0.0 { self.limits_words() } else { Value::Null };
        let info: Vec<String> = self.info_pieces(self.info_shown()).into_iter().flatten().map(|p| p.0).collect();
        let shows = format!("{rows}{info:?}");
        let new = shows != self.limits.shown;
        self.limits.shown = shows;
        new
    }

    /// The last commit of a project, from the thread that reads branches.
    pub fn on_commit(&mut self, new: (String, String, i64)) {
        let list = &mut self.limits.commits;
        match list.iter_mut().find(|c| crate::projects::same(&c.0, &new.0)) {
            Some(c) => *c = new,
            None => list.push(new),
        }
    }

    /// Does the 5-hour limit last? In words, and their colour.
    fn pace_words(&self, now: i64, long: bool) -> (String, Option<Rgb>) {
        let five = self.limits.known.get(&self.open_account()).and_then(|l| l.five);
        match five.and_then(|w| pace(&w, now)) {
            None => ("–".into(), None),
            Some(Pace::TooEarly) => ("too early to tell".into(), None),
            Some(Pace::Fine(p)) if long => (format!("on track · ~{p:.0}% at reset"), Some(tone(p.min(84.0)).1)),
            Some(Pace::Fine(p)) => (format!("~{p:.0}%"), Some(tone(p.min(84.0)).1)),
            Some(Pace::Full(s)) => (format!("full in {}", span(s)), Some(HIGH.1)),
        }
    }

    /// The last commit of the project you look at.
    fn open_commit(&self) -> Option<&(String, String, i64)> {
        let root = &self.tabs.get(self.active)?.group;
        self.limits.commits.iter().find(|c| crate::projects::same(&c.0, root))
    }

    /// Pace, network and last commit in full, for the tip and for tests.
    fn extras(&self) -> [(&'static str, String); 3] {
        let now = now();
        let net = self.limits.net.map_or("–".into(), |(d, u)| format!("↓ {}   ↑ {}", speed(d), speed(u)));
        let commit = self.open_commit().map_or("–".into(), |(_, id, at)| format!("{id} · {}", ago(now - at)));
        [("Pace", self.pace_words(now, true).0), ("Network", net), ("Last commit", commit)]
    }

    /// What the panel says, for tests and to see whether it must be drawn again.
    fn limits_words(&self) -> Value {
        let now = now();
        let rows: Vec<Value> = self
            .accounts
            .iter()
            .map(|a| match self.limits.known.get(&a.dir) {
                Some(l) => json!({"account": a.name, "five": l.five_now(now).round(), "week": l.week_now(now).round(), "line": self.limits.says(&a.dir, now).0}),
                None => json!({"account": a.name, "line": self.limits.says(&a.dir, now).0}),
            })
            .collect();
        json!({"rows": rows})
    }

    /// The pipe's "limits" (tests): what is on screen and where.
    pub fn limits_state(&self) -> Value {
        let r4 = |r: Rect| json!([r.x, r.y, r.w, r.h]);
        let mut out = self.limits_words();
        out["ok"] = true.into();
        out["open"] = self.limits.open.into();
        out["moving"] = self.limits.moving().into();
        out["rect"] = r4(self.limits.rect);
        out["scroll"] = json!([self.limits.scroll, self.limits.max_scroll]);
        out["rings"] = (0..self.accounts.len()).map(|i| r4(self.ring_rect(i, self.limits.openness()))).collect();
        let id = self.tabs.get(self.active).map_or(0, |t| t.focus);
        let tool = self.ui.tools.iter().find(|t| t.id == id);
        out["pane"] = id.into();
        out["told"] = self.limits.told.into();
        out["asked"] = self.accounts.iter().map(|a| self.limits.asked.get(&a.dir).map_or(Value::Null, |a| json!([a.at, a.fails, a.no_plan]))).collect();
        out["asking"] = self.limits.asking.into();
        out["tips"] = (0..self.accounts.len()).map(|i| json!(self.account_tip(i))).collect();
        out["extras"] = self.extras().map(|(k, v)| json!([k, v])).to_vec().into();
        out["info"] = json!({"rect": tool.map(|t| r4(t.info)), "more": tool.map(|t| t.more), "says": self.info_pieces(tool.map_or(0, |t| t.more)).iter().map(|p| p.iter().map(|w| w.0.as_str()).collect::<String>()).collect::<Vec<_>>()});
        out["chat"] = self.panes.get(&id).and_then(|p| p.status.as_ref()).map_or(Value::Null, |s| {
            json!({"model": s.model, "effort": s.effort, "context": s.percent(), "free": s.free(), "rect": tool.map(|t| r4(t.status)), "form": tool.map(|t| t.form), "tip": self.context_tip(s)})
        });
        out
    }

    // ---------------- layout and mouse ----------------

    /// Gives the panel its place above `end`, `w` wide, and returns where the list ends.
    pub fn layout_limits(&mut self, end: f32, top: f32, x: f32, w: f32) -> f32 {
        if !self.cfg.status_in_grace {
            self.limits.rect = Rect::default();
            return end;
        }
        // The projects keep a third of the panel.
        let most = ((end - top) * 0.66).round();
        let full = self.s(HEAD_H + 8.0) + self.accounts.len() as f32 * self.s(ROW_H);
        let h = if self.limits.open { full.min(most) } else { self.s(CLOSED_H) }.min((end - top).max(0.0));
        self.limits.max_scroll = if self.limits.open { (full - h).max(0.0) } else { 0.0 };
        self.limits.scroll = self.limits.scroll.clamp(0.0, self.limits.max_scroll);
        self.limits.rect = Rect::new(x, end - h, w, h);
        end - h
    }

    pub fn toggle_limits(&mut self) {
        let p = &mut self.limits;
        p.glide = Some((Instant::now(), p.rect.bottom() - p.top(), p.openness()));
        p.open = !p.open;
        p.soon = p.open;
        p.scroll = 0.0;
        self.layout_side();
        self.invalidate();
    }

    /// How many rings fit in the closed line, and the room for each.
    fn rings_fit(&self) -> (usize, f32) {
        let n = self.accounts.len();
        let room = self.limits.rect.w - self.s(PAD + 34.0);
        let (ring, gap, tight) = (self.s(RING.0), self.s(13.0), self.s(6.0));
        if n as f32 * (ring + gap) - gap <= room {
            return (n, ring + gap);
        }
        let fit = (((room + tight) / (ring + tight)).floor() as usize).clamp(1, n);
        (fit, if fit > 1 { ((room - ring) / (fit - 1) as f32).min(ring + gap) } else { ring })
    }

    /// The place of account `i`'s ring: in the line (`b` = 0), in the list (1), or on its way.
    fn ring_rect(&self, i: usize, b: f32) -> Rect {
        let (x, top) = (self.limits.rect.x + self.s(PAD), self.limits.top());
        let (small, big) = (self.s(RING.0), self.s(RING.1));
        let (_, step) = self.rings_fit();
        let mix = |a: f32, c: f32| a + (c - a) * b;
        let size = mix(small, big);
        let cy = mix(self.s(CLOSED_H) / 2.0, self.s(HEAD_H) + (i as f32 + 0.5) * self.s(ROW_H) - self.limits.scroll);
        Rect::new(mix(x + i as f32 * step, x), top + cy - size / 2.0, size, size)
    }

    /// The account under the mouse.
    fn limits_row(&self, x: f32, y: f32) -> Option<usize> {
        let p = &self.limits;
        if !p.rect.contains(x, y) || p.moving() || p.open && y < p.rect.y + self.s(HEAD_H) {
            return None;
        }
        let (fit, _) = self.rings_fit();
        (0..self.accounts.len()).find(|&i| {
            let r = self.ring_rect(i, p.openness());
            if p.open { (y - r.cy()).abs() < self.s(ROW_H) / 2.0 } else { i < fit && r.contains(x, y) }
        })
    }

    pub fn limits_hover_key(&self, x: f32, y: f32) -> u64 {
        if self.limits.rect.contains(x, y) { KEY | self.limits_row(x, y).map_or(0, |i| i as u64 + 1) } else { 0 }
    }

    /// A press in the panel: its line, or its header, opens and closes it.
    pub fn limits_mouse_down(&mut self, x: f32, y: f32, button: u8) -> bool {
        let r = self.limits.rect;
        if !r.contains(x, y) {
            return false;
        }
        if button == 0 && y < r.y + self.s(if self.limits.open { HEAD_H } else { CLOSED_H }) {
            self.toggle_limits();
        }
        true
    }

    /// The wheel over the panel, when it has more than it can show.
    pub fn limits_wheel(&mut self, delta: i16) -> bool {
        let (x, y) = self.ui.mouse;
        if self.limits.max_scroll <= 0.0 || !self.limits.rect.contains(x, y) {
            return false;
        }
        self.limits.scroll = (self.limits.scroll - delta as f32 / 120.0 * self.s(ROW_H)).clamp(0.0, self.limits.max_scroll).round();
        self.hover_fade.set(self.limits_hover_key(x, y));
        self.invalidate();
        true
    }

    // ---------------- drawing ----------------

    /// Two rings around the first letter of the account's name, on a breath of its colour.
    fn paint_rings(&self, i: usize, r: Rect, here: bool, a: f32) {
        let g = &self.gfx;
        let s = g.scale;
        let acc = &self.accounts[i];
        let (cx, cy, out, width) = (r.cx(), r.cy(), r.w / 2.0 - 2.0 * s, 2.6 * s);
        let inner = out - 4.6 * s;
        let now = now();
        let l = self.limits.known.get(&acc.dir);
        g.disc(cx, cy, inner - 1.0 * s, SKINS[acc.color % (SKINS.len() - 1)].light, if here { 0.42 } else { 0.24 } * a);
        for (r, used, k) in [(out, l.map(|l| l.five_now(now)), 1.0), (inner, l.map(|l| l.week_now(now)), 0.72)] {
            g.ring(cx, cy, r, width, WHITE, 0.11 * a);
            if let Some(used) = used.filter(|u| *u >= 0.5) {
                g.arc(cx, cy, r, width, used / 100.0, tone(used).0, k * a);
            }
        }
        let letter: String = acc.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
        g.text_kept(&letter, &g.ui_small_center, Rect::new(r.x, r.y - 0.5 * s, r.w, r.h), WHITE, if here { 1.0 } else { 0.8 } * a);
    }

    pub fn paint_limits(&self) {
        let p = &self.limits;
        if p.rect.h <= 0.0 {
            return;
        }
        let g = &self.gfx;
        let s = g.scale;
        let (b, top) = (p.openness(), p.top());
        let area = Rect::new(p.rect.x, top, p.rect.w, p.rect.bottom() - top);
        g.fill_a(Rect::new(area.x + 1.0, top, area.w - 2.0, 1.0), WHITE, 0.07);
        g.clip(area);
        let lit = |i: usize| self.hover_fade.amount(KEY | i as u64);
        let n = self.accounts.len();
        // The whole line is one button; open, only the header is.
        let f = if p.open { lit(0) } else { (0..=n).map(lit).sum::<f32>().min(1.0) };
        let head_h = at(CLOSED_H, HEAD_H, b) * s;
        if f > 0.0 {
            g.round(Rect::new(area.x + 6.0 * s, top + 4.0 * s, area.w - 12.0 * s, head_h - 8.0 * s), 10.0 * s, WHITE, 0.06 * f);
        }
        let (ax, ay, k) = (area.right() - 22.0 * s, top + head_h / 2.0, 4.0 * s);
        let turn = (b - 0.5) * k;
        g.stroke(&[(ax - k, ay - turn), (ax, ay + turn), (ax + k, ay - turn)], 1.5 * s, QUIET.mix(WHITE, f), 0.9);

        let words = ((b - 0.55) / 0.45).clamp(0.0, 1.0);
        let x = area.x + PAD * s;
        if words > 0.0 {
            g.text_kept("Limits", &g.ui_bold, Rect::new(x, top - 0.5 * s, 80.0 * s, head_h), HEAD_TEXT, words);
            let hint_x = x + g.measure("Limits", &g.ui_bold) + 9.0 * s;
            g.text_kept("outside 5 h, inside week", &g.ui_sub, Rect::new(hint_x, top - 0.5 * s, (ax - 10.0 * s - hint_x).max(0.0), head_h), QUIET, words);
        }

        let more = |yes: bool| if yes { 18.0 * s } else { 0.0 };
        let scrolls = p.max_scroll > 0.0 && b >= 1.0;
        if scrolls {
            g.begin_fade(Rect::new(area.x, top + head_h, area.w, area.h - head_h), more(p.scroll > 0.5), more(p.scroll < p.max_scroll - 0.5));
        }
        let here = self.open_account();
        let (fit, _) = self.rings_fit();
        let now = now();
        let end = area.right() - 14.0 * s;
        let week_w = g.measure("week", &g.ui_sub);
        for i in 0..n {
            let r = self.ring_rect(i, b);
            let acc = &self.accounts[i];
            let mine = crate::projects::same(&acc.dir, &here);
            let row = Rect::new(area.x + 6.0 * s, r.cy() - 23.0 * s, area.w - 12.0 * s, 46.0 * s);
            if words > 0.0 && (mine || lit(i + 1) > 0.0) {
                g.round(row, 10.0 * s, WHITE, (if mine { 0.055 } else { 0.0f32 }).max(0.04 * lit(i + 1)) * words);
            }
            self.paint_rings(i, r, mine, if i < fit { 1.0 } else { b });
            if words <= 0.0 {
                continue;
            }
            let l = self.limits.known.get(&acc.dir);
            let tx = r.right() + 12.0 * s;
            let mut right = end;
            if let Some(l) = l {
                let lx = end - week_w;
                for (dy, used, label) in [(-8.5, l.five_now(now), "5 h"), (8.5, l.week_now(now), "week")] {
                    let line = |x: f32, w: f32| Rect::new(x, r.cy() + (dy - 9.5) * s, w, 18.0 * s);
                    let t = format!("{used:.0}%");
                    let w = g.measure(&t, &g.ui_sub_bold) + 1.0;
                    g.text_kept(label, &g.ui_sub, line(lx, week_w + 2.0), QUIET, words);
                    g.text_kept(&t, &g.ui_sub_bold, line(lx - 5.0 * s - w, w + 1.0), tone(used).1, words);
                }
                right = lx - 40.0 * s;
            }
            let (says, ink) = p.says(&acc.dir, now);
            let w = (right - tx).max(10.0);
            g.text_kept(&acc.name, &g.ui_bold, Rect::new(tx, r.cy() - 18.5 * s, w, 20.0 * s), WHITE, if mine { 0.96 } else { 0.86 } * words);
            g.text_kept(&says, &g.ui_sub, Rect::new(tx, r.cy() - 1.0 * s, w, 18.0 * s), ink.unwrap_or(QUIET), words);
        }
        // With few accounts there is room for words in the closed line.
        if b < 0.5 {
            let left = self.ring_rect(fit - 1, 0.0).right() + 12.0 * s;
            if let Some(l) = self.limits.known.get(&here) {
                let t = format!("{:.0}% · {}", l.five_now(now), p.says(&here, now).0);
                if n > fit {
                    // No room for all rings: none for words either.
                } else if g.measure(&t, &g.ui_sub) < ax - 12.0 * s - left {
                    g.text_kept(&t, &g.ui_sub, Rect::new(left, top - 0.5 * s, ax - 10.0 * s - left, head_h), QUIET, 1.0 - 2.0 * b);
                }
            }
        }
        if scrolls {
            g.end_fade();
        }
        g.unclip();
    }

    // ---------------- the bar under a chat ----------------

    /// The status of the chat in pane `id`, while there is one.
    pub fn chat_status(&self, id: u64) -> Option<&ChatStatus> {
        let p = self.panes.get(&id).filter(|p| p.dormant.is_some() || p.is_claude())?;
        p.status.as_ref().filter(|s| self.cfg.status_in_grace && !s.model.is_empty())
    }

    /// How wide the status is: 1 = model, effort, context and what is free; 2 = without what is
    /// free; 3 = only the context. 9% and 88% take the same room, so the buttons next to it stay
    /// where they are.
    pub fn status_width(&self, id: u64, form: u8) -> f32 {
        let Some(c) = self.chat_status(id) else { return 0.0 };
        let g = &self.gfx;
        let mut w = self.s(16.0);
        if form < 3 {
            w += g.measure(&c.model, &g.ui_bold) + self.s(5.0) + g.measure(&c.effort, &g.ui_sub);
        }
        if c.context.is_some() {
            let used = g.measure(&c.percent(), &g.ui_bold);
            let free = if form == 1 { g.measure(&c.free(), &g.ui_sub) } else { 0.0 };
            let usual = g.measure("88%", &g.ui_bold) + if form == 1 { g.measure(" · 888k free", &g.ui_sub) } else { 0.0 };
            w += self.s(if form < 3 { 13.0 } else { 0.0 } + 21.0) + (used + free).max(usual);
        }
        w.ceil()
    }

    /// The most important thing in the bar, so it is first, bigger and brighter than the rest.
    pub fn paint_status(&self, id: u64, r: Rect, form: u8, lit: f32) {
        let Some(c) = self.chat_status(id) else { return };
        if r.w <= 0.0 {
            return;
        }
        let g = &self.gfx;
        let s = g.scale;
        if lit > 0.0 {
            g.round(r, 7.0 * s, TAB_HOVER, lit);
        }
        let mut x = r.x + 8.0 * s;
        let word = |x: f32, t: &str, fmt, c: Rgb| {
            let w = g.measure(t, fmt);
            g.text_kept(t, fmt, Rect::new(x, r.y, w + 2.0, r.h), c, 1.0);
            x + w
        };
        if form < 3 {
            x = word(x, &c.model, &g.ui_bold, HEAD_TEXT) + 5.0 * s;
            x = word(x, &c.effort, &g.ui_sub, QUIET) + 13.0 * s;
        }
        let Some(used) = c.context else { return };
        let (cx, rad) = (x + 7.5 * s, 6.2 * s);
        g.ring(cx, r.cy(), rad, 2.6 * s, WHITE, 0.14);
        if used >= 0.5 {
            g.arc(cx, r.cy(), rad, 2.6 * s, used / 100.0, tone(used).0, 1.0);
        }
        x = word(x + 21.0 * s, &c.percent(), &g.ui_bold, if used >= 60.0 { tone(used).1 } else { HEAD_TEXT });
        if form == 1 {
            word(x, &c.free(), &g.ui_sub, QUIET);
        }
    }

    /// Pace, network and last commit for the right end of the bar, as pieces of words with
    /// their colour and room. (An empty word is the place of an icon.) `more`: 4 = all, 3 = shorter, 2 = without the commit, 1 = only the
    /// pace, 0 = nothing.
    fn info_pieces(&self, more: u8) -> Vec<Vec<(String, Rgb, f32)>> {
        if !self.cfg.status_in_grace || more == 0 {
            return Vec::new();
        }
        let g = &self.gfx;
        let part = |t: String, c: Rgb| {
            let w = g.measure(&t, &g.ui_small);
            (t, c, w)
        };
        let now = now();
        let (pace, ink) = self.pace_words(now, more == 4);
        let icon = |c: Rgb| (String::new(), c, self.s(ICON_W));
        let ink = ink.unwrap_or(TEXT_DIM);
        let mut out = vec![vec![icon(ink), part(pace, ink)]];
        if more >= 2 {
            // Always the same room, or everything here would move with every new number.
            let room = g.measure("↓ 88.8 MB/s", &g.ui_small) + self.s(6.0);
            let (down, up) = self.limits.net.map_or(("–".into(), "–".into()), |(d, u)| (speed(d), speed(u)));
            out.push(vec![(format!("↓ {down}"), TEXT_DIM, room), (format!("↑ {up}"), TEXT_DIM, room)]);
        }
        if let Some((_, id, at)) = self.open_commit().filter(|_| more >= 3) {
            let t = if more == 4 { format!("{id} · {}", ago(now - at)) } else { id.clone() };
            out.push(vec![icon(TEXT_DIM), part(t, TEXT_DIM)]);
        }
        out
    }

    pub fn info_width(&self, more: u8) -> f32 {
        let all = self.info_pieces(more);
        let gaps = self.s(INFO_GAP) * all.len().saturating_sub(1) as f32;
        (all.iter().flatten().map(|p| p.2).sum::<f32>() + gaps).ceil()
    }

    /// How much of it, from the right, is the last commit: a click there opens Git.
    pub fn commit_width(&self, more: u8) -> f32 {
        if more < 3 || self.open_commit().is_none() {
            return 0.0;
        }
        self.info_pieces(more).last().map_or(0.0, |p| p.iter().map(|x| x.2).sum::<f32>() + self.s(6.0))
    }

    pub fn paint_info(&self, r: Rect, more: u8) {
        let g = &self.gfx;
        let mut x = r.x;
        for (i, piece) in self.info_pieces(more).into_iter().enumerate() {
            for (t, c, w) in piece {
                let at = Rect::new(x, r.y, self.s(13.0), r.h);
                match (t.is_empty(), i) {
                    (true, 0) => g.icon(I_GAUGE, at, c),
                    (true, _) => g.icon_commit(at, c),
                    _ => g.text_kept(&t, &g.ui_small, Rect::new(x, r.y, w + 2.0, r.h), c, 1.0),
                }
                x += w;
            }
            x += self.s(INFO_GAP);
        }
    }

    fn context_tip(&self, c: &ChatStatus) -> Vec<String> {
        let mut out = vec![format!("{} {}{}", c.model, c.effort, if c.thinking { ", thinking on" } else { "" })];
        if c.context.is_some() && c.size > 0 {
            out.push(format!("Context: {} of {} used{}", tokens(c.used_tokens()), tokens(c.size), c.free().replace(" ·", ",")));
        }
        if let Some((hit, until)) = c.cache {
            out.push(match until.map(|t| t - now()).filter(|left| *left > 0) {
                Some(left) => format!("Cache: {hit:.0}% hit, warm for {}", span(left)),
                None => format!("Cache: {hit:.0}% hit, cold now (the next message costs more)"),
            });
        }
        out
    }

    /// An account's limits in words, how old they are and when newer ones come.
    fn account_tip(&self, i: usize) -> Vec<String> {
        let (now, every, id) = (now(), self.usage_every(), &self.accounts[i].dir);
        let mut lines = vec![self.accounts[i].name.clone()];
        let (l, asked) = (self.limits.known.get(id), self.limits.asked.get(id));
        if let Some(l) = l {
            for (name, w) in [("5 hours", l.five), ("Week", l.week)] {
                let Some(w) = w else { continue };
                let reset = if w.resets > now { format!("resets in {}", span(w.resets - now)) } else { "not started".into() };
                lines.push(format!("{name}: {:.0}% used, {reset}", w.used_at(now)));
            }
            lines.push(format!("Updated {}", ago(now - l.seen)));
        }
        let again = || format!("Grace asks again in {}", span(crate::usage::next(self.limits.seen(id), asked, every, false) - now));
        match self.limits.last_word(id) {
            _ if every == 0 => lines.push(if l.is_some() { "Newer numbers come with a chat" } else { "Send one message with this account to see its limits" }.into()),
            Some(a) if a.no_plan => lines.push("Claude has no limits for this account. To sign in, type /login in a chat of it".into()),
            Some(a) if a.fails > 0 => lines.push(format!("No answer the last time. {}", again())),
            None if l.is_none() => lines.push("Grace asks for its limits now".into()),
            _ => lines.push(again()),
        }
        lines
    }

    /// What the mouse is on, in more words: an account's ring, or the status of a chat.
    pub fn paint_limits_tip(&self) {
        let (mx, my) = self.ui.mouse;
        if self.share_card_open() || self.menu_open() || self.side_covered() || !matches!(self.ui.drag, Drag::None) {
            return;
        }
        let (lines, at) = if let Some(i) = self.limits_row(mx, my) {
            (self.account_tip(i), self.ring_rect(i, self.limits.openness()))
        } else if let Some(t) = self.toolbar_at(mx, my).filter(|t| t.status.contains(mx, my) || t.info.contains(mx, my)) {
            let words = self.extras().map(|(k, v)| format!("{k}: {v}"));
            match self.chat_status(t.id).filter(|_| t.status.contains(mx, my)) {
                // What has no room in the bar is said here.
                Some(c) if t.more < 4 => ([self.context_tip(c), words.to_vec()].concat(), t.status),
                Some(c) => (self.context_tip(c), t.status),
                None => {
                    let id = self.open_account();
                    let name = self.accounts.iter().find(|a| crate::projects::same(&a.dir, &id)).map_or("This account".into(), |a| a.name.clone());
                    ([vec![name], words.to_vec()].concat(), t.info)
                }
            }
        } else {
            return;
        };
        let g = &self.gfx;
        let s = g.scale;
        let (cw, _) = self.client();
        let w = (lines.iter().map(|l| g.measure(l, &g.ui)).fold(0.0, f32::max) + 24.0 * s).min((cw - 12.0).max(0.0)).round();
        let h = (lines.len() as f32 * 20.0 + 14.0) * s;
        // Beside the open list, so that it covers no other account. Else above.
        let beside = self.limits.open && self.limits.rect.contains(mx, my);
        let (x, y) = if beside { (self.side_w() + 2.0 * s, at.cy() - h / 2.0) } else { (at.cx() - w / 2.0, at.y - h - 10.0 * s) };
        let r = Rect::new(x.min(cw - w - 6.0 * s).max(6.0 * s).round(), y.min(self.client().1 - h - 6.0 * s).round(), w, h);
        g.float(r, 8.0 * s, CARD, BORDER);
        for (k, l) in lines.iter().enumerate() {
            let fmt = if k == 0 { &g.ui_bold } else { &g.ui };
            g.text(l, fmt, Rect::new(r.x + 12.0 * s, r.y + (7.0 + k as f32 * 20.0) * s, w - 20.0 * s, 20.0 * s), TEXT);
        }
    }
}

fn at(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: i64 = 1_800_000_000;

    fn w(used: f32, resets: i64) -> Window {
        Window { used, resets }
    }

    #[test]
    fn the_settings_file_goes_right_after_the_program() {
        assert_eq!(add_settings("claude", "C:\\a b\\s.json"), "claude --settings \"C:\\a b\\s.json\"");
        assert_eq!(add_settings("claude --x --resume 1", "f"), "claude --settings \"f\" --x --resume 1");
        assert_eq!(add_settings("\"C:\\my apps\\claude.exe\" --x", "f"), "\"C:\\my apps\\claude.exe\" --settings \"f\" --x");
        // Your own settings file wins.
        assert_eq!(add_settings("claude --settings mine.json", "f"), "claude --settings mine.json");
    }

    #[test]
    fn an_old_chat_does_not_bring_old_numbers_back() {
        let old = Some(w(40.0, T));
        assert_eq!(newer(old, Some(w(12.0, T)), false), old);
        assert_eq!(newer(old, Some(w(55.0, T - 3)), false), Some(w(55.0, T - 3)));
        assert_eq!(newer(old, Some(w(90.0, T - 9000)), false), old, "a window that is over");
        assert_eq!(newer(old, Some(w(2.0, T + 18_000)), false), Some(w(2.0, T + 18_000)), "the next window");
        // Straight from the server: also when it is less (limits were given back).
        assert_eq!(newer(old, Some(w(0.0, T)), true), Some(w(0.0, T)));
        assert_eq!(newer(old, None, true), old);
        assert_eq!(newer(None, old, false), old);
    }

    #[test]
    fn pace_says_whether_it_lasts() {
        let half = T + FIVE_HOURS / 2;
        assert_eq!(pace(&w(20.0, half), T), Some(Pace::Fine(40.0)));
        assert_eq!(pace(&w(80.0, half), T), Some(Pace::Full(2250)));
        assert_eq!(pace(&w(5.0, T + FIVE_HOURS - 60), T), Some(Pace::TooEarly));
        assert_eq!(pace(&w(5.0, T), T), None);
    }

    #[test]
    fn an_account_says_what_matters() {
        let l = |five, week, seen| Limits { five: Some(five), week: Some(week), seen }.says(T).0;
        assert_eq!(l(w(21.0, T + 6180), w(37.0, T + 90_000), T), "resets in 1h 43m");
        assert_eq!(l(w(80.0, T + 9000), w(37.0, T + 90_000), T), "full in 38m");
        assert_eq!(l(w(100.0, T + 3120), w(37.0, T + 90_000), T), "full for 52m");
        assert_eq!(l(w(100.0, T + 3120), w(100.0, T + 183_600), T), "full for 2d 3h", "the week counts too");
        assert_eq!(l(w(80.0, T - 5), w(37.0, T + 90_000), T - 60), "ready");
        assert_eq!(l(w(80.0, T - 5), w(37.0, T + 90_000), T - 3 * 3600), "seen 3h ago");
        assert_eq!(w(80.0, T).used_at(T), 0.0);
    }

    #[test]
    fn reads_what_claude_sends() {
        let c = ChatStatus::read(&json!({"session_id": "a", "model": {"display_name": "Opus 5.6 (1M context)"}, "effort": {"level": "xhigh"}, "thinking": {"enabled": true},
            "context_window": {"used_percentage": 10, "context_window_size": 1_000_000}, "cost": {"total_api_duration_ms": 5}}));
        assert_eq!((c.model.as_str(), c.effort.as_str(), c.percent().as_str(), c.free().as_str(), c.api_ms), ("Opus 5.6", "xhigh", "10%", " · 900k free", 5));
        // Before the first answer there is no number.
        let c = ChatStatus::read(&json!({"model": {"display_name": "Haiku 5.5"}, "context_window": {"used_percentage": null, "context_window_size": 200_000}}));
        assert_eq!((c.context, c.percent().as_str(), c.free().as_str(), c.effort.as_str()), (None, "", "", ""));
        assert_eq!(Window::read(Some(&json!({"used_percentage": 23.5, "resets_at": 1_798_059_000}))), Some(w(23.5, 1_798_059_000)));
        assert_eq!(Window::read(Some(&json!({"used_percentage": null}))), None);
    }

    #[test]
    fn short_words() {
        assert_eq!([span(20), span(3120), span(6180), span(183_600)], ["1m", "52m", "1h 43m", "2d 3h"]);
        assert_eq!([speed(0), speed(982_016), speed(5_242_880)], ["0 KB/s", "959 KB/s", "5.0 MB/s"]);
        assert_eq!([tokens(950), tokens(99_600), tokens(1_000_000)], ["950", "100k", "1.0M"]);
        assert_eq!([ago(5), ago(720), ago(43_300)], ["just now", "12m ago", "12h ago"]);
    }

    #[test]
    fn a_plain_path_needs_no_quotes() {
        assert_eq!(plain_path(Path::new("C:\\Users\\me\\Grace\\grace.exe")), "C:/Users/me/Grace/grace.exe");
        let odd = plain_path(Path::new("C:\\no such folder\\grace.exe"));
        assert_eq!(odd, "\"C:/no such folder/grace.exe\"");
    }
}
