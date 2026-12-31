//! One terminal pane: the screen grid (alacritty_terminal) + the shell process (ConPTY).

use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config as TermConfig, Term};
use alacritty_terminal::tty;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::procmon::PaneStats;
use crate::render::RowCaches;

pub const WM_APP_WAKE: u32 = 0x8000 + 1;
static HWND_RAW: AtomicIsize = AtomicIsize::new(0);
static WAKE_PENDING: AtomicBool = AtomicBool::new(false);
/// When the pending wake message was sent (ms, from `clock_ms`).
static WAKE_SENT_MS: AtomicU64 = AtomicU64::new(0);

/// If a wake message got no answer for this long, it was lost: send another.
const WAKE_LOST_MS: u64 = 1000;

pub fn set_main_hwnd(h: HWND) {
    HWND_RAW.store(h.0 as isize, Ordering::SeqCst);
}

fn clock_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

/// Ask the UI thread to look at new events and repaint. Many calls in a row
/// become one message, so a fast-printing program cannot flood the window.
///
/// Safety net: if the message was lost (nobody answered for a second), send it again.
/// Before this, one lost message stopped the screen from updating until Grace restarted:
/// the flag stayed "already asked", so no new message was ever sent.
pub fn wake() {
    let now = clock_ms();
    if WAKE_PENDING.swap(true, Ordering::AcqRel) && now.saturating_sub(WAKE_SENT_MS.load(Ordering::Acquire)) < WAKE_LOST_MS {
        return;
    }
    WAKE_SENT_MS.store(now, Ordering::Release);
    let h = HWND_RAW.load(Ordering::SeqCst);
    let sent = unsafe { PostMessageW(Some(HWND(h as *mut _)), WM_APP_WAKE, WPARAM(0), LPARAM(0)) };
    if sent.is_err() {
        // Not sent (window not made yet, or its queue is full): let the next call try again.
        WAKE_PENDING.store(false, Ordering::Release);
    }
}

pub fn wake_handled() {
    WAKE_PENDING.store(false, Ordering::Release);
}

/// Set when a program printed something, so the screen must be redrawn.
static OUTPUT_DIRTY: AtomicBool = AtomicBool::new(false);

/// From another thread: something on screen changed, draw again soon.
pub fn redraw_soon() {
    OUTPUT_DIRTY.store(true, Ordering::Release);
    wake();
}

pub fn take_output_dirty() -> bool {
    OUTPUT_DIRTY.swap(false, Ordering::AcqRel)
}

pub enum AppEvent {
    Title(u64, Option<String>),
    Bell(u64),
    /// The program of this pane ended: its pane and process id. A pane can run another program
    /// by the time this is read, and that one did not end.
    Exited(u64, u32),
    Clipboard(String),
    Stats(crate::procmon::Snapshot),
    Ipc(crate::ipc::Request),
    /// The mic heard something (see voice.rs).
    Voice(crate::voice::VoiceEvent),
    /// News about a file on screen (see fileview.rs).
    File(crate::fileview::FileEvent),
    /// Each project's branch, and each folder's project (see sidebar.rs).
    Projects(crate::sidebar::ProjectNews),
    /// News from the tool that shares a port (see share.rs).
    Share(crate::share::ShareEvent),
    Update(crate::update::UpdateEvent),
    Git(crate::gitview::GitEvent),
    /// Claude's answer about the limits of an account (usage.rs).
    Usage(crate::usage::UsageEvent),
    /// What you asked last in the chat of a sleeping pane, and when it was used (sleep.rs).
    Asleep(u64, String, Option<String>, Option<std::time::SystemTime>),
}

#[derive(Clone, Copy)]
pub struct Size {
    pub cols: usize,
    pub lines: usize,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.lines
    }
    fn screen_lines(&self) -> usize {
        self.lines
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

#[derive(Clone)]
pub struct Proxy {
    pane: u64,
    /// The program that runs (0 in the screen's own copy, which outlives the program).
    pid: u32,
    started: std::time::Instant,
    tx: Sender<AppEvent>,
    pty: Arc<Mutex<Option<EventLoopSender>>>,
    size: Arc<Mutex<WindowSize>>,
}

impl Proxy {
    fn write(&self, bytes: Vec<u8>) {
        if let Some(tx) = self.pty.lock().unwrap().as_ref() {
            let _ = tx.send(Msg::Input(Cow::Owned(bytes)));
        }
    }
    fn send(&self, ev: AppEvent) {
        let _ = self.tx.send(ev);
        wake();
    }
}

impl EventListener for Proxy {
    fn send_event(&self, ev: Event) {
        match ev {
            Event::Wakeup => {
                OUTPUT_DIRTY.store(true, Ordering::Release);
                wake()
            }
            Event::PtyWrite(s) => self.write(s.into_bytes()),
            Event::Title(t) => self.send(AppEvent::Title(self.pane, Some(t))),
            Event::ResetTitle => self.send(AppEvent::Title(self.pane, None)),
            Event::Bell => self.send(AppEvent::Bell(self.pane)),
            // `Event::Exit` follows and says the same, but without telling which program.
            Event::ChildExit(_) => {
                self.send(AppEvent::Exited(self.pane, self.pid));
                // It ended right after its start: the tab stays, so you can read why (App::on_exit).
                // But this thread reads its words only once more, after this, and Windows' console
                // may not have passed them on yet.
                if self.started.elapsed() < std::time::Duration::from_secs(2) {
                    std::thread::sleep(std::time::Duration::from_millis(400));
                }
            }
            Event::ClipboardStore(_, s) => self.send(AppEvent::Clipboard(s)),
            Event::ColorRequest(i, f) => self.write(f(crate::theme::to_vrgb(crate::theme::slot(i))).into_bytes()),
            Event::TextAreaSizeRequest(f) => {
                let ws = *self.size.lock().unwrap();
                self.write(f(ws).into_bytes())
            }
            _ => {}
        }
    }
}

struct Job(HANDLE);

impl Drop for Job {
    fn drop(&mut self) {
        // Closing the last handle kills every process in the job: the shell,
        // Claude, and anything they started. No orphans left behind.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn make_job(pid: u32) -> Option<Job> {
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null()).ok()?;
        let job = Job(job);
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
        SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
        .ok()?;
        let proc = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, false, pid).ok()?;
        let ok = AssignProcessToJobObject(job.0, proc).is_ok();
        let _ = CloseHandle(proc);
        ok.then_some(job)
    }
}

pub type TermRef = Arc<FairMutex<Term<Proxy>>>;

pub struct Live {
    pub term: TermRef,
    pub tx: EventLoopSender,
    pub pid: u32,
    pub cmd: String,
    job: Option<Job>,
    size: Arc<Mutex<WindowSize>>,
}

impl Live {
    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let _ = self.tx.send(Msg::Input(bytes.into()));
    }

    pub fn resize(&self, cols: usize, lines: usize, cw: f32, ch: f32) {
        let ws = WindowSize {
            num_lines: lines as u16,
            num_cols: cols as u16,
            cell_width: cw.round() as u16,
            cell_height: ch.round() as u16,
        };
        *self.size.lock().unwrap() = ws;
        self.term.lock().resize(Size { cols, lines });
        let _ = self.tx.send(Msg::Resize(ws));
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Shutdown);
        self.job.take();
    }
}

pub struct SpawnArgs<'a> {
    pub pane: u64,
    pub cmd: &'a str,
    pub cwd: Option<&'a str>,
    pub cols: usize,
    pub lines: usize,
    pub cell_w: f32,
    pub cell_h: f32,
    pub scrollback: usize,
    pub tx: Sender<AppEvent>,
    /// Its Claude account ("" = the normal one), and whether you agreed in Grace to continue
    /// this chat with it (accounts.rs).
    pub account: &'a str,
    pub agreed: bool,
    /// Reuse an existing screen (keeps the old output above the new shell).
    pub reuse: Option<(TermRef, Arc<Mutex<Option<EventLoopSender>>>)>,
}

pub fn spawn(a: SpawnArgs<'_>) -> std::io::Result<(Live, Arc<Mutex<Option<EventLoopSender>>>)> {
    let ws = WindowSize {
        num_lines: a.lines as u16,
        num_cols: a.cols as u16,
        cell_width: a.cell_w.round() as u16,
        cell_height: a.cell_h.round() as u16,
    };
    let size = Arc::new(Mutex::new(ws));
    let (term, pty_slot) = match a.reuse {
        Some((t, slot)) => (t, slot),
        None => {
            let slot = Arc::new(Mutex::new(None));
            let proxy = Proxy { pane: a.pane, pid: 0, started: std::time::Instant::now(), tx: a.tx.clone(), pty: slot.clone(), size: size.clone() };
            let cfg = TermConfig { scrolling_history: a.scrollback, ..Default::default() };
            let term = Term::new(cfg, &Size { cols: a.cols, lines: a.lines }, proxy);
            (Arc::new(FairMutex::new(term)), slot)
        }
    };
    let mut env = std::collections::HashMap::new();
    env.insert("COLORTERM".to_string(), "truecolor".to_string());
    // On Windows, Node programs (Claude Code too) only use colour and Unicode
    // symbols when they recognise the terminal. This is the name they look for.
    env.insert("TERM".to_string(), "xterm-256color".to_string());
    env.insert("TERM_PROGRAM".to_string(), "Grace".to_string());
    // Claude Code only uses these when it knows the terminal by name (Warp, iTerm, ...).
    // It does not know "Grace", so without these it prints links as "text (https://...)"
    // and ~~old~~ with the tildes. Grace draws both, so turn them on.
    env.insert("FORCE_HYPERLINK".to_string(), "1".to_string());
    env.insert("CLAUDE_CODE_FORCE_STRIKETHROUGH".to_string(), "1".to_string());
    // Claude Code turns its full-screen mode off for the whole PC after two starts that did
    // not finish (a tab closed while Claude was still starting counts). Then chats run in
    // the classic mode, where the input box scrolls away with the chat. When your Claude
    // settings ask for full-screen, keep it on (Claude's own override for that switch).
    if std::env::var_os("CLAUDE_CODE_NO_FLICKER").is_none() && claude_wants_fullscreen(a.account) {
        env.insert("CLAUDE_CODE_NO_FLICKER".to_string(), "1".to_string());
    }
    // Claude Code marks each redraw as one frame only for terminals it knows by name. Without the
    // marks Grace can draw half a frame: the cursor flashes or jumps while you type, and letters
    // are missing for a moment. The busier the PC, the more often. With them, the terminal
    // library shows a frame only when all of it is there.
    if crate::console::passes_frames() && std::env::var_os("CLAUDE_CODE_FORCE_SYNC_OUTPUT").is_none() {
        env.insert("CLAUDE_CODE_FORCE_SYNC_OUTPUT".to_string(), "1".to_string());
    }
    env.insert("GRACE_PANE".to_string(), a.pane.to_string());
    // The old name, for scripts made before the rename.
    env.insert("PULSETERM_PANE".to_string(), a.pane.to_string());
    // If Grace was started from Warp, stop the Warp plugin from thinking it runs in Warp.
    env.insert("WARP_CLI_AGENT_PROTOCOL_VERSION".to_string(), String::new());
    env.insert("WARP_TERMINAL_SESSION_UUID".to_string(), String::new());
    crate::accounts::add_env(&mut env, a.account, a.agreed);
    let mut opts = tty::Options {
        shell: Some(tty::Shell::new(a.cmd.to_string(), Vec::new())),
        working_directory: a.cwd.filter(|d| std::path::Path::new(d).is_dir()).map(Into::into),
        drain_on_exit: true,
        env,
        escape_args: false,
    };
    let hidden = crate::accounts::hide_logins(a.account);
    let mut pty = tty::new(&opts, ws, a.pane);
    let not_found = pty.as_ref().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    if not_found && crate::config::Config::is_claude_command(a.cmd) {
        if let Some(cmd) = crate::missing::claude_elsewhere(a.cmd) {
            opts.shell = Some(tty::Shell::new(cmd, Vec::new()));
            pty = tty::new(&opts, ws, a.pane);
        }
    }
    drop(hidden);
    let pty = pty?;
    let pid = pty.child_watcher().pid().map(|p| p.get()).unwrap_or(0);
    let job = if pid != 0 { make_job(pid) } else { None };
    let proxy = Proxy { pane: a.pane, pid, started: std::time::Instant::now(), tx: a.tx.clone(), pty: pty_slot.clone(), size: size.clone() };
    let ev_loop = EventLoop::new(term.clone(), proxy, pty, true, false)?;
    let tx = ev_loop.channel();
    *pty_slot.lock().unwrap() = Some(tx.clone());
    ev_loop.spawn();
    {
        let mut t = term.lock();
        if t.columns() != a.cols || t.screen_lines() != a.lines {
            t.resize(Size { cols: a.cols, lines: a.lines });
        }
    }
    Ok((Live { term, tx, pid, cmd: a.cmd.to_string(), job, size }, pty_slot))
}

#[derive(Clone, Debug, Default)]
pub struct Dormant {
    pub claude_session: Option<String>,
    pub claude_name: Option<String>,
    /// MB freed when the tab was put to sleep (shown on the card).
    pub freed_mb: Option<u64>,
    /// The chat is still running in another window (process id). Resuming here would run it twice.
    pub elsewhere: Option<u32>,
    /// Claude Code is not on this PC (missing.rs).
    pub no_claude: bool,
    /// What its log says, for the page of the sleeping tab (sleep.rs).
    pub last: crate::sleep::Last,
}

pub struct Pane {
    pub id: u64,
    pub live: Option<Live>,
    pub dormant: Option<Dormant>,
    pub profile: String,
    pub cwd: Option<String>,
    /// The Claude account it uses: that account's folder, "" = the normal one (accounts.rs).
    pub account: String,
    /// The chat you agreed to continue with `account`, though another account started it.
    pub agreed: Option<String>,
    /// The old chat Claude was started with here, until Claude itself says which chat it has
    /// (about a second). So the same chat is not opened twice, or forgotten, in between, and
    /// the tab keeps its name.
    pub resumed: Option<Dormant>,
    /// The chat that ran here before and ended (saver.rs).
    pub ended: Option<crate::saver::Ended>,
    /// The chat is on its way to another account (accounts.rs).
    pub hand_to: Option<crate::accounts::Switch>,
    pub osc_title: Option<String>,
    pub cols: usize,
    pub lines: usize,
    pub cache: RowCaches,
    pub stats: PaneStats,
    pub prev_status: Option<String>,
    /// What its Claude says about itself: model, context (limits.rs).
    pub status: Option<crate::limits::ChatStatus>,
    pub closing: bool,
    pub exited: bool,
    pub slot: Option<Arc<Mutex<Option<EventLoopSender>>>>,
    pub scroll_acc: f32,
    pub started: std::time::Instant,
    /// When Claude last became idle in this pane.
    pub idle_since: Option<std::time::Instant>,
    /// The typing box (only shown for Claude).
    pub compose: crate::compose::Compose,
    /// The box text measured for drawing and clicks: (text version, width, layout).
    pub compose_layout: Option<(u64, u32, windows::Win32::Graphics::DirectWrite::IDWriteTextLayout)>,
    /// Pictures pasted into Claude but not sent yet: Claude's number -> the picture (for previews).
    pub pending_images: std::collections::HashMap<u32, crate::gfx::PicSource>,
    /// Letters drawn before Claude drew them (see `predict.rs`).
    pub predict: crate::predict::Predict,
    /// Which pictures each screen row points to, by the row's content hash (thumbnails).
    pub thumb_rows: std::collections::HashMap<u64, crate::thumbs::RowPics>,
    /// What each chat row was (answer, tool call...), by the row's content hash, so rows keep
    /// their look after their "●" scrolls off the top (see chat.rs).
    pub chat_kinds: std::collections::HashMap<u64, crate::chat::Kind>,
    /// What chat.rs found on screen in the last frame (test copy only, for the pipe).
    pub chat_info: Option<serde_json::Value>,
    /// The selection while a full-screen program (Claude) scrolls (see selmem.rs).
    pub selmem: crate::selmem::SelMem,
    /// Claude's chat area ends at this screen row (its input box starts there).
    pub chat_bottom: Option<usize>,
    /// Files instead of a program (fileview.rs).
    pub file: Option<Box<crate::fileview::FileView>>,
    /// The Git page instead of a program (gitview.rs).
    pub git: Option<Box<crate::gitview::GitView>>,
    /// The first page instead of a program (welcome.rs).
    pub welcome: Option<Box<crate::welcome::Welcome>>,
}

impl Pane {
    /// Is Claude running here (so the typing box makes sense)?
    /// It only shows something (files, Git), and runs no program.
    pub fn shows(&self) -> bool {
        self.file.is_some() || self.git.is_some() || self.welcome.is_some()
    }

    pub fn is_claude(&self) -> bool {
        self.live.as_ref().is_some_and(|l| self.stats.claude.is_some() || crate::config::Config::is_claude_command(&l.cmd))
    }

    pub fn new(id: u64, profile: &str, cwd: Option<String>) -> Pane {
        Pane {
            id,
            live: None,
            dormant: None,
            profile: profile.to_string(),
            cwd,
            account: String::new(),
            agreed: None,
            resumed: None,
            ended: None,
            hand_to: None,
            osc_title: None,
            cols: 80,
            lines: 24,
            cache: Default::default(),
            stats: PaneStats::default(),
            prev_status: None,
            status: None,
            closing: false,
            exited: false,
            slot: None,
            scroll_acc: 0.0,
            started: std::time::Instant::now(),
            idle_since: None,
            compose: Default::default(),
            compose_layout: None,
            pending_images: Default::default(),
            predict: Default::default(),
            thumb_rows: Default::default(),
            chat_kinds: Default::default(),
            chat_info: None,
            selmem: Default::default(),
            chat_bottom: None,
            file: None,
            git: None,
            welcome: None,
        }
    }

    /// The Claude chat of this pane: asleep, running, or just starting (then Claude has not
    /// said its id yet, but Grace knows which chat it started).
    pub fn chat_id(&self) -> Option<&str> {
        let id = match (&self.dormant, &self.stats.claude) {
            (Some(d), _) => d.claude_session.as_deref(),
            (None, Some(c)) if !c.session_id.is_empty() => Some(c.session_id.as_str()),
            _ => self.resumed.as_ref().and_then(|d| d.claude_session.as_deref()),
        };
        id.filter(|s| !s.is_empty())
    }

    pub fn claude_status(&self) -> Option<&str> {
        self.stats.claude.as_ref().map(|c| c.status.as_str())
    }

    /// Best name for the tab: Claude's chat name, then the program's title.
    pub fn display_title(&self) -> String {
        if let Some(f) = &self.file {
            return f.title();
        }
        if self.git.is_some() {
            return "Git".into();
        }
        if let Some(d) = &self.dormant {
            if let Some(n) = &d.claude_name {
                return n.clone();
            }
        }
        // The program's own title first: Claude sets it to the chat topic.
        if let Some(t) = &self.osc_title {
            let t = t.trim_start_matches(|c: char| !c.is_alphanumeric() && c != '\\' && c != '/' && c != '.').trim();
            // Shells put their own path in the title; the profile name reads better.
            if t.to_ascii_lowercase().ends_with(".exe") {
                return self.name_before();
            }
            let generic = t.eq_ignore_ascii_case("claude code") || t.eq_ignore_ascii_case("claude");
            if !t.is_empty() && !(generic && self.stats.claude.as_ref().is_some_and(|c| !c.name.is_empty())) {
                return t.to_string();
            }
        }
        if let Some(c) = &self.stats.claude {
            if !c.name.is_empty() {
                return c.name.clone();
            }
        }
        self.name_before()
    }

    /// Until the program says a title: the name of the chat it goes on with, or of the profile.
    fn name_before(&self) -> String {
        self.resumed.as_ref().and_then(|d| d.claude_name.clone()).unwrap_or(self.profile.clone())
    }
}

/// Does the account's `settings.json` say `"tui": "fullscreen"`?
fn claude_wants_fullscreen(account: &str) -> bool {
    let dir = crate::accounts::dir_of(account);
    let Ok(text) = std::fs::read_to_string(dir.join("settings.json")) else { return false };
    serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|v| v.get("tui")?.as_str().map(|t| t == "fullscreen")).unwrap_or(false)
}
