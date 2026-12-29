//! "Update ready": Grace looks once a day if there is a newer one, and says so with a quiet row in
//! the sidebar. Nothing pops up, and nothing is installed before you say so.
//!
//! - Grace from the Microsoft Store asks Windows' own Store service. "Update now" lets the Store
//!   download and install it. Windows closes Grace for that and starts it again. On Windows 11 24H2
//!   and newer it waits until Grace is closed (packaging/store/AppxManifest.xml).
//! - Any other grace.exe asks GitHub for the newest release, with Windows' curl. It is not signed
//!   yet, so it does not install anything by itself: the button opens the download page.
//!
//! `check_updates = false` in the settings switches all of this off.
//!
//! The test copy asks nobody. `GRACE_UPDATE` names a file with an answer as GitHub gives it, or is
//! "store:9.9.9" ("storefail:9.9.9") for a Store that is only played.

use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use windows::core::Interface;
use windows::Services::Store::{StoreContext, StorePackageUpdateState, StorePackageUpdateStatus};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Recovery::{RegisterApplicationRestart, UnregisterApplicationRestart, RESTART_NO_CRASH, RESTART_NO_HANG, RESTART_NO_REBOOT};
use windows::Win32::UI::Shell::IInitializeWithWindow;

use crate::app::{App, Drag};
use crate::gfx::Rgb;
use crate::layout::Rect;
use crate::pane::AppEvent;
use crate::theme::*;

const ASK: &str = "https://api.github.com/repos/AshishPatel11/Grace/releases/latest";
const PAGE: &str = "https://github.com/AshishPatel11/Grace/releases/latest";
const NEWS: &str = "https://github.com/AshishPatel11/Grace/releases";
const STORE_PAGE: &str = "ms-windows-store://pdp/?ProductId=9NCCGH7N733S";
/// The start of Grace has other things to do.
const FIRST: Duration = Duration::from_secs(20);
const DAY: u64 = 24 * 60 * 60;
const MINE: &str = env!("CARGO_PKG_VERSION");

const I_DOWN: &str = "\u{E896}";
const I_WARN: &str = "\u{E7BA}";
const I_NEXT: &str = "\u{E76C}";
const GLIDE_MS: f32 = 260.0;
const FADE_MS: f32 = 170.0;
/// Quiet words on a card.
const QUIET: Rgb = Rgb::hex(0x9AA1AD);
/// The hover keys (fade.rs): the row, then the buttons of the card.
const KEY: u64 = 17 << 40;

/// A newer Grace.
#[derive(Clone, Debug, PartialEq)]
pub struct New {
    pub version: String,
    /// What is new, a few short lines. The Store does not say it.
    pub lines: Vec<String>,
}

#[derive(Debug)]
pub enum UpdateEvent {
    /// The answer to "is there a newer one?". Err: nobody could be asked.
    Asked(Result<Option<New>, String>),
    /// The Store loads it: 0 to 100.
    Loads(u8),
    /// The Store is done. Grace still runs, so it comes with the next start.
    Waits,
    /// You said no in the Store's own question.
    Stopped,
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Step {
    #[default]
    Ready,
    Loads(u8),
    Waits,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Btn {
    Main,
    Later,
    News,
}

struct Card {
    rect: Rect,
    btns: Vec<(Btn, Rect)>,
    /// Picked with the keyboard.
    sel: Option<Btn>,
    since: Instant,
}

#[derive(Default)]
pub struct UpdateUi {
    pub new: Option<New>,
    step: Step,
    /// The row in the sidebar (no width: none).
    pub row: Rect,
    /// The row fades in since then.
    since: Option<Instant>,
    card: Option<Card>,
    /// When it was asked last, in this run. None: not yet.
    asked: Option<Instant>,
    /// The first tick of this run.
    born: Option<Instant>,
    asking: bool,
    /// Test copy: what would have been opened.
    did: Vec<String>,
}

/// "0.1.10" is newer than "0.1.9". What is no version is never newer.
fn newer(a: &str, than: &str) -> bool {
    let parts = |v: &str| -> Option<Vec<u32>> {
        let v: Vec<u32> = v.trim().trim_start_matches('v').split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
        (v.len() == 3).then_some(v)
    };
    matches!((parts(a), parts(than)), (Some(a), Some(b)) if a > b)
}

/// The list in the words of a release, as plain short lines.
fn lines_of(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    for l in body.lines() {
        let Some(l) = ["- ", "* ", "• "].iter().find_map(|m| l.strip_prefix(m)) else { continue };
        // "[words](link)" is only its words.
        let (mut t, mut rest) = (String::new(), l);
        while let Some((before, after)) = rest.split_once('[') {
            t.push_str(before);
            match after.split_once("](").and_then(|(w, r)| Some((w, r.split_once(')')?.1))) {
                Some((words, r)) => {
                    t.push_str(words);
                    rest = r;
                }
                None => {
                    t.push('[');
                    rest = after;
                }
            }
        }
        t.push_str(rest);
        let t: String = t.replace("**", "").chars().filter(|c| *c != '`' && !c.is_control()).collect();
        let t = t.trim();
        if !t.is_empty() {
            out.push(if t.chars().count() > 120 {
                // Not in the middle of a word.
                let cut: String = t.chars().take(119).collect();
                format!("{}…", cut.rsplit_once(' ').map_or(cut.as_str(), |c| c.0))
            } else {
                t.into()
            });
        }
        if out.len() == 4 {
            break;
        }
    }
    out
}

/// GitHub's answer about the newest release. None: it is not newer than this one.
fn read_answer(text: &str) -> Result<Option<New>, String> {
    let j: Value = serde_json::from_str(text).map_err(|_| "the answer is no JSON".to_string())?;
    let tag = j["tag_name"].as_str().ok_or("the answer names no version")?;
    if !newer(tag, MINE) {
        return Ok(None);
    }
    Ok(Some(New { version: tag.trim_start_matches('v').into(), lines: lines_of(j["body"].as_str().unwrap_or("")) }))
}

fn ask_github() -> Result<String, String> {
    let out = Command::new(crate::whisper::system_tool("curl.exe"))
        .args(["-sS", "--fail", "--proto", "=https", "--connect-timeout", "15", "--max-time", "40", "--max-filesize", "1000000", ASK])
        .creation_flags(0x0800_0000) // no window
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() { Ok(String::from_utf8_lossy(&out.stdout).into_owned()) } else { Err(format!("curl exit {:?}", out.status.code())) }
}

/// A version in the Store has a first number that is one higher (packaging/store/pack.py).
fn from_store(major: u16, minor: u16, build: u16) -> String {
    format!("{}.{minor}.{build}", major.saturating_sub(1))
}

fn ask_store() -> windows::core::Result<Option<New>> {
    let list = StoreContext::GetDefault()?.GetAppAndOptionalStorePackageUpdatesAsync()?.join()?;
    if list.Size()? == 0 {
        return Ok(None);
    }
    let v = list.GetAt(0)?.Package()?.Id()?.Version()?;
    Ok(Some(New { version: from_store(v.Major, v.Minor, v.Build), lines: Vec::new() }))
}

fn played() -> Option<String> {
    std::env::var("GRACE_UPDATE").ok().filter(|_| crate::dev())
}

/// Is the Store the one that updates this Grace?
fn by_store() -> bool {
    played().map_or_else(crate::store::inside, |p| p.starts_with("store"))
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn file() -> std::path::PathBuf {
    crate::config::data_dir().join("update.json")
}

fn look() -> Result<Option<New>, String> {
    match played() {
        Some(p) => match p.split_once(':').filter(|p| p.0.starts_with("store")) {
            Some((_, v)) => Ok(newer(v, MINE).then(|| New { version: v.into(), lines: Vec::new() })),
            None => read_answer(&std::fs::read_to_string(&p).map_err(|e| e.to_string())?),
        },
        None if crate::store::inside() => ask_store().map_err(|e| e.message()),
        None => {
            // The answer is kept: Grace that starts ten times a day still asks once.
            let old: Value = std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
            let at = old["asked"].as_u64().unwrap_or(0);
            if let Some(a) = old["answer"].as_str().filter(|_| at <= now() && now() - at < DAY - 60) {
                return read_answer(a);
            }
            let a = ask_github()?;
            // Only the two things that are used.
            let j: Value = serde_json::from_str(&a).map_err(|e| e.to_string())?;
            let kept = json!({"tag_name": j["tag_name"], "body": j["body"]}).to_string();
            let _ = std::fs::write(file(), json!({"asked": now(), "answer": kept}).to_string());
            read_answer(&kept)
        }
    }
}

fn ease(t: Instant, all: f32) -> f32 {
    if !crate::win::animations() {
        return 1.0;
    }
    1.0 - (1.0 - (t.elapsed().as_secs_f32() * 1000.0 / all).clamp(0.0, 1.0)).powi(3)
}

impl App {
    /// Once a second.
    pub fn update_tick(&mut self) {
        let u = &mut self.ui.update;
        if !self.cfg.check_updates {
            if u.new.is_some() && matches!(u.step, Step::Ready | Step::Failed) {
                (u.new, u.card) = (None, None);
                self.relayout();
                self.invalidate();
            }
            return;
        }
        // The test copy never asks for real.
        let first = if played().is_some() { Duration::from_millis(200) } else { FIRST };
        let due = match u.asked {
            None => u.born.get_or_insert_with(Instant::now).elapsed() >= first,
            Some(t) => t.elapsed().as_secs() >= DAY,
        };
        if !due || u.asking || (crate::dev() && played().is_none()) || matches!(u.step, Step::Loads(_) | Step::Waits) {
            return;
        }
        (u.asked, u.asking) = (Some(Instant::now()), true);
        let tx = self.tx.clone();
        let made = std::thread::Builder::new().name("update".into()).stack_size(512 * 1024).spawn(move || {
            let _ = tx.send(AppEvent::Update(UpdateEvent::Asked(look())));
            crate::pane::wake();
        });
        self.ui.update.asking = made.is_ok();
    }

    /// True: draw again.
    pub fn on_update(&mut self, ev: UpdateEvent) -> bool {
        let u = &mut self.ui.update;
        match ev {
            UpdateEvent::Asked(Ok(new)) => {
                u.asking = false;
                if u.new == new || matches!(u.step, Step::Loads(_) | Step::Waits) {
                    return false;
                }
                u.since = new.is_some().then(Instant::now);
                (u.new, u.step) = (new, Step::Ready);
                if u.new.is_none() {
                    u.card = None;
                }
            }
            UpdateEvent::Asked(Err(e)) => {
                u.asking = false;
                crate::log(&format!("update: could not look: {e}"));
                return false; // no internet: tomorrow, or at the next start
            }
            UpdateEvent::Loads(p) => u.step = Step::Loads(p),
            UpdateEvent::Waits => u.step = Step::Waits,
            UpdateEvent::Stopped => u.step = Step::Ready,
            UpdateEvent::Failed => u.step = Step::Failed,
        }
        if matches!(u.step, Step::Ready | Step::Failed | Step::Waits) && by_store() && !crate::dev() {
            // A crash or a normal end must not start Grace again.
            unsafe {
                let _ = UnregisterApplicationRestart();
            }
        }
        self.relayout();
        true
    }

    /// The Store downloads and installs it. It shows a question of its own first.
    fn update_install(&mut self) {
        self.ui.update.step = Step::Loads(0);
        let tx = self.tx.clone();
        let say = move |e: UpdateEvent| {
            let _ = tx.send(AppEvent::Update(e));
            crate::pane::wake();
        };
        if let Some(p) = played() {
            let made = std::thread::Builder::new().spawn(move || {
                for n in [30, 80] {
                    std::thread::sleep(Duration::from_millis(400));
                    say(UpdateEvent::Loads(n));
                }
                std::thread::sleep(Duration::from_millis(400));
                say(if p.starts_with("storefail") { UpdateEvent::Failed } else { UpdateEvent::Waits });
            });
            if made.is_err() {
                self.ui.update.step = Step::Failed;
            }
            return;
        }
        // Windows closes Grace to put the new one in. This line lets it start Grace again after that.
        unsafe {
            let _ = RegisterApplicationRestart(None, RESTART_NO_CRASH | RESTART_NO_HANG | RESTART_NO_REBOOT);
        }
        self.save_now();
        let hwnd = self.hwnd.0 as isize;
        let made = std::thread::Builder::new().name("update".into()).stack_size(512 * 1024).spawn(move || {
            let done = store_install(HWND(hwnd as *mut _), &say);
            say(match done {
                Ok(StorePackageUpdateState::Completed) => UpdateEvent::Waits,
                Ok(StorePackageUpdateState::Canceled) => UpdateEvent::Stopped,
                Ok(s) => {
                    crate::log(&format!("update: the Store stopped with state {}", s.0));
                    UpdateEvent::Failed
                }
                Err(e) => {
                    crate::log(&format!("update: {e}"));
                    UpdateEvent::Failed
                }
            });
        });
        if made.is_err() {
            self.ui.update.step = Step::Failed;
        }
    }

    /// For the menu: "Update to Grace 0.1.3…".
    pub fn update_words(&self) -> Option<String> {
        Some(format!("Update to Grace {}…", self.ui.update.new.as_ref()?.version))
    }

    pub fn update_card_open(&self) -> bool {
        self.ui.update.card.is_some()
    }

    pub fn update_open(&mut self) {
        if self.ui.update.new.is_none() {
            return;
        }
        self.share_close();
        self.hover_fade.set(0);
        self.toast = None;
        self.ui.update.card = Some(Card { rect: Rect::default(), btns: Vec::new(), sel: None, since: Instant::now() });
        self.invalidate();
    }

    pub fn update_close(&mut self) {
        if self.ui.update.card.take().is_some() {
            self.hover_fade.set(0);
            self.invalidate();
        }
    }

    fn update_browse(&mut self, url: &str) {
        if crate::dev() {
            self.ui.update.did.push(url.into());
        } else {
            crate::win::shell_open(url);
        }
    }

    fn update_press(&mut self, b: Btn) {
        match (b, self.ui.update.step) {
            (Btn::Later, _) => self.update_close(),
            (Btn::News, _) => {
                self.update_close();
                self.update_browse(NEWS);
            }
            (Btn::Main, Step::Ready) if by_store() => self.update_install(),
            (Btn::Main, Step::Ready) => {
                self.update_close();
                self.update_browse(PAGE);
            }
            (Btn::Main, Step::Failed) => {
                self.update_close();
                self.update_browse(STORE_PAGE);
            }
            (Btn::Main, Step::Waits) => {
                self.update_close();
                unsafe {
                    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
                    let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, Default::default(), Default::default());
                }
            }
            (Btn::Main, Step::Loads(_)) => {}
        }
        self.invalidate();
    }

    /// Keys while the card is open. Others close it and do what they normally do.
    pub fn update_card_key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> bool {
        use crate::input::*;
        let Some(c) = &mut self.ui.update.card else { return false };
        let n = c.btns.len();
        let back = matches!(vk, VK_LEFT | VK_UP) || (vk == VK_TAB && shift);
        match vk {
            VK_TAB | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN if !ctrl && !alt => {
                if n > 0 {
                    // From left to right, as they stand there.
                    let mut l: Vec<(Btn, f32)> = c.btns.iter().map(|b| (b.0, b.1.x)).collect();
                    l.sort_by(|a, b| a.1.total_cmp(&b.1));
                    let i = match c.sel.and_then(|s| l.iter().position(|b| b.0 == s)) {
                        None if back => n - 1,
                        None => 0,
                        Some(i) => (i + if back { n - 1 } else { 1 }) % n,
                    };
                    c.sel = Some(l[i].0);
                }
            }
            VK_ESCAPE => self.update_close(),
            VK_RETURN if !ctrl && !alt => {
                // Without a picked one: the main one, if there is one.
                if let Some(b) = c.sel.or(c.btns.iter().map(|b| b.0).find(|b| *b == Btn::Main)) {
                    self.update_press(b);
                }
            }
            VK_SPACE if c.sel.is_some() => {
                let b = c.sel.unwrap();
                self.update_press(b);
            }
            // Ctrl, Shift or Alt alone.
            0x10..=0x12 => return false,
            _ => {
                self.update_close();
                return false;
            }
        }
        self.invalidate();
        true
    }

    pub fn update_card_mouse_down(&mut self, x: f32, y: f32, button: u8) -> bool {
        let Some(c) = &self.ui.update.card else { return false };
        let hit = c.btns.iter().find(|b| b.1.contains(x, y)).map(|b| b.0);
        if !c.rect.contains(x, y) {
            self.update_close();
        } else if let (Some(b), 0) = (hit, button) {
            self.update_press(b);
        }
        true
    }

    pub fn update_card_hover(&mut self, x: f32, y: f32) -> bool {
        let Some(c) = &self.ui.update.card else { return false };
        let key = c.btns.iter().find(|b| b.1.contains(x, y)).map_or(0, |b| KEY + 1 + b.0 as u64);
        if !self.hover_fade.on(key) {
            self.hover_fade.set(key);
            self.invalidate();
        }
        true
    }

    pub fn update_card_cursor(&self, x: f32, y: f32) -> Option<u16> {
        let c = self.ui.update.card.as_ref()?;
        Some(if c.btns.iter().any(|b| b.1.contains(x, y)) { 2 } else { 0 })
    }

    // ---------------- the row in the sidebar ----------------

    /// Places it over `end`, and returns the new end of the project list.
    pub fn layout_update(&mut self, end: f32, top: f32, x: f32, w: f32) -> f32 {
        let (h, air) = (self.s(48.0).round(), self.s(9.0).round());
        // In a very low window the projects come first. The menu still has it.
        if self.ui.update.new.is_none() || end - top < h * 4.0 {
            self.ui.update.row = Rect::default();
            return end;
        }
        self.ui.update.row = Rect::new(x, end - air - h, w, h);
        end - 2.0 * air - h
    }

    pub fn update_hover_key(&self, x: f32, y: f32) -> u64 {
        if self.ui.update.row.contains(x, y) { KEY } else { 0 }
    }

    pub fn update_mouse_down(&mut self, x: f32, y: f32, button: u8) -> bool {
        if !self.ui.update.row.contains(x, y) {
            return false;
        }
        if button == 0 {
            self.update_open();
        }
        true
    }

    /// Words of the row: the big and the small line.
    fn update_says(&self) -> (&'static str, String) {
        let u = &self.ui.update;
        let grace = format!("Grace {}", u.new.as_ref().map_or("", |n| &n.version));
        match u.step {
            Step::Ready => ("Update ready", grace),
            Step::Loads(0) => ("Updating", "Asking the Store…".into()),
            Step::Loads(p) => ("Updating", format!("{p}%")),
            Step::Waits => ("Close Grace to finish", grace),
            Step::Failed => ("The update stopped", grace),
        }
    }

    /// `name_x`, `mark_x`: where the sidebar's names and icons are.
    pub fn paint_update_row(&self, mark_x: f32, name_x: f32) {
        let u = &self.ui.update;
        if u.row.w <= 0.0 {
            return;
        }
        let g = &self.gfx;
        let s = g.scale;
        let a = u.since.map_or(1.0, |t| ease(t, GLIDE_MS));
        let r = u.row;
        if a < 1.0 {
            g.begin_layer(r, a);
        }
        let f = if u.card.is_some() { 1.0 } else { self.hover_fade.amount(KEY) };
        g.blend(r, 12.0 * s, (ACCENT, 0.16 + 0.05 * f), (ACCENT, 0.05 + 0.04 * f), 1.0);
        g.blend_edge(r, 12.0 * s, (ACCENT, 0.32), (ACCENT, 0.14), 1.0, 1.0);
        if let Step::Loads(p) = u.step {
            // A thin line fills up at the bottom.
            let line = Rect::new(r.x + 14.0 * s, r.bottom() - 6.0 * s, r.w - 28.0 * s, 2.0 * s);
            g.round(line, s, HEAD_TEXT, 0.08);
            if p > 0 {
                g.round(Rect::new(line.x, line.y, line.w * p as f32 / 100.0, line.h), s, ACCENT, 0.75);
            }
        }
        let icon = if u.step == Step::Failed { I_WARN } else { I_DOWN };
        g.text(icon, &g.icons, Rect::new(r.x + (mark_x - 9.0) * s, r.y, 18.0 * s, r.h), if u.step == Step::Failed { AMBER } else { ACCENT });
        let (big, small) = self.update_says();
        let (x, w) = (r.x + name_x * s, r.w - (name_x + 26.0) * s);
        g.text(big, &g.ui_bold, Rect::new(x, r.y + 6.0 * s, w, 19.0 * s), HEAD_TEXT);
        g.text(&small, &g.ui_sub, Rect::new(x, r.y + 24.0 * s, w, 16.0 * s), QUIET.mix(TEXT, f));
        g.text(I_NEXT, &g.icons_small, Rect::new(r.right() - 26.0 * s, r.y, 14.0 * s, r.h), QUIET.mix(HEAD_TEXT, f));
        if a < 1.0 {
            g.end_fade();
            self.update_animates();
        }
    }

    /// The sidebar is closed: a small dot on its button.
    pub fn paint_update_dot(&self, button: Rect) {
        if self.ui.update.new.is_some() && self.side_w() <= 0.0 {
            let s = self.gfx.scale;
            let a = self.ui.update.since.map_or(1.0, |t| ease(t, GLIDE_MS));
            self.gfx.disc(button.right() - 5.5 * s, button.y + 6.0 * s, 4.5 * s, BAR, a);
            self.gfx.disc(button.right() - 5.5 * s, button.y + 6.0 * s, 3.0 * s, ACCENT, 0.9 * a);
            if a < 1.0 {
                self.update_animates();
            }
        }
    }

    fn update_animates(&self) {
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), crate::app::TIMER_ANIM, 15, None);
        }
    }

    // ---------------- the card ----------------

    pub fn paint_update_card(&mut self) {
        let Some(mut c) = self.ui.update.card.take() else { return };
        let Some(new) = self.ui.update.new.clone() else { return };
        if !matches!(self.ui.drag, Drag::None) {
            return;
        }
        let step = self.ui.update.step;
        let store = by_store();
        let busy = (0..self.tabs.len()).filter(|i| self.tab_status(*i) == "busy").count();
        let g = &self.gfx;
        let s = g.scale;
        let px = |n: f32| (n * s).round();
        let (cw, ch) = self.client();
        let w = px(372.0).min(cw - px(16.0));
        let pad = px(20.0);
        let inner = w - 2.0 * pad;
        let line = px(20.0);
        let wrap = |t: &str, w: f32| crate::chrome::wrap(t, w, |l| g.measure(l, &g.ui));
        let small = |t: &str, w: f32| crate::chrome::wrap(t, w, |l| g.measure(l, &g.ui_sub));

        let list: Vec<Vec<String>> = if step == Step::Ready { new.lines.iter().map(|l| wrap(l, inner - px(18.0))).collect() } else { Vec::new() };
        let text = match step {
            Step::Ready if store => "Grace closes for the update and starts again. Your tabs come back.",
            Step::Ready => "Your browser opens the download page. Start the new grace.exe from there. Your chats go on until you close Grace.",
            Step::Loads(_) => "The Microsoft Store is loading it. You can go on working.",
            Step::Waits => "It is loaded. Windows puts it in when Grace is closed. Then start Grace again, and your tabs come back.",
            Step::Failed => "The Store could not finish it. You can update on Grace's page in the Store.",
        };
        let text = wrap(text, inner);
        let warn = if busy > 0 && store && matches!(step, Step::Ready | Step::Waits) {
            let chats = if busy == 1 { "1 chat is still working.".into() } else { format!("{busy} chats are still working.") };
            small(&format!("{chats} The update stops that work."), inner - px(48.0))
        } else {
            Vec::new()
        };
        let main = match step {
            Step::Ready if store => Some("Update now"),
            Step::Ready => Some("Download"),
            Step::Waits => Some("Close Grace"),
            Step::Failed => Some("Open the Store"),
            Step::Loads(_) => None,
        };
        let (head, button) = (px(38.0), px(32.0));
        let list_h = list.iter().map(|l| l.len() as f32 * line + px(5.0)).sum::<f32>();
        let warn_h = if warn.is_empty() { 0.0 } else { warn.len() as f32 * px(17.0) + px(20.0) + px(14.0) };
        let gap = if list.is_empty() { 0.0 } else { px(9.0) };
        let h = pad + head + px(14.0) + list_h + gap + text.len() as f32 * line + px(16.0) + warn_h + button + px(18.0);

        // Beside its row, or under the title bar when the sidebar is closed.
        let row = self.ui.update.row;
        let (up, seen) = (ease(c.since, GLIDE_MS), ease(c.since, FADE_MS));
        let (x, y) = if row.w > 0.0 { (self.side_w() + px(2.0), row.bottom() - h) } else { (px(10.0), self.bar_h() + px(6.0)) };
        let x = x.min(cw - w - px(8.0)).max(px(8.0)).round();
        let y = (y.min(ch - h - px(8.0)).max(self.bar_h() + px(4.0)) + (1.0 - up) * 8.0 * s).round();
        c.rect = Rect::new(x, y, w, h);
        c.btns.clear();
        if seen < 1.0 {
            g.begin_layer(c.rect.inset(-40.0 * s), seen);
        }
        crate::menu::surface(g, c.rect);

        let tint = if step == Step::Failed { AMBER } else { ACCENT };
        let lx = x + pad;
        let mut y = y + pad;
        let tile = Rect::new(lx, y, head, head);
        g.blend(tile, 10.0 * s, (tint, 0.20), (tint, 0.08), 1.0);
        g.text(if step == Step::Failed { I_WARN } else { I_DOWN }, &g.icons_big, tile, tint);
        let tx = tile.right() + px(13.0);
        let title = match step {
            Step::Ready => format!("Grace {} is ready", new.version),
            Step::Loads(_) => format!("Updating to {}", new.version),
            Step::Waits => "Almost done".into(),
            Step::Failed => "The update stopped".into(),
        };
        g.text(&title, &g.ui_title, Rect::new(tx, y - px(1.0), x + w - pad - tx, px(22.0)), HEAD_TEXT);
        g.text(&format!("You have {MINE}"), &g.ui_sub, Rect::new(tx, y + px(21.0), x + w - pad - tx, px(17.0)), QUIET);
        y += head + px(14.0);
        for l in &list {
            g.disc(lx + 5.0 * s, y + line / 2.0 + 0.5 * s, 2.0 * s, ACCENT, 0.75);
            for t in l {
                g.text(t, &g.ui, Rect::new(lx + px(16.0), y, inner - px(14.0), line), TEXT);
                y += line;
            }
            y += px(5.0);
        }
        y += gap;
        for t in &text {
            g.text(t, &g.ui, Rect::new(lx, y, inner + 2.0 * s, line), if list.is_empty() { TEXT } else { QUIET });
            y += line;
        }
        y += px(16.0);
        if !warn.is_empty() {
            let r = Rect::new(lx, y, inner, warn_h - px(14.0));
            g.blend(r, 9.0 * s, (AMBER, 0.12), (AMBER, 0.05), 1.0);
            g.text(I_WARN, &g.icons_small, Rect::new(lx + px(11.0), y + px(10.0), px(16.0), px(17.0)), AMBER);
            for (i, t) in warn.iter().enumerate() {
                g.text(t, &g.ui_sub, Rect::new(lx + px(36.0), y + px(10.0) + i as f32 * px(17.0), inner - px(44.0), px(17.0)), TEXT);
            }
            y += warn_h;
        }
        let lit = |b: Btn| self.hover_fade.amount(KEY + 1 + b as u64);
        let mut right = x + w - pad;
        let labels = [(Btn::Main, main), (Btn::Later, Some(if main.is_none() { "Close" } else { "Later" }))];
        for (b, label) in labels.into_iter().filter_map(|(b, l)| Some((b, l?))) {
            let bw = (g.measure(label, &g.ui).round() + px(32.0)).max(px(70.0));
            let r = Rect::new(right - bw, y, bw, button);
            right = r.x - px(8.0);
            if b == Btn::Main {
                g.blend(r, 8.0 * s, (tint, 0.20 + 0.09 * lit(b)), (tint, 0.13 + 0.09 * lit(b)), 1.0);
                g.text(label, &g.ui_center, r, tint.mix(HEAD_TEXT, 0.45 + 0.35 * lit(b)));
            } else {
                g.round(r, 8.0 * s, HEAD_TEXT, 0.05 + 0.06 * lit(b));
                g.text(label, &g.ui_center, r, TEXT.mix(HEAD_TEXT, 0.7 * lit(b)));
            }
            c.btns.push((b, r));
        }
        if list.is_empty() && step == Step::Ready {
            // The Store does not tell what is new. The page on GitHub does.
            let r = Rect::new(lx - px(8.0), y, g.measure("What's new", &g.ui).round() + px(16.0), button);
            g.round(r, 8.0 * s, HEAD_TEXT, 0.06 * lit(Btn::News));
            g.text("What's new", &g.ui_center, r, QUIET.mix(HEAD_TEXT, lit(Btn::News)));
            c.btns.push((Btn::News, r));
        }
        if let Some((_, r)) = c.sel.and_then(|b| c.btns.iter().find(|x| x.0 == b)) {
            g.outline(*r, 8.0 * s, LINK_HOVER, (1.5 * s).round().max(1.0));
        }
        crate::menu::surface_edge(g, c.rect);
        if seen < 1.0 {
            g.end_fade();
        }
        if up < 1.0 || seen < 1.0 {
            self.update_animates();
        }
        self.ui.update.card = Some(c);
    }

    /// For the tests.
    pub fn update_state(&self) -> Value {
        let u = &self.ui.update;
        let r = |r: &Rect| json!([r.x, r.y, r.w, r.h]);
        json!({"ok": true, "new": u.new.as_ref().map(|n| n.version.clone()), "lines": u.new.as_ref().map(|n| n.lines.clone()), "step": format!("{:?}", u.step),
               "row": r(&u.row), "says": self.update_says().0, "asked": u.asked.is_some() && !u.asking, "did": u.did, "mine": MINE,
               "card": u.card.as_ref().map(|c| json!({"rect": r(&c.rect), "picked": c.sel.map(|b| format!("{b:?}")),
                   "buttons": c.btns.iter().map(|(b, x)| (format!("{b:?}"), r(x))).collect::<serde_json::Map<_, _>>()}))})
    }
}

/// Runs on a thread of its own: it takes as long as the download.
fn store_install(hwnd: HWND, say: &(impl Fn(UpdateEvent) + Clone + Send + 'static)) -> windows::core::Result<StorePackageUpdateState> {
    let store = StoreContext::GetDefault()?;
    // The Store's question belongs over Grace's window.
    unsafe { store.cast::<IInitializeWithWindow>()?.Initialize(hwnd)? };
    let list = store.GetAppAndOptionalStorePackageUpdatesAsync()?.join()?;
    let op = store.RequestDownloadAndInstallStorePackageUpdatesAsync(&list)?;
    let tell = say.clone();
    op.SetProgress(&windows_future::AsyncOperationProgressHandler::new(move |_, p: windows::core::Ref<StorePackageUpdateStatus>| {
        // 0 to 0.8 is the download, the rest puts it in.
        tell(UpdateEvent::Loads((p.TotalDownloadProgress * 100.0).clamp(0.0, 100.0) as u8));
        Ok(())
    }))?;
    op.join()?.OverallState()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_higher_version_is_newer() {
        assert!(newer("v0.1.10", "0.1.9") && newer("1.0.0", "0.9.9") && newer("0.2.0", "0.1.30"));
        for v in ["0.1.3", "v0.1.2", "", "v1", "0.1", "0.1.x", "0.1.4-beta", "9.9.9.9"] {
            assert!(!newer(v, "0.1.3"), "{v}");
        }
        assert_eq!(from_store(1, 1, 3), "0.1.3");
    }

    #[test]
    fn reads_the_answer_of_github() {
        let a = |tag: &str, body: &str| read_answer(&json!({"tag_name": tag, "body": body}).to_string());
        assert_eq!(a(&format!("v{MINE}"), "- x"), Ok(None));
        let body = "# Grace\r\nWords.\r\n- **Fast:** see [the guide](https://a.b/c) and `x`\r\n* Two\r\n  - deeper\r\n- [not a link\n- Four\n- Five";
        let n = a("v99.0.1", body).unwrap().unwrap();
        assert_eq!((n.version.as_str(), &n.lines[..]), ("99.0.1", &["Fast: see the guide and x".to_string(), "Two".into(), "[not a link".into(), "Four".into()][..]));
        assert_eq!(lines_of(&format!("- {}", "é".repeat(200)))[0].chars().count(), 120);
        assert_eq!(lines_of(&format!("- {}", "word ".repeat(40)))[0], format!("{}word…", "word ".repeat(22)));
        assert!(read_answer("<html>").is_err() && read_answer("{\"message\":\"rate limit\"}").is_err());
    }
}
