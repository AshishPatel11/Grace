//! Share a dev server ("localhost:3000") with a link.
//!
//! Microsoft's free `devtunnel` tool does the work: it makes an https address that leads to
//! the port on this PC. Grace only starts the tool, reads the link it prints, and stops it.
//!
//! - Private is the normal way: only the account that is signed in can open the link.
//!   Public (anyone with the link) needs a second click, after a warning.
//! - Sharing stops when you stop it, when its tab closes or sleeps, when Grace closes, when
//!   another tab takes the port, or when the dev server was gone for 30 seconds.
//! - The tool runs in a job object, so Windows ends it with Grace, also after a crash.
//! - The tool leaves its tunnel on your account for 30 days when it is ended, and an account can
//!   have only 10. So Grace marks its tunnels (`label`, `new_run`) and deletes them (`tidy`).
//! - Sign-in is the tool's own: it opens the browser. Grace never reads the account or its
//!   tokens, and never writes a link to the log.
//!
//! Finding and starting the tool can take seconds, so it runs on its own thread, which sends
//! `AppEvent::Share`. The card with the link is in `sharecard.rs`, the chip in `toolbar.rs`.

use std::io::BufRead;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, SetHandleInformation, GENERIC_READ, HANDLE, HANDLE_FLAGS, HANDLE_FLAG_INHERIT, WAIT_OBJECT_0};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::JobObjects::{
    CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
};
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::Threading::*;

use crate::app::{App, Deferred, MenuCtx};
use crate::menu::Ink;
use crate::pane::AppEvent;

/// How long the dev server may be gone (a restart) before sharing stops.
const GONE: Duration = Duration::from_secs(30);
/// The tool must give a link within this time.
const SLOW: Duration = Duration::from_secs(60);
/// The link is there but the tool did not say "ready": show it after this time.
const READY_AFTER: Duration = Duration::from_secs(3);
/// How long the sign-in in the browser may take.
const SIGN_IN: Duration = Duration::from_secs(300);
/// How long one question to the tool may take while Grace tidies up.
const TIDY: Duration = Duration::from_secs(20);
/// So many tunnels can one account have.
const MOST: usize = 10;
/// The command the "Install" button runs, in a tab where you can read and answer it.
pub const INSTALL: &str = "winget install --id Microsoft.devtunnel -e";

/// What you can do with a port in its menu (`MenuCtx::Port`).
const P_OPEN: u32 = 1;
const P_COPY: u32 = 2;
const P_SHARE: u32 = 3;
const P_COPY_LINK: u32 = 4;
const P_OPEN_LINK: u32 = 5;
const P_PUBLIC: u32 = 6;
const P_PRIVATE: u32 = 7;
const P_STOP: u32 = 8;

/// How it is shared, for the top of its menu (the card has room for more words).
pub fn in_short(s: Option<&Share>) -> &'static str {
    match s {
        Some(s) if s.url().is_some() && s.gone.is_some() => "Shared, but the site is off",
        Some(s) if s.url().is_some() && s.public => "Shared with anyone",
        Some(s) if s.url().is_some() => "Shared, only for you",
        Some(s) if s.working() => crate::sharecard::status(Some(s)),
        _ => "Only on this PC",
    }
}

/// The buttons at the top of a port's menu.
pub fn quick(s: Option<&Share>) -> Vec<(u32, String)> {
    let on: &[(u32, &str)] = &[(P_COPY_LINK, "Copy link"), (P_OPEN_LINK, "Open link"), (P_STOP, "Stop")];
    let off: &[(u32, &str)] = &[(P_OPEN, "Open"), (P_COPY, "Copy address"), (P_SHARE, "Share…")];
    let list = if s.is_some_and(|s| s.url().is_some()) { on } else { off };
    list.iter().map(|(i, n)| (*i, n.to_string())).collect()
}

/// The icon of a line in that menu.
pub fn ink(id: u32) -> Ink {
    match id {
        P_OPEN | P_OPEN_LINK => Ink::Glyph('\u{E8A7}'),
        P_COPY | P_COPY_LINK => Ink::Glyph('\u{E8C8}'),
        P_SHARE => Ink::Share,
        P_PUBLIC => Ink::Glyph('\u{E774}'),
        P_PRIVATE => Ink::Glyph('\u{E72E}'),
        P_STOP => Ink::Glyph('\u{E711}'),
        _ => Ink::None,
    }
}

/// The account kinds the tool can sign in with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    GitHub,
    Microsoft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// The tool runs and has not given a link yet.
    Starting,
    /// The tool is not on this PC.
    Missing,
    /// `tried`: a sign-in just ended without an account.
    SignedOut { tried: bool },
    SigningIn,
    On(String),
    /// One plain sentence.
    Failed(String),
}

/// What the tool's thread says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    Missing,
    SignedOut,
    SignInFailed,
    /// Signed in; the tool starts now.
    SignedIn,
    Link(String),
    Ready,
    Failed(String),
}

/// `run` tells the news of the tool that runs now from the news of one stopped before.
pub struct ShareEvent {
    port: u16,
    run: u64,
    news: News,
}

/// Who listens on a shared port now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Server {
    Here,
    /// Nobody in its tab.
    Gone,
    /// A program in another tab.
    Elsewhere,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Tick {
    Same,
    Changed,
    /// Sharing must end, and why.
    End(&'static str),
}

/// One shared port.
pub struct Share {
    pub port: u16,
    pub pane: u64,
    pub public: bool,
    pub state: State,
    /// Since when nobody listens on the port.
    pub gone: Option<Instant>,
    run: u64,
    /// When the tool was started.
    since: Instant,
    /// The link, before the tool says that it works.
    link: Option<(String, Instant)>,
    /// The tool's process: ends when this is dropped.
    job: Option<Arc<Job>>,
}

impl Share {
    fn new(pane: u64, port: u16, public: bool, run: u64) -> Share {
        Share { port, pane, public, state: State::Starting, gone: None, run, since: Instant::now(), link: None, job: None }
    }

    /// The link, when it works.
    pub fn url(&self) -> Option<&str> {
        match &self.state {
            State::On(u) => Some(u),
            _ => None,
        }
    }

    /// The tool runs, or is about to.
    pub fn working(&self) -> bool {
        matches!(self.state, State::Starting | State::SigningIn | State::On(_))
    }

    /// News from the tool. Returns true when something on screen changes.
    fn news(&mut self, run: u64, news: News) -> bool {
        // From a tool that was stopped or started again since.
        if run != self.run {
            return false;
        }
        let next = match news {
            News::Link(u) if self.state == State::Starting => {
                self.link = Some((u, Instant::now()));
                return false;
            }
            // The tool can come back from a lost connection by itself: same link.
            News::Link(_) => return false,
            News::Ready => match (&self.state, self.link.take()) {
                (State::Starting, Some((u, _))) => State::On(u),
                _ => return false,
            },
            News::Missing => State::Missing,
            News::SignedOut => State::SignedOut { tried: false },
            News::SignInFailed => State::SignedOut { tried: true },
            News::SignedIn => {
                self.since = Instant::now();
                State::Starting
            }
            News::Failed(why) => State::Failed(why),
        };
        let changed = self.state != next;
        self.state = next;
        if !self.working() {
            self.end_tool();
        }
        changed
    }

    fn end_tool(&mut self) {
        if let Some(j) = self.job.take() {
            j.stop();
        }
    }

    /// Once a second.
    fn tick(&mut self, now: Instant, server: Server) -> Tick {
        if self.state == State::Starting {
            if self.link.as_ref().is_some_and(|(_, t)| now.saturating_duration_since(*t) >= READY_AFTER) {
                self.state = State::On(self.link.take().unwrap().0);
                return Tick::Changed;
            }
            if self.link.is_none() && now.saturating_duration_since(self.since) >= SLOW {
                self.end_tool();
                self.state = State::Failed("The tool did not give a link within a minute. Check the internet connection.".into());
                return Tick::Changed;
            }
        }
        if !self.working() {
            return Tick::Same;
        }
        match server {
            // The link must never lead to something else than what was shared.
            Server::Elsewhere => Tick::End("another tab uses this port now"),
            Server::Here => {
                if self.gone.take().is_some() {
                    Tick::Changed
                } else {
                    Tick::Same
                }
            }
            Server::Gone => match self.gone {
                None => {
                    self.gone = Some(now);
                    Tick::Changed
                }
                Some(t) if now.saturating_duration_since(t) >= GONE => Tick::End("the site was off for 30 seconds"),
                Some(_) => Tick::Same,
            },
        }
    }
}

// ---------------- the tool's process ----------------

/// A job object with the tool in it. Windows ends everything in it when the last handle is
/// closed, and that also happens when Grace crashes or is ended by force.
struct Job {
    h: HANDLE,
    stopped: AtomicBool,
}

unsafe impl Send for Job {}
unsafe impl Sync for Job {}

impl Job {
    /// `lets_go`: what the tool starts stays out of the job. For the sign-in: a browser that
    /// the tool opens must not close with it.
    fn new(lets_go: bool) -> windows::core::Result<Job> {
        unsafe {
            let job = Job { h: CreateJobObjectW(None, PCWSTR::null())?, stopped: AtomicBool::new(false) };
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if lets_go {
                info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
            }
            SetInformationJobObject(job.h, JobObjectExtendedLimitInformation, &info as *const _ as *const _, size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32)?;
            Ok(job)
        }
    }

    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        unsafe {
            let _ = TerminateJobObject(self.h, 1);
        }
    }

    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.h);
        }
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        self.end_tool();
    }
}

/// Starts the tool without a window, already inside `job` (there is no moment in which it
/// runs outside). Returns the process and what it prints.
fn launch(exe: &Path, args: &[&str], job: &Job) -> windows::core::Result<(OwnedHandle, std::fs::File)> {
    // Only quotes and spaces matter here: the arguments are ours, the path is a real file's.
    let cmd = std::iter::once(format!("\"{}\"", exe.display())).chain(args.iter().map(|a| a.to_string())).collect::<Vec<_>>().join(" ");
    let mut cmd: Vec<u16> = cmd.encode_utf16().chain(Some(0)).collect();
    // Not the project's folder: a program that runs in a folder keeps it from being deleted.
    let home: Vec<u16> = std::env::temp_dir().to_string_lossy().encode_utf16().chain(Some(0)).collect();
    unsafe {
        let shared = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, bInheritHandle: true.into(), ..Default::default() };
        let own = |h: HANDLE| OwnedHandle::from_raw_handle(h.0);
        let raw = |h: &OwnedHandle| HANDLE(h.as_raw_handle());
        let (mut r, mut w) = (HANDLE::default(), HANDLE::default());
        CreatePipe(&mut r, &mut w, Some(&shared), 0)?;
        let (r, w) = (own(r), own(w));
        SetHandleInformation(raw(&r), HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0))?;
        let nul = own(CreateFileW(w!("NUL"), GENERIC_READ.0, FILE_SHARE_READ | FILE_SHARE_WRITE, Some(&shared), OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None)?);

        let mut size = 0;
        let _ = InitializeProcThreadAttributeList(None, 2, None, &mut size);
        let mut room = vec![0u64; size.div_ceil(8)];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(room.as_mut_ptr() as *mut _);
        InitializeProcThreadAttributeList(Some(list), 2, None, &mut size)?;
        let (handles, jobs) = ([raw(&w), raw(&nul)], [job.h]);
        let set = |what: u32, v: &[HANDLE]| UpdateProcThreadAttribute(list, 0, what as usize, Some(v.as_ptr() as *const _), size_of_val(v), None, None);
        let ready = set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &handles).and_then(|_| set(PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs));
        let mut si = STARTUPINFOEXW { lpAttributeList: list, ..Default::default() };
        si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        si.StartupInfo.hStdInput = raw(&nul);
        si.StartupInfo.hStdOutput = raw(&w);
        si.StartupInfo.hStdError = raw(&w);
        let mut pi = PROCESS_INFORMATION::default();
        let flags = CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT;
        let made = ready.and_then(|_| CreateProcessW(PCWSTR::null(), Some(PWSTR(cmd.as_mut_ptr())), None, None, true, flags, None, PCWSTR(home.as_ptr()), &si.StartupInfo, &mut pi));
        DeleteProcThreadAttributeList(list);
        made?;
        let _ = CloseHandle(pi.hThread);
        Ok((own(pi.hProcess), std::fs::File::from(r)))
    }
}

/// How a run of the tool ended.
enum End {
    /// It ended by itself, with this code.
    Code(u32),
    /// `on_line` said stop, the time was up, or it was cancelled.
    Cut,
}

/// Runs the tool to its end and gives each line it prints to `on_line` (false = end it now).
/// `cancel` is looked at once a second when it is another job than `job`.
fn run_tool(exe: &Path, args: &[&str], job: &Job, cancel: &Job, limit: Option<Duration>, mut on_line: impl FnMut(&str) -> bool) -> windows::core::Result<End> {
    let (process, out) = match launch(exe, args, job) {
        // Windows takes no new program into a job that is still ending the old ones.
        Err(_) if cancel.stopped() => return Ok(End::Cut),
        started => started?,
    };
    // Stopped while it started: `stop` found an empty job.
    if cancel.stopped() {
        job.stop();
        return Ok(End::Cut);
    }
    let (tx, rx): (Sender<String>, Receiver<String>) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new().name("share-read".into()).stack_size(128 * 1024).spawn(move || {
        let mut out = std::io::BufReader::with_capacity(4096, out);
        let mut line = Vec::new();
        while matches!(out.read_until(b'\n', &mut line), Ok(n) if n > 0) {
            if tx.send(String::from_utf8_lossy(&line).trim_end().to_string()).is_err() {
                return;
            }
            line.clear();
        }
    });
    let start = Instant::now();
    let wait = |ms: u32| unsafe { WaitForSingleObject(HANDLE(process.as_raw_handle()), ms) } == WAIT_OBJECT_0;
    let mut ended = false;
    loop {
        // The end of its output is the end of the tool. The look at the process itself is for
        // the rare case that another program got hold of the output.
        match rx.recv_timeout(Duration::from_millis(if ended { 200 } else { 1000 })) {
            Ok(line) => {
                if !on_line(&line) {
                    job.stop();
                    return Ok(End::Cut);
                }
            }
            Err(RecvTimeoutError::Timeout) if ended => break,
            Err(RecvTimeoutError::Timeout) => {
                if cancel.stopped() || limit.is_some_and(|l| start.elapsed() > l) {
                    job.stop();
                    return Ok(End::Cut);
                }
                ended = wait(0);
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    if !wait(3000) || job.stopped() || cancel.stopped() {
        job.stop();
        return Ok(End::Cut);
    }
    let mut code = 0;
    unsafe { GetExitCodeProcess(HANDLE(process.as_raw_handle()), &mut code)? };
    Ok(End::Code(code))
}

/// Where the tool is: the setting, the PATH, then winget's folders (a new install is not on
/// the PATH of a program that already runs).
fn find_tool(setting: &str) -> Option<PathBuf> {
    // Tests: only this one, never the real tool.
    if let Some(p) = std::env::var_os("GRACE_DEVTUNNEL") {
        return Some(PathBuf::from(p)).filter(|p| p.is_file());
    }
    if !setting.trim().is_empty() {
        return Some(PathBuf::from(setting.trim())).filter(|p| p.is_absolute() && p.is_file());
    }
    const EXE: &str = "devtunnel.exe";
    let path = std::env::var_os("PATH").unwrap_or_default();
    // Not from a folder like ".": anyone could put a program there.
    if let Some(p) = std::env::split_paths(&path).filter(|d| d.is_absolute()).map(|d| d.join(EXE)).find(|p| p.is_file()) {
        return Some(p);
    }
    let roots = [("LOCALAPPDATA", "Microsoft\\WinGet"), ("ProgramFiles", "WinGet")];
    roots.iter().filter_map(|(v, d)| Some(PathBuf::from(std::env::var_os(v)?).join(d))).find_map(|root| {
        let link = root.join("Links").join(EXE);
        if link.is_file() {
            return Some(link);
        }
        let dirs = std::fs::read_dir(root.join("Packages")).ok()?;
        dirs.flatten().filter(|d| d.file_name().to_string_lossy().starts_with("Microsoft.devtunnel_")).map(|d| d.path().join(EXE)).find(|p| p.is_file())
    })
}

// ---------------- what the tool says ----------------

#[derive(Debug, PartialEq, Eq)]
enum Said {
    Link(String),
    Ready,
    /// It runs on, but its connection is dead for good.
    Lost,
    Other,
}

/// Reads one line of `devtunnel host`. It looks like this today, and has changed before:
///
/// ```text
/// Hosting port: 3000
/// Connect via browser: https://abcd1234.euw.devtunnels.ms:3000, https://abcd1234-3000.euw.devtunnels.ms
/// Inspect network activity: https://abcd1234-3000-inspect.euw.devtunnels.ms
/// Ready to accept connections for tunnel: happy-hill-abc1234.euw
/// ```
fn read_line(line: &str, port: u16) -> Said {
    let low = line.to_ascii_lowercase();
    if low.contains("ready to accept") {
        return Said::Ready;
    }
    if low.contains("error connecting host") {
        return Said::Lost;
    }
    let for_browser = low.contains("browser");
    let ends = format!("-{port}");
    let mut best: Option<(u8, String)> = None;
    for (at, _) in line.match_indices("https://") {
        let url: String = line[at..].chars().take_while(|c| c.is_ascii_alphanumeric() || "-._~:/?#=&%".contains(*c)).collect();
        let url = url.trim_end_matches(['/', '.', ':']);
        let host = url.strip_prefix("https://").and_then(|u| u.split(['/', '?', '#']).next()).unwrap_or("");
        let (name, host_port) = host.split_once(':').map_or((host, ""), |(n, p)| (n, p));
        let first = name.split('.').next().unwrap_or("");
        if first.is_empty() || !name.contains('.') || first.ends_with("-inspect") {
            continue;
        }
        let rank = match (name.ends_with(".devtunnels.ms"), for_browser) {
            // The usual port of https: it also works where other ports are closed.
            (true, _) if host_port.is_empty() && first.ends_with(&ends) => 3,
            (true, _) => 2,
            (false, true) => 1,
            _ => continue,
        };
        if best.as_ref().is_none_or(|(r, _)| rank > *r) {
            best = Some((rank, url.to_string()));
        }
    }
    best.map_or(Said::Other, |(_, u)| Said::Link(u))
}

/// Why the tool gave up. None = nobody is signed in.
fn reason(lines: &[String]) -> Option<String> {
    let low: Vec<String> = lines.iter().map(|l| l.to_ascii_lowercase()).collect();
    let any = |t: &str| low.iter().any(|l| l.contains(t));
    if ["anonymous does not have", "login required", "not logged in", "devtunnel user login", "login token expired"].iter().any(|t| any(t)) {
        return None;
    }
    if ["no such host is known", "name or service not known", "could not be resolved", "network is unreachable"].iter().any(|t| any(t)) {
        return Some("Microsoft's tunnel service could not be reached. Check the internet connection.".into());
    }
    let noise = ["request id", "at ", "--->", "---", "hosting port", "connect via", "inspect ", "ready to", "welcome to", "http"];
    let good = |i: &usize| !low[*i].trim().is_empty() && !noise.iter().any(|n| low[*i].trim_start().starts_with(n));
    let i = (0..lines.len()).filter(good).find(|i| low[*i].contains("error")).or_else(|| (0..lines.len()).rev().find(good));
    let Some(i) = i else { return Some("The tool stopped and did not say why.".into()) };
    // "Tunnel service error: Something went wrong. More words." -> "Something went wrong."
    let text = low[i].find("error: ").map_or(lines[i].as_str(), |at| &lines[i][at + 7..]).trim();
    let text = text.split_inclusive(". ").next().unwrap_or(text).trim().trim_end_matches('.');
    let short: String = text.chars().take(160).collect();
    let dots = if short.len() < text.len() { "…" } else { "." };
    Some(format!("The tool says: {short}{dots}"))
}

// ---------------- the tunnels on the account ----------------

/// The names of the runs that share something now. Their tunnels are never tidied away.
static RUNS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn runs() -> std::sync::MutexGuard<'static, Vec<String>> {
    RUNS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Eight letters and digits that nobody else has.
fn random() -> String {
    use std::hash::{BuildHasher, Hasher};
    format!("{:08x}", std::collections::hash_map::RandomState::new().build_hasher().finish() as u32)
}

/// The mark on every tunnel of this Grace. It is random and says nothing about you. Another PC
/// with the same account has another one, so neither deletes the tunnels of the other.
fn label() -> String {
    static LABEL: Mutex<String> = Mutex::new(String::new());
    let mut l = LABEL.lock().unwrap_or_else(|e| e.into_inner());
    if l.is_empty() {
        let file = crate::config::data_dir().join("share_id");
        let good = |t: &String| t.len() == 8 && t.bytes().all(|b| b.is_ascii_hexdigit());
        let id = std::fs::read_to_string(&file).map(|t| t.trim().to_string()).ok().filter(good).unwrap_or_else(|| {
            let new = random();
            let _ = std::fs::write(&file, &new);
            new
        });
        *l = format!("grace-{id}");
    }
    l.clone()
}

/// Runs the tool for one answer. None = it failed.
fn ask(exe: &Path, args: &[&str]) -> Option<String> {
    let job = Job::new(false).ok()?;
    let mut out = String::new();
    let end = run_tool(exe, args, &job, &job, Some(TIDY), |l| {
        out.push_str(l);
        out.push('\n');
        true
    });
    matches!(end, Ok(End::Code(0))).then_some(out)
}

/// The answer of `devtunnel list --json`. Without tunnels it holds only a warning.
fn tunnels(out: &str) -> Vec<Value> {
    let json = out.find('{').zip(out.rfind('}')).and_then(|(a, b)| out.get(a..=b));
    let v: Value = json.and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default();
    v["tunnels"].as_array().cloned().unwrap_or_default()
}

/// Which tunnels in that list can go: those with our mark that no run uses. `ended` = the run
/// that was just stopped: the service can still count its connection for a moment.
fn left_behind(list: &[Value], label: &str, ended: Option<&str>, on: &[String]) -> Vec<String> {
    let ours = |t: &&Value| t["labels"].as_array().is_some_and(|l| l.iter().any(|l| l == label));
    let free = |t: &&Value| {
        let run = t["description"].as_str().unwrap_or("");
        !on.iter().any(|r| r == run) && (Some(run) == ended || t["hostConnections"].as_u64() == Some(0))
    };
    // It goes back to the tool as an argument.
    let name = |id: &&str| id.starts_with(|c: char| c.is_ascii_alphanumeric()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b));
    list.iter().filter(ours).filter(free).filter_map(|t| t["tunnelId"].as_str()).filter(name).map(String::from).collect()
}

/// Deletes the tunnels that Grace left on the account.
fn tidy(exe: &Path, ended: Option<&str>) {
    // One after the other: two at once would delete the same ones.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let label = label();
    let Some(out) = ask(exe, &["list", "--labels", &label, "--json"]) else { return };
    let on = runs().clone();
    for id in left_behind(&tunnels(&out), &label, ended, &on) {
        ask(exe, &["delete", &id, "-f"]);
    }
}

/// The same on its own thread: it asks the service, and nobody has to wait for that.
fn tidy_soon(exe: &Path, ended: Option<String>) {
    let exe = exe.to_path_buf();
    let _ = std::thread::Builder::new().name("share-tidy".into()).stack_size(256 * 1024).spawn(move || tidy(&exe, ended.as_deref()));
}

/// The tool says "Rate limit exceeded. Please wait about a minute" for two things: too many
/// questions in a short time, and too many tunnels on the account. For the second, waiting does
/// not help.
fn at_limit(lines: &[String]) -> bool {
    lines.iter().any(|l| l.to_ascii_lowercase().contains("limit exceeded"))
}

fn why_limit(exe: &Path) -> String {
    match ask(exe, &["list", "--json"]).map(|t| tunnels(&t).len()) {
        Some(n) if n >= MOST => format!("Your account has {n} tunnels, and Microsoft allows no more. \"devtunnel list\" shows them, and \"devtunnel delete\" with a name deletes one."),
        _ => "Microsoft's tunnel service got too many requests. Wait a minute and try again.".into(),
    }
}

/// The whole way from "find the tool" to the link, on its own thread.
fn work(port: u16, public: bool, who: Option<Who>, setting: String, job: Arc<Job>, say: impl Fn(News)) {
    let Some(exe) = find_tool(&setting) else { return say(News::Missing) };
    if let Some(who) = who {
        let flag = if who == Who::GitHub { "-g" } else { "-e" };
        // Its own job: the browser it opens stays when Grace closes.
        let Ok(own) = Job::new(true) else { return say(News::SignInFailed) };
        let end = run_tool(&exe, &["user", "login", flag], &own, &job, Some(SIGN_IN), |_| true);
        if job.stopped() {
            return;
        }
        if !matches!(end, Ok(End::Code(0))) {
            return say(News::SignInFailed);
        }
        say(News::SignedIn);
    }
    // What a crash left behind, or a Grace that closed while it shared.
    tidy_soon(&exe, None);
    let mut end = host(&exe, port, public, &job, &say);
    if matches!(&end, Hosted::Ended(said) if at_limit(said)) {
        tidy(&exe, None);
        if !job.stopped() {
            end = host(&exe, port, public, &job, &say);
        }
    }
    match end {
        Hosted::Lost => say(News::Failed("The connection to Microsoft's tunnel service was lost.".into())),
        _ if job.stopped() => {}
        Hosted::NotStarted => say(News::Failed("The dev tunnels tool did not start.".into())),
        Hosted::Ended(said) if at_limit(&said) => say(News::Failed(why_limit(&exe))),
        Hosted::Ended(said) => match reason(&said) {
            None => say(News::SignedOut),
            Some(why) => say(News::Failed(why)),
        },
    }
}

/// How sharing ended.
enum Hosted {
    /// The connection is dead for good.
    Lost,
    NotStarted,
    /// With the last lines of the tool.
    Ended(Vec<String>),
}

/// Runs the tool until sharing ends, and then deletes the tunnel that it made.
fn host(exe: &Path, port: u16, public: bool, job: &Job, say: &impl Fn(News)) -> Hosted {
    let (number, label, run) = (port.to_string(), label(), format!("Grace-{}", random()));
    let mut args = vec!["host", "-p", &number, "--protocol", "http", "--labels", &label, "--description", &run];
    if public {
        args.push("--allow-anonymous");
    }
    runs().push(run.clone());
    let mut said: Vec<String> = Vec::new();
    let (mut lost, mut made) = (false, false);
    let end = run_tool(exe, &args, job, job, None, |line| {
        match read_line(line, port) {
            Said::Link(u) => {
                made = true;
                say(News::Link(u));
            }
            Said::Ready => say(News::Ready),
            Said::Lost => {
                lost = true;
                return false;
            }
            Said::Other => {
                // The last few lines, for the reason when it stops.
                if said.len() == 40 {
                    said.remove(0);
                }
                said.push(line.to_string());
            }
        }
        true
    });
    runs().retain(|r| *r != run);
    // Also when it was stopped before it gave a link: the tunnel can be there already.
    if made || job.stopped() {
        tidy_soon(exe, Some(run));
    }
    match end {
        _ if lost => Hosted::Lost,
        Err(_) => Hosted::NotStarted,
        Ok(_) => Hosted::Ended(said),
    }
}

// ---------------- the window ----------------

impl App {
    /// Is a site of these panes shared now, and with whom? In two words, for the sidebar.
    pub fn shared_word(&self, of: impl Fn(u64) -> bool) -> Option<&'static str> {
        let mut on = self.shares.iter().filter(|s| s.url().is_some() && of(s.pane)).peekable();
        on.peek()?;
        Some(if on.any(|s| s.public) { "Shared with anyone" } else { "Shared, only for you" })
    }

    pub fn share_of(&self, port: u16) -> Option<&Share> {
        self.shares.iter().find(|s| s.port == port)
    }

    /// Starts sharing `port`, or starts it again in another way (then the link is a new one).
    pub fn share_start(&mut self, pane: u64, port: u16, public: bool, who: Option<Who>) {
        self.shares.retain(|s| s.port != port);
        let run = self.id();
        let mut share = Share::new(pane, port, public, run);
        if who.is_some() {
            share.state = State::SigningIn;
        }
        match Job::new(false) {
            Ok(j) => {
                let job = Arc::new(j);
                share.job = Some(job.clone());
                let (tx, setting) = (self.tx.clone(), self.cfg.devtunnel.clone());
                let say = move |news| {
                    let _ = tx.send(AppEvent::Share(ShareEvent { port, run, news }));
                    crate::pane::wake();
                };
                let made = std::thread::Builder::new().name("share".into()).stack_size(256 * 1024).spawn(move || work(port, public, who, setting, job, say));
                if made.is_err() {
                    share.state = State::Failed("Windows did not start the tool.".into());
                }
            }
            Err(_) => share.state = State::Failed("Windows did not start the tool.".into()),
        }
        self.shares.push(share);
        self.relayout();
        self.invalidate();
    }

    /// Ends sharing (dropping it ends the tool).
    pub fn share_stop(&mut self, port: u16) {
        self.shares.retain(|s| s.port != port);
        self.relayout();
        self.invalidate();
    }

    /// The pane closed or went to sleep.
    pub fn share_pane_closed(&mut self, pane: u64) {
        self.shares.retain(|s| s.pane != pane);
    }

    /// News from a tool. Returns true when the window must be drawn again.
    pub fn on_share(&mut self, ev: ShareEvent) -> bool {
        let Some(s) = self.shares.iter_mut().find(|s| s.port == ev.port) else { return false };
        if !s.news(ev.run, ev.news) {
            return false;
        }
        let state = s.state.clone();
        if self.ui.share.card_for(ev.port).is_none() {
            match state {
                State::On(_) => self.show_toast(format!("localhost:{} is shared now. Click its chip for the link.", ev.port)),
                State::Failed(why) => self.show_toast(format!("localhost:{} is not shared. {why}", ev.port)),
                // Nobody looks at the card: the chip goes back to normal.
                State::Missing | State::SignedOut { .. } => self.shares.retain(|s| s.port != ev.port),
                _ => {}
            }
        }
        // The chip gets wider or narrower.
        self.relayout();
        true
    }

    /// Once a second, with the news about who listens on which port.
    pub fn share_tick(&mut self) {
        self.share_card_tick();
        if self.shares.is_empty() {
            return;
        }
        let now = Instant::now();
        let has = |p: &crate::pane::Pane, port: u16| p.live.is_some() && p.stats.ports.contains(&port);
        let (mut changed, mut ended) = (false, Vec::new());
        for s in &mut self.shares {
            let server = match self.panes.get(&s.pane) {
                Some(p) if has(p, s.port) => Server::Here,
                _ if self.panes.iter().any(|(id, p)| *id != s.pane && has(p, s.port)) => Server::Elsewhere,
                _ => Server::Gone,
            };
            match s.tick(now, server) {
                Tick::Same => {}
                Tick::Changed => changed = true,
                Tick::End(why) => ended.push((s.port, why)),
            }
        }
        for (port, why) in &ended {
            self.shares.retain(|s| s.port != *port);
            self.show_toast(format!("Sharing localhost:{port} stopped: {why}."));
        }
        if changed || !ended.is_empty() {
            self.relayout();
            self.invalidate();
        }
    }

    /// A tab where you see and accept the installation yourself.
    pub fn share_install(&mut self, pane: u64) {
        let shell = self.cfg.profile("PowerShell").command;
        let low = shell.to_ascii_lowercase();
        let shell = if low.contains("powershell") || low.contains("pwsh") { shell } else { "powershell.exe -NoLogo".into() };
        let cwd = self.pane_folder(pane);
        self.new_tab_with("PowerShell", cwd, None, Some(format!("{shell} -NoExit -Command \"{INSTALL}\"")));
    }

    /// The port button (and the pane it belongs to) at (x, y).
    pub fn port_at(&self, x: f32, y: f32) -> Option<(u64, u16)> {
        let t = self.toolbar_at(x, y)?;
        t.ports[..t.n_ports].iter().find(|(r, _)| r.contains(x, y)).map(|(_, p)| (t.id, *p))
    }

    /// The menu of a port button.
    pub fn port_menu(&mut self, pane: u64, port: u16, x: i32, y: i32) {
        let line = |c: u32, t: &str| (c, t.to_string());
        let mut items = vec![line(P_OPEN, "Open in browser"), line(P_COPY, "Copy address"), line(0, "")];
        match self.share_of(port) {
            Some(s) if s.url().is_some() => {
                items.push(line(P_COPY_LINK, "Copy link"));
                items.push(line(P_OPEN_LINK, "Open link"));
                items.push(if s.public { line(P_PRIVATE, "Make private") } else { line(P_PUBLIC, "Make public…") });
                items.push(line(P_STOP, "Stop sharing"));
            }
            Some(s) if s.working() => {
                items.push(line(P_SHARE, "Share…"));
                items.push(line(P_STOP, "Stop sharing"));
            }
            _ => items.push(line(P_SHARE, "Share…")),
        }
        self.pending.push(Deferred::Menu { items, x, y, ctx: MenuCtx::Port(pane, port) });
    }

    pub fn port_command(&mut self, pane: u64, port: u16, cmd: u32) {
        let link = self.share_of(port).and_then(|s| s.url()).map(String::from);
        match (cmd, link) {
            (P_OPEN, _) => {
                self.share_browse(&format!("http://localhost:{port}/"));
                self.show_toast(format!("Opening localhost:{port} in your browser."));
            }
            (P_COPY, _) => {
                self.share_copy(&format!("http://localhost:{port}/"));
                self.show_toast("Address copied.".into());
            }
            (P_SHARE, _) => self.share_open(pane, port, false),
            (P_COPY_LINK, Some(l)) => {
                self.share_copy(&l);
                self.show_toast("Link copied.".into());
            }
            (P_OPEN_LINK, Some(l)) => self.share_browse(&l),
            (P_PUBLIC, _) => self.share_open(pane, port, true),
            (P_PRIVATE, _) => {
                self.share_start(pane, port, false, None);
                self.share_open(pane, port, false);
            }
            (P_STOP, _) => {
                self.share_stop(port);
                self.show_toast(format!("localhost:{port} is not shared any more."));
            }
            // The menu was open while sharing stopped.
            _ => self.show_toast("There is no link any more.".into()),
        }
    }

    /// Opens an address in the browser. A test with a stand-in only writes down which one.
    pub fn share_browse(&mut self, url: &str) {
        if crate::dev() && std::env::var_os("GRACE_DEVTUNNEL").is_some() {
            self.ui.share.did.push(format!("open {url}"));
        } else {
            crate::win::shell_open(url);
        }
    }

    /// The same for the clipboard: a test must not change what you copied.
    pub fn share_copy(&mut self, text: &str) {
        if crate::dev() && std::env::var_os("GRACE_DEVTUNNEL").is_some() {
            self.ui.share.did.push(format!("copy {text}"));
        } else {
            crate::win::set_clipboard_text(self.hwnd, text);
        }
    }

    /// Test copy only. {"cmd":"share"} tells the state; "do": "open" (with "tab" and "port"),
    /// "click" (with "button"), "age" (the server is gone / the tool runs for "secs" longer).
    pub fn share_ipc(&mut self, j: &Value) -> Value {
        let port = j.get("port").and_then(Value::as_u64).unwrap_or(0) as u16;
        match j.get("do").and_then(Value::as_str).unwrap_or("") {
            "open" => {
                let i = (j.get("tab").and_then(Value::as_u64).unwrap_or(self.active as u64 + 1) as usize).wrapping_sub(1);
                let Some(pane) = self.tabs.get(i).map(|t| t.focus) else { return json!({"ok": false, "error": "no such tab"}) };
                self.share_open(pane, port, false);
            }
            "click" => {
                let want = j.get("button").and_then(Value::as_str).unwrap_or("");
                if !self.share_click_named(want) {
                    return json!({"ok": false, "error": format!("no button '{want}' on the card")});
                }
            }
            "age" => {
                let by = Duration::from_secs(j.get("secs").and_then(Value::as_u64).unwrap_or(0));
                let back = |t: Instant| t.checked_sub(by).unwrap_or(t);
                if let Some(s) = self.shares.iter_mut().find(|s| s.port == port) {
                    s.since = back(s.since);
                    s.gone = s.gone.map(back);
                }
                self.share_tick();
            }
            _ => {}
        }
        let shares: Vec<Value> = self
            .shares
            .iter()
            .map(|s| {
                let (name, text) = match &s.state {
                    State::Starting => ("starting", ""),
                    State::Missing => ("missing", ""),
                    State::SignedOut { tried: false } => ("signed out", ""),
                    State::SignedOut { tried: true } => ("signed out", "tried"),
                    State::SigningIn => ("signing in", ""),
                    State::On(u) => ("on", u.as_str()),
                    State::Failed(w) => ("failed", w.as_str()),
                };
                json!({"port": s.port, "pane": s.pane, "public": s.public, "state": name, "text": text, "gone": s.gone.is_some()})
            })
            .collect();
        let r = |r: crate::layout::Rect| json!([r.x, r.y, r.w, r.h]);
        let chips: Vec<Value> = self
            .ui
            .tools
            .iter()
            .flat_map(|t| (0..t.n_ports).map(move |i| json!({"port": t.ports[i].1, "rect": r(t.ports[i].0), "share": r(t.share[i])})))
            .collect();
        json!({"ok": true, "shares": shares, "chips": chips, "card": self.share_card_state(), "did": self.ui.share.did,
               "toast": self.toast.as_ref().map(|t| t.0.clone())})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &str = "Connect via browser: https://9k5n9v0j.inc1.devtunnels.ms:8080, https://9k5n9v0j-8080.inc1.devtunnels.ms";

    fn link(u: &str) -> Said {
        Said::Link(u.into())
    }

    #[test]
    fn reads_the_link() {
        // Two addresses: the one on the usual https port.
        assert_eq!(read_line(TWO, 8080), link("https://9k5n9v0j-8080.inc1.devtunnels.ms"));
        // The newer output has one.
        assert_eq!(read_line("Connect via browser: https://ztlnq9kt-7190.usw3.devtunnels.ms", 7190), link("https://ztlnq9kt-7190.usw3.devtunnels.ms"));
        // Other words, colours around it, a slash at the end.
        assert_eq!(read_line("Open: \x1b[36mhttps://ab12-3000.euw.devtunnels.ms/\x1b[0m.", 3000), link("https://ab12-3000.euw.devtunnels.ms"));
        // Only the form with the port.
        assert_eq!(read_line("Connect via browser: https://ab12.euw.devtunnels.ms:3000", 3000), link("https://ab12.euw.devtunnels.ms:3000"));
        // Another domain only on the line that says so.
        assert_eq!(read_line("Connect via browser: https://x-1.tunnels.example", 1), link("https://x-1.tunnels.example"));
        for l in [
            "Hosting port: 8080",
            "Inspect network activity: https://9k5n9v0j-8080-inspect.inc1.devtunnels.ms",
            "By using the software, you agree to https://aka.ms/devtunnels/tos",
            "Connect via browser: https://",
            "https://.devtunnels.ms",
            "",
        ] {
            assert_eq!(read_line(l, 8080), Said::Other, "{l}");
        }
        assert_eq!(read_line("Ready to accept connections for tunnel: neat-book-lt7dxtt.inc1", 8080), Said::Ready);
        assert_eq!(read_line("devtunnel: Error connecting host tunnel session: Not authorized0.", 8080), Said::Lost);
        assert_eq!(read_line("Connection to host tunnel relay closed. Connection lost.. Reconnecting.", 8080), Said::Other);
    }

    #[test]
    fn says_why_it_failed() {
        let why = |t: &str| reason(&t.lines().map(String::from).collect::<Vec<_>>());
        assert_eq!(why("Welcome to dev tunnels!\nTunnel service error: Request not permitted. Unauthorized tunnel creation access: Anonymous does not have 'create' access scope for The default tunnel domain.\nRequest ID: 1-2"), None);
        assert_eq!(why("Login required."), None);
        assert_eq!(why("Hosting port: 3000\nTunnel service error: Too many tunnels. Delete one first.\nRequest ID: 1-2"), Some("The tool says: Too many tunnels.".into()));
        assert!(why("Unhandled exception: No such host is known. (x:443)\n   at System.Net").unwrap().contains("internet"));
        assert_eq!(why("Something odd\n   at Foo.Bar()\nRequest ID: 3"), Some("The tool says: Something odd.".into()));
        assert_eq!(why("\nRequest ID: 3\n"), Some("The tool stopped and did not say why.".into()));
        assert!(why(&"ä".repeat(500)).unwrap().ends_with('…'));
    }

    #[test]
    fn finds_the_tunnels_it_left_behind() {
        let t = |id: &str, label: &str, run: &str, hosts: u64| json!({"tunnelId": id, "labels": [label], "description": run, "hostConnections": hosts});
        let list = [
            t("old-hill-1.inc1", "grace-aa", "Grace-1", 0),
            t("in-use-2.inc1", "grace-aa", "Grace-2", 0), // it just starts
            t("other-pc-3.inc1", "grace-bb", "Grace-3", 0),
            t("just-ended-4.inc1", "grace-aa", "Grace-4", 1),
            t("other-grace-5.inc1", "grace-aa", "Grace-5", 1), // the one from the Store on this PC
            t("--all", "grace-aa", "", 0),
            json!({"tunnelId": "by-hand-6.inc1", "labels": [], "description": "", "hostConnections": 0}),
            json!({"tunnelId": "odd-7.inc1"}),
        ];
        let on = ["Grace-2".to_string()];
        assert_eq!(left_behind(&list, "grace-aa", Some("Grace-4"), &on), ["old-hill-1.inc1", "just-ended-4.inc1"]);
        assert_eq!(left_behind(&list, "grace-aa", None, &on), ["old-hill-1.inc1"]);
        // What the tool really prints.
        assert_eq!(tunnels("Welcome!\n{\n  \"tunnels\": [\n    {\n      \"tunnelId\": \"a.inc1\"\n    }\n  ]\n}\n").len(), 1);
        for nothing in ["{\n  \"warning\": \"No tunnels found.\"\n}", "", "}{", "No tunnels found."] {
            assert!(tunnels(nothing).is_empty(), "{nothing}");
        }
        let said = |t: &str| at_limit(&[t.to_string()]);
        assert!(said("Rate limit exceeded. Please wait about a minute and try again.") && !said("Login required."));
        let l = label();
        assert!(l == label() && l.len() == 14 && l.starts_with("grace-"), "{l}");
        assert_ne!(random(), random());
    }

    #[test]
    fn from_start_to_link() {
        let mut s = Share::new(1, 3000, false, 7);
        assert!(!s.news(7, News::Link("https://a".into())), "not shown before the tool is ready");
        assert_eq!(s.url(), None);
        assert!(!s.news(6, News::Failed("old".into())), "news of an older run");
        assert!(s.news(7, News::Ready));
        assert_eq!(s.url(), Some("https://a"));
        // It lost the connection and came back by itself.
        assert!(!s.news(7, News::Link("https://a".into())) && !s.news(7, News::Ready));
        assert_eq!(s.url(), Some("https://a"));
        assert!(s.news(7, News::Failed("x".into())) && !s.working());
        // No "ready" line: the link shows a little later.
        let mut s = Share::new(1, 3000, false, 1);
        s.news(1, News::Link("https://a".into()));
        let now = Instant::now();
        assert_eq!(s.tick(now, Server::Here), Tick::Same);
        assert_eq!(s.tick(now + READY_AFTER * 2, Server::Here), Tick::Changed);
        assert_eq!(s.url(), Some("https://a"));
        // Ready without a link is not a link.
        let mut s = Share::new(1, 3000, false, 1);
        assert!(!s.news(1, News::Ready) && s.state == State::Starting);
        assert_eq!(s.tick(Instant::now() + SLOW, Server::Here), Tick::Changed);
        assert!(matches!(s.state, State::Failed(_)));
    }

    #[test]
    fn signing_in() {
        let mut s = Share::new(1, 3000, false, 1);
        assert!(s.news(1, News::SignedOut) && s.state == State::SignedOut { tried: false });
        s.state = State::SigningIn;
        assert!(s.news(1, News::SignInFailed) && s.state == State::SignedOut { tried: true });
        s.state = State::SigningIn;
        assert!(s.news(1, News::SignedIn) && s.state == State::Starting);
        assert!(s.news(1, News::Missing) && !s.working());
    }

    #[test]
    fn a_server_that_goes_away() {
        let now = Instant::now();
        let on = || {
            let mut s = Share::new(1, 3000, true, 1);
            s.state = State::On("https://a".into());
            s
        };
        let mut s = on();
        assert_eq!(s.tick(now, Server::Here), Tick::Same);
        assert_eq!(s.tick(now, Server::Gone), Tick::Changed);
        assert_eq!(s.tick(now + Duration::from_secs(29), Server::Gone), Tick::Same);
        // A restart: the link stays, and the 30 seconds start again the next time.
        assert_eq!(s.tick(now + Duration::from_secs(29), Server::Here), Tick::Changed);
        assert_eq!(s.tick(now + Duration::from_secs(40), Server::Gone), Tick::Changed);
        assert_eq!(s.tick(now + Duration::from_secs(69), Server::Gone), Tick::Same);
        assert!(matches!(s.tick(now + Duration::from_secs(70), Server::Gone), Tick::End(_)));
        // Another project's server on the same port must not be reachable, not even briefly.
        assert!(matches!(on().tick(now, Server::Elsewhere), Tick::End(_)));
        // Nothing runs: nothing to stop.
        let mut s = on();
        s.state = State::Failed("x".into());
        assert_eq!(s.tick(now, Server::Elsewhere), Tick::Same);
    }

    /// A real program in the job: its lines arrive, and `stop` ends it at once.
    #[test]
    fn runs_and_stops_a_program() {
        let cmd = PathBuf::from(std::env::var("ComSpec").unwrap());
        let job = Arc::new(Job::new(false).unwrap());
        let mut got = Vec::new();
        let end = run_tool(&cmd, &["/c", "echo one& echo two& exit 3"], &job, &job, None, |l| {
            got.push(l.trim().to_string());
            true
        });
        assert!(matches!(end, Ok(End::Code(3))));
        assert_eq!(got, ["one", "two"]);

        let ping = "ping -n 30 127.0.0.1";
        let (stop, t0) = (job.clone(), Instant::now());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            stop.stop();
        });
        assert!(matches!(run_tool(&cmd, &["/c", ping], &job, &job, None, |_| true), Ok(End::Cut)));
        assert!(t0.elapsed() < Duration::from_secs(5));
        // Stopped before it started, and stopped by what it says.
        assert!(matches!(run_tool(&cmd, &["/c", ping], &job, &job, None, |_| true), Ok(End::Cut)));
        let job = Job::new(false).unwrap();
        assert!(matches!(run_tool(&cmd, &["/c", ping], &job, &job, None, |_| false), Ok(End::Cut)));
        assert!(t0.elapsed() < Duration::from_secs(8));
        let job = Job::new(false).unwrap();
        assert!(run_tool(Path::new("C:\\no\\such.exe"), &[], &job, &job, None, |_| true).is_err());
    }
}
