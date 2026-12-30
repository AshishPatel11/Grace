//! Several Claude accounts in one Grace, and moving a chat from one account to another.
//!
//! Claude Code asks for one folder per account (`CLAUDE_CONFIG_DIR`). So an account is a
//! name plus a folder: `~/.claude` for the normal one (no variable set, exactly as before),
//! `~/.claude-work` for "Work". You sign in to each folder once, in Claude itself.
//!
//! What the accounts share, and what they never share:
//! - `projects` (the chats) and your skills, agents, commands and rules are junctions
//!   (folder links) to the normal folder. That is why any account can continue any chat.
//! - `CLAUDE.md` is one line that imports the normal one.
//! - Of `settings.json` only a fixed list of harmless settings is copied, once (`COPIED`).
//!   Keys, scripts, hooks and everything that chooses a login or a provider stay out.
//! - Claude deletes old chats by itself, by the settings of the account that starts. As the
//!   chats are shared, every extra account keeps them as long as the most careful one.
//! - Logins stay where Claude puts them. Grace never opens, copies or logs
//!   `.credentials.json` or `.claude.json`.
//!
//! Grace never changes account by itself: you pick it, for a new chat or for an open one.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::dialog::Question;
use crate::app::{App, Confirmed, SUB_END, SUB_START};
use crate::chrome::CHROME_BASE;
use crate::gfx::Rgb;
use crate::layout::Rect;
use crate::pane::Dormant;
use crate::projects::{same, COLORS};
use crate::theme::*;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    /// The name you gave it ("Work").
    pub name: String,
    /// Its Claude folder; "" = the normal one (`~/.claude`, no variable set). This is also
    /// its id: panes and projects remember an account by its folder.
    pub dir: String,
    /// An index into `projects::COLORS`.
    pub color: usize,
    /// The Chrome profile folder this account's Claude in Chrome lives in ("Profile 1").
    pub chrome: Option<String>,
    /// Only in the normal account: Grace told you that another account wants to keep chats
    /// this many days, longer than the normal one does.
    #[serde(skip_serializing_if = "is_zero")]
    pub told_days: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// Settings an extra account starts with: how Claude looks and works. None of them can hold
/// a key, run a command, or choose a login or a provider. New settings of Claude are left
/// out until somebody looks at them.
const COPIED: &[&str] = &[
    "alwaysThinkingEnabled", "attribution", "autoCompactEnabled", "autoCompactWindow", "autoMemoryDirectory", "autoMemoryEnabled",
    "autoScrollEnabled", "autoUpdatesChannel", "awaySummaryEnabled", "axScreenReader", "bashEditDiffEnabled", "claudeMdExcludes",
    "defaultShell", "disableArtifact", "disableAutoMode", "disableClaudeAiConnectors", "disableRemoteControl", "editorMode",
    "effortLevel", "emojiCompletionEnabled", "fileCheckpointingEnabled", "includeCoAuthoredBy", "includeGitInstructions",
    "keybindingFlavor", "language", "maxProseWidth", "minimumVersion", "outputStyle", "plansDirectory", "preferredNotifChannel",
    "prefersReducedMotion", "promptSuggestionEnabled", "respectGitignore", "showClearContextOnPlanAccept", "showThinkingSummaries",
    "showTurnDuration", "skillOverrides", "spinnerTipsEnabled", "spinnerVerbs", "syntaxHighlightingDisabled",
    "terminalProgressBarEnabled", "terminalTitleFromRename", "theme", "timeFormat", "timeZone", "tui", "verbose", "viewMode",
    "vimInsertModeRemaps", "voiceEnabled", "wheelScrollAccelerationEnabled",
];
/// The parts of `permissions` and `sandbox` that protect you. Not `permissions.allow`: a
/// saved rule can be a whole command, with a key in it.
const COPIED_PARTS: &[(&str, &[&str])] = &[
    ("permissions", &["ask", "blockReadsOutsideWorkingDirectories", "blockWritesOutsideWorkingDirectories", "defaultMode", "deny", "disableBypassPermissionsMode"]),
    ("sandbox", &["allowUnsandboxedCommands", "autoAllowBashIfSandboxed", "enabled", "failIfUnavailable"]),
];
/// How long Claude keeps chats, and what it does when the setting is not there.
const KEEP: &str = "cleanupPeriodDays";
const KEEP_DEFAULT: u64 = 30;
/// Folders every account uses together, when the normal one has them.
const SHARED: [&str; 4] = ["skills", "agents", "commands", "rules"];
const MAX_NAME: usize = 24;
const MAX_ACCOUNTS: usize = 20;

// Menu ids. In the ☰ menu each account has its own block of 100 (Chrome's lines too).
const ADD: u32 = 9999;
const BLOCK: u32 = 10_000;
const NEW_CHAT: u32 = 1;
const RENAME: u32 = 2;
const REMOVE: u32 = 3;
const COLOR: u32 = 10;
/// In the menus of a tab and of a project (base + account number).
pub const PICK_BASE: u32 = 20_000;
const NEW_WITH: u32 = PICK_BASE;
const CONTINUE: u32 = PICK_BASE + 100;
const DEFAULT: u32 = PICK_BASE + 200;
const STAY: u32 = PICK_BASE + 300;

// ---------------- folders ----------------

/// The folders of all accounts but the normal one, for code that has no `App` (the
/// background threads that read chats and Claude's status).
static OTHERS: RwLock<Vec<PathBuf>> = RwLock::new(Vec::new());

/// The Claude folder of an account id.
pub fn dir_of(account: &str) -> PathBuf {
    if account.is_empty() { crate::procmon::claude_dir() } else { account.into() }
}

/// The account id of a Claude folder.
pub fn id_of(dir: &Path) -> String {
    if dir.as_os_str().is_empty() || dir == crate::procmon::claude_dir() { String::new() } else { dir.to_string_lossy().into() }
}

/// Every account's Claude folder, the normal one first.
pub fn dirs() -> Vec<PathBuf> {
    let mut out = vec![crate::procmon::claude_dir()];
    out.extend(OTHERS.read().unwrap().iter().cloned());
    out
}

/// Each real folder once: accounts share `projects` through links, and a chat must not be
/// read or listed twice.
fn distinct(list: Vec<PathBuf>) -> Vec<PathBuf> {
    if list.len() < 2 {
        return list;
    }
    let mut seen = HashSet::new();
    list.into_iter().filter(|p| std::fs::canonicalize(p).is_ok_and(|real| seen.insert(real))).collect()
}

/// The folders with chat logs (`projects/<project>`) of all accounts, each once.
pub fn chat_dirs() -> Vec<PathBuf> {
    distinct(dirs().into_iter().map(|d| d.join("projects")).collect())
        .iter()
        .filter_map(|p| std::fs::read_dir(p).ok())
        .flat_map(|entries| entries.flatten().map(|e| e.path()))
        .collect()
}

/// "Work (EU)" -> "work-eu". Letters of every language stay.
fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-');
    if out.is_empty() { "account".into() } else { out.into() }
}

fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// The folder for an account you add, next to the normal one: `.claude-work`. An account you
/// had before (`old`) gets its own folder back (true). Any other folder that is already there
/// is not touched: it can belong to another account, or to another program.
fn folder_for(name: &str, normal: &Path, used: &[String], old: &[Account]) -> (PathBuf, bool) {
    let taken = |p: &Path| used.iter().any(|u| same(u, &p.to_string_lossy()));
    if let Some(dir) = old.iter().filter(|o| same_name(&o.name, name)).map(|o| PathBuf::from(&o.dir)).find(|d| d.is_dir() && !taken(d)) {
        return (dir, true);
    }
    let base = format!("{}-{}", normal.file_name().map_or(".claude".into(), |n| n.to_string_lossy().to_string()), slug(name));
    let mut p = normal.with_file_name(&base);
    let mut n = 2;
    while taken(&p) || std::fs::symlink_metadata(&p).is_ok() {
        p = normal.with_file_name(format!("{base}-{n}"));
        n += 1;
    }
    (p, false)
}

/// Makes `link` a junction to the folder `target`. A junction needs no admin rights (a
/// symbolic link does). Removing it with `remove_dir` removes the link only.
fn junction(link: &Path, target: &Path) -> std::io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::IO::DeviceIoControl;
    const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
    const MOUNT_POINT: u32 = 0xA000_0003;
    const OPEN_THE_LINK_ITSELF: u32 = 0x0200_0000 | 0x0020_0000; // backup semantics, open reparse point

    let plain = std::path::absolute(target)?.to_string_lossy().replace('/', "\\");
    let print: Vec<u16> = plain.encode_utf16().collect();
    let real: Vec<u16> = format!("\\??\\{plain}").encode_utf16().collect();
    let (rl, pl) = (real.len() as u16 * 2, print.len() as u16 * 2);
    let mut data: Vec<u8> = Vec::new();
    data.extend(MOUNT_POINT.to_le_bytes());
    // Its size, then: where each of the two names starts and how long it is (in bytes).
    for v in [8 + rl + 2 + pl + 2, 0, 0, rl, rl + 2, pl] {
        data.extend(v.to_le_bytes());
    }
    for c in real.iter().chain(&[0]).chain(&print).chain(&[0]) {
        data.extend(c.to_le_bytes());
    }
    std::fs::create_dir(link)?;
    let made = (|| {
        let f = std::fs::OpenOptions::new().write(true).custom_flags(OPEN_THE_LINK_ITSELF).open(link)?;
        let mut got = 0u32;
        unsafe { DeviceIoControl(HANDLE(f.as_raw_handle()), FSCTL_SET_REPARSE_POINT, Some(data.as_ptr() as *const _), data.len() as u32, None, 0, Some(&mut got), None) }
            .map_err(std::io::Error::other)
    })();
    if made.is_err() {
        let _ = std::fs::remove_dir(link); // the empty folder made above
    }
    made
}

/// `.claude-work\settings.json`: messages have little room.
fn short(file: &Path) -> String {
    let name = |p: Option<&std::ffi::OsStr>| p.unwrap_or_default().to_string_lossy().to_string();
    format!("{}\\{}", name(file.parent().and_then(|p| p.file_name())), name(file.file_name()))
}

/// A Claude folder's settings. None = it has no settings file; Err = the file has an error.
fn read_settings(dir: &Path) -> Result<Option<Map<String, Value>>, String> {
    let file = dir.join("settings.json");
    let broken = || format!("Fix the error in {} first.", short(&file));
    match std::fs::read(&file) {
        Ok(bytes) => {
            // Some editors put an invisible mark (BOM) before the text.
            let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
            serde_json::from_slice(text).map(Some).map_err(|_| broken())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(broken()),
    }
}

/// How many days this account's Claude keeps chats. Err = its settings have an error.
fn keeps_days(dir: &Path) -> Result<u64, String> {
    match read_settings(dir)?.as_ref().and_then(|s| s.get(KEEP)) {
        None => Ok(KEEP_DEFAULT),
        Some(v) => v.as_u64().filter(|d| *d > 0).ok_or(format!("{KEEP} must be a number of days. Fix it in {}.", short(&dir.join("settings.json")))),
    }
}

/// The settings an extra account starts with (see `COPIED`).
fn settings_to_copy(from: &Map<String, Value>) -> Map<String, Value> {
    let mut out: Map<String, Value> = from.iter().filter(|(k, _)| COPIED.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
    for (part, keys) in COPIED_PARTS {
        let Some(all) = from.get(*part).and_then(|p| p.as_object()) else { continue };
        let kept: Map<String, Value> = all.iter().filter(|(k, _)| keys.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
        if !kept.is_empty() {
            out.insert(part.to_string(), kept.into());
        }
    }
    // "opus" or "claude-…", not a name that only one provider knows (an ARN, a path).
    if let Some(m) = from.get("model").and_then(|m| m.as_str()).filter(|m| !m.contains([':', '/'])) {
        out.insert("model".into(), m.into());
    }
    out
}

fn write_settings(dir: &Path, s: &Map<String, Value>) -> std::io::Result<()> {
    let tmp = dir.join("settings.json.grace-tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(s)? + "\n")?;
    std::fs::rename(&tmp, dir.join("settings.json"))
}

/// Do both accounts use one `projects` folder?
fn share_chats(a: &Path, b: &Path) -> bool {
    let real = |d: &Path| std::fs::canonicalize(d.join("projects")).ok();
    real(a).is_some() && real(a) == real(b)
}

/// Makes an account's folder ready. Only adds what is missing, so it can run again.
/// The settings come before the chats: without them this account would delete chats after
/// Claude's own 30 days, also the ones you want to keep longer.
fn prepare(dir: &Path, normal: &Path) -> Result<(), String> {
    let missing = |name: &str| std::fs::symlink_metadata(dir.join(name)).is_err();
    let fail = |e: std::io::Error| format!("Could not make {}: {e}", dir.display());
    if missing("settings.json") {
        let days = keeps_days(normal)?;
        let mut s = settings_to_copy(&read_settings(normal)?.unwrap_or_default());
        s.insert(KEEP.into(), days.into());
        std::fs::create_dir_all(dir).map_err(fail)?;
        write_settings(dir, &s).map_err(fail)?;
    }
    (|| {
        if missing("projects") {
            std::fs::create_dir_all(normal.join("projects"))?;
            junction(&dir.join("projects"), &normal.join("projects"))?;
        }
        for name in SHARED {
            if missing(name) && normal.join(name).is_dir() {
                junction(&dir.join(name), &normal.join(name))?;
            }
        }
        if missing("CLAUDE.md") {
            let home = std::env::var("USERPROFILE").unwrap_or_default();
            let from = if normal == Path::new(&home).join(".claude") { "~/.claude".into() } else { normal.to_string_lossy().replace('\\', "/") };
            std::fs::write(dir.join("CLAUDE.md"), format!("@{from}/CLAUDE.md\n"))?;
        }
        Ok(())
    })()
    .map_err(fail)
}

/// The accounts share their chats, and each Claude deletes old chats by its own settings. So
/// the extra account `dir` keeps them as long as the account in `all` that keeps them longest.
/// Returns that number of days (None: this account has chats of its own). Changes only the
/// settings of `dir`.
fn keep_long_enough(dir: &Path, all: &[PathBuf]) -> Result<Option<u64>, String> {
    if !all.iter().any(|o| o != dir && share_chats(dir, o)) {
        return Ok(None);
    }
    let own = keeps_days(dir)?;
    let most = all.iter().filter(|o| share_chats(dir, o)).filter_map(|o| keeps_days(o).ok()).max().unwrap_or(own).max(own);
    let mut s = read_settings(dir)?.unwrap_or_default();
    if own < most || !s.contains_key(KEEP) {
        s.insert(KEEP.into(), most.into());
        write_settings(dir, &s).map_err(|e| format!("Could not set how long this account keeps chats, so it was not started: {e}"))?;
    }
    Ok(Some(most))
}

// ---------------- the environment of a tab ----------------

/// Adds an account's variables to a new tab's environment. `agreed`: you said yes in Grace to
/// continuing this very chat with this account, so Claude does not ask the same again.
pub fn add_env(env: &mut HashMap<String, String>, account: &str, agreed: bool) {
    if !account.is_empty() {
        env.insert("CLAUDE_CONFIG_DIR".into(), account.into());
    }
    if agreed {
        env.insert("CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG".into(), "1".into());
    }
}

/// Variables that win over the login in an account's folder: a key, another provider or
/// server, or who pays. Names of models stay.
fn is_login_var(name: &str) -> bool {
    let n = name.to_ascii_uppercase();
    n.starts_with("ANTHROPIC_") && !n.contains("MODEL")
        || n.starts_with("CLAUDE_CODE_USE_") && n != "CLAUDE_CODE_USE_POWERSHELL_TOOL"
        || n.starts_with("CLAUDE_CODE_SKIP_") && n.ends_with("_AUTH")
        || n.starts_with("CLAUDE_CODE_OAUTH_")
        || n.starts_with("CLAUDE_CODE_API_KEY_")
        || matches!(n.as_str(), "CLAUDE_CODE_PROVIDER_MANAGED_BY_HOST" | "CLAUDE_GATEWAY_KEY_EXCHANGES")
        // Claude uses this one only with a folder of its own: it would hide the shared chats.
        || n == "CLAUDE_CODE_PROJECT_DIR_NAME"
}

/// The same for a program without a tab: it runs with this account and its login.
pub fn run_as(c: &mut std::process::Command, account: &str) {
    if account.is_empty() {
        return;
    }
    for (k, _) in std::env::vars_os().filter(|(k, _)| is_login_var(&k.to_string_lossy())) {
        c.env_remove(k);
    }
    c.env("CLAUDE_CONFIG_DIR", account);
}

/// While this lives, Grace's own environment has no login variables (see `hide_logins`).
pub struct Hidden(Vec<(OsString, OsString)>);

/// A new program gets a copy of Grace's environment, and the terminal library can only add
/// to it. So for another account the login variables are taken out while its tab starts.
pub fn hide_logins(account: &str) -> Hidden {
    if account.is_empty() {
        return Hidden(Vec::new());
    }
    let found: Vec<_> = std::env::vars_os().filter(|(k, _)| is_login_var(&k.to_string_lossy())).collect();
    for (k, _) in &found {
        // SAFETY: on Windows the environment can be changed while other threads run.
        unsafe { std::env::remove_var(k) };
    }
    Hidden(found)
}

impl Drop for Hidden {
    fn drop(&mut self) {
        for (k, v) in &self.0 {
            // SAFETY: see `hide_logins`.
            unsafe { std::env::set_var(k, v) };
        }
    }
}

// ---------------- saving ----------------

fn file(name: &str) -> PathBuf {
    crate::config::data_dir().join(name)
}

/// Your accounts. The normal one is always there, and first.
pub fn load() -> Vec<Account> {
    let mut list: Vec<Account> = std::fs::read_to_string(file("accounts.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    match list.iter().position(|a| a.dir.is_empty()) {
        Some(i) => {
            let normal = list.remove(i);
            list.insert(0, normal);
        }
        None => list.insert(0, Account { name: "Main".into(), ..Default::default() }),
    }
    remember_dirs(&list);
    list
}

pub fn save(list: &[Account]) {
    remember_dirs(list);
    write_json("accounts.json", &list);
}

fn remember_dirs(list: &[Account]) {
    *OTHERS.write().unwrap() = list.iter().filter(|a| !a.dir.is_empty()).map(|a| a.dir.clone().into()).collect();
}

pub fn write_json(name: &str, v: &impl Serialize) {
    if let Ok(text) = serde_json::to_string_pretty(v) {
        // A temp file first, so a crash mid-write never leaves a broken file.
        let tmp = file(name).with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, file(name));
        }
    }
}

/// Which account each chat used last (chat id -> account). Chats of the normal account are
/// not in it. So an old chat you find again opens with the account it had.
pub fn load_chats() -> HashMap<String, String> {
    std::fs::read_to_string(file("chat_accounts.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Accounts you removed, so that adding one again finds its own folder.
fn load_removed() -> Vec<Account> {
    std::fs::read_to_string(file("removed_accounts.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// A chat on its way to another account. First Grace waits until Claude is done, then until
/// that Claude has ended. Only then the chat starts again: it must never run twice.
pub struct Switch {
    to: String,
    chat: String,
    /// The Claude that has the chat now. Another one in the same tab (a script that runs
    /// `claude -p`) changes nothing. None: Claude just starts and has not said its id.
    claude: Option<(u32, OwnedHandle)>,
    /// Set when that Claude was told to stop.
    stopping: Option<Arc<AtomicU8>>,
}

const STOPPING: u8 = 0;
const ENDED: u8 = 1;
const STILL_THERE: u8 = 2;

fn open_process(pid: u32) -> Option<OwnedHandle> {
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};
    // SAFETY: a new handle that nobody else closes.
    unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid).ok().map(|h| OwnedHandle::from_raw_handle(h.0)) }
}

/// Has this process ended? Waits for it at most `ms`.
fn ended(h: &OwnedHandle, ms: u32) -> bool {
    use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
    unsafe { windows::Win32::System::Threading::WaitForSingleObject(HANDLE(h.as_raw_handle()), ms) == WAIT_OBJECT_0 }
}

const OPEN_ELSEWHERE: &str = "This chat is also open somewhere else. Close it there first.";

/// Notes the account of each chat: (it runs, pane, chat, account). Two tabs can have the same
/// chat: the one that runs counts. Returns true when something changed.
fn note_accounts(known: &mut HashMap<String, String>, mut list: Vec<(bool, u64, String, String)>) -> bool {
    list.sort();
    let now: HashMap<String, String> = list.into_iter().map(|(_, _, chat, account)| (chat, account)).collect();
    let mut changed = false;
    for (chat, account) in now {
        if known.get(&chat).map_or("", |a| a.as_str()) != account {
            changed = true;
            if account.is_empty() {
                known.remove(&chat);
            } else {
                known.insert(chat, account);
            }
        }
    }
    changed
}

/// The box a name is typed in: for a new account, or a new name for one.
pub struct NameBox {
    /// The account that gets the name; None = a new one.
    account: Option<String>,
    pub text: String,
    /// Accounts you had before.
    old: Vec<Account>,
    error: Option<String>,
    card: Rect,
    ok: Rect,
    cancel: Rect,
}

impl App {
    // ---------------- looking things up ----------------

    pub fn account_ix(&self, id: &str) -> Option<usize> {
        self.accounts.iter().position(|a| same(&a.dir, id))
    }

    pub fn account_name(&self, id: &str) -> String {
        self.account_ix(id).map_or_else(|| crate::folders::short_name(id), |i| self.accounts[i].name.clone())
    }

    fn several(&self) -> bool {
        self.accounts.len() > 1
    }

    /// The account a new chat in this project uses.
    pub fn project_account(&self, root: &str) -> String {
        self.project(root).map(|p| p.account.clone()).filter(|a| self.account_ix(a).is_some()).unwrap_or_default()
    }

    /// The pane of tab `i` that has a Claude chat: the one you are in, else the first.
    fn chat_pane(&self, i: usize) -> Option<&crate::pane::Pane> {
        let t = &self.tabs[i];
        let has = |id: &u64| {
            self.panes.get(id).filter(|p| p.is_claude() || p.dormant.as_ref().is_some_and(|d| d.claude_session.is_some()))
        };
        has(&t.focus).or_else(|| t.root.leaves().iter().find_map(has))
    }

    /// Tab `i`'s account name, when it is worth saying (you have several accounts).
    pub fn tab_account(&self, i: usize) -> Option<String> {
        self.chat_pane(i).filter(|_| self.several()).map(|p| self.account_name(&p.account))
    }

    /// The account id of tab `i`'s chat.
    pub fn tab_account_id(&self, i: usize) -> Option<String> {
        self.chat_pane(i).map(|p| p.account.clone())
    }

    /// "Work" for the page of a sleeping chat (None: one account, or the normal one).
    pub fn account_note(&self, id: &str) -> Option<String> {
        (self.several() && !id.is_empty()).then(|| self.account_name(id))
    }

    /// The chat of pane `id`: its id, and its name for you.
    fn chat_of(&self, id: u64) -> Option<(String, String)> {
        let p = self.panes.get(&id)?;
        Some((p.chat_id()?.to_string(), p.display_title()))
    }

    /// The account an old chat belongs to: the one it used last, else the one whose own
    /// (not shared) folder it is in.
    fn account_of_chat(&self, session: &str) -> String {
        if !self.several() {
            return String::new();
        }
        if let Some(a) = self.chat_accounts.get(session).filter(|a| self.account_ix(a).is_some()) {
            return a.clone();
        }
        // <account folder>\projects\<project>\<chat>.jsonl
        let dir = crate::images::transcript_path(session).and_then(|p| Some(p.ancestors().nth(3)?.to_path_buf()));
        dir.map(|d| id_of(&d)).unwrap_or_default()
    }

    /// Pane `id` was just made for this old chat: use the chat's account.
    pub fn use_account_of(&mut self, id: u64, session: &str) {
        let account = self.account_of_chat(session);
        if let Some(p) = self.panes.get_mut(&id) {
            p.account = account;
        }
    }

    // ---------------- menus ----------------

    /// "Label ▸ Main, Work…" with ids `base` + account number. `mark`: say "(now)" at this one.
    fn pick_menu(&self, label: &str, base: u32, skip: Option<usize>, mark: Option<usize>) -> Vec<(u32, String)> {
        let mut items = vec![(SUB_START, label.to_string())];
        for i in (0..self.accounts.len()).filter(|i| Some(*i) != skip) {
            items.push((base + i as u32, if mark == Some(i) { format!("{}   (now)", self.accounts[i].name) } else { self.accounts[i].name.clone() }));
        }
        items.push((SUB_END, String::new()));
        items
    }

    /// The accounts part of the ☰ menu.
    pub fn accounts_menu_items(&mut self) -> Vec<(u32, String)> {
        let mut items = Vec::new();
        if self.several() {
            items.extend(self.pick_menu("New chat with account", NEW_WITH, None, None));
        }
        items.push((SUB_START, "Accounts".into()));
        for i in 0..self.accounts.len() {
            let base = BLOCK + i as u32 * 100;
            items.push((SUB_START, self.accounts[i].name.clone()));
            items.push((base + NEW_CHAT, "New chat".into()));
            items.push((base + RENAME, "Rename…".into()));
            items.push((SUB_START, "Colour".into()));
            for (k, (name, _)) in COLORS.iter().enumerate() {
                let now = k == self.accounts[i].color % COLORS.len();
                items.push((base + COLOR + k as u32, if now { format!("{name}   (now)") } else { name.to_string() }));
            }
            items.push((SUB_END, String::new()));
            let chrome = self.chrome_menu_items(i);
            if !chrome.is_empty() {
                items.push((0, String::new()));
                // Chrome's ids are the same for every account, so move each account's apart.
                items.extend(chrome.into_iter().map(|(id, l)| (if (CHROME_BASE..CHROME_BASE + 100).contains(&id) { id + i as u32 * 100 } else { id }, l)));
            }
            if i > 0 {
                items.push((0, String::new()));
                items.push((base + REMOVE, "Remove from Grace…".into()));
            }
            items.push((SUB_END, String::new()));
        }
        items.push((0, String::new()));
        items.push((ADD, "Add account…".into()));
        items.push((SUB_END, String::new()));
        items
    }

    /// A pick from `accounts_menu_items`. Returns false when it was another line.
    pub fn accounts_menu_pick(&mut self, cmd: u32) -> bool {
        if cmd < CHROME_BASE {
            return false;
        }
        if cmd == ADD {
            self.open_name_box(None);
            return true;
        }
        if cmd >= PICK_BASE {
            if let Some(a) = self.accounts.get((cmd - NEW_WITH) as usize).map(|a| a.dir.clone()) {
                self.new_chat_with(None, a);
            }
            return true;
        }
        let block = if cmd >= BLOCK { BLOCK } else { CHROME_BASE };
        let (i, k) = (((cmd - block) / 100) as usize, (cmd - block) % 100);
        let Some(id) = self.accounts.get(i).map(|a| a.dir.clone()) else { return true };
        if block == CHROME_BASE {
            self.chrome_menu_pick(i, CHROME_BASE + k);
            return true;
        }
        match k {
            NEW_CHAT => self.new_chat_with(None, id),
            RENAME => self.open_name_box(Some(id)),
            REMOVE => self.ask_remove_account(&id),
            c if (COLOR..COLOR + COLORS.len() as u32).contains(&c) => {
                self.accounts[i].color = (c - COLOR) as usize;
                save(&self.accounts);
                self.invalidate();
            }
            _ => {}
        }
        true
    }

    /// The accounts part of a tab's menu (nothing while you have one account).
    pub fn tab_account_items(&self, i: usize) -> Vec<(u32, String)> {
        if !self.several() {
            return Vec::new();
        }
        let mut items = vec![(0, String::new())];
        if let Some(p) = self.chat_pane(i) {
            if let Some(sw) = &p.hand_to {
                items.push((STAY, format!("Stay with {} (don't switch to {})", self.account_name(&p.account), self.account_name(&sw.to))));
            } else if self.chat_of(p.id).is_some() {
                items.extend(self.pick_menu("Continue with account", CONTINUE, self.account_ix(&p.account), None));
            }
        }
        items.extend(self.pick_menu("New chat with account", NEW_WITH, None, None));
        items
    }

    /// The picture for a line that stands for an account, or does something with them.
    pub fn account_ink(&self, cmd: u32) -> Option<crate::menu::Ink> {
        use crate::menu::Ink;
        let colour = |k: u32| self.accounts.get(k as usize).map_or(Ink::None, |a| Ink::Color(a.color));
        Some(match cmd {
            STAY => Ink::Glyph('\u{E77B}'),
            c if c >= DEFAULT => colour(c - DEFAULT),
            c if c >= CONTINUE => colour(c - CONTINUE),
            c if c >= NEW_WITH => colour(c - NEW_WITH),
            c if c >= BLOCK => match (c - BLOCK) % 100 {
                NEW_CHAT => Ink::Glyph('\u{E8BD}'),
                RENAME => Ink::Glyph('\u{E8AC}'),
                REMOVE => Ink::Glyph('\u{E74D}'),
                _ => Ink::None,
            },
            ADD => Ink::Glyph('\u{E710}'),
            c if c >= CHROME_BASE => match (c - CHROME_BASE) % 100 {
                1 => Ink::Glyph('\u{E8A7}'),
                2 => Ink::Glyph('\u{E897}'),
                _ => Ink::None,
            },
            _ => return None,
        })
    }

    pub fn tab_account_pick(&mut self, i: usize, cmd: u32) {
        let pane = self.chat_pane(i).map(|p| p.id);
        match (cmd, pane) {
            (STAY, Some(id)) => {
                // Too late once its Claude was told to stop.
                if let Some(p) = self.panes.get_mut(&id).filter(|p| p.hand_to.as_ref().is_some_and(|s| s.stopping.is_none())) {
                    p.hand_to = None;
                }
                self.invalidate();
            }
            (c, Some(id)) if (CONTINUE..DEFAULT).contains(&c) => {
                if let Some(to) = self.accounts.get((c - CONTINUE) as usize).map(|a| a.dir.clone()) {
                    self.ask_continue_with(id, to);
                }
            }
            (c, _) if (NEW_WITH..CONTINUE).contains(&c) => {
                if let Some(a) = self.accounts.get((c - NEW_WITH) as usize).map(|a| a.dir.clone()) {
                    let dir = self.pane_folder(self.tabs[i].focus);
                    self.new_chat_with(dir, a);
                }
            }
            _ => {}
        }
    }

    /// The accounts part of a project's menu.
    pub fn project_account_items(&self, root: &str) -> Vec<(u32, String)> {
        if !self.several() {
            return Vec::new();
        }
        let now = self.account_ix(&self.project_account(root));
        let mut items = self.pick_menu("New chat with account", NEW_WITH, None, None);
        items.extend(self.pick_menu("Default account", DEFAULT, None, now));
        items
    }

    pub fn project_account_pick(&mut self, root: &str, cmd: u32) {
        let base = if cmd >= DEFAULT { DEFAULT } else { NEW_WITH };
        let Some(a) = self.accounts.get((cmd - base) as usize).cloned() else { return };
        if base == NEW_WITH {
            let home = std::env::var("USERPROFILE").ok();
            self.new_chat_with(if root == crate::projects::OTHER { home } else { Some(root.to_string()) }, a.dir);
            return;
        }
        self.set_project_account(root, &a.dir);
        self.show_toast(format!("New chats in {} now use {}. Open chats stay as they are.", self.project_label(root), a.name));
    }

    /// A new Claude chat with this account (in `dir`, or where a new tab would open).
    fn new_chat_with(&mut self, dir: Option<String>, account: String) {
        let prof = self.claude_profile();
        self.new_tab_as(&prof, dir.filter(|d| Path::new(d).is_dir()), Some(account));
    }

    // ---------------- add, rename, remove ----------------

    fn open_name_box(&mut self, account: Option<String>) {
        if account.is_none() && self.accounts.len() >= MAX_ACCOUNTS {
            self.show_toast(format!("Grace can hold {MAX_ACCOUNTS} accounts."));
            return;
        }
        let text = account.as_ref().map(|a| self.account_name(a)).unwrap_or_default();
        self.ui.name_box = Some(NameBox { account, text, old: load_removed(), error: None, card: Rect::default(), ok: Rect::default(), cancel: Rect::default() });
        self.invalidate();
    }

    fn name_box_ok(&mut self) {
        let Some(b) = &self.ui.name_box else { return };
        let (name, account) = (b.text.trim().to_string(), b.account.clone());
        if name.is_empty() {
            return;
        }
        let twin = self.accounts.iter().any(|a| same_name(&a.name, &name) && Some(&a.dir) != account.as_ref());
        let done = if twin {
            Err(format!("You already have an account called {name}."))
        } else if let Some(i) = account.and_then(|a| self.account_ix(&a)) {
            self.accounts[i].name = name;
            save(&self.accounts);
            Ok(())
        } else {
            self.add_account(&name)
        };
        match done {
            Ok(()) => self.ui.name_box = None,
            Err(e) => {
                if let Some(b) = &mut self.ui.name_box {
                    b.error = Some(e);
                }
            }
        }
        self.invalidate();
    }

    fn new_folder(&self, name: &str, old: &[Account]) -> (PathBuf, bool) {
        let used: Vec<String> = self.accounts.iter().map(|a| a.dir.clone()).collect();
        folder_for(name, &crate::procmon::claude_dir(), &used, old)
    }

    /// Makes the account and opens a tab with it, where Claude asks you to sign in.
    fn add_account(&mut self, name: &str) -> Result<(), String> {
        let mut old = load_removed();
        let (dir, back) = self.new_folder(name, &old);
        let normal = crate::procmon::claude_dir();
        // Without readable settings Grace cannot see how long you keep your chats.
        keeps_days(&normal)?;
        prepare(&dir, &normal)?;
        let dir = dir.to_string_lossy().to_string();
        let before = old.iter().position(|o| same(&o.dir, &dir)).map(|i| old.remove(i));
        write_json("removed_accounts.json", &old);
        let color = (0..COLORS.len()).find(|c| !self.accounts.iter().any(|a| a.color % COLORS.len() == *c)).unwrap_or(0);
        let mut account = before.filter(|_| back).unwrap_or(Account { color, ..Default::default() });
        account.name = name.into();
        account.dir = dir.clone();
        self.accounts.push(account);
        save(&self.accounts);
        self.new_chat_with(None, dir);
        self.show_toast(if back { format!("{name} is back, with the folder it had.") } else { format!("{name} is ready. If Claude asks, sign in here with that account, once.") });
        Ok(())
    }

    /// Before a tab of `account` starts: its folder is there with the shared parts, and it
    /// will not delete chats that another account keeps. Err = it must not start, and why.
    pub fn account_ready(&mut self, account: &str) -> Result<(), String> {
        if account.is_empty() {
            return Ok(());
        }
        let (dir, normal) = (Path::new(account), crate::procmon::claude_dir());
        prepare(dir, &normal)?;
        let mut all = dirs();
        all.push(dir.into());
        let Some(most) = keep_long_enough(dir, &all)? else { return Ok(()) };
        match keeps_days(&normal) {
            Err(e) => self.show_toast(e),
            Ok(days) if share_chats(dir, &normal) && days < most && self.accounts[0].told_days != most => {
                self.accounts[0].told_days = most;
                save(&self.accounts);
                let (main, name) = (self.accounts[0].name.clone(), self.account_name(account));
                let text = format!(
                    "{name} is set to keep them {most} days, but the two share their chats, so {main} deletes them first. To keep them longer, put this in {main}'s settings file:\n\n\t\"{KEEP}\": {most}\n\nGrace does not change that file by itself."
                );
                let title = format!("{main} deletes chats after {days} days");
                self.ask(Question { cancel: "Not now".into(), ..Question::new("\u{E713}", title, &text, "Open the file") }, Confirmed::OpenClaudeSettings);
            }
            Ok(_) => {}
        }
        Ok(())
    }

    pub fn open_claude_settings(&mut self) {
        let dir = crate::procmon::claude_dir();
        let file = dir.join("settings.json");
        // No file yet: show the folder it belongs in.
        crate::win::open_in_editor(&self.cfg.editor, &(if file.exists() { file } else { dir }).to_string_lossy(), None, None);
    }

    /// Panes that use this account, or wait to switch to it.
    fn panes_with(&self, id: &str) -> usize {
        self.panes.values().filter(|p| same(&p.account, id) || p.hand_to.as_ref().is_some_and(|s| same(&s.to, id))).count()
    }

    fn ask_remove_account(&mut self, id: &str) {
        let name = self.account_name(id);
        let n = self.panes_with(id);
        if n > 0 {
            let tabs = if n == 1 { "1 tab still uses".into() } else { format!("{n} tabs still use") };
            self.show_toast(format!("{tabs} {name}. Close or move {} to another account first.", if n == 1 { "it" } else { "them" }));
            return;
        }
        let text = format!(
            "Nothing on disk is deleted. The chats stay, and so does its folder, with its login:\n\n\t{id}\n\nTo get it back, add an account called {name} again."
        );
        self.ask(Question::stop("\u{E77B}", format!("Remove {name} from Grace?"), &text, "Remove"), Confirmed::RemoveAccount(id.to_string()));
    }

    /// Grace forgets the account. Nothing on disk is deleted.
    pub fn remove_account(&mut self, id: &str) {
        let Some(i) = self.account_ix(id).filter(|i| *i > 0) else { return };
        if self.panes_with(id) > 0 {
            return;
        }
        let gone = self.accounts.remove(i);
        save(&self.accounts);
        let mut old = load_removed();
        old.retain(|o| !same(&o.dir, id) && !same_name(&o.name, &gone.name));
        old.push(gone.clone());
        write_json("removed_accounts.json", &old);
        self.forget_project_account(id);
        self.chat_accounts.retain(|_, a| !same(a, id));
        write_json("chat_accounts.json", &self.chat_accounts);
        self.show_toast(format!("{} is no longer in Grace. Its folder is still there.", gone.name));
    }

    // ---------------- continuing a chat with another account ----------------

    /// Can this account open the chat? (Yes when its `projects` is the shared one.)
    fn sees_chat(account: &str, session: &str) -> bool {
        // <account folder>\projects\<project>\<chat>.jsonl
        let dir = crate::images::transcript_path(session).and_then(|p| Some(p.ancestors().nth(3)?.to_path_buf()));
        dir.is_some_and(|d| share_chats(&d, &dir_of(account)))
    }

    fn ask_continue_with(&mut self, id: u64, to: String) {
        let Some((session, _)) = self.chat_of(id) else { return };
        let name = self.account_name(&to);
        if !crate::procmon::transcript_exists(&session) {
            self.show_toast(format!("This chat has no messages yet. Start a new chat with {name} instead."));
            return;
        }
        if let Err(why) = self.account_ready(&to) {
            self.show_toast(why);
            return;
        }
        if !Self::sees_chat(&to, &session) {
            self.show_toast(format!("{name} keeps its chats in its own folder, so it cannot open this one."));
            return;
        }
        let working = match self.panes.get(&id).and_then(|p| p.claude_status()) {
            Some("busy") => "\n\nClaude is still working. Grace waits until it is done, then switches.",
            Some("asking") => "\n\nClaude is waiting for your answer. Grace switches when that work is done.",
            _ => "",
        };
        let text = format!(
            "Claude restarts in this tab with the same chat. Your next message sends the whole chat again, and it uses {name}'s limit.\n\nIf {name} belongs to a company or a school, its admins may be able to read this chat.{working}"
        );
        self.ask(Question::new("\u{E77B}", format!("Continue this chat with {name}?"), &text, "Continue"), Confirmed::ContinueWith(id, session, to));
    }

    /// Another tab, or another window, that runs this chat now.
    fn runs_elsewhere(&self, id: u64, chat: &str) -> bool {
        let here = |p: &crate::pane::Pane| p.id != id && p.live.is_some() && !p.exited && p.chat_id() == Some(chat);
        if self.panes.values().any(here) {
            return true;
        }
        let ours: Vec<u32> = self.panes.values().filter_map(|p| p.stats.claude.as_ref().map(|c| c.pid)).collect();
        crate::procmon::other_chats(&ours).iter().any(|c| c.session_id == chat)
    }

    /// You said yes. Now, or as soon as Claude is done.
    pub fn continue_with(&mut self, id: u64, chat: String, to: String) {
        // The question can stay open for a while: is it still the same chat?
        if self.chat_of(id).is_none_or(|c| c.0 != chat) || self.account_ix(&to).is_none() {
            self.show_toast("That tab or account changed, so nothing was switched.".into());
            return;
        }
        let name = self.account_name(&to);
        if self.panes.get(&id).is_some_and(|p| p.dormant.is_some()) {
            if self.runs_elsewhere(id, &chat) {
                self.show_toast(OPEN_ELSEWHERE.into());
                return;
            }
            self.start_with(id, chat, to);
            return;
        }
        let Some(p) = self.panes.get_mut(&id) else { return };
        p.hand_to = Some(Switch { to, chat, claude: None, stopping: None });
        if !self.try_switch(id) {
            self.show_toast(format!("Grace switches to {name} when Claude is done."));
        }
        self.invalidate();
    }

    /// Starts a chat that sleeps with another account. You agreed to it.
    fn start_with(&mut self, id: u64, chat: String, to: String) {
        let Some(p) = self.panes.get_mut(&id) else { return };
        p.account = to.clone();
        p.agreed = Some(chat);
        p.hand_to = None;
        self.remember_chat_accounts();
        self.start_pane(id, None, false);
        if self.panes.get(&id).is_some_and(|p| p.live.is_some()) {
            self.show_toast(format!("This chat now uses {}.", self.account_name(&to)));
        }
        self.invalidate();
    }

    fn stop_waiting(&mut self, id: u64, why: &str) -> bool {
        if let Some(p) = self.panes.get_mut(&id) {
            p.hand_to = None;
        }
        self.show_toast(why.into());
        true
    }

    /// Stops the Claude of a waiting pane when it is idle. Returns false when it still waits.
    fn try_switch(&mut self, id: u64) -> bool {
        const CHANGED: &str = "That tab has another chat now, so nothing was switched.";
        let Some(p) = self.panes.get_mut(&id) else { return true };
        let same_chat = |p: &crate::pane::Pane, s: &Switch| p.live.is_some() && p.chat_id() == Some(s.chat.as_str());
        let Some(mut sw) = p.hand_to.take() else { return true };
        if sw.stopping.is_some() {
            p.hand_to = Some(sw);
            return true;
        }
        if sw.claude.is_none() {
            if !same_chat(p, &sw) {
                return self.stop_waiting(id, CHANGED);
            }
            sw.claude = p.stats.claude.as_ref().and_then(|c| Some((c.pid, open_process(c.pid)?)));
        }
        let Some((pid, process)) = &sw.claude else {
            p.hand_to = Some(sw); // Claude just starts
            return false;
        };
        if p.live.is_none() || ended(process, 0) {
            return self.stop_waiting(id, "Claude stopped in that tab, so nothing was switched.");
        }
        // Read Claude's status now: the last one can be a second old. When its file is just
        // being written, look again in a second.
        let now = crate::procmon::read_session(&dir_of(&p.account), *pid).filter(|c| !c.session_id.is_empty());
        if now.as_ref().is_some_and(|c| c.session_id != sw.chat) {
            return self.stop_waiting(id, CHANGED);
        }
        if now.is_none_or(|c| c.status == "busy" || c.status == "asking") {
            p.hand_to = Some(sw);
            return false;
        }
        if self.runs_elsewhere(id, &sw.chat) {
            return self.stop_waiting(id, OPEN_ELSEWHERE);
        }
        let Some(p) = self.panes.get_mut(&id) else { return true };
        let title = p.display_title();
        p.closing = true;
        p.live = None; // stops Claude and everything it started
        p.closing = false;
        p.stats = Default::default();
        p.prev_status = None;
        p.idle_since = None;
        p.resumed = None;
        p.dormant = Some(Dormant { claude_session: Some(sw.chat.clone()), claude_name: Some(title), ..Default::default() });
        self.targets.lock().unwrap().retain(|t| t.0 != id);
        // Another thread waits for it to end, so the window never stands still.
        let state = Arc::new(AtomicU8::new(STOPPING));
        sw.stopping = Some(state.clone());
        if let Some((pid, process)) = sw.claude.take() {
            let told = state.clone();
            let wait = std::thread::Builder::new().name("switch".into()).spawn(move || {
                told.store(if ended(&process, 3000) { ENDED } else { STILL_THERE }, Ordering::Release);
                crate::pane::wake();
            });
            if wait.is_err() {
                state.store(STILL_THERE, Ordering::Release);
            }
            // Until it has ended, the chat counts as open there (Enter asks first).
            if let Some(d) = &mut p.dormant {
                d.elsewhere = Some(pid);
            }
        }
        p.hand_to = Some(sw);
        self.invalidate();
        true
    }

    /// The account pane `id` is being switched to right now: its old Claude is ending.
    pub fn switching_to(&self, id: u64) -> Option<String> {
        self.panes.get(&id)?.hand_to.as_ref().filter(|s| s.stopping.is_some()).map(|s| self.account_name(&s.to))
    }

    /// The old Claude of a switch has ended: start the chat with the new account.
    pub fn finish_switches(&mut self) {
        let done = |p: &crate::pane::Pane| {
            let state = p.hand_to.as_ref()?.stopping.as_ref()?.load(Ordering::Acquire);
            (state != STOPPING).then_some((p.id, state))
        };
        let ready: Vec<(u64, u8)> = self.panes.values().filter_map(done).collect();
        for (id, state) in ready {
            let Some(p) = self.panes.get_mut(&id) else { continue };
            let Some(sw) = p.hand_to.take() else { continue };
            if state == ENDED {
                if let Some(d) = &mut p.dormant {
                    d.elsewhere = None;
                }
                self.start_with(id, sw.chat, sw.to);
            } else {
                self.show_toast("The old Claude did not stop, so nothing was switched. Press Enter in the tab to go on.".into());
            }
        }
    }

    /// Once a second, with Claude's new status: switch the chats that wait for it, and
    /// remember which account each chat uses.
    pub fn accounts_tick(&mut self) {
        if !self.several() {
            return;
        }
        let waiting: Vec<u64> = self.panes.values().filter(|p| p.hand_to.is_some()).map(|p| p.id).collect();
        for id in waiting {
            self.try_switch(id);
        }
        self.remember_chat_accounts();
    }

    fn remember_chat_accounts(&mut self) {
        let list = self.panes.values().filter_map(|p| Some((p.live.is_some(), p.id, p.chat_id()?.to_string(), p.account.clone()))).collect();
        if note_accounts(&mut self.chat_accounts, list) {
            write_json("chat_accounts.json", &self.chat_accounts);
        }
    }

    // ---------------- the box for a name ----------------

    /// Keys while the box is open. Returns true when used (letters come as characters).
    pub fn name_box_key(&mut self, vk: u16, ctrl: bool) -> bool {
        use crate::input::*;
        let hwnd = self.hwnd;
        let Some(b) = &mut self.ui.name_box else { return false };
        match vk {
            VK_ESCAPE => self.ui.name_box = None,
            VK_RETURN => self.name_box_ok(),
            VK_BACK => {
                b.error = None;
                if ctrl {
                    b.text.clear();
                } else {
                    b.text.pop();
                }
            }
            0x56 if ctrl => {
                let pasted = crate::win::clipboard_text(hwnd).unwrap_or_default();
                self.name_box_char(pasted.lines().next().unwrap_or(""));
            }
            _ => return ctrl,
        }
        self.invalidate();
        true
    }

    pub fn name_box_char(&mut self, s: &str) -> bool {
        let Some(b) = &mut self.ui.name_box else { return false };
        for c in s.chars().filter(|c| !c.is_control()) {
            if b.text.chars().count() < MAX_NAME {
                b.text.push(c);
                b.error = None;
            }
        }
        self.invalidate();
        true
    }

    /// A press while the box is open: its buttons, or outside to close it.
    pub fn name_box_mouse_down(&mut self, x: f32, y: f32) -> bool {
        let Some(b) = &self.ui.name_box else { return false };
        if b.ok.contains(x, y) {
            self.name_box_ok();
        } else if b.cancel.contains(x, y) || !b.card.contains(x, y) {
            self.ui.name_box = None;
        }
        self.invalidate();
        true
    }

    pub fn paint_name_box(&mut self) {
        let Some(mut b) = self.ui.name_box.take() else { return };
        let g = &self.gfx;
        let s = g.scale;
        let (w, h) = self.client();
        g.fill_a(Rect::new(0.0, 0.0, w, h), BAR, 0.55);
        let new = b.account.is_none();
        let (title, ok): (&str, &str) = if new { ("Add a Claude account", "Add account") } else { ("Rename account", "Rename") };
        let about: &[&str] = if new {
            &["Claude opens next and asks you to sign in. In your browser,", "pick the account you want here. You do this only once."]
        } else {
            &["Only the name in Grace changes."]
        };
        let pad = 24.0 * s;
        let line = 20.0 * s;
        let cw = (440.0 * s).min(w - 32.0 * s).round();
        let ch = (pad + 24.0 * s + 8.0 * s + about.len() as f32 * line + 16.0 * s + 36.0 * s + 6.0 * s + line + 16.0 * s + 32.0 * s + 20.0 * s).round();
        // A little above the middle, where the eye rests.
        let card = Rect::new(((w - cw) / 2.0).round(), ((h - ch) * 0.4).max(self.bar_h()).round(), cw, ch);
        g.float(card, 12.0 * s, CARD, BORDER);
        let (x, iw) = (card.x + pad, cw - 2.0 * pad);
        let mut y = card.y + pad;
        g.text(title, &g.heads[1], Rect::new(x, y, iw, 24.0 * s), HEAD_TEXT);
        y += 32.0 * s;
        for l in about {
            g.text(l, &g.ui, Rect::new(x, y, iw, line), TEXT_DIM.mix(TEXT, 0.4));
            y += line;
        }
        y = (y + 16.0 * s).round();
        let field = Rect::new(x, y, iw, 36.0 * s);
        g.round(field, 8.0 * s, BAR, 1.0);
        g.outline(field, 8.0 * s, if b.error.is_some() { RED } else { ACCENT.mix(BG, 0.35) }, 1.0);
        let inside = Rect::new(field.x + 12.0 * s, field.y, field.w - 24.0 * s, field.h);
        g.text(&format!("{}▏", b.text), &g.ui, inside, HEAD_TEXT);
        if b.text.is_empty() {
            g.text("Work, Personal, a client's name…", &g.ui, Rect::new(inside.x + 8.0 * s, inside.y, inside.w - 8.0 * s, inside.h), TEXT_DIM);
        }
        y = field.bottom() + 6.0 * s;
        // Under the field: what is wrong, or where the account will live.
        let name = b.text.trim();
        if let Some(e) = &b.error {
            g.text(e, &g.ui_small, Rect::new(x, y, iw, line), RED);
        } else if new && !name.is_empty() {
            let (dir, back) = self.new_folder(name, &b.old);
            let label = if back { "You had it before. Its folder" } else { "Its folder" };
            let mut text = format!("{label}: {}", dir.display());
            if g.measure(&text, &g.ui_small) > iw {
                // The end is the part that says something.
                text = format!("{label}: …\\{}", crate::folders::short_name(&dir.to_string_lossy()));
            }
            g.text(&text, &g.ui_small, Rect::new(x, y, iw, line), TEXT_DIM);
        }
        let bh = (32.0 * s).round();
        let by = (card.bottom() - 20.0 * s - bh).round();
        let ow = (g.measure(ok, &g.ui_bold) + 32.0 * s).round();
        let kw = (g.measure("Cancel", &g.ui) + 32.0 * s).round();
        b.ok = Rect::new(card.right() - pad - ow, by, ow, bh);
        b.cancel = Rect::new(b.ok.x - 8.0 * s - kw, by, kw, bh);
        let (mx, my) = self.ui.mouse;
        let label = |r: Rect, t: &str, f: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat, c: Rgb| {
            let tw = g.measure(t, f);
            g.text(t, f, Rect::new((r.cx() - tw / 2.0).round(), r.y, tw + 2.0, r.h), c);
        };
        let hot = b.cancel.contains(mx, my);
        g.round(b.cancel, 8.0 * s, if hot { TAB_EDGE } else { TAB_ON }, 1.0);
        label(b.cancel, "Cancel", &g.ui, if hot { HEAD_TEXT } else { TEXT });
        if name.is_empty() {
            g.round(b.ok, 8.0 * s, TAB_ON, 1.0);
            label(b.ok, ok, &g.ui_bold, TEXT_DIM);
        } else {
            g.round(b.ok, 8.0 * s, if b.ok.contains(mx, my) { ACCENT } else { ACCENT.mix(BG, 0.16) }, 1.0);
            label(b.ok, ok, &g.ui_bold, BAR);
        }
        b.card = card;
        self.ui.name_box = Some(b);
    }

    /// The name of the account a tab's chat uses, or "→ name" while it waits to switch there.
    /// None for the normal account, or when there is only that one.
    pub fn account_word(&self, i: usize) -> Option<String> {
        let p = self.chat_pane(i).filter(|_| self.several())?;
        let id = p.hand_to.as_ref().map_or(&p.account, |s| &s.to);
        let acc = &self.accounts[self.account_ix(id)?];
        match &p.hand_to {
            Some(_) => Some(format!("→ {}", acc.name)),
            None => (!id.is_empty()).then(|| acc.name.clone()),
        }
    }

    /// The account's name at the end of a tab or a row, in small quiet letters. The normal
    /// account has none: it is what you expect. It stands between `left` (where the title
    /// starts) and `right`, and leaves the title whole, or at least `keep` wide. Returns the
    /// room it took.
    pub fn paint_account(&self, i: usize, left: f32, right: f32, cy: f32, keep: f32, under: Rgb, a: f32) -> f32 {
        if !self.several() {
            return 0.0;
        }
        let Some(p) = self.chat_pane(i) else { return 0.0 };
        // Waiting to switch: say where it goes.
        let id = p.hand_to.as_ref().map_or(&p.account, |s| &s.to);
        let Some(acc) = self.account_ix(id).map(|k| &self.accounts[k]) else { return 0.0 };
        if id.is_empty() && p.hand_to.is_none() {
            return 0.0;
        }
        let g = &self.gfx;
        let s = g.scale;
        let Some(text) = self.account_word(i) else { return 0.0 };
        let w = (g.measure(&text, &g.ui_small) + 2.0).min(90.0 * s).ceil();
        let rest = right - left - w - 8.0 * s;
        if rest < keep && rest < g.measure(&self.tab_title(i), &g.ui_bold) {
            return 0.0;
        }
        let ink = COLORS[acc.color % COLORS.len()].1.mix(HEAD_TEXT, 0.4);
        g.text(&text, &g.ui_small, Rect::new(right - w, cy - 8.0 * s, w, 16.0 * s), under.mix(ink, 0.85 * a));
        w + 8.0 * s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake Claude folder with one chat, one skill and settings.
    fn normal(test: &str) -> (PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("grace-accounts-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let n = base.join(".claude");
        std::fs::create_dir_all(n.join("projects").join("p")).unwrap();
        std::fs::write(n.join("projects").join("p").join("chat.jsonl"), "{}\n").unwrap();
        std::fs::create_dir_all(n.join("skills").join("one")).unwrap();
        std::fs::write(n.join("settings.json"), r#"{"tui": "fullscreen"}"#).unwrap();
        std::fs::write(n.join(".credentials.json"), "not a real login").unwrap();
        std::fs::write(n.join(".claude.json"), "not a real login").unwrap();
        (base, n)
    }

    #[test]
    fn a_new_account_shares_chats_and_never_the_login() {
        let (base, n) = normal("new");
        let (work, back) = folder_for("Work", &n, &[], &[]);
        assert_eq!((&work, back), (&base.join(".claude-work"), false));
        prepare(&work, &n).unwrap();
        assert!(work.join("projects").join("p").join("chat.jsonl").exists(), "the same chats");
        assert!(work.join("skills").join("one").is_dir());
        assert!(!work.join("agents").exists(), "only what the normal account has");
        assert!(!work.join(".credentials.json").exists() && !work.join(".claude.json").exists());
        assert!(std::fs::read_to_string(work.join("CLAUDE.md")).unwrap().starts_with('@'));
        assert_eq!(serde_json::Value::from(read_settings(&work).unwrap().unwrap()), serde_json::json!({"tui": "fullscreen", "cleanupPeriodDays": 30}));
        // A chat written through the new account is in the normal folder too.
        std::fs::write(work.join("projects").join("p").join("new.jsonl"), "{}\n").unwrap();
        assert!(n.join("projects").join("p").join("new.jsonl").exists());
        // Again: adds what is new, keeps what you changed.
        std::fs::create_dir_all(n.join("agents")).unwrap();
        std::fs::write(work.join("settings.json"), "{}").unwrap();
        prepare(&work, &n).unwrap();
        assert!(work.join("agents").is_dir());
        assert_eq!(std::fs::read_to_string(work.join("settings.json")).unwrap(), "{}");
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn deleting_a_link_never_deletes_the_chats() {
        let (base, n) = normal("delete");
        let chat = n.join("projects").join("p").join("chat.jsonl");
        let (a, b) = (base.join(".claude-a"), base.join(".claude-b"));
        prepare(&a, &n).unwrap();
        prepare(&b, &n).unwrap();
        std::fs::remove_dir(a.join("projects")).unwrap();
        assert!(!a.join("projects").exists() && chat.exists(), "only the link went");
        // Even when somebody deletes the whole account folder.
        std::fs::remove_dir_all(&b).unwrap();
        assert!(!b.exists() && chat.exists() && n.join("skills").join("one").is_dir());
        // And as Explorer and `rmdir /s` do it.
        prepare(&b, &n).unwrap();
        assert!(std::process::Command::new("cmd").args(["/c", "rmdir", "/s", "/q"]).arg(&b).status().unwrap().success());
        assert!(!b.exists() && chat.exists() && n.join("skills").join("one").is_dir());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_shared_folder_is_read_once() {
        let (base, n) = normal("once");
        let (a, own) = (base.join(".claude-a"), base.join(".claude-own"));
        prepare(&a, &n).unwrap();
        std::fs::create_dir_all(own.join("projects")).unwrap();
        let list = [&n, &a, &own, &base.join("missing")].iter().map(|d| d.join("projects")).collect();
        assert_eq!(distinct(list), [n.join("projects"), own.join("projects")]);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn folder_names() {
        assert_eq!(slug("Work (EU)"), "work-eu");
        assert_eq!(slug("  Tom & Co. "), "tom-co");
        assert_eq!((slug("日本"), slug("中国"), slug("Büro")), ("日本".into(), "中国".into(), "büro".into()));
        assert_eq!(slug("!?"), "account");
        let (base, n) = normal("names");
        let at = |s: &str| base.join(s);
        let account = |name: &str, dir: PathBuf| Account { name: name.into(), dir: dir.to_string_lossy().into(), ..Default::default() };
        prepare(&at(".claude-work"), &n).unwrap();
        // A folder that is there belongs to somebody else, also when it looks like an account.
        assert_eq!(folder_for("work", &n, &[], &[]), (at(".claude-work-2"), false));
        assert_eq!(folder_for("!?", &n, &[], &[account("日本", at(".claude-work"))]), (at(".claude-account"), false));
        // Only the account you removed gets it back, by the name it had last.
        let old = [account("Acme", at(".claude-work"))];
        assert_eq!(folder_for(" acme ", &n, &[], &old), (at(".claude-work"), true));
        assert_eq!(folder_for("Work", &n, &[], &old), (at(".claude-work-2"), false));
        let used = [at(".CLAUDE-work").to_string_lossy().to_string()];
        assert_eq!(folder_for("Acme", &n, &used, &old), (at(".claude-acme"), false), "in use");
        assert_eq!(folder_for("Gone", &n, &[], &[account("Gone", at(".claude-x"))]), (at(".claude-gone"), false), "its folder was deleted");
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn only_harmless_settings_are_copied() {
        let from = serde_json::json!({
            "apiKeyHelper": "x", "awsAuthRefresh": "x", "awsCredentialExport": "x", "gcpAuthRefresh": "x", "otelHeadersHelper": "x",
            "customHeadersHelper": "x", "forceLoginMethod": "console", "forceLoginOrgUUID": "x", "forceLoginGatewayUrl": "x",
            "env": {"FOO": "1"}, "hooks": {}, "statusLine": {}, "enabledPlugins": {}, "extraKnownMarketplaces": {}, "someNewSetting": "x",
            "tui": "fullscreen", "model": "opus", "cleanupPeriodDays": 5,
            "permissions": {"allow": ["Bash(curl -H 'key: x')"], "deny": ["Read(.env)"], "defaultMode": "plan"},
            "sandbox": {"enabled": true, "credentials": {}, "network": {}},
        });
        let to = settings_to_copy(from.as_object().unwrap());
        assert_eq!(Value::from(to), serde_json::json!({
            "tui": "fullscreen", "model": "opus", "permissions": {"deny": ["Read(.env)"], "defaultMode": "plan"}, "sandbox": {"enabled": true},
        }));
        let arn = serde_json::json!({"model": "arn:aws:bedrock:x"});
        assert!(settings_to_copy(arn.as_object().unwrap()).is_empty(), "a model of one provider");
        for k in COPIED {
            assert!(!is_login_var(k) && !["env", "hooks"].contains(k) && !k.ends_with("Helper") && !k.starts_with("forceLogin"), "{k}");
        }
    }

    #[test]
    fn an_account_never_deletes_chats_another_one_keeps() {
        let (base, n) = normal("keep");
        let (a, b, own) = (base.join(".claude-a"), base.join(".claude-b"), base.join(".claude-own"));
        let set = |d: &Path, s: &str| std::fs::write(d.join("settings.json"), s).unwrap();
        let all = [n.clone(), a.clone(), b.clone(), own.clone()];
        // With the invisible mark (BOM) some editors write.
        set(&n, "\u{feff}{\"cleanupPeriodDays\": 365}");
        prepare(&a, &n).unwrap();
        assert_eq!(keeps_days(&a), Ok(365), "from the start");
        for small in [r#"{"cleanupPeriodDays": 5, "tui": "x"}"#, r#"{"tui": "x"}"#] {
            set(&a, small);
            assert_eq!(keep_long_enough(&a, &all), Ok(Some(365)));
            assert_eq!(Value::from(read_settings(&a).unwrap().unwrap()), serde_json::json!({"cleanupPeriodDays": 365, "tui": "x"}));
        }
        // Another extra account keeps them longer: this one too. The normal file never changes.
        prepare(&b, &n).unwrap();
        set(&b, r#"{"cleanupPeriodDays": 4000}"#);
        assert_eq!(keep_long_enough(&a, &all), Ok(Some(4000)));
        assert_eq!(std::fs::read_to_string(n.join("settings.json")).unwrap(), "\u{feff}{\"cleanupPeriodDays\": 365}");
        // A folder with chats of its own is not our business.
        std::fs::create_dir_all(own.join("projects")).unwrap();
        assert_eq!(keep_long_enough(&own, &all), Ok(None));
        // Errors in a file: a new account is not made, and an old one keeps what it has.
        set(&n, "{ not json");
        let c = base.join(".claude-c");
        assert!(prepare(&c, &n).unwrap_err().contains("error in") && !c.exists());
        assert_eq!(keep_long_enough(&a, &all), Ok(Some(4000)));
        set(&a, "{ not json");
        assert!(keep_long_enough(&a, &all).is_err() && std::fs::read_to_string(a.join("settings.json")).unwrap() == "{ not json");
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn two_tabs_with_one_chat_do_not_fight() {
        let row = |live, pane, account: &str| (live, pane, "chat".to_string(), account.to_string());
        let mut known = HashMap::new();
        assert!(note_accounts(&mut known, vec![row(true, 1, "work"), row(false, 2, "client")]));
        assert_eq!(known["chat"], "work", "the one that runs counts");
        assert!(!note_accounts(&mut known, vec![row(false, 2, "client"), row(true, 1, "work")]), "nothing new: no file is written");
        assert!(note_accounts(&mut known, vec![row(true, 1, "")]) && known.is_empty());
        assert!(!note_accounts(&mut known, vec![row(true, 1, "")]));
    }

    #[test]
    fn login_variables() {
        for k in ["ANTHROPIC_API_KEY", "anthropic_auth_token", "ANTHROPIC_BASE_URL", "ANTHROPIC_CUSTOM_HEADERS", "ANTHROPIC_PROFILE", "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "CLAUDE_CODE_USE_FOUNDRY", "CLAUDE_CODE_SKIP_BEDROCK_AUTH", "CLAUDE_CODE_OAUTH_TOKEN"] {
            assert!(is_login_var(k), "{k}");
        }
        for k in ["PATH", "ANTHROPIC_MODEL", "CLAUDE_CODE_USE_POWERSHELL_TOOL", "CLAUDE_CODE_MAX_OUTPUT_TOKENS", "AWS_PROFILE", "GITHUB_TOKEN"] {
            assert!(!is_login_var(k), "{k}");
        }
    }

    #[test]
    fn only_other_accounts_lose_the_login_variables() {
        let k = "CLAUDE_CODE_OAUTH_TOKEN"; // nothing else in the tests uses it
        unsafe { std::env::set_var(k, "fake") };
        {
            let _h = hide_logins("");
            assert!(std::env::var_os(k).is_some(), "the normal account stays as it was");
        }
        {
            let _h = hide_logins("C:\\x\\.claude-work");
            assert!(std::env::var_os(k).is_none());
        }
        assert_eq!(std::env::var(k).unwrap(), "fake", "back for the next tab");
        unsafe { std::env::remove_var(k) };

        let mut env = HashMap::new();
        add_env(&mut env, "", false);
        assert!(env.is_empty(), "nothing new for the normal account");
        add_env(&mut env, "C:\\x\\.claude-work", true);
        assert_eq!(env["CLAUDE_CONFIG_DIR"], "C:\\x\\.claude-work");
        assert_eq!(env["CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG"], "1");
    }

    #[test]
    fn menu_ids_do_not_meet() {
        assert!(CHROME_BASE + MAX_ACCOUNTS as u32 * 100 <= ADD);
        assert!(BLOCK + MAX_ACCOUNTS as u32 * 100 <= PICK_BASE);
        assert!(MAX_ACCOUNTS <= 100 && COLOR + (COLORS.len() as u32) < 100);
    }
}
