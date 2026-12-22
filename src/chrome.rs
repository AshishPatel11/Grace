//! Claude in Chrome with several accounts: one Chrome profile per Claude account.
//!
//! The Claude extension keeps one sign-in per Chrome profile. A chat finds "its" Chrome by
//! account: the extension must be signed in to the same account and organization as the chat
//! (code.claude.com/docs/en/chrome). So with one profile per account, all of them can stay
//! open and nobody has to switch. Grace remembers which profile belongs to which account,
//! opens it, and explains the set-up. Signing in is up to you.
//!
//! From Chrome, Grace reads only the list of profiles (their folders and names) in the file
//! `Local State`: no e-mail addresses, cookies, history or logins.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{json, Value};

use crate::app::{App, SUB_END, SUB_START};
use crate::layout::Rect;
use crate::theme::*;

/// Menu ids from here up (to +99) are Chrome's lines in an account's menu.
pub const CHROME_BASE: u32 = 4000;
const C_NONE: u32 = CHROME_BASE;
const C_OPEN: u32 = CHROME_BASE + 1;
const C_HELP: u32 = CHROME_BASE + 2;
/// The chosen profile, when Chrome no longer has it.
const C_GONE: u32 = CHROME_BASE + 3;
const C_PROFILE: u32 = CHROME_BASE + 10;
const MAX_PROFILES: usize = 90;

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    /// Its folder ("Default", "Profile 1"): what `--profile-directory` wants.
    pub dir: String,
    /// The name Chrome shows.
    pub name: String,
}

/// Chrome's part of `Ui`.
#[derive(Default)]
pub struct ChromeUi {
    /// The profiles in the menu that is open: a pick is an index into this list.
    shown: Vec<Profile>,
    /// The "How to set this up" card, when open.
    note: Option<Note>,
}

struct Note {
    acc: usize,
    /// How many profiles Chrome has; None = Chrome is not on this PC.
    profiles: Option<usize>,
    /// Where things were drawn last (for clicks).
    card: Rect,
    ok: Rect,
    open: Rect,
}

// ---------------- what Chrome has ----------------

/// The few fields Grace looks at. Everything else in the file is skipped while reading.
#[derive(Default, Deserialize)]
#[serde(default)]
struct State {
    profile: ProfilePart,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ProfilePart {
    info_cache: HashMap<String, Entry>,
    profiles_order: Value,
}

/// `Value`, so one odd field does not make the whole file unreadable.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Entry {
    name: Value,
    gaia_given_name: Value,
    gaia_name: Value,
    is_using_default_name: Value,
    is_ephemeral: Value,
    is_omitted_from_profile_list: Value,
}

/// One line, no control characters, not too long for a menu.
fn clean(v: &Value) -> String {
    let t: String = v.as_str().unwrap_or("").chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > 40 {
        t.chars().take(39).collect::<String>() + "…"
    } else {
        t
    }
}

/// The name Chrome shows: the Google account's name, with your own name for the profile
/// behind it: "Sam (Work)". A name Chrome made up ("Person 1") is left out.
fn shown_name(dir: &str, e: &Entry) -> String {
    let own = clean(&e.name);
    let google = [&e.gaia_given_name, &e.gaia_name].into_iter().map(clean).find(|n| !n.is_empty()).unwrap_or_default();
    match (own.is_empty(), google.is_empty()) {
        (true, true) => dir.to_string(),
        (false, true) => own,
        (true, false) => google,
        _ if e.is_using_default_name == Value::Bool(true) || own.eq_ignore_ascii_case(&google) => google,
        _ => format!("{google} ({own})"),
    }
}

/// A plain folder name. It goes on Chrome's command line, so nothing that could mean more.
fn safe_dir(dir: &str) -> bool {
    !dir.is_empty() && dir != "." && dir != ".." && !dir.contains(|c: char| c.is_control() || r#"\/:*?"<>|"#.contains(c))
}

/// The profiles in the text of `Local State`, in Chrome's own order. None = not readable.
fn parse(text: &str) -> Option<Vec<Profile>> {
    let part = serde_json::from_str::<State>(text).ok()?.profile;
    let order: Vec<&str> = part.profiles_order.as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let yes = |v: &Value| *v == Value::Bool(true);
    let mut list: Vec<Profile> = part
        .info_cache
        .iter()
        .filter(|(dir, e)| safe_dir(dir) && !yes(&e.is_ephemeral) && !yes(&e.is_omitted_from_profile_list))
        .map(|(dir, e)| Profile { dir: dir.clone(), name: shown_name(dir, e) })
        .collect();
    let number = |d: &str| d.rsplit(' ').next().and_then(|n| n.parse::<u32>().ok()).unwrap_or(0);
    list.sort_by_cached_key(|p| (order.iter().position(|d| *d == p.dir).unwrap_or(usize::MAX), number(&p.dir), p.dir.clone()));
    // Two with the same name: say which is which.
    let names: Vec<String> = list.iter().map(|p| p.name.to_lowercase()).collect();
    for p in &mut list {
        if p.name != p.dir && names.iter().filter(|n| **n == p.name.to_lowercase()).count() > 1 {
            p.name = format!("{} · {}", p.name, p.dir);
        }
    }
    Some(list)
}

/// Chrome's file with the list of profiles. The test copy never looks at the real one:
/// it uses the path in GRACE_CHROME_STATE.
fn state_file() -> Option<PathBuf> {
    if crate::dev() {
        return std::env::var_os("GRACE_CHROME_STATE").map(PathBuf::from);
    }
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Google\Chrome\User Data\Local State"))
}

/// chrome.exe, as Windows knows it (App Paths: yours first, then the PC's). The test copy
/// only knows the program in GRACE_CHROME_EXE, so it can never open the real Chrome.
fn chrome_exe() -> Option<PathBuf> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    if crate::dev() {
        return std::env::var_os("GRACE_CHROME_EXE").map(PathBuf::from).filter(|p| p.is_file());
    }
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().filter_map(app_path).find(|p| p.is_file())
}

fn app_path(root: windows::Win32::System::Registry::HKEY) -> Option<PathBuf> {
    use windows::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_SZ};
    let mut buf = [0u16; 1024];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let key = windows::core::w!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\chrome.exe");
    let r = unsafe { RegGetValueW(root, key, None, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size)) };
    let len = buf.iter().position(|c| *c == 0)?;
    (r.is_ok() && len > 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len]).trim_matches('"')))
}

fn read_profiles() -> Option<Vec<Profile>> {
    parse(&std::fs::read_to_string(state_file()?).ok()?)
}

/// Is this profile still there? Asked before opening it: for a folder Chrome does not know,
/// `--profile-directory` would quietly make a new, empty profile.
fn still_there(dir: &str, list: Option<&[Profile]>, data: &Path) -> bool {
    safe_dir(dir) && data.join(dir).is_dir() && list.is_some_and(|l| l.iter().any(|p| p.dir == dir))
}

/// Open Chrome with this profile (a new window if it already runs).
fn open_chrome(exe: &Path, dir: &str) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    let mut c = Command::new(exe);
    c.arg(format!("--profile-directory={dir}")).creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // Chrome starts Claude Code's helper for the extension. It must not get one account's
    // folder from Grace.
    for (k, _) in std::env::vars_os().filter(|(k, _)| k.to_string_lossy().to_uppercase().starts_with("CLAUDE")) {
        c.env_remove(k);
    }
    c.spawn().map(|_| ())
}

// ---------------- the menu ----------------

/// The menu lines. `used`: the other account that already has this profile.
fn menu(chrome: bool, list: Option<&[Profile]>, chosen: Option<&str>, used: impl Fn(&str) -> Option<String>) -> Vec<(u32, String)> {
    let help = (C_HELP, "How to set up Chrome…".to_string());
    if !chrome {
        return vec![help];
    }
    // Windows reads "&" as "underline the next letter", and puts text after a tab on the right.
    let line = |name: &str, right: &str| {
        let name = name.replace('&', "&&");
        if right.is_empty() { name } else { format!("{name}\t{}", right.replace('&', "&&")) }
    };
    let list = list.unwrap_or_default();
    let mut items = vec![(SUB_START, "Chrome profile".to_string())];
    items.push((C_NONE, line("None", if chosen.is_none() { "✓" } else { "" })));
    items.push((0, String::new()));
    for (i, p) in list.iter().take(MAX_PROFILES).enumerate() {
        let right = if chosen == Some(p.dir.as_str()) { "✓".into() } else { used(&p.dir).map(|a| format!("used by {a}")).unwrap_or_default() };
        items.push((C_PROFILE + i as u32, line(&p.name, &right)));
    }
    if let Some(dir) = chosen.filter(|c| !list.iter().any(|p| p.dir == **c)) {
        items.push((C_GONE, line(&format!("{dir} (not found)"), "✓")));
    }
    items.push((SUB_END, String::new()));
    if chosen.is_some() {
        items.push((C_OPEN, "Open this account's Chrome".into()));
    }
    items.push(help);
    items
}

impl App {
    /// Chrome's lines for the menu of account number `acc` (an index into `App::accounts`).
    /// Like every menu: (id, label), id 0 = a dividing line, SUB_START / SUB_END = a submenu.
    pub fn chrome_menu_items(&mut self, acc: usize) -> Vec<(u32, String)> {
        let Some(chosen) = self.accounts.get(acc).map(|a| a.chrome.clone()) else { return Vec::new() };
        let list = read_profiles();
        let items = menu(chrome_exe().is_some(), list.as_deref(), chosen.as_deref(), |dir| self.chrome_used_by(acc, dir));
        self.ui.chrome.shown = list.unwrap_or_default();
        items
    }

    /// Another account that already has this Chrome profile.
    fn chrome_used_by(&self, acc: usize, dir: &str) -> Option<String> {
        self.accounts.iter().enumerate().find(|(i, a)| *i != acc && a.chrome.as_deref() == Some(dir)).map(|(_, a)| a.name.clone())
    }

    /// A pick from `chrome_menu_items`.
    pub fn chrome_menu_pick(&mut self, acc: usize, cmd: u32) {
        let Some(name) = self.accounts.get(acc).map(|a| a.name.clone()) else { return };
        match cmd {
            C_NONE => self.set_chrome(acc, None),
            C_OPEN => self.open_account_chrome(acc),
            C_HELP => {
                let profiles = chrome_exe().map(|_| read_profiles().map_or(0, |l| l.len()));
                self.ui.chrome.note = Some(Note { acc, profiles, card: Rect::default(), ok: Rect::default(), open: Rect::default() });
                self.invalidate();
            }
            C_GONE => self.show_toast("Chrome does not have this profile any more. Pick another one.".into()),
            _ => {
                let Some(p) = cmd.checked_sub(C_PROFILE).and_then(|i| self.ui.chrome.shown.get(i as usize)).cloned() else { return };
                let other = self.chrome_used_by(acc, &p.dir);
                self.set_chrome(acc, Some(p.dir));
                self.show_toast(match other {
                    // One profile = one extension = one sign-in.
                    Some(o) => format!("{o} uses this Chrome profile too. Its Claude extension can be signed in to only one account."),
                    None => format!("{name} now has the Chrome profile \"{}\".", p.name),
                });
            }
        }
    }

    fn set_chrome(&mut self, acc: usize, dir: Option<String>) {
        if self.accounts[acc].chrome != dir {
            self.accounts[acc].chrome = dir;
            crate::accounts::save(&self.accounts);
        }
        self.invalidate();
    }

    fn open_account_chrome(&mut self, acc: usize) {
        let Some(dir) = self.accounts.get(acc).and_then(|a| a.chrome.clone()) else {
            return self.show_toast("Pick a Chrome profile for this account first.".into());
        };
        let Some(exe) = chrome_exe() else {
            return self.show_toast("Google Chrome is not on this PC.".into());
        };
        let data = state_file().and_then(|f| f.parent().map(PathBuf::from)).unwrap_or_default();
        let list = read_profiles();
        if list.is_none() {
            // A folder can be left over from a deleted profile: only the list knows.
            return self.show_toast("Grace could not read Chrome's list of profiles. Start Chrome once, then try again.".into());
        }
        if !still_there(&dir, list.as_deref(), &data) {
            return self.show_toast("Chrome does not have this profile any more. Pick another one.".into());
        }
        if let Err(e) = open_chrome(&exe, &dir) {
            self.show_toast(format!("Chrome did not open: {e}"));
        }
    }

    /// Test copy only: lists Chrome's menu lines for an account and picks one.
    /// {"cmd":"chrome","account":0,"label":"Work"}; "set": "Profile 9" chooses a folder directly.
    pub fn chrome_ipc(&mut self, j: &Value) -> Value {
        let acc = j.get("account").and_then(Value::as_u64).unwrap_or(0) as usize;
        if acc >= self.accounts.len() {
            return json!({"ok": false, "error": "no such account"});
        }
        if let Some(d) = j.get("set").and_then(Value::as_str) {
            self.set_chrome(acc, Some(d.to_string()));
        }
        let items = self.chrome_menu_items(acc);
        let want = j.get("label").and_then(Value::as_str).unwrap_or("");
        let pick = items.iter().find(|(c, l)| !want.is_empty() && *c != 0 && *c < SUB_END && l.split('\t').next() == Some(want)).map(|x| x.0);
        self.toast = None;
        if let Some(cmd) = pick {
            self.chrome_menu_pick(acc, cmd);
        }
        let r = |r: Rect| json!([r.x, r.y, r.w, r.h]);
        json!({"ok": true, "picked": pick, "chosen": self.accounts[acc].chrome,
               "items": items.iter().filter(|i| i.0 != 0 && i.0 != SUB_END).map(|i| i.1.clone()).collect::<Vec<_>>(),
               "toast": self.toast.as_ref().map(|t| t.0.clone()),
               "note": self.ui.chrome.note.as_ref().map(|n| json!({"card": r(n.card), "ok": r(n.ok), "open": r(n.open)}))})
    }
}

// ---------------- the "How to set this up" card ----------------

/// The steps, and the warning under them.
fn note_text(profiles: Option<usize>) -> (Vec<&'static str>, Option<&'static str>) {
    let Some(n) = profiles else {
        return (vec!["Install Google Chrome. Grace did not find it on this PC.", "Then open this note again. It shows the next steps."], None);
    };
    let pick = if n < 2 {
        "Make a second Chrome profile: in Chrome, click your picture at the top right and add a profile. Then pick it in this account's menu, under \"Chrome profile\"."
    } else {
        "Pick a Chrome profile in this account's menu, under \"Chrome profile\". Take one that no other account uses."
    };
    (
        vec![
            pick,
            "Open it with \"Open this account's Chrome\". Add the Claude extension there if it is missing.",
            "Sign in to the extension with the same account and the same organization as this account's chats. Type /status in a chat to see both.",
            "Type /chrome in a chat of this account. There you turn Chrome on and see if it is connected. If Claude asks which browser to use, pick this one.",
        ],
        Some("Do not sign out of the extension in your other Chrome profile. Signing out deletes the shortcuts and scheduled tasks saved in it."),
    )
}

/// Breaks text into lines that fit `width`.
fn wrap(text: &str, width: f32, measure: impl Fn(&str) -> f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(l) if measure(&format!("{l} {word}")) <= width => {
                l.push(' ');
                l.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    lines
}

impl App {
    pub fn chrome_note_open(&self) -> bool {
        self.ui.chrome.note.is_some()
    }

    /// Keys while the note is open: Esc or Enter closes it, nothing reaches the terminal.
    pub fn chrome_note_key(&mut self, vk: u16) -> bool {
        if !self.chrome_note_open() {
            return false;
        }
        if vk == crate::input::VK_ESCAPE || vk == crate::input::VK_RETURN {
            self.ui.chrome.note = None;
            self.invalidate();
        }
        true
    }

    /// A press while the note is open: a button, or outside the card to close it.
    pub fn chrome_note_mouse_down(&mut self, x: f32, y: f32, button: u8) -> bool {
        let Some(n) = &self.ui.chrome.note else { return false };
        let (acc, open) = (n.acc, button == 0 && n.open.contains(x, y));
        if open || (button == 0 && n.ok.contains(x, y)) || !n.card.contains(x, y) {
            self.ui.chrome.note = None;
            self.invalidate();
        }
        if open {
            self.open_account_chrome(acc);
        }
        true
    }

    pub fn chrome_note_cursor(&self, x: f32, y: f32) -> Option<u16> {
        let n = self.ui.chrome.note.as_ref()?;
        Some(if n.ok.contains(x, y) || n.open.contains(x, y) { 2 } else { 0 })
    }

    pub fn paint_chrome_note(&mut self) {
        let Some(mut n) = self.ui.chrome.note.take() else { return };
        let Some(acc) = self.accounts.get(n.acc) else { return };
        let g = &self.gfx;
        let s = g.scale;
        let (w, h) = self.client();
        let (mx, my) = self.ui.mouse;
        g.fill_a(Rect::new(0.0, 0.0, w, h), BAR, 0.55);

        // Break the text into lines first: they decide how tall the card is.
        let (steps, warn) = note_text(n.profiles);
        let cw = (520.0 * s).min(w - 32.0 * s).round();
        let (pad, line, gap) = ((24.0 * s).round(), (20.0 * s).round(), (12.0 * s).round());
        let (ball, warn_pad, button_h) = ((22.0 * s).round(), (12.0 * s).round(), (32.0 * s).round());
        let text_x = ball + 12.0 * s;
        let fit = |t: &str, width: f32| wrap(t, width, |l| g.measure(l, &g.ui));
        let steps: Vec<Vec<String>> = steps.iter().map(|t| fit(t, cw - 2.0 * pad - text_x)).collect();
        let warn = warn.map(|t| fit(t, cw - 2.0 * pad - 2.0 * warn_pad - 26.0 * s)).unwrap_or_default();
        let steps_h: f32 = steps.iter().map(|l| l.len() as f32 * line + gap).sum();
        let warn_h = if warn.is_empty() { 0.0 } else { warn.len() as f32 * line + 2.0 * warn_pad };
        let head_h = (56.0 * s).round();
        let ch = pad + head_h + steps_h + warn_h + (20.0 * s).round() + button_h + pad;
        let y = (self.bar_h() + (h - self.bar_h() - ch) / 2.2).min(h - ch - 8.0 * s).max(8.0 * s);
        let card = Rect::new(((w - cw) / 2.0).round(), y.round(), cw, ch);
        g.float(card, 12.0 * s, CARD, BORDER);
        n.card = card;

        let (x, inner) = (card.x + pad, card.w - 2.0 * pad);
        let mut y = card.y + pad;
        let title = if acc.name.is_empty() { "Chrome for this account".to_string() } else { format!("Chrome for {}", acc.name) };
        g.text(&title, &g.ui_bold, Rect::new(x, y, inner, line), HEAD_TEXT);
        g.text("One Chrome profile for each Claude account. All of them can stay open.", &g.ui, Rect::new(x, y + line + 2.0 * s, inner, line), TEXT_DIM);
        y += head_h;

        for (i, lines) in steps.iter().enumerate() {
            let c = Rect::new(x, y - 1.0 * s, ball, ball);
            g.round(c, ball / 2.0, TAB_ON, 1.0);
            g.text(&(i + 1).to_string(), &g.ui_small_center, c, HEAD_TEXT);
            for l in lines {
                g.text(l, &g.ui, Rect::new(x + text_x, y, inner - text_x + 2.0 * s, line), TEXT);
                y += line;
            }
            y += gap;
        }
        if !warn.is_empty() {
            g.round(Rect::new(x, y, inner, warn_h), 8.0 * s, AMBER, 0.10);
            let mut ly = y + warn_pad;
            g.text("\u{E7BA}", &g.icons, Rect::new(x + warn_pad - 2.0 * s, ly, 18.0 * s, line), AMBER);
            for l in &warn {
                g.text(l, &g.ui, Rect::new(x + warn_pad + 26.0 * s, ly, inner - 2.0 * warn_pad - 24.0 * s, line), TEXT);
                ly += line;
            }
            y += warn_h;
        }
        y += (20.0 * s).round();

        let button = |label: &str, right: f32, main: bool| {
            let bw = (g.measure(label, &g.ui) + 28.0 * s).round();
            let r = Rect::new(right - bw, y, bw, button_h);
            let hot = r.contains(mx, my);
            let fill = if main { TAB_ON.mix(HEAD_TEXT, if hot { 0.14 } else { 0.06 }) } else { TAB_ON };
            if main || hot {
                g.round(r, 8.0 * s, fill, 1.0);
            }
            g.text(label, &g.ui_center, r, if main || hot { HEAD_TEXT } else { TEXT });
            r
        };
        n.ok = button("Got it", card.right() - pad, true);
        n.open = Rect::default();
        if acc.chrome.is_some() && n.profiles.is_some() {
            n.open = button("Open this account's Chrome", n.ok.x - 8.0 * s, false);
        }
        self.ui.chrome.note = Some(n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirs(l: &[Profile]) -> Vec<&str> {
        l.iter().map(|p| p.dir.as_str()).collect()
    }

    fn names(l: &[Profile]) -> Vec<&str> {
        l.iter().map(|p| p.name.as_str()).collect()
    }

    #[test]
    fn names_as_chrome_shows_them() {
        let l = parse(
            r#"{"browser":{"x":1},"profile":{"info_cache":{
            "Default":{"name":"Person 1","gaia_given_name":"Sam","is_using_default_name":true,"user_name":"sam@example.com"},
            "Profile 1":{"name":"Work & Play","gaia_given_name":"","gaia_name":"Sam Doe"},
            "Profile 2":{"name":"sam","gaia_given_name":"Sam"},
            "Profile 3":{"name":"  Büro\n\t🚀 "},
            "Profile 4":{"name":""},
            "Profile 5":{"name":7,"gaia_name":null,"is_ephemeral":"no"},
            "Profile 6":{"name":"A very long name that goes on and on and on for ever"}}}}"#,
        )
        .unwrap();
        // Two would both be "Sam": the folder tells them apart.
        assert_eq!(
            names(&l),
            ["Sam · Default", "Sam Doe (Work & Play)", "Sam · Profile 2", "Büro 🚀", "Profile 4", "Profile 5", "A very long name that goes on and on an…"]
        );
        assert!(!format!("{l:?}").contains('@'));
    }

    #[test]
    fn order_and_hidden_profiles() {
        let t = r#"{"profile":{"profiles_order":["Profile 2","Default"],"info_cache":{
            "Default":{"name":"a"},"Profile 10":{"name":"b"},"Profile 9":{"name":"c"},"Profile 2":{"name":"d"},
            "Profile 3":{"name":"guest","is_ephemeral":true},"Profile 4":{"name":"hidden","is_omitted_from_profile_list":true},
            "..":{"name":"up"},"a\\b":{"name":"path"},"x\" --y":{"name":"quote"}}}}"#;
        assert_eq!(dirs(&parse(t).unwrap()), ["Profile 2", "Default", "Profile 9", "Profile 10"]);
    }

    #[test]
    fn missing_or_broken_file() {
        for bad in ["", "{", "[]x", r#"{"profile":"#, r#"{"profile":{"info_cache":[1,2]}}"#, "\u{0}\u{0}"] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
        // Readable, but without profiles.
        for empty in ["{}", r#"{"profile":{}}"#, r#"{"profile":{"info_cache":{},"profiles_order":3}}"#] {
            assert_eq!(parse(empty), Some(vec![]), "{empty:?}");
        }
        assert!(std::fs::read_to_string(r"C:\no such folder\Local State").is_err());
    }

    #[test]
    fn a_deleted_profile_is_never_opened() {
        let data = std::env::temp_dir().join(format!("grace-chrome-{}", std::process::id()));
        std::fs::create_dir_all(data.join("Profile 1")).unwrap();
        std::fs::create_dir_all(data.join("Profile 2")).unwrap();
        let list = [Profile { dir: "Profile 1".into(), name: "a".into() }, Profile { dir: "Profile 3".into(), name: "b".into() }];
        assert!(still_there("Profile 1", Some(&list), &data));
        assert!(!still_there("Profile 2", Some(&list), &data)); // Chrome forgot it, folder left over
        assert!(!still_there("Profile 3", Some(&list), &data)); // in the list, folder gone
        assert!(!still_there("Profile 1", None, &data)); // list not readable: it could be a leftover
        assert!(!still_there("..", None, &data));
        let _ = std::fs::remove_dir_all(&data);
    }

    /// On this PC, read-only: if Windows knows a Chrome, it is a real program, and its list
    /// of profiles can be read (only the count is shown).
    #[test]
    fn this_pc() {
        let exe = chrome_exe();
        assert!(exe.iter().all(|p| p.is_file() && p.ends_with("chrome.exe")), "{exe:?}");
        let list = read_profiles();
        println!("chrome found: {}, profiles: {:?}", exe.is_some(), list.as_ref().map(|l| l.len()));
        assert!(list.iter().flatten().all(|p| safe_dir(&p.dir) && !p.name.is_empty()));
    }

    #[test]
    fn menu_lines() {
        let list = [Profile { dir: "Default".into(), name: "Me & you".into() }, Profile { dir: "Profile 1".into(), name: "Work".into() }];
        let used = |d: &str| (d == "Default").then(|| "R&D".to_string());
        let labels = |v: Vec<(u32, String)>| v.into_iter().filter(|i| i.0 != 0 && i.0 != SUB_END).map(|i| i.1).collect::<Vec<_>>();
        assert_eq!(labels(menu(true, Some(&list), None, used)), ["Chrome profile", "None\t✓", "Me && you\tused by R&&D", "Work", "How to set up Chrome…"]);
        assert_eq!(
            labels(menu(true, Some(&list), Some("Profile 1"), used)),
            ["Chrome profile", "None", "Me && you\tused by R&&D", "Work\t✓", "Open this account's Chrome", "How to set up Chrome…"]
        );
        assert!(labels(menu(true, Some(&list), Some("Profile 7"), used)).contains(&"Profile 7 (not found)\t✓".to_string()));
        assert_eq!(labels(menu(true, None, None, used)), ["Chrome profile", "None\t✓", "How to set up Chrome…"]);
        assert_eq!(labels(menu(false, None, None, used)), ["How to set up Chrome…"]);
        // Every id stays in Chrome's own range, also with far too many profiles.
        let many: Vec<Profile> = (0..300).map(|i| Profile { dir: format!("Profile {i}"), name: format!("p{i}") }).collect();
        assert!(menu(true, Some(&many), None, |_| None).iter().all(|(c, _)| *c == 0 || *c >= SUB_END || (CHROME_BASE..CHROME_BASE + 100).contains(c)));
    }

    #[test]
    fn note_lines() {
        let width = |t: &str| t.chars().count() as f32;
        assert_eq!(wrap("one two  three four", 9.0, width), ["one two", "three", "four"]);
        assert_eq!(wrap("a averyveryverylongword b", 5.0, width), ["a", "averyveryverylongword", "b"]);
        assert!(wrap("", 5.0, width).is_empty());
        assert!(note_text(Some(3)).1.unwrap().contains("Do not sign out"));
        assert_ne!(note_text(Some(1)).0[0], note_text(Some(2)).0[0]);
        assert!(note_text(None).0[0].contains("Install"));
    }
}
