//! The app: tabs, panes, keyboard, mouse, alerts, sleep/resume, saved tabs.

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::search::RegexSearch;
use alacritty_terminal::term::TermMode;
use alacritty_terminal::index::Direction;
use serde_json::json;
use windows::core::HSTRING;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetDoubleClickTime, GetKeyState, ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetWindowPlacement, SetWindowTextW, HICON, SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED, WPF_RESTORETOMAXIMIZED,
    WINDOWPLACEMENT,
};

use crate::dialog::Question;
use crate::config::{self, Config, SavedNode, SavedPane, SavedSession, SavedTab};
use crate::images::{self, Paste};
use crate::input::*;
use crate::layout::{neighbor, Divider, Node, Rect};
use crate::links::{self, Link, Target};
use crate::pane::{spawn, AppEvent, Dormant, Pane, SpawnArgs};
use crate::procmon::{self, SysMem};
use crate::win;

pub const BAR_H: f32 = 40.0;
pub const PAD_X: f32 = 14.0;
pub const PAD_Y: f32 = 10.0;
pub const GAP: f32 = 5.0;
/// The icon of a question about closing something.
pub const I_CLOSE: &str = "\u{E8BB}";

/// A tab's name in a question: long ones are cut.
fn short(name: &str) -> String {
    match name.char_indices().nth(60) {
        Some((i, _)) => format!("{}…", name[..i].trim_end()),
        None => name.to_string(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alert {
    None,
    Done,
    Asking,
}

pub struct Tab {
    pub id: u64,
    pub root: Node,
    pub focus: u64,
    pub custom_title: Option<String>,
    pub alert: Alert,
    /// One pane shown full size (Ctrl+Shift+Z).
    pub zoom: Option<u64>,
    /// The project you moved it to by hand; None = its folder decides (projects.rs).
    pub project: Option<String>,
    /// The project it is in (kept up to date by `regroup`).
    pub group: String,
    /// What it is doing, and since when (kept up to date by `marks_tick`).
    pub mark: (crate::sidebar::Mark, Instant),
}

impl Tab {
    pub fn new(id: u64, root: Node) -> Tab {
        let focus = root.leaves()[0];
        Tab { id, root, focus, custom_title: None, alert: Alert::None, zoom: None, project: None, group: String::new(), mark: (crate::sidebar::Mark::New, Instant::now()) }
    }
}

/// What the name being typed is for.
#[derive(Clone, Debug, PartialEq)]
pub enum Rename {
    /// A tab, typed in the strip.
    Tab(u64),
    /// A tab, typed in its sidebar row.
    Row(u64),
    /// A project (its folder).
    Project(String),
}

#[derive(Clone, Debug)]
pub struct TabHit {
    pub rect: Rect,
    pub close: Rect,
    pub badge: Rect,
}

#[derive(Clone, Debug, Default)]
pub enum Drag {
    #[default]
    None,
    Select(u64),
    Divider(Divider),
    Tab { tab: u64, start_x: f32, moved: bool },
    /// A project's header in the sidebar: a click folds it, a drag moves it.
    Project { root: String, start_y: f32, moved: bool },
    /// A tab's row in the sidebar.
    SideTab { tab: u64, start_y: f32, moved: bool },
    /// The sidebar's right edge.
    Sidebar,
    Scroll(u64),
    /// Selecting text in a typing box.
    Compose(u64),
    /// Button down in a program that uses the mouse (Claude): a drag will select text
    /// here, a plain click goes to the program when the button comes up.
    /// `link`: the press was on a link; letting go without moving shows its menu.
    Pending { id: u64, x: f32, y: f32, link: Option<Target> },
    /// The program gets this press, its moves and its release.
    App(u64),
    /// A press on a tab's × (left button) or anywhere on a tab (middle button): the tab
    /// closes when the button comes up on the same tab, not on the press.
    TabClose { tab: u64, middle: bool },
    /// Selecting text in a file pane, and a press on the × of one of its files (fileview.rs).
    File(u64),
    /// Selecting text in the message of the Git page.
    GitText(u64),
    FileClose { pane: u64, i: usize, middle: bool },
}

pub struct TabSlide {
    pub start: Instant,
    pub old_x: Vec<(u64, f32)>,
    pub gone: Rect,
    pub plus_x: f32,
}

impl TabSlide {
    /// 0 at the start, 1 when done (eased: fast first, then slow).
    pub fn progress(&self) -> f32 {
        let t = (self.start.elapsed().as_secs_f32() * 1000.0 / TAB_SLIDE_MS).min(1.0);
        1.0 - (1.0 - t).powi(3)
    }
}

pub struct Search {
    pub pane: u64,
    pub query: String,
    pub found: Option<bool>,
    /// The text came from the selection: typing replaces it.
    pub picked: bool,
}

#[derive(Default)]
pub struct Ui {
    pub tabs: Vec<TabHit>,
    pub plus: Rect,
    pub menu: Rect,
    pub sys: Rect,
    pub panes: Vec<(u64, Rect)>,
    pub dividers: Vec<Divider>,
    pub mouse: (f32, f32),
    pub drag: Drag,
    /// Mouse buttons whose press went to something open on top (a box, a menu, a big
    /// picture), one bit each: letting them go must not open a menu under it.
    pub press_used: u8,
    pub rename: Option<(Rename, String)>,
    pub search: Option<Search>,
    pub clicks: (u32, f32, f32, u32),
    /// The link under the mouse (drawn highlighted), and the text it covered then.
    pub link: Option<(u64, Link)>,
    pub link_text: String,
    /// The text cell the link above was looked up for (looked up again only when it changes).
    pub link_cell: Option<(u64, Point)>,
    /// The open menu, whatever it is for (menu.rs), and the link it is about when a link
    /// was clicked (linkmenu.rs).
    pub pop: Option<crate::menu::Menu>,
    pub menu_link: Option<Target>,
    /// A tab just closed: when, where every tab was drawn before (by tab id), the closed
    /// tab's place and the + button's old x. The tabs slide from there (paint_bar).
    pub tab_slide: Option<TabSlide>,
    /// When the last tab was closed with the mouse (see CLOSE_GUARD_MS).
    pub closed_at: Option<Instant>,
    pub jump: Vec<(u64, Rect)>,
    pub cards: Vec<(u64, Rect)>,
    /// Pages of sleeping tabs that fade out, because the tab just woke (sleep.rs).
    pub waking: Vec<crate::sleep::Waking>,
    /// The link to Claude Code's setup page, on the card of a tab that needs it (missing.rs).
    pub setup_links: Vec<(u64, Rect)>,
    pub tracking: bool,
    /// The same for the parts of the window Windows treats as title bar (titlebar.rs).
    pub nc_tracking: bool,
    /// Minimize, maximize, close (titlebar.rs), and which one the mouse is on / pressed
    /// (a WM_NCHITTEST code, 0 = none).
    pub caption: [Rect; 3],
    pub cap_hover: u32,
    pub cap_press: u32,
    /// Typing boxes in the active tab.
    pub boxes: Vec<crate::composebox::BoxHit>,
    /// The picture under the mouse, shown as a preview.
    pub preview: Option<crate::preview::Preview>,
    /// Toolbars (mic, Rich input) under Claude tabs in the active tab.
    pub tools: Vec<crate::toolbar::ToolHit>,
    /// Claude panes that show thumbnails (they float over the pane's right edge).
    pub thumb_panes: Vec<u64>,
    /// Thumbnails drawn in the last frame (click one to open it big).
    pub thumbs: Vec<crate::thumbs::ThumbHit>,
    /// The pictures of each album drawn in the last frame (`ThumbHit::album` points here).
    pub albums: Vec<Vec<crate::preview::Preview>>,
    /// A picture opened big, over everything. Esc or a click closes it.
    pub modal: Option<crate::preview::Preview>,
    /// The album the big picture belongs to: ←/→ move through it.
    pub modal_album: Vec<crate::preview::Preview>,
    /// The recent folders shown in the last folder menu (menu id 200 + index).
    pub folder_menu: Vec<String>,
    /// Copy buttons on code blocks drawn in the last frame.
    pub code_buttons: Vec<crate::chat::CodeHit>,
    /// The Claude panes listed in the last "Ask Claude about this" menu (see ask.rs).
    pub ask_targets: Vec<u64>,
    /// The tabs listed in the last "Split with another tab" menu.
    pub join_tabs: Vec<u64>,
    /// The first tab the strip shows, when it has no room for all.
    pub strip_first: usize,
    /// The projects listed in the last "Move to project" menu, and the project whose own
    /// menu was opened last (projects.rs).
    pub menu_projects: Vec<String>,
    pub menu_project: String,
    /// The "find an old chat" box, when open (finder.rs).
    pub finder: Option<crate::finder::Finder>,
    /// The "open a file" box, when open (filefind.rs).
    pub find_file: Option<crate::filefind::FindFile>,
    /// The box for the name of an account, when open (accounts.rs).
    pub name_box: Option<crate::accounts::NameBox>,
    /// The diff viewer, when open (diffview.rs).
    pub diff: Option<crate::diffview::DiffView>,
    /// Chrome's lines in an account's menu, and its set-up note (chrome.rs).
    pub chrome: crate::chrome::ChromeUi,
    /// Vim keys (vim.rs).
    pub vim: crate::vim::VimUi,
    /// The settings, when open (settings.rs), and when their file was last changed.
    pub settings: Option<crate::settings::Card>,
    pub settings_seen: Option<Option<std::time::SystemTime>>,
    /// All shortcuts, when open (keycard.rs).
    pub keycard: Option<crate::keycard::Card>,
    pub update: crate::update::UpdateUi,
    /// The three buttons that say where the Git page stands (gitplace.rs).
    pub git_place: [Rect; 3],
    /// What the lines of the page's open menu do.
    pub git_picks: Vec<crate::gitview::Pick>,
    /// A tab is held over this pane, near this edge.
    pub drop: Option<(u64, crate::gitplace::Edge)>,
    /// The tab that was open before the one you pressed.
    pub drag_from: Option<u64>,
    /// Questions with buttons (dialog.rs).
    pub asks: crate::dialog::Asks,
    /// The card of a shared port (sharecard.rs).
    pub share: crate::sharecard::ShareUi,
    /// The Copy button just clicked (shows "Copied" for a moment).
    pub copied: Option<(usize, Instant)>,
}

/// Timer: keep scrolling while a selection drag is past the top or bottom edge.
pub const TIMER_DRAG: usize = 6;
/// Frames of the tab slide after a tab closes.
pub const TIMER_ANIM: usize = 7;
/// How long the other tabs take to slide into place after a tab closes.
pub const TAB_SLIDE_MS: f32 = 180.0;
/// After a tab closes with the mouse, another close click within this time is ignored
/// (the next tab has just slid under the mouse).
const CLOSE_GUARD_MS: u128 = 400;

/// In a menu's items: `(SUB_START, "Label")` opens a submenu, `(SUB_END, "")` closes it.
pub const SUB_START: u32 = u32::MAX;
pub const SUB_END: u32 = u32::MAX - 1;
/// `(SUB_HEAD, "Label")`: a small heading over the next lines.
pub const SUB_HEAD: u32 = u32::MAX - 2;
/// Menu ids from here up pick a tab in "Split with another tab" that comes on the right
/// (base + its place in the list); from `JOIN_DOWN` up, one that comes below.
const JOIN_RIGHT: u32 = 1000;
const JOIN_DOWN: u32 = 2000;
/// In the ☰ menu next to +.
pub const SETTINGS: u32 = 104;
pub const RELOAD: u32 = 105;
pub const VIM: u32 = 106;
pub const VIM_KEYS: u32 = 107;
pub const UPDATE: u32 = 108;
pub const GIT: u32 = 109;
pub const SHORTCUTS: u32 = 110;

pub enum Deferred {
    Menu { items: Vec<(u32, String)>, x: i32, y: i32, ctx: MenuCtx },
    /// Windows' folder picker, then Claude opens in the chosen folder.
    PickFolder { start: Option<String> },
}

#[derive(Clone, Copy)]
pub enum MenuCtx {
    /// By id: tabs can change places while a menu is open.
    Tab(u64),
    /// The project in `Ui::menu_project`.
    Project,
    Pane(u64),
    Profiles,
    /// The folder button under a Claude pane.
    Folder(u64),
    /// The clicked link in `Ui::menu_link`.
    Link,
    /// A "localhost:3000" button: its pane and port (share.rs).
    Port(u64, u16),
    /// The Git page (gitview.rs).
    Git(u64),
    /// What a line of the settings can be (settings.rs).
    Setting,
}

/// What happens when a question (dialog.rs) is answered with yes.
#[derive(PartialEq)]
pub enum Confirmed {
    ClosePane(u64),
    CloseTab(u64),
    SleepProject(String),
    CloseProject(String),
    CloseWindow,
    Paste(u64, String),
    Refresh(u64),
    ResumeAnyway(u64),
    /// Continue a chat with another account: (pane, chat, account).
    ContinueWith(u64, String, String),
    RemoveAccount(String),
    /// Open the normal account's settings file.
    OpenClaudeSettings,
    /// The Git page does this in that repo (gitview.rs).
    Git(u64, std::path::PathBuf, Box<crate::git::Do>),
}

pub struct App {
    pub hwnd: HWND,
    pub cfg: Config,
    pub gfx: crate::gfx::Gfx,
    /// Sorted by project (projects.rs).
    pub tabs: Vec<Tab>,
    pub active: usize,
    /// Every project seen so far, in your order, and the project of each folder looked up.
    pub projects: Vec<crate::projects::Project>,
    pub roots: HashMap<String, String>,
    /// Your Claude accounts; the first is the normal one (accounts.rs).
    pub accounts: Vec<crate::accounts::Account>,
    /// The ports that are shared now (share.rs).
    pub shares: Vec<crate::share::Share>,
    /// The account each chat used last, when it is not the normal one.
    pub chat_accounts: HashMap<String, String>,
    pub side: crate::sidebar::Side,
    pub limits: crate::limits::Panel,
    pub panes: HashMap<u64, Pane>,
    next_id: u64,
    pub(crate) tx: Sender<AppEvent>,
    rx: Receiver<AppEvent>,
    pub(crate) targets: Arc<Mutex<Vec<procmon::Target>>>,
    pub sys: SysMem,
    pub ui: Ui,
    pub focused: bool,
    /// The hover highlight that is fading in or out (fade.rs).
    pub hover_fade: crate::fade::HoverFade,
    /// The cursor blink starts from here: it is reset when you type, click, or the
    /// cursor moves, so the cursor stays solid while you work (see `cursor_alpha`).
    pub blink_from: Instant,
    /// Where the cursor was drawn last (pane, line, column), to notice it moving.
    pub blink_at: Option<(u64, i32, usize)>,
    /// Windows' cursor blink time in ms (Settings > Accessibility > Text cursor); 0 = no blink.
    pub blink_ms: u32,
    /// How long it keeps blinking after the last key or move (Windows' caret timeout).
    pub blink_timeout: u64,
    /// Set while painting when a blinking cursor or caret was drawn.
    pub blink_needed: bool,
    pub pending: Vec<Deferred>,
    pub icon: HICON,
    high_surrogate: Option<u16>,
    last_title: String,
    alert_tab: Option<u64>,
    pub quit_ok: bool,
    /// Keeps the open tabs on disk (saver.rs).
    pub saver: crate::saver::Saver,
    pub toast: Option<(String, Instant)>,
    /// Time of the last frames, in microseconds (shown by `list`, for checking speed).
    pub frame_us: std::collections::VecDeque<u64>,
    /// Since last `list`: lock wait, copy, draw (microseconds), rows shaped.
    pub perf: (u64, u64, u64, u64),
    /// Where the pictures of each chat are in its log (for previews).
    pub chat_images: HashMap<String, crate::images::ChatImages>,
    /// Every Claude chat on this PC, for the "find an old chat" box (finder.rs).
    pub chat_index: crate::finder::Shared,
    /// Code blocks of each Claude chat, read from its log (for code boxes and Copy).
    pub chat_code: HashMap<String, crate::chat::CodeIndex>,
    /// Thumbnails that could not be loaded, and when we last tried (retry after a while).
    pub thumb_miss: HashMap<String, Instant>,
    /// The mic is listening (see voice.rs).
    pub voice: Option<crate::voice::Voice>,
    pub voice_seq: u64,
    /// Right Alt is held, but there is no speech model on this PC yet.
    pub voice_hint: Option<Instant>,
    /// The "offline engine, turn on online speech for better results" note was shown.
    pub voice_note_shown: bool,
    /// To the thread that reads files and watches them; None = no file is open (fileview.rs).
    pub files: Option<Sender<crate::fileview::Look>>,
    /// Test copy only: the mic listens to this .wav file (set by the pipe's "voice" command).
    pub voice_test_wav: Option<String>,
}

fn key(vk: u16) -> bool {
    unsafe { GetKeyState(vk as i32) < 0 }
}

impl App {
    pub fn new(hwnd: HWND, cfg: Config, scale: f32, icon: HICON) -> windows::core::Result<App> {
        let gfx = crate::gfx::Gfx::new(&cfg.font_family, cfg.font_size, scale)?;
        let (tx, rx) = channel();
        let targets = Arc::new(Mutex::new(Vec::new()));
        procmon::start(targets.clone(), tx.clone());
        crate::ipc::start_server(tx.clone());
        Ok(App {
            hover_fade: Default::default(),
            hwnd,
            cfg,
            gfx,
            tabs: Vec::new(),
            active: 0,
            projects: crate::projects::load(),
            accounts: crate::accounts::load(),
            shares: Vec::new(),
            chat_accounts: crate::accounts::load_chats(),
            roots: HashMap::new(),
            side: Default::default(),
            limits: Default::default(),
            panes: HashMap::new(),
            next_id: 1,
            tx,
            rx,
            targets,
            sys: SysMem::default(),
            ui: Ui::default(),
            focused: true,
            blink_from: Instant::now(),
            blink_at: None,
            blink_ms: crate::blink::system_blink_ms(),
            blink_timeout: crate::blink::system_blink_timeout_ms(),
            blink_needed: false,
            pending: Vec::new(),
            icon,
            high_surrogate: None,
            last_title: String::new(),
            alert_tab: None,
            quit_ok: false,
            saver: Default::default(),
            toast: None,
            frame_us: Default::default(),
            perf: (0, 0, 0, 0),
            chat_images: HashMap::new(),
            chat_code: HashMap::new(),
            chat_index: crate::finder::new_index(),
            thumb_miss: HashMap::new(),
            voice: None,
            voice_seq: 0,
            voice_hint: None,
            voice_note_shown: false,
            voice_test_wav: None,
            files: None,
        })
    }

    pub fn s(&self, v: f32) -> f32 {
        (v * self.gfx.scale).round()
    }

    pub(crate) fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    pub fn client(&self) -> (f32, f32) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        (rc.right as f32, rc.bottom as f32)
    }

    // ---------------- startup ----------------

    pub fn restore_or_new(&mut self, new_if_empty: bool) {
        let saved = if self.cfg.restore_tabs { config::load_session() } else { None };
        if let Some((open, w)) = saved.as_ref().and_then(|s| s.sidebar) {
            self.side.open = open;
            self.side.width = w;
        }
        self.limits.open = saved.as_ref().is_some_and(|s| s.limits_open);
        let again = saved.as_ref().is_some_and(|s| s.welcome);
        if let Some(s) = saved.filter(|s| !s.tabs.is_empty()) {
            for t in &s.tabs {
                let root = self.build_saved(&t.layout);
                let id = self.id();
                self.tabs.push(Tab { custom_title: t.title.clone(), project: t.project.clone(), ..Tab::new(id, root) });
            }
            self.active = s.active.min(self.tabs.len() - 1);
            self.side.reveal = true;
            self.relayout();
            self.wake_tab(self.active);
        } else if new_if_empty && (again || config::first_start()) {
            self.welcome_open();
        } else if new_if_empty {
            let p = self.cfg.default_profile.clone();
            self.new_tab(&p, None);
        }
    }

    fn build_saved(&mut self, n: &SavedNode) -> Node {
        match n {
            SavedNode::Leaf(sp) => {
                let id = self.id();
                let chat = sp.claude_session.clone().filter(|s| procmon::transcript_exists(s));
                let profile = if chat.is_some() { &sp.profile } else { sp.without_chat.as_ref().unwrap_or(&sp.profile) };
                let mut p = Pane::new(id, profile, sp.cwd.clone());
                p.account = sp.account.clone();
                p.agreed = sp.agreed.clone();
                if !sp.files.is_empty() {
                    p.file = Some(Box::new(crate::fileview::FileView::saved(&sp.files, sp.file, sp.cwd.as_deref())));
                    self.panes.insert(id, p);
                    return Node::Leaf(id);
                }
                if let Some(repo) = &sp.git {
                    p.git = Some(Box::new(crate::gitview::GitView::new(sp.cwd.as_deref().unwrap_or(repo), Some(repo.clone()))));
                    self.panes.insert(id, p);
                    self.git_start(id);
                    return Node::Leaf(id);
                }
                p.dormant = Some(Dormant {
                    claude_session: chat,
                    claude_name: sp.claude_name.clone(),
                    ..Default::default()
                });
                self.panes.insert(id, p);
                Node::Leaf(id)
            }
            SavedNode::Split { vertical, ratio, a, b } => Node::Split {
                vertical: *vertical,
                ratio: *ratio,
                a: Box::new(self.build_saved(a)),
                b: Box::new(self.build_saved(b)),
            },
        }
    }

    pub fn saved_window() -> Option<config::SavedWindow> {
        config::load_session().and_then(|s| s.window)
    }

    /// Everything that comes back at the next start (saver.rs). `running`: a chat that ended a
    /// moment ago still counts as open.
    pub fn session(&self, running: bool) -> SavedSession {
        let mut tabs = Vec::new();
        let (mut active, mut welcome) = (0, false);
        for (i, t) in self.tabs.iter().enumerate() {
            // The first page does not come back next to other tabs.
            if self.only_welcome(&t.root) {
                welcome = true;
                continue;
            }
            if i <= self.active {
                active = tabs.len();
            }
            tabs.push(SavedTab { title: t.custom_title.clone(), project: t.project.clone(), layout: self.save_node(&t.root, running) });
        }
        let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let window = unsafe { GetWindowPlacement(self.hwnd, &mut wp) }.ok().map(|_| {
            let r = wp.rcNormalPosition;
            config::SavedWindow {
                x: r.left,
                y: r.top,
                w: r.right - r.left,
                h: r.bottom - r.top,
                // In the taskbar now, and it comes back maximized from there.
                maximized: wp.showCmd == SW_SHOWMAXIMIZED.0 as u32 || wp.showCmd == SW_SHOWMINIMIZED.0 as u32 && wp.flags.contains(WPF_RESTORETOMAXIMIZED),
            }
        });
        SavedSession { window, welcome: welcome && tabs.is_empty(), tabs, active, sidebar: Some((self.side.open, self.side.width)), limits_open: self.limits.open }
    }

    fn only_welcome(&self, n: &Node) -> bool {
        n.leaves().iter().all(|id| self.panes.get(id).is_some_and(|p| p.welcome.is_some()))
    }

    fn save_node(&self, n: &Node, running: bool) -> SavedNode {
        match n {
            Node::Leaf(id) => {
                let p = &self.panes[id];
                let mut session = p.chat_id().map(String::from);
                let mut name = match &p.dormant {
                    Some(d) => d.claude_name.clone(),
                    None => session.as_ref().map(|_| p.display_title()),
                };
                if let (None, None, true, Some(e)) = (&session, &p.dormant, running, p.ended.as_ref().filter(|e| e.just_now())) {
                    session = Some(e.chat.clone());
                    name = Some(e.name.clone());
                }
                // Whether the chat is on disk is looked up when it comes back: this runs once a
                // second, and an empty chat can get its first message at any time.
                let profile = if session.is_some() { "Claude".to_string() } else { p.profile.clone() };
                let without_chat = Some(p.profile.clone()).filter(|own| *own != profile);
                let (files, file) = p.file.as_ref().map(|f| f.save()).unwrap_or_default();
                SavedNode::Leaf(SavedPane {
                    profile,
                    cwd: p.cwd.clone(),
                    account: p.account.clone(),
                    agreed: p.agreed.clone().filter(|a| session.as_ref() == Some(a)),
                    claude_session: session,
                    claude_name: name,
                    without_chat,
                    files,
                    file,
                    git: p.git.as_ref().map(|g| g.save()),
                })
            }
            Node::Split { vertical, ratio, a, b } => SavedNode::Split {
                vertical: *vertical,
                ratio: *ratio,
                a: Box::new(self.save_node(a, running)),
                b: Box::new(self.save_node(b, running)),
            },
        }
    }

    // ---------------- panes ----------------

    fn cmd_for(&self, p: &Pane) -> (String, Option<String>) {
        if let Some(sid) = p.dormant.as_ref().and_then(|d| d.claude_session.clone()) {
            return (format!("{} --resume {}", self.cfg.claude_command, sid), p.cwd.clone());
        }
        let prof = self.cfg.profile(&p.profile);
        (prof.command, p.cwd.clone().or(prof.cwd))
    }

    pub(crate) fn start_pane(&mut self, id: u64, cmd_override: Option<String>, reuse: bool) {
        let (cols, lines, cw, ch) = {
            let p = &self.panes[&id];
            (p.cols, p.lines, self.gfx.cell_w, self.gfx.cell_h)
        };
        let account = self.panes[&id].account.clone();
        if let Err(why) = self.account_ready(&account) {
            if let Some(p) = self.panes.get_mut(&id) {
                p.dormant.get_or_insert_default().claude_name.get_or_insert(format!("Could not start: {why}"));
            }
            self.show_toast(why);
            return;
        }
        let (mut cmd, cwd) = self.cmd_for(&self.panes[&id]);
        if let Some(c) = cmd_override {
            cmd = c;
        }
        let reuse_args = if reuse {
            let p = self.panes.get_mut(&id).unwrap();
            match (p.live.take(), p.slot.clone()) {
                (Some(old), Some(slot)) => {
                    let t = old.term.clone();
                    std::mem::forget(old); // the old process already ended; keep its screen
                    Some((t, slot))
                }
                _ => None,
            }
        } else {
            None
        };
        let agreed = {
            let p = &self.panes[&id];
            let chat = p.dormant.as_ref().and_then(|d| d.claude_session.as_ref());
            chat.is_some() && chat == p.agreed.as_ref()
        };
        let with_status = self.with_status(&cmd);
        let vim = self.cfg.vim && with_status != cmd;
        let res = spawn(SpawnArgs {
            pane: id,
            account: &account,
            agreed,
            cmd: &with_status,
            cwd: cwd.as_deref(),
            cols,
            lines,
            cell_w: cw,
            cell_h: ch,
            scrollback: self.cfg.scrollback_lines,
            tx: self.tx.clone(),
            reuse: reuse_args,
        });
        let p = self.panes.get_mut(&id).unwrap();
        match res {
            Ok((live, slot)) => {
                let pid = live.pid;
                p.live = Some(live);
                // The title of the program before it. Not every console says a new one at the start.
                p.osc_title = None;
                p.predict.vim = vim;
                p.slot = Some(slot);
                p.resumed = p.dormant.take().filter(|d| d.claude_session.is_some());
                p.exited = false;
                p.started = Instant::now();
                p.cache.clear();
                let mut t = self.targets.lock().unwrap();
                t.retain(|t| t.0 != id);
                t.push((id, pid, crate::accounts::dir_of(&account)));
            }
            Err(e) => {
                crate::log(&format!("could not start '{cmd}': {e}"));
                if e.kind() == std::io::ErrorKind::NotFound && Config::is_claude_command(&cmd) {
                    // Its chat, if it had one, stays: Enter tries again.
                    p.dormant.get_or_insert_default().no_claude = true;
                    return;
                }
                p.dormant = Some(Dormant { claude_name: Some(format!("Could not start: {cmd}")), ..Default::default() });
            }
        }
    }

    pub(crate) fn add_pane(&mut self, profile: &str, cwd: Option<String>) -> u64 {
        let id = self.id();
        self.panes.insert(id, Pane::new(id, profile, cwd));
        id
    }

    pub fn new_tab(&mut self, profile: &str, cwd: Option<String>) {
        self.new_tab_as(profile, cwd, None);
    }

    /// A new tab with this Claude account; None = its project's default account.
    pub fn new_tab_as(&mut self, profile: &str, cwd: Option<String>, account: Option<String>) {
        self.new_tab_with(profile, cwd, account, None);
    }

    /// `cmd`: runs this instead of the profile's command, only this once.
    pub fn new_tab_with(&mut self, profile: &str, cwd: Option<String>, account: Option<String>, cmd: Option<String>) {
        // A folder asked for by name always wins (Duplicate tab, "Open Claude in folder").
        let asked = cwd.is_some();
        let cwd = cwd.or_else(|| self.focused_pane().and_then(|p| p.cwd.clone()));
        let prof = self.cfg.profile(profile);
        // Inside a project a new tab stays in it. The profile's own folder counts elsewhere.
        let here = self.tabs.get(self.active).map(|t| (t.group.clone(), t.project.clone())).filter(|_| !asked);
        let in_project = here.as_ref().is_some_and(|(g, _)| g != crate::projects::OTHER);
        let cwd = if !asked && !in_project && prof.cwd.is_some() && profile != self.focused_pane().map(|p| p.profile.clone()).unwrap_or_default() {
            prof.cwd.clone()
        } else {
            cwd.or(prof.cwd.clone())
        };
        let id = self.add_pane(&prof.name, cwd);
        let tid = self.id();
        self.tabs.push(Tab { project: here.and_then(|h| h.1), ..Tab::new(tid, Node::Leaf(id)) });
        self.side.reveal = true;
        self.active = self.tabs.len() - 1;
        self.relayout();
        let account = account.unwrap_or_else(|| self.project_account(&self.tabs[self.active].group));
        if let Some(p) = self.panes.get_mut(&id) {
            p.account = account;
        }
        self.start_pane(id, cmd, false);
        self.invalidate();
    }

    pub fn split(&mut self, vertical: bool) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let target = tab.focus;
        let (profile, cwd, account) = {
            let p = &self.panes[&target];
            // Next to a file: a new chat (or your default program).
            (if p.shows() { self.cfg.default_profile.clone() } else { p.profile.clone() }, p.cwd.clone(), p.account.clone())
        };
        let id = self.add_pane(&profile, cwd);
        if let Some(p) = self.panes.get_mut(&id) {
            p.account = account;
        }
        let tab = &mut self.tabs[self.active];
        tab.root.split(target, id, vertical);
        tab.focus = id;
        self.relayout();
        self.start_pane(id, None, false);
        self.invalidate();
    }

    /// Moves every pane of tab `src` next to pane `target` (in another tab): right of it
    /// when `vertical`, below it otherwise. Tab `src` goes away, but its programs keep
    /// running (nothing restarts, chats are not touched).
    pub fn join_tab(&mut self, src: usize, target: u64, vertical: bool) -> bool {
        let Some(dst) = self.tab_of(target) else { return false };
        if src == dst || src >= self.tabs.len() {
            return false;
        }
        let moved = self.tabs.remove(src);
        let dst = if dst > src { dst - 1 } else { dst };
        let tab = &mut self.tabs[dst];
        tab.root.split_with(target, moved.root, vertical);
        tab.focus = moved.focus;
        tab.zoom = None;
        self.activate(dst);
        true
    }

    /// Takes a pane out of a split and gives it its own tab (right after the old one).
    /// Returns false when it is already alone in its tab.
    pub fn detach_pane(&mut self, id: u64) -> bool {
        let Some(ti) = self.tab_of(id) else { return false };
        if !self.tabs[ti].root.remove(id) {
            return false;
        }
        let tab = &mut self.tabs[ti];
        if tab.focus == id {
            tab.focus = tab.root.leaves()[0];
        }
        if tab.zoom == Some(id) {
            tab.zoom = None;
        }
        let project = self.tabs[ti].project.clone();
        let tid = self.id();
        self.tabs.insert(ti + 1, Tab { project, ..Tab::new(tid, Node::Leaf(id)) });
        self.activate(ti + 1);
        true
    }

    /// "Split with another tab ▸": every tab except `skip`, to the right of this one or below.
    fn join_menu_items(&mut self, skip: usize) -> Vec<(u32, String)> {
        let others: Vec<usize> = (0..self.tabs.len()).filter(|i| *i != skip).collect();
        if others.is_empty() {
            return Vec::new();
        }
        let mut items = vec![(SUB_START, "Split with another tab".to_string())];
        for (label, base) in [("On the right", JOIN_RIGHT), ("Below", JOIN_DOWN)] {
            items.push((0, String::new()));
            items.push((SUB_HEAD, label.to_string()));
            for (k, i) in others.iter().enumerate() {
                let from = if self.tabs[*i].group == self.tabs[skip].group { String::new() } else { format!("\t{}", self.project_label(&self.tabs[*i].group)) };
                items.push((base + k as u32, format!("{}{from}", self.tab_title(*i))));
            }
        }
        items.push((SUB_END, String::new()));
        self.ui.join_tabs = others.iter().map(|i| self.tabs[*i].id).collect();
        items
    }

    /// The tab a menu line stands for: one to split with, or a Claude to ask.
    pub fn menu_tab(&self, ctx: MenuCtx, cmd: u32) -> Option<u64> {
        match cmd {
            JOIN_RIGHT..JOIN_DOWN => self.ui.join_tabs.get((cmd - JOIN_RIGHT) as usize).copied(),
            c if (JOIN_DOWN..JOIN_DOWN + 1000).contains(&c) => self.ui.join_tabs.get((c - JOIN_DOWN) as usize).copied(),
            c if (crate::ask::ASK_BASE..JOIN_RIGHT).contains(&c) && matches!(ctx, MenuCtx::Pane(_)) => {
                let pane = *self.ui.ask_targets.get((c - crate::ask::ASK_BASE) as usize)?;
                self.tab_of(pane).map(|i| self.tabs[i].id)
            }
            _ => None,
        }
    }

    /// A pick from `join_menu_items`: brings that tab next to pane `target`.
    fn join_menu_pick(&mut self, cmd: u32, target: u64) -> bool {
        let (src, vertical) = match cmd {
            c if (JOIN_RIGHT..JOIN_DOWN).contains(&c) => (c - JOIN_RIGHT, true),
            c if (JOIN_DOWN..JOIN_DOWN + 1000).contains(&c) => (c - JOIN_DOWN, false),
            _ => return false,
        };
        let Some(src) = self.ui.join_tabs.get(src as usize).and_then(|id| self.tab_by_id(*id)) else { return false };
        self.join_tab(src, target, vertical)
    }

    pub fn focused_id(&self) -> Option<u64> {
        self.tabs.get(self.active).map(|t| t.focus)
    }

    pub fn focused_pane(&self) -> Option<&Pane> {
        self.focused_id().and_then(|id| self.panes.get(&id))
    }

    pub fn tab_by_id(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    pub fn tab_of(&self, pane: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.root.leaves().contains(&pane))
    }

    fn kill_pane(&mut self, id: u64) {
        self.voice_pane_closed(id);
        self.share_pane_closed(id);
        if let Some(mut p) = self.panes.remove(&id) {
            p.closing = true;
            p.live = None;
        }
        self.targets.lock().unwrap().retain(|t| t.0 != id);
    }

    pub fn close_pane(&mut self, id: u64, ask: bool) {
        if ask && self.panes.get(&id).and_then(|p| p.claude_status()) == Some("busy") {
            let text = "Claude is still working in it. Closing it stops that work.\n\nThe chat is kept: Ctrl+Shift+P finds it again.";
            self.ask(Question::stop(I_CLOSE, "Close this pane?", text, "Close pane"), Confirmed::ClosePane(id));
            return;
        }
        let Some(ti) = self.tab_of(id) else { return };
        if !self.tabs[ti].root.remove(id) {
            self.close_tab(ti, false);
            return;
        }
        self.kill_pane(id);
        let tab = &mut self.tabs[ti];
        if tab.focus == id {
            tab.focus = tab.root.leaves()[0];
        }
        self.relayout();
        self.invalidate();
    }

    pub fn close_tab(&mut self, idx: usize, ask: bool) {
        if idx >= self.tabs.len() {
            return;
        }
        let leaves = self.tabs[idx].root.leaves();
        if ask && leaves.iter().any(|id| self.panes.get(id).and_then(|p| p.claude_status()) == Some("busy")) {
            let text = "Claude is still working in this tab. Closing it stops that work.\n\nThe chat is kept: Ctrl+Shift+P finds it again.";
            let title = format!("Close “{}”?", short(&self.tab_title(idx)));
            self.ask(Question::stop(I_CLOSE, title, text, "Close tab"), Confirmed::CloseTab(self.tabs[idx].id));
            return;
        }
        for id in leaves {
            self.kill_pane(id);
        }
        // Where each tab is drawn now (mid-slide included), so the rest can slide from there.
        let old_x: Vec<(u64, f32)> = (0..self.tabs.len()).filter_map(|i| Some((self.tabs[i].id, self.tab_draw_rect(i)?.x))).collect();
        let group = self.tabs[idx].group.clone();
        let gone = self.tab_draw_rect(idx).unwrap_or_default();
        let plus_x = self.ui.plus.x + self.ui.tab_slide.as_ref().map_or(0.0, |sl| (sl.plus_x - self.ui.plus.x) * (1.0 - sl.progress()));
        self.ui.tab_slide = Some(TabSlide { start: Instant::now(), old_x, gone, plus_x });
        self.tabs.remove(idx);
        if self.tabs.is_empty() {
            self.quit_ok = true;
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    Some(self.hwnd),
                    windows::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                    Default::default(),
                    Default::default(),
                );
            }
            return;
        }
        if self.active != idx {
            // Another tab than the open one: nothing else changes, and the sidebar stays put.
            if self.active > idx {
                self.active -= 1;
            }
            self.relayout();
            self.update_title();
            self.invalidate();
            return;
        } else {
            // The next tab of the same project, else the one before it, else any.
            let same = |i: usize| self.tabs.get(i).is_some_and(|t| t.group == group);
            self.active = if same(idx) || idx == 0 { idx } else if same(idx - 1) { idx - 1 } else { idx.min(self.tabs.len() - 1) };
        }
        self.activate(self.active);
    }

    pub fn activate(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        self.active = idx;
        self.ui.search = None;
        self.ui.rename = None;
        if self.focused {
            self.tabs[idx].alert = Alert::None;
        }
        self.side.reveal = true;
        // This can sort the tabs again, so `idx` may be another tab after it.
        self.relayout();
        let (tab, group) = (self.tabs[self.active].id, self.tabs[self.active].group.clone());
        if let Some(p) = self.projects.iter_mut().find(|p| crate::projects::same(&p.root, &group)) {
            p.last = tab;
        }
        self.wake_tab(self.active);
        self.update_title();
        self.invalidate();
    }

    /// Start the plain shells of a restored tab. Chats wait for Enter (they can use a lot of RAM).
    fn wake_tab(&mut self, idx: usize) {
        for id in self.tabs[idx].root.leaves() {
            let wake = self.panes.get(&id).is_some_and(|p| {
                p.dormant.as_ref().is_some_and(|d| d.claude_session.is_none() && d.freed_mb.is_none())
                    && !Config::is_claude_command(&self.cfg.profile(&p.profile).command)
            });
            if wake {
                self.start_pane(id, None, false);
            }
        }
    }

    /// Open a new tab that resumes an existing chat (`grace --resume <id>`).
    pub fn resume_chat(&mut self, session: &str, cwd: Option<String>) {
        let id = self.add_pane("Claude", cwd.or_else(|| self.cfg.profile("Claude").cwd));
        self.use_account_of(id, session);
        if let Some(p) = self.panes.get_mut(&id) {
            p.dormant = Some(Dormant { claude_session: Some(session.to_string()), ..Default::default() });
        }
        let tid = self.id();
        self.tabs.push(Tab::new(tid, Node::Leaf(id)));
        self.active = self.tabs.len() - 1;
        self.side.reveal = true;
        self.relayout();
        self.start_pane(id, None, false);
        self.invalidate();
    }

    pub fn resume(&mut self, id: u64) {
        if self.switching_to(id).is_some() {
            return; // its old Claude is still stopping
        }
        let other = self.panes.get(&id).and_then(|p| p.dormant.as_ref()).and_then(|d| d.elsewhere);
        if let Some(pid) = other.filter(|pid| procmon::alive(*pid)) {
            let text = format!("Close it there first (process {pid}). If you resume it here too, two copies of the same chat run at once.");
            self.ask(Question::new(crate::sharecard::I_WARN, "This chat is open in another window", &text, "Resume here anyway"), Confirmed::ResumeAnyway(id));
            return;
        }
        if self.panes.get(&id).is_some_and(|p| p.dormant.is_some()) {
            let page = self.page_before(id);
            self.start_pane(id, None, false);
            self.page_goes(page);
            self.invalidate();
        }
    }

    /// Restart Claude in this tab with the same chat. A long-running Claude keeps growing;
    /// a fresh one loads the same chat and uses far less (measured 1,655 MB -> 580 MB).
    pub fn refresh_tab(&mut self, idx: usize) {
        let Some(tab) = self.tabs.get(idx) else { return };
        for id in tab.root.leaves() {
            let Some(p) = self.panes.get_mut(&id) else { continue };
            let Some(c) = p.stats.claude.clone() else { continue };
            if !procmon::transcript_exists(&c.session_id) {
                continue;
            }
            let name = p.display_title();
            p.closing = true;
            p.live = None;
            p.closing = false;
            p.stats = Default::default();
            p.prev_status = None;
            p.idle_since = None;
            p.dormant = Some(Dormant { claude_session: Some(c.session_id), claude_name: Some(name), ..Default::default() });
            self.targets.lock().unwrap().retain(|t| t.0 != id);
            self.start_pane(id, None, false);
        }
        self.invalidate();
    }

    /// How many Claude chats other windows have that `import_chats` can bring here.
    pub fn chats_elsewhere(&self) -> usize {
        let ours: Vec<u32> = self.panes.values().filter_map(|p| p.stats.claude.as_ref().map(|c| c.pid)).collect();
        procmon::other_chats(&ours).iter().filter(|c| procmon::transcript_exists(&c.session_id) && !self.panes.values().any(|p| p.chat_id() == Some(c.session_id.as_str()))).count()
    }

    /// Claude chats open in other windows (Warp...) become sleeping tabs here.
    pub fn import_chats(&mut self) -> usize {
        let ours: Vec<u32> = self.panes.values().filter_map(|p| p.stats.claude.as_ref().map(|c| c.pid)).collect();
        let known: Vec<String> = self.panes.values().filter_map(|p| p.chat_id().map(String::from)).collect();
        let mut n = 0;
        for c in procmon::other_chats(&ours) {
            if known.contains(&c.session_id) || !procmon::transcript_exists(&c.session_id) {
                continue;
            }
            let name = procmon::chat_title(&c.session_id).unwrap_or(c.name.clone());
            let id = self.add_pane("Claude", Some(c.cwd.clone()).filter(|s| !s.is_empty()));
            if let Some(p) = self.panes.get_mut(&id) {
                p.account = crate::accounts::id_of(&c.dir);
                p.dormant = Some(Dormant {
                    claude_session: Some(c.session_id.clone()),
                    claude_name: Some(if name.is_empty() { "Imported chat".into() } else { name }),
                    elsewhere: Some(c.pid),
                    ..Default::default()
                });
            }
            let tid = self.id();
            self.tabs.push(Tab::new(tid, Node::Leaf(id)));
            n += 1;
        }
        self.relayout();
        self.invalidate();
        n
    }

    /// A short message at the bottom of the window. It goes away after 4 seconds.
    pub fn show_toast(&mut self, text: String) {
        self.toast = Some((text, Instant::now()));
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), 2, 4000, None);
        }
        self.invalidate();
    }

    pub fn toggle_zoom(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        tab.zoom = if tab.zoom.is_some() { None } else { Some(tab.focus) };
        self.relayout();
        self.invalidate();
    }

    /// True when a Claude in this tab is big and has been idle 10+ minutes.
    pub fn refresh_hint(&self, idx: usize) -> bool {
        let warn = self.cfg.ram_warn_mb * 1_048_576;
        self.tabs[idx].root.leaves().iter().filter_map(|id| self.panes.get(id)).any(|p| {
            p.stats.claude.is_some() && p.stats.mem >= warn && p.idle_since.is_some_and(|t| t.elapsed() >= Duration::from_secs(600))
        })
    }

    /// Estimated RAM a refresh gives back: a fresh Claude with a big chat used ~600 MB here.
    pub fn refresh_gain(&self, idx: usize) -> u64 {
        self.tabs[idx]
            .root
            .leaves()
            .iter()
            .filter_map(|id| self.panes.get(id))
            .filter(|p| p.stats.claude.is_some())
            .map(|p| p.stats.mem.saturating_sub(600 * 1_048_576))
            .sum()
    }

    /// Stop a tab's programs to free RAM. The chat id is kept, so Enter resumes it.
    pub fn sleep_tab(&mut self, idx: usize) {
        let Some(tab) = self.tabs.get(idx) else { return };
        for id in tab.root.leaves() {
            let Some(p) = self.panes.get_mut(&id) else { continue };
            if p.live.is_none() {
                continue;
            }
            let freed = p.stats.mem / 1_048_576;
            let chat = p.chat_id().map(String::from);
            let name = p.display_title();
            p.closing = true;
            p.live = None;
            p.closing = false;
            p.cache.clear();
            p.dormant = Some(Dormant {
                claude_session: chat.filter(|s| procmon::transcript_exists(s)),
                claude_name: Some(name),
                freed_mb: Some(freed),
                ..Default::default()
            });
            p.stats = Default::default();
            p.prev_status = None;
            self.targets.lock().unwrap().retain(|t| t.0 != id);
            self.share_pane_closed(id);
            // The buttons of its ports go. Not a new layout: that can sort the tabs, and
            // `idx` and the caller's numbers would mean other tabs.
            if let Some(t) = self.ui.tools.iter_mut().find(|t| t.id == id) {
                t.n_ports = 0;
            }
        }
        self.tabs[idx].alert = Alert::None;
        self.invalidate();
    }

    // ---------------- layout ----------------

    pub fn bar_h(&self) -> f32 {
        self.s(BAR_H)
    }

    pub fn relayout(&mut self) {
        self.regroup();
        let (w, h) = self.client();
        let top = self.bar_h();
        if w < 50.0 || h < top + 20.0 {
            // Minimized or not shown yet: keep the old sizes.
            return;
        }
        let area = self.page_rect();
        let gap = self.s(GAP);
        let (px, py) = (self.s(PAD_X), self.s(PAD_Y));
        let (cw, ch) = (self.gfx.cell_w, self.gfx.cell_h);
        let mut all = Vec::new();
        for tab in &self.tabs {
            let mut rects = Vec::new();
            let mut divs = Vec::new();
            match tab.zoom.filter(|z| tab.root.leaves().contains(z)) {
                Some(z) => rects.push((z, area)),
                None => tab.root.layout(area, gap, &mut rects, &mut divs),
            }
            all.push((rects, divs));
        }
        for (ti, (rects, divs)) in all.into_iter().enumerate() {
            let mut term_rects = Vec::new();
            let mut boxes = Vec::new();
            let mut tools = Vec::new();
            let mut thumb_panes = Vec::new();
            for (id, r) in rects {
                // A Claude pane gets, from the bottom up: the toolbar, the typing box (when
                // open), and the terminal. Thumbnails float over the terminal's right edge.
                let mut tr = r;
                let bar = self.toolbar_wanted(id);
                if bar {
                    let t = self.toolbar_geometry(id, r);
                    tr = Rect::new(r.x, r.y, r.w, (t.rect.y - r.y).max(ch + 2.0 * py));
                    tools.push(t);
                }
                if let Some(p) = self.panes.get_mut(&id) {
                    p.compose.bar = bar;
                }
                if self.box_wanted(id) {
                    let area = tr;
                    let (b, lines) = self.box_geometry(id, area);
                    tr = Rect::new(r.x, r.y, r.w, (b.rect.y - r.y).max(ch + 2.0 * py));
                    if let Some(p) = self.panes.get_mut(&id) {
                        p.compose.shown = true;
                        p.compose.shown_lines = lines;
                    }
                    boxes.push(b);
                } else if let Some(p) = self.panes.get_mut(&id) {
                    p.compose.shown = false;
                }
                // Thumbnails: only for Claude. They take no columns (they are drawn on
                // empty space), so the terminal keeps its full width.
                let claude = self.panes.get(&id).is_some_and(|p| p.dormant.is_none() && p.is_claude());
                if bar && claude && self.cfg.thumbnails && tr.w > 60.0 * cw {
                    thumb_panes.push(id);
                }
                if let Some(p) = self.panes.get_mut(&id) {
                    let cols = (((tr.w - 2.0 * px) / cw).floor() as usize).max(2);
                    let lines = (((tr.h - 2.0 * py) / ch).floor() as usize).max(1);
                    if cols != p.cols || lines != p.lines {
                        p.cols = cols;
                        p.lines = lines;
                        p.cache.clear();
                        if let Some(l) = &p.live {
                            l.resize(cols, lines, cw, ch);
                        }
                    }
                }
                term_rects.push((id, tr));
            }
            if ti == self.active {
                self.ui.panes = term_rects;
                self.ui.dividers = divs;
                self.ui.boxes = boxes;
                self.ui.tools = tools;
                self.ui.thumb_panes = thumb_panes;
            }
        }
        self.layout_bar();
    }

    /// Where tab `i` is drawn right now: its place, or on the way there after a close.
    pub fn tab_draw_rect(&self, i: usize) -> Option<Rect> {
        let r = self.ui.tabs.get(i).filter(|t| t.rect.w > 0.0)?.rect;
        Some(Rect::new(r.x + self.tab_dx(i), r.y, r.w, r.h))
    }

    /// How far tab `i` is still from its place while the tabs slide (0 when not sliding).
    pub fn tab_dx(&self, i: usize) -> f32 {
        let Some(sl) = &self.ui.tab_slide else { return 0.0 };
        let (Some(t), Some(hit)) = (self.tabs.get(i), self.ui.tabs.get(i)) else { return 0.0 };
        let p = sl.progress();
        if p >= 1.0 {
            return 0.0;
        }
        sl.old_x.iter().find(|(id, _)| *id == t.id).map_or(0.0, |(_, x)| (x - hit.rect.x) * (1.0 - p))
    }

    /// The page: a card on the window's base, with the strip above it and the sidebar left.
    pub fn page_rect(&self) -> Rect {
        let (w, h) = self.client();
        let (m, top) = (self.s(8.0).round(), self.bar_h());
        let left = self.side_w().max(m);
        Rect::new(left, top, (w - left - m).max(0.0), (h - top - m).max(0.0))
    }

    pub fn layout_bar(&mut self) {
        self.layout_side();
        let (w, _) = self.client();
        let s = self.gfx.scale;
        let top = (6.0 * s).round();
        let h = (28.0 * s).round();
        let sys_w = (150.0 * s).round();
        let btn = (28.0 * s).round();
        let side = self.side_w();
        let left = if side > 0.0 { side } else { self.side.toggle.right() + (6.0 * s).round() };
        // Right side: RAM meter, then minimize / maximize / close. Keep a free strip after
        // the + button: it is where you grab the window to move it.
        let caps = 3.0 * (crate::titlebar::CAP_W * s).round();
        let grab = (48.0 * s).round();
        let gap = (4.0 * s).round();
        let room = w - left - 2.0 * btn - 16.0 * s - caps - grab;
        // Where the Git page stands: three small buttons, when there is room.
        let place_w = self.git_place_room();
        let place_w = if room - place_w < 200.0 * s { 0.0 } else { place_w };
        let room = room - place_w;
        // The RAM meter goes first when the window is narrow.
        let sys_w = if room - sys_w < 220.0 * s { 0.0 } else { sys_w };
        let mut shown = self.strip_tabs();
        let at = shown.iter().position(|&i| i == self.active).unwrap_or(0);
        let (tw, fit) = strip_fit(room - sys_w, shown.len(), 56.0 * s, 230.0 * s, gap);
        // No room for all: show a part that has the open tab in it.
        let first = self.ui.strip_first.clamp((at + 1).saturating_sub(fit), at).min(shown.len().saturating_sub(fit));
        self.ui.strip_first = first;
        shown = shown.into_iter().skip(first).take(fit).collect();
        // Little room in a tab: its RAM goes first, then its × (middle click still closes).
        let (has_badge, has_close) = (tw >= 140.0 * s, tw >= 110.0 * s);
        let mut x = left;
        self.ui.tabs.clear();
        for i in 0..self.tabs.len() {
            if !shown.contains(&i) {
                // Another project's tab (only in the sidebar), or no room for it.
                self.ui.tabs.push(TabHit { rect: Rect::default(), close: Rect::default(), badge: Rect::default() });
                continue;
            }
            let r = Rect::new(x, top, tw, h);
            let ch = (18.0 * s).round();
            let cs = if has_close { ch } else { 0.0 };
            let close = Rect::new(r.right() - cs - 8.0 * s, r.y + (h - ch) / 2.0, cs, ch);
            let bw = if has_badge { (44.0 * s).round() } else { 0.0 };
            let badge = Rect::new(close.x - bw - 4.0 * s, r.y + (h - 16.0 * s) / 2.0, bw, (16.0 * s).round());
            self.ui.tabs.push(TabHit { rect: r, close, badge });
            x += tw + gap;
        }
        let by = top + (h - btn) / 2.0;
        self.ui.plus = Rect::new(x + 4.0 * s, by, btn, btn);
        self.ui.menu = Rect::new(self.ui.plus.right() + (2.0 * s).round(), by, btn, btn);
        self.ui.sys = Rect::new(w - caps - sys_w - 12.0 * s, top, sys_w, h);
        self.git_place_layout(self.ui.sys.x - 14.0 * s, place_w);
        self.layout_caption();
    }

    /// What a hover highlight belongs to at (x, y): a tab, +, the ☰ next to it (0 = none).
    pub fn hover_key(&self, x: f32, y: f32) -> u64 {
        if x < 0.0 {
            return 0;
        }
        let side = self.side_hover_key(x, y);
        if side != 0 || x < self.side_w() {
            return side;
        }
        if y >= self.bar_h() {
            if let Some(k) = self.git_hover_key(x, y).or_else(|| self.file_hover_key(x, y)).or_else(|| self.welcome_hover_key(x, y)) {
                return k;
            }
            return match self.tool_hover_key(x, y) {
                0 => self.page_hover_key(x, y),
                k => k,
            };
        }
        if let Some(i) = self.ui.tabs.iter().position(|t| t.rect.contains(x, y)) {
            return self.tabs.get(i).map_or(0, |t| t.id | 2 << 40);
        }
        if let Some(k) = self.git_place_hover(x, y) {
            return k;
        }
        if self.ui.plus.contains(x, y) {
            return 3 << 40;
        }
        if self.ui.menu.contains(x, y) {
            return 4 << 40;
        }
        0
    }

    pub fn text_origin(&self, r: Rect) -> (f32, f32) {
        (r.x + self.s(PAD_X), r.y + self.s(PAD_Y))
    }

    pub fn set_scale(&mut self, scale: f32) {
        let fam = self.cfg.font_family.clone();
        let pt = self.gfx.font_pt;
        let _ = self.gfx.set_font(&fam, pt, scale);
        for p in self.panes.values_mut() {
            p.cache.clear();
        }
        self.asks_again();
        self.relayout();
        self.invalidate();
    }

    pub fn zoom(&mut self, delta: f32) {
        let fam = self.cfg.font_family.clone();
        let pt = if delta == 0.0 { self.cfg.font_size } else { (self.gfx.font_pt + delta).clamp(6.0, 40.0) };
        let scale = self.gfx.scale;
        let _ = self.gfx.set_font(&fam, pt, scale);
        for p in self.panes.values_mut() {
            p.cache.clear();
        }
        self.relayout();
        self.invalidate();
    }

    // ---------------- titles & alerts ----------------

    pub fn tab_title(&self, idx: usize) -> String {
        let t = &self.tabs[idx];
        if let Some(c) = &t.custom_title {
            return c.clone();
        }
        self.panes.get(&self.title_pane(t)).map(|p| p.display_title()).unwrap_or_default()
    }

    /// "busy", "asking", "idle", "shell" (no Claude), "sleeping", "exited".
    pub fn tab_status(&self, idx: usize) -> &'static str {
        let leaves = self.tabs[idx].root.leaves();
        let ps: Vec<&Pane> = leaves.iter().filter_map(|id| self.panes.get(id)).filter(|p| !p.shows()).collect();
        if ps.iter().any(|p| p.claude_status() == Some("asking")) {
            return "asking";
        }
        if ps.iter().any(|p| p.claude_status() == Some("busy")) {
            return "busy";
        }
        if ps.iter().any(|p| p.stats.claude.is_some()) {
            return "idle";
        }
        if !ps.is_empty() && ps.iter().all(|p| p.dormant.is_some()) {
            return "sleeping";
        }
        "shell"
    }

    pub fn tab_mem(&self, idx: usize) -> u64 {
        self.tabs[idx].root.leaves().iter().filter_map(|id| self.panes.get(id)).map(|p| p.stats.mem).sum()
    }

    fn update_title(&mut self) {
        if self.tabs.is_empty() {
            return;
        }
        let name = if crate::dev() { "Grace (test copy)" } else { "Grace" };
        let t = format!("{} — {name}", self.tab_title(self.active));
        if t != self.last_title {
            unsafe {
                let _ = SetWindowTextW(self.hwnd, &HSTRING::from(t.as_str()));
            }
            self.last_title = t;
        }
    }

    fn alert(&mut self, ti: usize, kind: Alert, body: String) {
        let visible = ti == self.active && self.focused;
        if visible {
            return;
        }
        self.tabs[ti].alert = kind;
        if !self.focused {
            win::flash(self.hwnd);
            if self.cfg.notify_popup {
                let title = if kind == Alert::Asking { "Claude needs you" } else { "Claude finished" };
                win::tray_popup(self.hwnd, title, &body, kind == Alert::Asking);
                self.alert_tab = Some(self.tabs[ti].id);
            }
        }
    }

    pub fn on_tray(&mut self) {
        if let Some(tid) = self.alert_tab.take() {
            if let Some(i) = self.tabs.iter().position(|t| t.id == tid) {
                self.activate(i);
            }
        }
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::*;
            if IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    // ---------------- events from other threads ----------------

    /// What the tab strip shows. If this did not change, a stats update needs no repaint.
    fn bar_signature(&self) -> String {
        let mut s = String::new();
        for i in 0..self.tabs.len() {
            s.push_str(&format!(
                "{}|{}|{:?}|{};",
                self.tab_status(i),
                procmon::fmt_bytes(self.tab_mem(i)),
                self.tabs[i].alert,
                self.tab_title(i)
            ));
        }
        let gb = |b: u64| (b as f64 / 1.073_741_824e8).round() as u64;
        s.push_str(&format!("{}/{}", gb(self.sys.total - self.sys.avail), gb(self.sys.total)));
        s
    }

    pub fn drain(&mut self) {
        crate::pane::wake_handled();
        let mut paint = crate::pane::take_output_dirty();
        let before = self.bar_signature();
        while let Ok(ev) = self.rx.try_recv() {
            // A chat says its status again and again. `on_status` knows whether it is new.
            let status = matches!(&ev, AppEvent::Ipc(r) if r.json["cmd"] == "status");
            if !status && !matches!(ev, AppEvent::Stats(_) | AppEvent::File(_) | AppEvent::Projects(_) | AppEvent::Share(_) | AppEvent::Update(_) | AppEvent::Git(_) | AppEvent::Usage(_) | AppEvent::Asleep(..)) {
                paint = true;
            }
            match ev {
                AppEvent::Title(id, t) => {
                    if let Some(p) = self.panes.get_mut(&id) {
                        p.osc_title = t;
                    }
                }
                AppEvent::Bell(id) => {
                    if let Some(ti) = self.tab_of(id) {
                        if !(ti == self.active && self.focused) {
                            win::flash(self.hwnd);
                        }
                    }
                }
                AppEvent::Exited(id, pid) => self.on_exit(id, pid),
                AppEvent::Clipboard(s) => win::set_clipboard_text(self.hwnd, &s),
                AppEvent::Stats(snap) => {
                    let net = snap.net;
                    self.on_stats(snap);
                    paint |= self.limits_tick(net);
                }
                AppEvent::Ipc(req) => {
                    let out = self.on_ipc(&req.json);
                    let _ = req.reply.send(out.to_string());
                    if !self.pending.is_empty() {
                        // It opens a menu or a box, and that happens after this. The next command
                        // is for what is open then, so it waits for the next round.
                        crate::pane::wake();
                        break;
                    }
                }
                AppEvent::Voice(ev) => self.on_voice(ev),
                AppEvent::File(ev) => paint |= self.on_file(ev),
                AppEvent::Projects(news) => paint |= self.on_project_news(news),
                AppEvent::Share(ev) => paint |= self.on_share(ev),
                AppEvent::Update(ev) => paint |= self.on_update(ev),
                AppEvent::Git(ev) => paint |= self.on_git(ev),
                AppEvent::Usage(ev) => paint |= self.on_usage(ev),
                AppEvent::Asleep(id, chat, question, used) => paint |= self.on_asleep(id, chat, question, used),
            }
        }
        self.find_file_tick();
        self.finish_switches();
        self.update_title();
        self.box_check();
        paint |= self.marks_tick();
        if paint || self.bar_signature() != before {
            self.invalidate();
        }
    }

    fn on_exit(&mut self, id: u64, pid: u32) {
        let Some(p) = self.panes.get_mut(&id) else { return };
        // Another program runs here by now ("Refresh chat"): that one did not end.
        if p.closing || p.live.as_ref().is_none_or(|l| l.pid != pid) {
            return;
        }
        let was_claude = p.live.as_ref().is_some_and(|l| Config::is_claude_command(&l.cmd));
        p.ended = crate::saver::Ended::of(p);
        p.exited = true;
        self.targets.lock().unwrap().retain(|t| t.0 != id);
        if was_claude && p.started.elapsed() > Duration::from_secs(2) {
            // Like Warp: when the chat ends you land in a shell in the same folder.
            if let Some(c) = &p.stats.claude {
                if !c.cwd.is_empty() {
                    p.cwd = Some(c.cwd.clone());
                }
            }
            p.stats = Default::default();
            p.prev_status = None;
            p.status = None;
            let shell = self.cfg.fallback_shell.clone();
            self.start_pane(id, Some(shell), true);
            return;
        }
        if p.started.elapsed() < Duration::from_secs(2) {
            // It died at once: keep the pane so the error stays readable.
            self.show_toast("This program ended right after it started. Press Enter to try again.".into());
            return;
        }
        self.close_pane(id, false);
    }

    fn on_stats(&mut self, snap: procmon::Snapshot) {
        self.look_at_projects(false);
        self.sys = snap.sys;
        self.file_tick();
        let mut alerts = Vec::new();
        let mut ports_changed = false;
        let mut moved = false;
        for (id, mut st) in snap.panes {
            let Some(p) = self.panes.get_mut(&id) else { continue };
            // Asleep, or these are the numbers of the program that ran here before.
            if p.live.as_ref().is_none_or(|l| l.pid != st.root) {
                continue;
            }
            if let Some(c) = &mut st.claude {
                if c.status == "shell" {
                    c.status = "idle".into();
                }
                if !c.cwd.is_empty() {
                    // Its tab may belong to another project now.
                    moved |= p.cwd.as_deref() != Some(c.cwd.as_str());
                    p.cwd = Some(c.cwd.clone());
                }
            }
            let new = st.claude.as_ref().map(|c| c.status.clone());
            let old = p.prev_status.take();
            if new.as_deref() == Some("idle") {
                if old.as_deref() != Some("idle") || p.idle_since.is_none() {
                    p.idle_since = Some(Instant::now());
                }
            } else {
                p.idle_since = None;
            }
            p.prev_status = new.clone();
            let waiting = st.claude.as_ref().map(|c| c.waiting_for.clone()).unwrap_or_default();
            // A dev server started or stopped: the toolbar's port buttons change.
            ports_changed |= p.stats.ports != st.ports;
            p.stats = st;
            if p.stats.claude.is_some() {
                p.resumed = None;
            }
            let name = p.display_title();
            match (old.as_deref(), new.as_deref()) {
                (Some("busy"), Some("idle")) => alerts.push((id, Alert::Done, format!("{name} is done."))),
                (o, Some("asking")) if o != Some("asking") => {
                    let what = if waiting.is_empty() { "your answer".to_string() } else { waiting };
                    alerts.push((id, Alert::Asking, format!("{name} is waiting for {what}.")))
                }
                _ => {}
            }
        }
        if ports_changed || moved {
            self.relayout();
            self.invalidate();
        }
        for (id, kind, body) in alerts {
            if let Some(ti) = self.tab_of(id) {
                self.alert(ti, kind, body);
            }
        }
        self.share_tick();
        self.update_tick();
        self.git_tick();
        self.accounts_tick();
        self.save_tick();
        for (ti, t) in self.tabs.iter_mut().enumerate() {
            if t.alert == Alert::Asking {
                let still = t.root.leaves().iter().any(|id| self.panes.get(id).and_then(|p| p.claude_status()) == Some("asking"));
                if !still {
                    t.alert = Alert::None;
                }
            }
            if ti == self.active && self.focused {
                t.alert = Alert::None;
            }
        }
    }

    // ---------------- IPC ----------------

    fn tab_arg(&self, j: &serde_json::Value) -> Option<usize> {
        match j.get("tab").and_then(|v| v.as_u64()) {
            Some(n) if n >= 1 => Some(n as usize - 1).filter(|i| *i < self.tabs.len()),
            Some(_) => None,
            None => Some(self.active),
        }
    }

    fn on_ipc(&mut self, j: &serde_json::Value) -> serde_json::Value {
        let cmd = j.get("cmd").and_then(|v| v.as_str()).unwrap_or("");
        match cmd {
            "list" => {
                let tabs: Vec<_> = (0..self.tabs.len())
                    .map(|i| {
                        let session = self.tabs[i].root.leaves().iter().find_map(|id| {
                            self.panes.get(id)?.chat_id().map(String::from)
                        });
                        json!({
                            "index": i + 1,
                            "title": self.tab_title(i),
                            "status": self.tab_status(i),
                            "mem_mb": self.tab_mem(i) / 1_048_576,
                            "active": i == self.active,
                            "project": self.project_label(&self.tabs[i].group),
                            "claude_session": session,
                            "account": self.tab_account(i),
                            // Where the tab and its × are on screen (for click tests).
                            "rect": self.ui.tabs.get(i).map(|h| [h.rect.x, h.rect.y, h.rect.w, h.rect.h]),
                            "close": self.ui.tabs.get(i).map(|h| [h.close.cx(), h.close.cy()]),
                        })
                    })
                    .collect();
                let n = self.frame_us.len().max(1) as u64;
                let avg = self.frame_us.iter().sum::<u64>() / n;
                let max = self.frame_us.iter().copied().max().unwrap_or(0);
                let (hist, off) = self
                    .focused_pane()
                    .and_then(|p| p.live.as_ref())
                    .map(|l| {
                        let t = l.term.lock();
                        (t.grid().history_size(), t.grid().display_offset())
                    })
                    .unwrap_or((0, 0));
                let out = json!({"ok": true, "tabs": tabs, "grace_mb": self.sys.self_mem / 1_048_576,
                       "frame_avg_ms": avg as f64 / 1000.0, "frame_max_ms": max as f64 / 1000.0,
                       "frames": self.frame_us.len(), "history_lines": hist, "scrolled_up": off,
                       "perf_ms": {"lock_wait": self.perf.0 as f64 / 1000.0, "copy": self.perf.1 as f64 / 1000.0,
                                   "draw": self.perf.2 as f64 / 1000.0, "rows_shaped": self.perf.3}});
                self.perf = (0, 0, 0, 0);
                self.frame_us.clear();
                out
            }
            "focus" => match self.tab_arg(j) {
                Some(i) => {
                    self.activate(i);
                    self.on_tray_focus_only();
                    json!({"ok": true})
                }
                None => json!({"ok": false, "error": "no such tab"}),
            },
            "new_tab" => {
                let prof = j.get("profile").and_then(|v| v.as_str()).map(String::from).unwrap_or(self.cfg.default_profile.clone());
                let cwd = j.get("cwd").and_then(|v| v.as_str()).map(String::from);
                if let Some(sid) = j.get("resume").and_then(|v| v.as_str()) {
                    self.resume_chat(sid, cwd);
                } else {
                    self.new_tab(&prof, cwd);
                }
                json!({"ok": true, "index": self.active + 1})
            }
            "send" | "paste" => {
                let Some(ti) = self.tab_arg(j) else { return json!({"ok": false, "error": "no such tab"}) };
                let pid = self.title_pane(&self.tabs[ti]);
                let text = j.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let Some(live) = self.panes.get(&pid).and_then(|p| p.live.as_ref()) else {
                    return json!({"ok": false, "error": "that tab is asleep"});
                };
                if cmd == "send" {
                    live.write(text.into_bytes());
                    return json!({"ok": true});
                }
                // Like Ctrl+V with this text: a shell asks before several lines (tests).
                if crate::dev() && j.get("ask").is_some() {
                    self.activate(ti);
                    self.paste_text(pid, text, true);
                    return json!({"ok": true});
                }
                let image = j.get("image").and_then(|v| v.as_bool()).unwrap_or(false);
                let submit = j.get("submit").and_then(|v| v.as_bool()).unwrap_or(false);
                let tx = live.tx.clone();
                if image {
                    self.note_pasted_image(pid);
                }
                if j.get("focus").and_then(|v| v.as_bool()).unwrap_or(true) {
                    self.activate(ti);
                }
                // Text goes in as a bracketed paste, so it never touches the clipboard and
                // the clipboard keeps the picture. Then Alt+V tells Claude to paste the picture.
                std::thread::spawn(move || {
                    use alacritty_terminal::event_loop::Msg;
                    use std::borrow::Cow;
                    if !text.is_empty() {
                        let clean = text.replace("\r\n", "\r").replace('\n', "\r").replace('\x1b', "");
                        let _ = tx.send(Msg::Input(Cow::Owned(format!("\x1b[200~{clean}\x1b[201~").into_bytes())));
                        std::thread::sleep(Duration::from_millis(150));
                    }
                    if image {
                        let _ = tx.send(Msg::Input(Cow::Borrowed(b"\x1bv")));
                    }
                    if submit {
                        std::thread::sleep(Duration::from_millis(if image { 2000 } else { 300 }));
                        let _ = tx.send(Msg::Input(Cow::Borrowed(b"\r")));
                    }
                });
                json!({"ok": true})
            }
            "import" => json!({"ok": true, "added": self.import_chats()}),
            // For testing the typing box: press a key, type text, read the box.
            "key" => {
                let vk = j.get("vk").and_then(|v| v.as_u64()).unwrap_or(0) as u16;
                let b = |k: &str| j.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
                let used = self.on_key(vk, b("ctrl"), b("shift"), b("alt"));
                json!({"ok": true, "used": used})
            }
            "type" => {
                let text = j.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string();
                for u in text.encode_utf16() {
                    self.on_char(u, false);
                }
                json!({"ok": true})
            }
            "box" => self.box_state(),
            "vim" => self.vim_state(),
            "update" => self.update_state(),
            // The Git page: {"cmd":"git"} says what it shows, "do":"open" opens it, "place":1 moves it.
            "git" => {
                if j.get("do").and_then(|v| v.as_str()) == Some("open") {
                    self.open_git();
                }
                if let (Some(p), Some((id, _))) = (j.get("place").and_then(|v| v.as_u64()), self.git_here()) {
                    self.git_place(id, (p as usize).min(2));
                }
                // "only": the graph shows this branch, "" = all.
                if let (Some(b), Some((id, _))) = (j.get("only").and_then(|v| v.as_str()), self.git_here()) {
                    self.git_only(id, Some(b.to_string()).filter(|b| !b.is_empty()));
                }
                self.git_state()
            }
            // Draws now. Windows never asks a window on the tests' hidden desktop to draw.
            "frame" if crate::dev() => {
                self.paint();
                json!({"ok": true})
            }
            // Show a file in Grace (`grace <file>` sends this), and what its pane shows.
            "open_file" => {
                let path = j.get("path").and_then(|v| v.as_str()).unwrap_or("").to_string();
                self.open_file(&path, j.get("line").and_then(|v| v.as_u64()).map(|l| l as u32));
                self.file_state()
            }
            "file" => self.file_state(),
            // Open Claude in a folder, as the folder menu does (for tests and scripts).
            "open_dir" => {
                let dir = j.get("dir").and_then(|v| v.as_str()).unwrap_or("").to_string();
                self.open_claude_in(&dir);
                json!({"ok": true, "tabs": self.tabs.len()})
            }
            // Thumbnails on screen, the open picture, and the toolbar (for tests).
            "thumbs" => json!({
                "ok": true,
                "thumbs": self.ui.thumbs.iter().map(|t| json!({"rect": [t.rect.x, t.rect.y, t.rect.w, t.rect.h], "title": t.pv.title, "album": t.album})).collect::<Vec<_>>(),
                "albums": self.ui.albums.iter().map(|a| a.len()).collect::<Vec<_>>(),
                "modal": self.ui.modal.as_ref().map(|p| p.title.clone()),
                "modal_album": self.ui.modal_album.len(),
                "tools": self.ui.tools.iter().map(|t| json!({"mic": [t.mic.x, t.mic.y, t.mic.w, t.mic.h], "rich": [t.rich.x, t.rich.y, t.rich.w, t.rich.h],
                    "folder": [t.folder.x, t.folder.y, t.folder.w, t.folder.h], "folder_path": self.pane_folder(t.id),
                    "changes": [t.changes.x, t.changes.y, t.changes.w, t.changes.h],
                    "ports": t.ports[..t.n_ports].iter().map(|(r, p)| json!({"port": p, "rect": [r.x, r.y, r.w, r.h]})).collect::<Vec<_>>()})).collect::<Vec<_>>(),
            }),
            // Move the mouse to a point (tests), and say which picture preview it shows.
            "hover" => {
                let f = |k: &str| j.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                self.on_mouse_move(f("x"), f("y"));
                self.invalidate();
                // "pasted": where the picture of an `[Image #N]` that is not sent yet comes from.
                let pasted = self.ui.preview.as_ref().and_then(|v| self.panes.get(&v.pane)?.pending_images.get(&v.n)).map(|p| match p {
                    crate::gfx::PicSource::File(f) => f.as_str(),
                    crate::gfx::PicSource::Bytes(_) => "clipboard",
                });
                json!({"ok": true, "preview": self.ui.preview.as_ref().map(|p| p.title.clone()), "pasted": pasted})
            }
            // Bring tab `tab` next to the focused pane of tab `into` (default: the active tab).
            // {"cmd":"join","tab":3,"into":1,"vertical":true}
            "join" => {
                let src = j.get("tab").and_then(|v| v.as_u64()).map(|n| n as usize).unwrap_or(0).wrapping_sub(1);
                let into = j.get("into").and_then(|v| v.as_u64()).map(|n| (n as usize).wrapping_sub(1)).unwrap_or(self.active);
                let vertical = j.get("vertical").and_then(|v| v.as_bool()).unwrap_or(true);
                let ok = self.tabs.get(into).map(|t| t.focus).is_some_and(|target| self.join_tab(src, target, vertical));
                json!({"ok": ok, "tabs": self.tabs.len()})
            }
            // The focused pane of tab `tab` (default: active) gets its own tab.
            "detach" => {
                let ok = self.tab_arg(j).and_then(|i| self.tabs.get(i)).map(|t| t.focus).is_some_and(|id| self.detach_pane(id));
                json!({"ok": ok, "tabs": self.tabs.len()})
            }
            // Test copy only: open a menu and pick the line that contains "label" (no label:
            // just list the lines). {"cmd":"menu_pick","menu":"pane"|"changes"|"folder","tab":2,"label":"..."}
            "menu_pick" if crate::dev() => {
                let Some(ti) = self.tab_arg(j) else { return json!({"ok": false, "error": "no such tab"}) };
                let id = self.tabs[ti].focus;
                match j.get("menu").and_then(|v| v.as_str()).unwrap_or("pane") {
                    "folder" => self.folder_menu(id, 0, 0),
                    "tab" => self.tab_menu(ti, 0, 0),
                    "port" => self.port_menu(id, j.get("port").and_then(|v| v.as_u64()).unwrap_or(0) as u16, 0, 0),
                    "new" | "profiles" => self.profile_menu_at_button(),
                    "project" => {
                        let root = self.tabs[ti].group.clone();
                        self.project_menu(&root, 0, 0)
                    }
                    _ => self.pane_menu(id, 0, 0),
                }
                let Some(pos) = self.pending.iter().rposition(|d| matches!(d, Deferred::Menu { .. })) else {
                    return json!({"ok": false, "error": "no menu (see the toast)", "toast": self.toast.as_ref().map(|t| t.0.clone())});
                };
                let Deferred::Menu { items, ctx, .. } = self.pending.remove(pos) else { unreachable!() };
                let labels: Vec<String> = items.iter().filter(|i| i.0 != 0).map(|i| i.1.clone()).collect();
                let want = j.get("label").and_then(|v| v.as_str()).unwrap_or("");
                // The exact label wins over one that only contains it.
                let find = |exact: bool| items.iter().find(|(c, l)| !want.is_empty() && *c != 0 && *c < SUB_HEAD && if exact { l == want } else { l.contains(want) });
                // "id" picks a line whose label is in the menu more than once.
                let pick = j.get("id").and_then(|v| v.as_u64()).map(|n| n as u32).or_else(|| find(true).or_else(|| find(false)).map(|x| x.0));
                if let Some(cmd) = pick {
                    self.menu_command(ctx, cmd);
                }
                json!({"ok": true, "picked": pick, "items": labels, "ids": items.iter().filter(|i| i.0 != 0).map(|i| i.0).collect::<Vec<_>>(), "toast": self.toast.as_ref().map(|t| t.0.clone())})
            }
            "settings" if crate::dev() => self.settings_state(),
            "keycard" if crate::dev() => self.keycard_state(),
            "welcome" if crate::dev() => self.welcome_state(j),
            // Another screen scaling, as if the window moved to such a screen (for pictures).
            "scale" if crate::dev() => {
                self.set_scale(j.get("to").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32);
                self.relayout();
                self.invalidate();
                json!({"ok": true})
            }
            // A tab did what it does for this long already (for pictures and tests).
            "age" if crate::dev() => {
                let n = |k: &str| j.get(k).and_then(|v| v.as_u64()).unwrap_or(0);
                let secs = n("secs");
                self.marks_tick();
                if let Some(t) = (n("tab") as usize).checked_sub(1).and_then(|i| self.tabs.get_mut(i)) {
                    t.mark.1 = Instant::now().checked_sub(std::time::Duration::from_secs(secs)).unwrap_or(t.mark.1);
                }
                json!({"ok": true})
            }
            "share" if crate::dev() => self.share_ipc(j),
            "chrome" if crate::dev() => self.chrome_ipc(j),
            // The open menu (tests): its cards, lines and what is selected.
            "menu" if crate::dev() => self.menu_state(),
            // The window, and the picture Grace draws for it: they must have the same size.
            "sizes" if crate::dev() => {
                let (w, h) = self.client();
                let cols: Vec<_> = self.ui.panes.iter().filter_map(|(id, r)| Some((self.panes.get(id)?.cols, r.w, self.gfx.cell_w))).collect();
                json!({"ok": true, "window": [w, h], "picture": self.gfx.target_size(), "maximized": crate::titlebar::maximized(self.hwnd), "panes": cols})
            }
            // The question that is open now.
            "ask" if crate::dev() => self.ask_state(),
            // {"cmd":"menu_open","menu":"folder","tab":2}: the menu of the folder button.
            "menu_open" if crate::dev() => {
                let Some(ti) = self.tab_arg(j) else { return json!({"ok": false, "error": "no such tab"}) };
                let (x, y) = self.to_screen(self.s(420.0), self.client().1 - self.s(40.0));
                self.folder_menu(self.tabs[ti].focus, x, y);
                json!({"ok": true})
            }
            // A link (tests): {"cmd":"link","x":..,"y":..,"label":"Copy"} clicks at (x, y), returns
            // the link's menu lines and picks the one containing "label".
            "link" if crate::dev() => {
                let f = |k: &str| j.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                let (x, y) = (f("x"), f("y"));
                self.on_mouse_move(x, y);
                let hover = self.ui.link.as_ref().map(|(_, l)| format!("{:?} {:?}-{:?}", l.target, l.start, l.end));
                self.on_mouse_down(x, y, 0);
                self.on_mouse_up(x, y, 0);
                let lines = self.link_lines();
                if lines.is_empty() {
                    return json!({"ok": false, "hover": hover, "error": "no link menu"});
                }
                let want = j.get("label").and_then(|v| v.as_str()).unwrap_or("");
                let pick = lines.iter().find(|i| !want.is_empty() && i.1.contains(want)).map(|i| i.0);
                if pick.is_some() || j.get("keep").and_then(|v| v.as_bool()) != Some(true) {
                    self.close_menu();
                }
                if let Some(cmd) = pick {
                    self.link_command(cmd);
                }
                let labels: Vec<String> = lines.iter().map(|(_, label, hint)| format!("{label} [{hint}]")).collect();
                json!({"ok": true, "hover": hover, "items": labels, "picked": pick, "toast": self.toast.as_ref().map(|t| t.0.clone())})
            }
            // The diff viewer (tests): {"cmd":"diff","tab":2} opens it; then "key" moves in it.
            // Returns the files and the first lines shown.
            "diff" => {
                let Some(ti) = self.tab_arg(j) else { return json!({"ok": false, "error": "no such tab"}) };
                if self.ui.diff.is_none() {
                    let id = self.tabs[ti].focus;
                    self.open_diff_view(id);
                }
                match &self.ui.diff {
                    Some(v) => json!({"ok": true, "cur": v.cur, "top": v.top,
                        "files": v.files.iter().map(|f| format!("{} {}", f.letter(), f.path)).collect::<Vec<_>>(),
                        "lines": v.lines.iter().skip(v.top).take(12).map(|l| format!("{:?} {:?} {:?} {}", l.kind, l.old, l.new, l.text)).collect::<Vec<_>>()}),
                    None => json!({"ok": false, "toast": self.toast.as_ref().map(|t| t.0.clone())}),
                }
            }
            // The project sidebar: {"cmd":"side"} lists it, "open": true/false opens or closes it.
            "side" => {
                if let Some(open) = j.get("open").and_then(|v| v.as_bool()) {
                    if open != self.side.open {
                        self.toggle_side();
                    }
                }
                self.layout_bar();
                let r4 = |r: Rect| json!([r.x, r.y, r.w, r.h]);
                let rows: Vec<_> = self
                    .side
                    .rows
                    .iter()
                    .map(|r| match &r.item {
                        crate::sidebar::Item::Project(p) => json!({"project": self.project_label(p), "folder": p, "line": self.side_head_line(p), "color": self.project(p).map(|p| p.color), "hot": self.hover_fade.on(r.id), "rect": r4(r.rect), "button": r4(r.button)}),
                        crate::sidebar::Item::Tab(id) => {
                            let i = self.tab_by_id(*id).unwrap_or(0);
                            json!({"tab": i + 1, "title": self.tab_title(i), "status": self.tab_status(i), "says": self.tab_says(i), "hot": self.hover_fade.on(r.id), "rect": r4(r.rect), "button": r4(r.button)})
                        }
                    })
                    .collect();
                json!({"ok": true, "open": self.side.open, "width": self.side_w(), "rows": rows, "moving": self.side.moving(), "scroll": self.side.scroll(), "scale": self.gfx.scale,
                       "toggle": r4(self.side.toggle), "pill": r4(self.side.pill), "foot": r4(self.side.foot), "need_you": self.asking_count()})
            }
            // Claude's status line command has the newest numbers (limits.rs).
            "status" => {
                self.on_status(j);
                json!({"ok": true})
            }
            // The limits in the sidebar (tests): "open": true/false opens or closes them.
            "limits" => {
                if j.get("open").and_then(|v| v.as_bool()).is_some_and(|open| open != self.limits.open) {
                    self.toggle_limits();
                }
                self.layout_bar();
                self.limits_state()
            }
            // Jump to the next chat that needs you (Ctrl+Shift+A).
            "attention" => {
                self.go_to_needing();
                json!({"ok": true, "tab": self.active + 1})
            }
            // Find an old chat (tests): {"cmd":"finder","query":"webhook"} opens the box with that
            // text and lists the results; {"cmd":"finder","pick":0} opens one; {"cmd":"finder"} closes.
            "finder" => {
                if let Some(n) = j.get("pick").and_then(|v| v.as_u64()) {
                    let hit = self.ui.finder.as_ref().and_then(|f| f.hits.get(n as usize).cloned());
                    return match hit {
                        Some(h) => {
                            self.finder_open(&h);
                            json!({"ok": true, "opened": h.title, "toast": self.toast.as_ref().map(|t| t.0.clone())})
                        }
                        None => json!({"ok": false, "error": "no such result"}),
                    };
                }
                match j.get("query").and_then(|v| v.as_str()) {
                    Some(q) => {
                        if self.ui.finder.is_none() {
                            self.open_finder();
                        }
                        if let Some(f) = &mut self.ui.finder {
                            f.query = q.to_string();
                        }
                        self.finder_search();
                    }
                    None => self.ui.finder = None,
                }
                self.invalidate();
                let ix = self.chat_index.lock().unwrap();
                json!({"ok": true, "chats": ix.chats.len(), "busy": ix.busy,
                       "hits": self.ui.finder.as_ref().map(|f| f.hits.iter().take(10).map(|h| json!([h.title, h.cwd, h.snippet])).collect::<Vec<_>>())})
            }
            // The "open a file" box (tests, see filefind.rs).
            "find_file" => self.find_file_ipc(j),
            // Mouse steps for tests: {"cmd":"mouse","do":"down"|"move"|"up"|"wheel","x":..,"y":..,"delta":120}.
            "mouse" => {
                let f = |k: &str| j.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                let (x, y) = (f("x"), f("y"));
                // "button": 0 left (default), 1 middle, 2 right.
                let b = j.get("button").and_then(|v| v.as_u64()).unwrap_or(0) as u8;
                match j.get("do").and_then(|v| v.as_str()).unwrap_or("") {
                    "down" => self.on_mouse_down(x, y, b),
                    "move" => self.on_mouse_move(x, y),
                    "up" => self.on_mouse_up(x, y, b),
                    "wheel" => self.on_wheel(x, y, f("delta") as i16),
                    other => return json!({"ok": false, "error": format!("unknown mouse step '{other}'")}),
                }
                self.invalidate();
                // "no_menu": says if a menu would open now, and does not open it.
                let menu = self.pending.iter().rposition(|d| matches!(d, Deferred::Menu { .. })).filter(|_| crate::dev() && j.get("no_menu").is_some());
                json!({"ok": true, "menu": menu.map(|i| self.pending.remove(i)).is_some()})
            }
            // A left click at a point (tests), and what is open big afterwards.
            "click" => {
                let f = |k: &str| j.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                self.on_mouse_down(f("x"), f("y"), 0);
                self.on_mouse_up(f("x"), f("y"), 0);
                self.invalidate();
                json!({"ok": true, "modal": self.ui.modal.as_ref().map(|p| p.title.clone()), "modal_album": self.ui.modal_album.len()})
            }
            "boxhit" => {
                let f = |k: &str| j.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                self.box_probe(f("x"), f("y"))
            }
            // The mic: start or stop listening, read the state, or pretend it heard words.
            // In the test copy {"wav": "C:/x.wav"} makes the mic listen to that file.
            "voice" => {
                if let Some(w) = j.get("wav").and_then(|v| v.as_str()).filter(|_| crate::dev()) {
                    self.voice_test_wav = Some(w.to_string()).filter(|w| !w.is_empty());
                }
                self.toggle_voice();
                self.voice_state()
            }
            "voice_state" => self.voice_state(),
            // Put tab `tab` (default: active) to sleep, like the RAM saver does (for tests).
            "sleep" => match self.tab_arg(j) {
                Some(i) => {
                    self.sleep_tab(i);
                    self.relayout();
                    json!({"ok": true})
                }
                None => json!({"ok": false, "error": "no such tab"}),
            },
            // Push to talk without a keyboard: {"down": true} = Right Alt down, false = up.
            "voice_hold" => {
                if let Some(w) = j.get("wav").and_then(|v| v.as_str()).filter(|_| crate::dev()) {
                    self.voice_test_wav = Some(w.to_string()).filter(|w| !w.is_empty());
                }
                if j.get("down").and_then(|v| v.as_bool()).unwrap_or(false) {
                    self.voice_hold_down();
                } else {
                    self.voice_hold_up();
                }
                self.voice_state()
            }
            "voice_heard" => {
                let text = j.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string();
                json!({"ok": self.voice_fake_heard(&text)})
            }
            "scroll" => {
                let s = match j.get("to").and_then(|v| v.as_str()) {
                    Some("top") => Scroll::Top,
                    Some("bottom") => Scroll::Bottom,
                    _ => Scroll::Delta(j.get("lines").and_then(|v| v.as_i64()).unwrap_or(0) as i32),
                };
                self.scroll(s);
                self.frame_us.clear();
                json!({"ok": true})
            }
            "zoom" => {
                self.toggle_zoom();
                json!({"ok": true})
            }
            "selection" => {
                let t = self.focused_id().and_then(|id| self.selection_text(id));
                json!({"ok": true, "text": t})
            }
            "refresh" => {
                let Some(ti) = self.tab_arg(j) else { return json!({"ok": false, "error": "no such tab"}) };
                self.refresh_tab(ti);
                json!({"ok": true})
            }
            "split" | "sleep" | "resume" | "close_tab" => {
                let Some(ti) = self.tab_arg(j) else { return json!({"ok": false, "error": "no such tab"}) };
                match cmd {
                    "split" => {
                        self.activate(ti);
                        self.split(j.get("vertical").and_then(|v| v.as_bool()).unwrap_or(true));
                    }
                    "sleep" => self.sleep_tab(ti),
                    "resume" => {
                        for id in self.tabs[ti].root.leaves() {
                            self.resume(id);
                        }
                    }
                    _ => self.close_tab(ti, false),
                }
                json!({"ok": true})
            }
            "dump" => {
                let Some(ti) = self.tab_arg(j) else { return json!({"ok": false, "error": "no such tab"}) };
                let pid = self.tabs[ti].focus;
                let Some(p) = self.panes.get(&pid) else { return json!({"ok": false}) };
                let Some(live) = &p.live else {
                    let link = self.ui.setup_links.iter().find(|l| l.0 == pid).map(|(_, r)| [r.x, r.y, r.w, r.h]);
                    return json!({"ok": true, "sleeping": true, "lines": [], "setup_link": link, "page": p.chat_info, "toast": self.toast.as_ref().map(|t| t.0.clone())});
                };
                let t = live.term.lock();
                let g = t.grid();
                let off = g.display_offset() as i32;
                let mut lines = Vec::new();
                // {"styles": true}: each row also lists its runs as [column, text, fg, bg, flags],
                // so tests can see the colours a program used.
                let want_styles = j.get("styles").and_then(|v| v.as_bool()).unwrap_or(false);
                let mut styles = Vec::new();
                for r in 0..t.screen_lines() as i32 {
                    let row = &g[Line(r - off)];
                    let s: String = (0..t.columns()).map(|c| row[Column(c)].c).collect();
                    lines.push(s.trim_end().to_string());
                    if want_styles {
                        let mut runs: Vec<serde_json::Value> = Vec::new();
                        let mut cur: Option<(usize, String, String, String, String)> = None;
                        for c in 0..t.columns() {
                            let cell = &row[Column(c)];
                            let fg = crate::theme::resolve(cell.fg, t.colors());
                            let bg = crate::theme::resolve(cell.bg, t.colors());
                            let key = (format!("{:02x}{:02x}{:02x}", fg.0, fg.1, fg.2), format!("{:02x}{:02x}{:02x}", bg.0, bg.1, bg.2), format!("{:?}{}", cell.flags, if cell.hyperlink().is_some() { " LINK" } else { "" }));
                            match &mut cur {
                                Some(x) if (&x.2, &x.3, &x.4) == (&key.0, &key.1, &key.2) => x.1.push(cell.c),
                                _ => {
                                    if let Some(x) = cur.take() {
                                        runs.push(json!([x.0, x.1, x.2, x.3, x.4]));
                                    }
                                    cur = Some((c, cell.c.to_string(), key.0, key.1, key.2));
                                }
                            }
                        }
                        if let Some(x) = cur.take() {
                            if !x.1.trim().is_empty() || x.3 != "14161b" {
                                runs.push(json!([x.0, x.1, x.2, x.3, x.4]));
                            }
                        }
                        styles.push(serde_json::Value::Array(runs));
                    }
                }
                let c = t.grid().cursor.point;
                let cell = &g[c.line][c.column];
                json!({"ok": true, "cols": t.columns(), "lines": lines, "styles": styles, "chat": p.chat_info,
                       "origin": self.ui.panes.iter().find(|(q, _)| *q == pid).map(|(_, r)| self.text_origin(*r)), "cell": [self.gfx.cell_w, self.gfx.cell_h],
                       "code_buttons": self.ui.code_buttons.iter().map(|b| [b.rect.x, b.rect.y, b.rect.w, b.rect.h]).collect::<Vec<_>>(), "mode": format!("{:?}", t.mode()),
                       "cursor": [c.line.0, c.column.0], "cursor_cell": format!("{:?} {:?}", cell.c, cell.flags),
                       "cursor_style": format!("{:?}", t.cursor_style())})
            }
            _ => json!({"ok": false, "error": format!("unknown cmd '{cmd}'")}),
        }
    }

    /// The window has a question: show it, also when it is only a button in the taskbar.
    pub fn bring_up(&self) {
        if !crate::dev() {
            self.on_tray_focus_only();
        }
    }

    fn on_tray_focus_only(&self) {
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::*;
            if IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    // ---------------- keyboard ----------------

    pub fn write_focused(&mut self, bytes: Vec<u8>) {
        let Some(id) = self.focused_id() else { return };
        if let Some(p) = self.panes.get_mut(&id) {
            if let Some(l) = &p.live {
                {
                    let mut t = l.term.lock();
                    if t.grid().display_offset() != 0 {
                        t.scroll_display(Scroll::Bottom);
                    }
                    t.selection = None;
                    p.selmem.forget();
                }
                l.write(bytes);
            }
        }
    }

    fn app_cursor(&self) -> bool {
        self.focused_pane()
            .and_then(|p| p.live.as_ref())
            .is_some_and(|l| l.term.lock().mode().contains(TermMode::APP_CURSOR))
    }

    fn has_selection(&self) -> bool {
        self.focused_pane()
            .and_then(|p| p.live.as_ref())
            .is_some_and(|l| l.term.lock().selection.as_ref().is_some_and(|s| !s.is_empty()))
    }

    /// Called before TranslateMessage. Returns true when we used the key.
    pub fn on_keydown(&mut self, vk: u16) -> bool {
        let (ctrl, shift, alt) = (key(VK_CONTROL), key(VK_SHIFT), key(VK_MENU));
        self.on_key(vk, ctrl, shift, alt)
    }

    /// A key press with its Ctrl/Shift/Alt state. Returns true when we used the key.
    pub fn on_key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> bool {
        if vk == VK_CONTROL || vk == VK_SHIFT || vk == VK_MENU {
            if vk == VK_CONTROL {
                self.invalidate();
            }
            self.keycard_hold(ctrl, shift, alt);
            return false;
        }
        // A key pressed while Right Alt is held for talking: it is a shortcut (AltGr+E = é),
        // so stop listening and type nothing.
        self.voice_hold_cancel();
        if self.ask_key(vk, ctrl, shift, alt) {
            return true;
        }
        // A picture opened big: ←/→ show the other pictures of its album, any other key
        // closes it (and does nothing else). (A key we use is not turned into a typed
        // letter, so nothing else reaches Claude.)
        if (vk == VK_LEFT || vk == VK_RIGHT) && self.modal_step(if vk == VK_RIGHT { 1 } else { -1 }) {
            return true;
        }
        if self.close_modal() {
            return true;
        }
        // Esc while the mic listens: stop listening (and nothing else, so Claude does
        // not also get an Esc and stop its work).
        if vk == VK_ESCAPE && self.stop_voice() {
            return true;
        }
        // A menu, the "find an old chat" box and the diff viewer take the keys while open.
        if self.menu_key(vk, ctrl, shift, alt) {
            return true;
        }
        for card in [App::keycard_key, App::settings_key, App::vim_card_key] {
            if let Some(used) = card(self, vk, ctrl, shift, alt) {
                return used;
            }
        }
        if self.update_card_open() && self.update_card_key(vk, ctrl, shift, alt) {
            return true;
        }
        if self.share_card_open() && self.share_card_key(vk, ctrl && !alt, shift) {
            return true;
        }
        if self.chrome_note_key(vk) {
            return true;
        }
        if self.ui.name_box.is_some() {
            return self.name_box_key(vk, ctrl && !alt); // AltGr (Ctrl+Alt) types letters
        }
        if self.ui.finder.is_some() {
            return self.finder_key(vk, ctrl && !alt); // AltGr comes as Ctrl+Alt: a letter
        }
        if self.ui.find_file.is_some() {
            return self.find_file_key(vk, ctrl && !alt, shift);
        }
        if self.ui.diff.is_some() {
            return self.diff_key(vk);
        }

        // Typing in a tab name.
        if let Some((_, text)) = &mut self.ui.rename {
            match vk {
                VK_RETURN => self.finish_rename(),
                VK_ESCAPE => self.ui.rename = None,
                VK_BACK => {
                    text.pop();
                }
                _ => return false,
            }
            self.invalidate();
            return true;
        }

        // Typing in the find box.
        if self.ui.search.is_some() {
            match vk {
                VK_ESCAPE => {
                    self.ui.search = None;
                    self.invalidate();
                    return true;
                }
                VK_RETURN if self.vim_found() => return true,
                VK_RETURN => {
                    self.search_step(!shift);
                    return true;
                }
                VK_BACK => {
                    if let Some(s) = &mut self.ui.search {
                        s.query.pop();
                        if std::mem::take(&mut s.picked) {
                            s.query.clear();
                        }
                    }
                    self.search_from_bottom();
                    return true;
                }
                _ if ctrl && shift && vk == b'F' as u16 => {
                    self.ui.search = None;
                    self.invalidate();
                    return true;
                }
                _ if !ctrl && !alt => return false,
                _ => {}
            }
        }

        // F1: all shortcuts. Full-screen programs like htop keep the key for their own help.
        if vk == VK_F1 && !ctrl && !shift && !alt && self.find_file_wants_key() {
            self.keycard_open();
            return true;
        }
        if self.welcome_key(vk, ctrl, shift, alt) {
            return true;
        }
        // The Git page: its list and what you type in it.
        if self.git_key(vk, ctrl, shift, alt) {
            return true;
        }
        // Vim keys for an open file, and to read a chat (vim.rs).
        if let Some(used) = self.vim_key(vk, ctrl, shift, alt) {
            return used;
        }
        // Ctrl+P: open a file. Full-screen programs like vim keep the key.
        if ctrl && !shift && !alt && vk == 0x50 && self.find_file_wants_key() {
            self.open_find_file();
            return true;
        }
        // A file pane scrolls, finds, copies.
        if self.file_key(vk, ctrl, shift, alt) {
            return true;
        }

        // The typing box under a Claude tab.
        if self.box_key(vk, ctrl, shift, alt) {
            return true;
        }

        let altgr = ctrl && alt;
        if ctrl && shift && !alt {
            match vk {
                0x41 => self.go_to_needing(), // A: the next chat that needs you
                0x42 => self.toggle_side(),   // B: the project sidebar
                0x47 => self.open_git(),      // G
                0x31..=0x39 => self.go_to_project((vk - 0x31) as usize),
                0x49 => self.box_toggle(), // I
                0x4D => self.toggle_voice(), // M: the mic
                0x4F => self.pick_folder_for_claude(), // O
                0x50 => self.open_finder(), // P: find an old chat
                0x54 => {
                    let p = self.cfg.default_profile.clone();
                    self.new_tab(&p, None)
                } // T
                0x57 => {
                    if let Some(id) = self.focused_id() {
                        self.close_pane(id, true)
                    }
                } // W
                0x44 => self.split(true),  // D
                0x45 => self.split(false), // E
                0x46 => self.open_search(), // F
                0x43 => self.copy(),       // C
                0x56 => self.paste(),      // V
                0x52 => self.start_rename(self.active), // R
                0x5A => self.toggle_zoom(),             // Z
                VK_TAB => self.step_tab(-1),
                _ if vk == crate::input::key_over_tab() => self.step_project(-1),
                VK_PRIOR => self.move_tab(-1),
                VK_NEXT => self.move_tab(1),
                VK_HOME => self.scroll(Scroll::Top),
                VK_END => self.scroll(Scroll::Bottom),
                VK_SPACE => self.profile_menu_at_button(),
                _ => return false,
            }
            return true;
        }
        if ctrl && !shift && !alt {
            match vk {
                VK_TAB => {
                    self.step_tab(1);
                    return true;
                }
                _ if vk == crate::input::key_over_tab() => {
                    self.step_project(1);
                    return true;
                }
                0x31..=0x39 => {
                    let n = (vk - 0x30) as usize;
                    // The number is the place in the strip, so it counts only what you see there.
                    let shown = self.strip_tabs();
                    let at = if n == 9 { shown.len().saturating_sub(1) } else { n - 1 };
                    if let Some(i) = shown.get(at) {
                        self.activate(*i);
                    }
                    return true;
                }
                VK_OEM_PLUS | VK_ADD => {
                    self.zoom(1.0);
                    return true;
                }
                VK_OEM_MINUS | VK_SUBTRACT => {
                    self.zoom(-1.0);
                    return true;
                }
                0x30 => {
                    self.zoom(0.0);
                    return true;
                }
                VK_OEM_COMMA => {
                    self.settings_open();
                    return true;
                }
                0x43 if self.has_selection() => {
                    self.copy();
                    if let Some(p) = self.focused_pane() {
                        if let Some(l) = p.live.as_ref() {
                            l.term.lock().selection = None;
                        }
                        p.selmem.forget();
                    }
                    self.invalidate();
                    return true;
                }
                0x56 => {
                    self.paste();
                    return true;
                }
                _ => {}
            }
        }
        if altgr && !shift {
            let d = match vk {
                VK_LEFT => Some((-1, 0)),
                VK_RIGHT => Some((1, 0)),
                VK_UP => Some((0, -1)),
                VK_DOWN => Some((0, 1)),
                _ => None,
            };
            if let Some((dx, dy)) = d {
                if let Some(cur) = self.focused_id() {
                    if let Some(n) = neighbor(&self.ui.panes, cur, dx, dy) {
                        self.focus_pane(n);
                    }
                }
                return true;
            }
        }
        if shift && !ctrl && !alt {
            match vk {
                VK_PRIOR => {
                    self.scroll(Scroll::PageUp);
                    return true;
                }
                VK_NEXT => {
                    self.scroll(Scroll::PageDown);
                    return true;
                }
                VK_INSERT => {
                    self.paste();
                    return true;
                }
                _ => {}
            }
        }

        // One that ended at once (`on_exit`): Enter tries again, with the same chat if it had one.
        if let Some(id) = self.focused_pane().filter(|p| p.exited && vk == VK_RETURN).map(|p| p.id) {
            if let Some(p) = self.panes.get_mut(&id) {
                p.dormant = p.resumed.take();
            }
            self.start_pane(id, None, true);
            return true;
        }

        // A sleeping pane: Enter wakes it.
        if let Some(p) = self.focused_pane() {
            if p.dormant.is_some() {
                if vk == VK_RETURN {
                    let id = p.id;
                    self.resume(id);
                }
                return true;
            }
        }

        if self.vim_reads() {
            return true; // you read: nothing goes to the program
        }
        if vk == VK_F10 && !ctrl {
            self.write_focused(b"\x1b[21~".to_vec());
            return true;
        }
        if let Some(bytes) = special(vk, shift, ctrl && !altgr, alt && !altgr, self.app_cursor()) {
            if vk == VK_BACK && !ctrl && !alt {
                self.guess_backspace();
            } else {
                self.guess_clear();
            }
            self.write_focused(bytes);
            return true;
        }
        false
    }

    pub fn on_char(&mut self, ch: u16, sys: bool) {
        if (0xD800..0xDC00).contains(&ch) {
            self.high_surrogate = Some(ch);
            return;
        }
        let s = if (0xDC00..0xE000).contains(&ch) {
            match self.high_surrogate.take() {
                Some(h) => String::from_utf16_lossy(&[h, ch]),
                None => return,
            }
        } else {
            String::from_utf16_lossy(&[ch])
        };
        if self.asking() || self.keycard_char(&s) || self.settings_char(&s) || self.vim_card_char(&s) || self.chrome_note_open() || self.name_box_char(&s) || self.finder_char(&s) || self.find_file_char(&s) {
            return;
        }
        if let Some((_, text)) = &mut self.ui.rename {
            if !s.chars().any(|c| c.is_control()) {
                text.push_str(&s);
                self.invalidate();
            }
            return;
        }
        if let Some(search) = &mut self.ui.search {
            if !s.chars().any(|c| c.is_control()) {
                if std::mem::take(&mut search.picked) {
                    search.query.clear();
                }
                search.query.push_str(&s);
                self.search_from_bottom();
            }
            return;
        }
        if self.git_char(&s) || self.vim_char(&s) || self.focused_pane().is_some_and(|p| p.dormant.is_some()) || self.box_char(&s, sys) {
            return;
        }
        if sys {
            self.guess_clear();
        } else {
            self.guess_char(&s);
        }
        let mut bytes = Vec::new();
        if sys {
            bytes.push(0x1b);
        }
        bytes.extend_from_slice(s.as_bytes());
        self.write_focused(bytes);
    }

    // ---------------- clipboard ----------------

    pub fn copy(&mut self) {
        let text = self.focused_id().and_then(|id| self.selection_text(id));
        if let Some(t) = text {
            win::set_clipboard_text(self.hwnd, &t);
        }
    }

    pub fn paste(&mut self) {
        self.guess_clear();
        if let Some(id) = self.box_takes_keys() {
            self.box_paste(id);
            return;
        }
        let Some(id) = self.focused_id() else { return };
        match win::clipboard_text(self.hwnd) {
            Some(t) if !t.is_empty() => self.paste_text(id, t, true),
            _ => self.paste_no_text(id),
        }
    }

    /// Ctrl+V with no text on the clipboard: a picture, files copied in Explorer, or nothing that
    /// Grace can use. That last one says so: a key that does nothing looks broken.
    pub(crate) fn paste_no_text(&mut self, id: u64) {
        let files = win::clipboard_files(self.hwnd);
        if self.is_file(id) {
            // Like files dropped on a file pane.
            files.iter().for_each(|f| self.open_file(f, None));
            return;
        }
        let Some(p) = self.panes.get(&id).filter(|p| p.live.is_some()) else { return };
        let (claude, boxed) = (p.is_claude(), self.box_takes_keys() == Some(id));
        let (bitmap, png) = (win::clipboard_has_image(), images::clipboard_has_png());
        match images::what_to_paste(files.len(), bitmap, png, claude, boxed) {
            Some(Paste::Picture) => {
                // Claude Code reads pictures from the clipboard on Alt+V.
                self.note_pasted_image(id);
                self.write_focused(b"\x1bv".to_vec());
            }
            Some(Paste::Files) => self.put_files(id, &files),
            Some(Paste::Png) => match images::save_clipboard_png(self.hwnd) {
                Ok(f) => self.put_files(id, &[f.display().to_string()]),
                Err(e) => self.show_toast(format!("The picture could not be pasted: {e}")),
            },
            None if bitmap || png => self.show_toast("Only a Claude chat takes a picture.".into()),
            None => self.show_toast("Grace cannot paste this. It takes text, pictures and files.".into()),
        }
    }

    pub fn paste_text(&mut self, id: u64, text: String, ask: bool) {
        let Some(p) = self.panes.get(&id) else { return };
        let Some(l) = &p.live else { return };
        let t = text.replace("\r\n", "\r").replace('\n', "\r");
        let bracketed = l.term.lock().mode().contains(TermMode::BRACKETED_PASTE) || p.stats.claude.is_some();
        let out = if bracketed {
            format!("\x1b[200~{}\x1b[201~", t.replace('\x1b', ""))
        } else {
            if ask && self.cfg.confirm_multiline_paste && t.trim_end_matches('\r').contains('\r') {
                let lines: Vec<&str> = t.trim_end_matches('\r').split('\r').collect();
                let show = if lines.len() > 6 { 5 } else { lines.len() };
                let mut code: Vec<String> = lines[..show].iter().map(|l| format!("\t{}", l.replace('\t', "    ").replace(char::is_control, ""))).collect();
                if lines.len() > show {
                    code.push(format!("\t… and {} more", lines.len() - show));
                }
                let words = format!("In a shell, each line runs as a command.\n\n{}", code.join("\n"));
                self.ask(Question::new("\u{E77F}", format!("Paste {} lines?", lines.len()), &words, "Paste"), Confirmed::Paste(id, text));
                return;
            }
            t
        };
        self.focus_pane(id);
        self.write_focused(out.into_bytes());
    }

    // ---------------- search ----------------

    pub(crate) fn open_search(&mut self) {
        if let Some(id) = self.focused_id() {
            if self.panes.get(&id).is_some_and(|p| p.live.is_some() || p.file.is_some()) {
                let query = self.file_find_first(id);
                self.ui.search = Some(Search { pane: id, picked: !query.is_empty(), query, found: None });
                self.file_find();
                self.invalidate();
            }
        }
    }

    fn search_from_bottom(&mut self) {
        if self.file_find() {
            return;
        }
        if let Some(l) = self.ui.search.as_ref().and_then(|s| self.panes.get(&s.pane)).and_then(|p| p.live.as_ref()) {
            let mut t = l.term.lock();
            t.selection = None;
            t.scroll_display(Scroll::Bottom);
        }
        if let Some(p) = self.ui.search.as_ref().and_then(|s| self.panes.get(&s.pane)) {
            p.selmem.forget();
        }
        self.search_step(true);
    }

    /// `up` = look at older lines.
    fn search_step(&mut self, up: bool) {
        if self.file_find_step(up) {
            return;
        }
        let Some(s) = &mut self.ui.search else { return };
        let Some(l) = self.panes.get(&s.pane).and_then(|p| p.live.as_ref()) else { return };
        if s.query.is_empty() {
            s.found = None;
            l.term.lock().selection = None;
            if let Some(p) = self.panes.get(&s.pane) {
                p.selmem.forget();
            }
            self.invalidate();
            return;
        }
        let Ok(mut re) = RegexSearch::new(&regex::escape(&s.query)) else { return };
        let mut t = l.term.lock();
        let origin = match t.selection.as_ref().and_then(|x| x.to_range(&*t)) {
            Some(r) => {
                if up {
                    r.start
                } else {
                    r.end
                }
            }
            None => Point::new(Line(t.screen_lines() as i32 - 1), Column(t.columns() - 1)),
        };
        let (dir, side) = if up { (Direction::Left, Side::Left) } else { (Direction::Right, Side::Right) };
        let origin = if up {
            origin.sub(&*t, alacritty_terminal::index::Boundary::Grid, 1)
        } else {
            origin.add(&*t, alacritty_terminal::index::Boundary::Grid, 1)
        };
        let m = t.search_next(&mut re, origin, dir, side, None);
        s.found = Some(m.is_some());
        if let Some(m) = m {
            let mut sel = Selection::new(SelectionType::Simple, *m.start(), Side::Left);
            sel.update(*m.end(), Side::Right);
            t.selection = Some(sel);
            // Scroll so the match is on screen.
            let off = t.grid().display_offset() as i32;
            let row = m.start().line.0 + off;
            let lines = t.screen_lines() as i32;
            if row < 0 || row >= lines {
                let target = -m.start().line.0 + lines / 2;
                let delta = target - off;
                t.scroll_display(Scroll::Delta(delta));
            }
        }
        drop(t);
        self.invalidate();
    }

    // ---------------- misc commands ----------------

    fn scroll(&mut self, s: Scroll) {
        if let Some(l) = self.focused_pane().and_then(|p| p.live.as_ref()) {
            l.term.lock().scroll_display(s);
        }
        self.invalidate();
    }

    fn move_tab(&mut self, d: i32) {
        let n = self.tabs.len() as i32;
        let to = self.active as i32 + d;
        // Tabs move inside their project.
        if to < 0 || to >= n || self.tabs[to as usize].group != self.tabs[self.active].group {
            return;
        }
        self.tabs.swap(self.active, to as usize);
        self.active = to as usize;
        self.layout_bar();
        self.invalidate();
    }

    pub fn start_rename(&mut self, idx: usize) {
        let Some(t) = self.tabs.get(idx) else { return };
        // Typed in the strip, or in the sidebar when the strip does not show this tab.
        let who = if self.tab_draw_rect(idx).is_some() { Rename::Tab(t.id) } else { Rename::Row(t.id) };
        self.ui.rename = Some((who, self.tab_title(idx)));
        self.invalidate();
    }

    /// Keep the name typed so far.
    pub fn finish_rename(&mut self) {
        let Some((who, text)) = self.ui.rename.take() else { return };
        match who {
            Rename::Project(root) => self.rename_project(&root, &text),
            Rename::Tab(id) | Rename::Row(id) => {
                if let Some(i) = self.tab_by_id(id) {
                    self.tabs[i].custom_title = Some(text.trim().to_string()).filter(|t| !t.is_empty());
                }
            }
        }
        self.invalidate();
    }

    /// Is (x, y) on the box the new name is typed in?
    fn on_rename(&self, x: f32, y: f32) -> bool {
        use crate::sidebar::Item;
        match &self.ui.rename {
            Some((Rename::Tab(id), _)) => self.tab_by_id(*id).and_then(|i| self.ui.tabs.get(i)).is_some_and(|t| t.rect.contains(x, y)),
            Some((Rename::Row(id), _)) => matches!(self.side_row(x, y).map(|r| &r.item), Some(Item::Tab(t)) if t == id),
            Some((Rename::Project(p), _)) => matches!(self.side_row(x, y).map(|r| &r.item), Some(Item::Project(q)) if q == p),
            None => false,
        }
    }

    pub fn focus_pane(&mut self, id: u64) {
        let Some(ti) = self.tab_of(id) else { return };
        let old = self.tabs[ti].focus;
        if old != id {
            self.focus_report(old, false);
            self.tabs[ti].focus = id;
            self.focus_report(id, true);
        }
        if self.tabs[ti].zoom.is_some_and(|z| z != id) {
            // Another pane fills the tab: the keys would go to one you cannot see.
            self.tabs[ti].zoom = None;
            self.relayout();
        }
        self.invalidate();
    }

    pub fn focus_report(&self, id: u64, on: bool) {
        if let Some(l) = self.panes.get(&id).and_then(|p| p.live.as_ref()) {
            if l.term.lock().mode().contains(TermMode::FOCUS_IN_OUT) {
                l.write(if on { b"\x1b[I".to_vec() } else { b"\x1b[O".to_vec() });
            }
        }
    }

    pub fn on_focus(&mut self, on: bool) {
        // The test copy never has the keyboard; draw it as if it had, so screenshots show the caret.
        self.focused = on || crate::dev();
        self.blink_reset();
        if on {
            // A folder may have become a git repo meanwhile: look the projects up again.
            self.look_at_projects(true);
            self.settings_look();
            self.welcome_look();
        }
        if !on && !crate::dev() {
            self.close_menu();
        }
        if !on {
            // Right Alt held for talking, then Alt+Tab away: we will never see it come up.
            if self.voice.as_ref().is_some_and(|v| v.hold.is_some()) {
                crate::log("voice: window lost focus while Right Alt was held");
            }
            self.voice_hold_up();
        }
        if let Some(id) = self.focused_id() {
            self.focus_report(id, on);
        }
        if on {
            if let Some(t) = self.tabs.get_mut(self.active) {
                t.alert = Alert::None;
            }
        }
        self.invalidate();
    }

    fn profile_menu_at_button(&mut self) {
        let r = self.ui.menu;
        let mut items: Vec<(u32, String)> = self.cfg.profiles.iter().enumerate().map(|(i, p)| (i as u32 + 1, p.name.clone())).collect();
        items.push((0, String::new()));
        items.extend(self.folder_items_for_new_tab());
        items.push((0, String::new()));
        items.extend(self.accounts_menu_items());
        items.push((0, String::new()));
        items.push((100, "Bring in chats open in other windows".into()));
        items.push((102, "Find an old chat…\tCtrl+Shift+P".into()));
        items.push((103, "Open a file…\tCtrl+P".into()));
        items.push((GIT, "Git\tCtrl+Shift+G".into()));
        if self.cfg.vim {
            items.push((VIM_KEYS, "Change the Vim keys…".into()));
        }
        items.push((VIM, if self.cfg.vim { "Turn off Vim keys" } else { "Turn on Vim keys" }.into()));
        items.push((SETTINGS, "Settings\tCtrl+,".into()));
        items.push((SHORTCUTS, "Keyboard shortcuts\tF1".into()));
        items.push((RELOAD, "Reload settings".into()));
        if let Some(t) = self.update_words() {
            items.push((UPDATE, t));
        }
        let (x, y) = self.to_screen(r.x, r.bottom() + self.s(4.0));
        self.pending.push(Deferred::Menu { items, x, y, ctx: MenuCtx::Profiles });
    }

    pub fn to_screen(&self, x: f32, y: f32) -> (i32, i32) {
        let mut p = POINT { x: x as i32, y: y as i32 };
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::ClientToScreen(self.hwnd, &mut p);
        }
        (p.x, p.y)
    }

    pub fn menu_command(&mut self, ctx: MenuCtx, cmd: u32) {
        if cmd == 0 {
            return;
        }
        match ctx {
            MenuCtx::Folder(id) => self.folder_command(id, cmd),
            MenuCtx::Port(id, port) => self.port_command(id, port, cmd),
            MenuCtx::Profiles => {
                if self.accounts_menu_pick(cmd) {
                    return;
                }
                if cmd == 101 {
                    self.pick_folder_for_claude();
                    return;
                }
                if cmd == 102 {
                    self.open_finder();
                    return;
                }
                if cmd == 103 {
                    self.open_find_file();
                    return;
                }
                if cmd == SETTINGS {
                    self.settings_open();
                    return;
                }
                if cmd == SHORTCUTS {
                    self.keycard_open();
                    return;
                }
                if cmd == RELOAD {
                    self.settings_reload();
                    return;
                }
                if cmd == GIT {
                    self.open_git();
                    return;
                }
                if cmd == UPDATE {
                    self.update_open();
                    return;
                }
                if cmd == VIM {
                    self.vim_switch(!self.cfg.vim);
                    return;
                }
                if cmd == VIM_KEYS {
                    self.vim_card_open();
                    return;
                }
                if let Some(d) = self.recent_from_menu(cmd) {
                    self.open_claude_in(&d);
                    return;
                }
                if cmd == 100 {
                    let n = self.import_chats();
                    if n == 0 {
                        self.show_toast("No other Claude chats are open right now.".into());
                    } else {
                        self.show_toast(format!("Added {n} sleeping chat tab(s). Close them in the other window, then press Enter here."));
                    }
                    return;
                }
                if let Some(p) = self.cfg.profiles.get(cmd as usize - 1) {
                    let name = p.name.clone();
                    self.new_tab(&name, None);
                }
            }
            MenuCtx::Project => self.project_command(cmd),
            MenuCtx::Git(id) => self.git_place_command(id, cmd),
            MenuCtx::Setting => self.settings_pick(cmd),
            MenuCtx::Link => self.link_command(cmd),
            MenuCtx::Tab(id) if cmd >= crate::accounts::PICK_BASE => {
                if let Some(i) = self.tab_by_id(id) {
                    self.tab_account_pick(i, cmd);
                }
            }
            MenuCtx::Tab(id) if cmd >= crate::projects::MOVE_BASE => {
                if let Some(i) = self.tab_by_id(id) {
                    self.move_menu_pick(i, cmd);
                }
            }
            MenuCtx::Tab(id) if cmd >= JOIN_RIGHT => {
                if let Some(target) = self.tab_by_id(id).map(|i| self.tabs[i].focus) {
                    self.join_menu_pick(cmd, target);
                }
            }
            MenuCtx::Pane(id) if (crate::ask::ASK_BASE..JOIN_RIGHT).contains(&cmd) => self.ask_menu_pick(id, cmd),
            MenuCtx::Pane(id) if cmd >= JOIN_RIGHT => {
                self.join_menu_pick(cmd, id);
            }
            MenuCtx::Tab(id) => {
                if let Some(i) = self.tab_by_id(id) {
                    self.tab_command(i, cmd);
                }
            }
            MenuCtx::Pane(id) if cmd >= 20 => self.file_command(id, cmd),
            MenuCtx::Pane(id) => match cmd {
                1 => self.copy(),
                2 => {
                    self.focus_pane(id);
                    self.paste()
                }
                3 => {
                    self.focus_pane(id);
                    self.split(true)
                }
                4 => {
                    self.focus_pane(id);
                    self.split(false)
                }
                5 => {
                    self.focus_pane(id);
                    self.open_search()
                }
                6 => {
                    if let Some(l) = self.panes.get(&id).and_then(|p| p.live.as_ref()) {
                        let mut t = l.term.lock();
                        let top = t.grid().topmost_line();
                        let bot = t.grid().bottommost_line();
                        let mut s = Selection::new(SelectionType::Lines, Point::new(top, Column(0)), Side::Left);
                        s.update(Point::new(bot, Column(0)), Side::Right);
                        t.selection = Some(s);
                    }
                    self.invalidate();
                }
                7 => self.close_pane(id, true),
                8 => {
                    self.detach_pane(id);
                }
                _ => {}
            },
        }
    }

    fn tab_command(&mut self, i: usize, cmd: u32) {
        match cmd {
            1 => self.start_rename(i),
            2 => {
                self.activate(i);
                let (p, cwd, account) = self
                    .focused_pane()
                    .map(|p| (if p.shows() { self.cfg.default_profile.clone() } else { p.profile.clone() }, p.cwd.clone(), Some(p.account.clone())))
                    .unwrap_or((self.cfg.default_profile.clone(), None, None));
                self.new_tab_as(&p, cwd, account);
            }
            3 => {
                self.activate(i);
                self.split(true)
            }
            4 => {
                self.activate(i);
                self.split(false)
            }
            5 => self.sleep_tab(i),
            10 => {
                if self.tab_status(i) == "busy" {
                    let text = "Claude is working in this tab. Refreshing stops that work, then Claude starts again with the same chat.";
                    self.ask(Question::stop("\u{E72C}", "Refresh this chat?", text, "Refresh"), Confirmed::Refresh(self.tabs[i].id));
                } else {
                    self.refresh_tab(i)
                }
            }
            6 => self.close_tab(i, true),
            7 => {
                // Only this project's: the others may not even be on screen.
                let group = self.tabs[i].group.clone();
                for j in self.tabs_in(&group).into_iter().rev().filter(|j| *j != i).collect::<Vec<_>>() {
                    self.close_tab(j, true);
                }
            }
            _ => {}
        }
    }

    pub fn tab_menu(&mut self, i: usize, x: i32, y: i32) {
        let mem = self.tab_mem(i);
        let mut items = vec![
            (1, "Rename tab\tCtrl+Shift+R".to_string()),
            (2, "Duplicate tab".into()),
            (3, "Split right\tCtrl+Shift+D".into()),
            (4, "Split down\tCtrl+Shift+E".into()),
        ];
        items.extend(self.join_menu_items(i));
        items.extend(self.move_menu_items(i));
        items.extend(self.tab_account_items(i));
        items.push((0, String::new()));
        if self.tabs[i].root.leaves().iter().any(|id| self.panes.get(id).is_some_and(|p| p.stats.claude.is_some())) {
            let gain = self.refresh_gain(i);
            items.push((10, if gain > 50 * 1_048_576 { format!("Refresh chat\tfrees about {}", procmon::fmt_bytes(gain)) } else { "Refresh chat".into() }));
        }
        if self.tab_status(i) != "sleeping" {
            items.push((5, if mem > 0 { format!("Sleep\tfrees {}", procmon::fmt_bytes(mem)) } else { "Sleep".into() }));
        }
        items.push((0, String::new()));
        items.push((6, "Close\tCtrl+Shift+W".into()));
        if self.tabs_in(&self.tabs[i].group).len() > 1 {
            items.push((7, "Close this project's other tabs".into()));
        }
        self.pending.push(Deferred::Menu { items, x, y, ctx: MenuCtx::Tab(self.tabs[i].id) });
    }

    pub fn pane_menu(&mut self, id: u64, x: i32, y: i32) {
        if self.welcome_right_click(id) || self.file_menu(id, x, y) {
            return;
        }
        if self.is_git(id) {
            let (mx, my) = self.ui.mouse;
            if !self.git_right_click(id, mx, my) {
                self.git_place_menu(id, x, y);
            }
            return;
        }
        let mut items = vec![(1, "Copy\tCtrl+C".to_string()), (2, "Paste\tCtrl+V".into())];
        // With text selected: "Ask Claude about this" > a Claude tab (ask.rs).
        items.extend(self.ask_menu_items(id));
        items.extend([
            (0, String::new()),
            (3, "Split right\tCtrl+Shift+D".into()),
            (4, "Split down\tCtrl+Shift+E".into()),
        ]);
        let ti = self.tab_of(id).unwrap_or(self.active);
        items.extend(self.join_menu_items(ti));
        if self.tabs.get(ti).is_some_and(|t| t.root.leaves().len() > 1) {
            items.push((8, "Move pane to its own tab".into()));
        }
        items.extend([
            (0, String::new()),
            (5, "Find\tCtrl+Shift+F".into()),
            (6, "Select all".into()),
            (0, String::new()),
            (7, "Close pane\tCtrl+Shift+W".into()),
        ]);
        self.pending.push(Deferred::Menu { items, x, y, ctx: MenuCtx::Pane(id) });
    }

    /// A question was answered with yes.
    pub fn after_confirm(&mut self, then: Confirmed) {
        match then {
            Confirmed::ClosePane(id) => self.close_pane(id, false),
            Confirmed::CloseTab(id) => {
                if let Some(i) = self.tab_by_id(id) {
                    self.close_tab(i, false)
                }
            }
            Confirmed::SleepProject(root) => self.sleep_project(&root),
            Confirmed::CloseProject(root) => self.close_project(&root),
            Confirmed::CloseWindow => {
                self.quit_ok = true;
                // Not DestroyWindow from here: Windows would say "destroyed" while the app is in
                // use, so `shutdown` could not run and the tabs were not saved.
                unsafe {
                    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
                    let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, Default::default(), Default::default());
                }
            }
            Confirmed::Paste(id, t) => self.paste_text(id, t, false),
            Confirmed::Refresh(id) => {
                if let Some(i) = self.tab_by_id(id) {
                    self.refresh_tab(i)
                }
            }
            Confirmed::ContinueWith(id, chat, account) => self.continue_with(id, chat, account),
            Confirmed::RemoveAccount(id) => self.remove_account(&id),
            Confirmed::OpenClaudeSettings => self.open_claude_settings(),
            Confirmed::Git(id, root, what) => self.git_agreed(id, root, *what),
            Confirmed::ResumeAnyway(id) => {
                if let Some(d) = self.panes.get_mut(&id).and_then(|p| p.dormant.as_mut()) {
                    d.elsewhere = None;
                }
                self.resume(id)
            }
        }
    }

    /// Window close: ask if Claude is working, then save tabs.
    pub fn on_close(&mut self) -> bool {
        if self.quit_ok {
            return true;
        }
        let busy = (0..self.tabs.len()).filter(|i| self.tab_status(*i) == "busy").count();
        if busy > 0 {
            let tabs = if busy == 1 { "1 tab".into() } else { format!("{busy} tabs") };
            let text = format!("Claude is still working in {tabs}. Closing Grace stops that work.\n\nYour tabs come back when you start Grace again.");
            self.ask(Question::stop("\u{E7E8}", "Close Grace?", &text, "Close Grace"), Confirmed::CloseWindow);
            return false;
        }
        self.quit_ok = true;
        true
    }

    pub fn shutdown(&mut self) {
        self.save_now();
        let ids: Vec<u64> = self.panes.keys().copied().collect();
        for id in ids {
            self.kill_pane(id);
        }
        win::tray_remove(self.hwnd);
    }

    // ---------------- mouse ----------------

    pub fn pane_at(&self, x: f32, y: f32) -> Option<(u64, Rect)> {
        self.ui.panes.iter().find(|(_, r)| r.contains(x, y)).copied()
    }

    pub fn grid_point(&self, id: u64, r: Rect, x: f32, y: f32) -> Option<(Point, Side)> {
        let p = self.panes.get(&id)?;
        let l = p.live.as_ref()?;
        let (ox, oy) = self.text_origin(r);
        let cf = (x - ox) / self.gfx.cell_w;
        let col = (cf.floor().max(0.0) as usize).min(p.cols.saturating_sub(1));
        let side = if cf - cf.floor() < 0.5 { Side::Left } else { Side::Right };
        let row = ((y - oy) / self.gfx.cell_h).floor() as i32;
        let row = row.clamp(0, p.lines as i32 - 1);
        let off = l.term.lock().grid().display_offset() as i32;
        Some((Point::new(Line(row - off), Column(col)), side))
    }

    fn mouse_mode(&self, id: u64) -> bool {
        self.panes
            .get(&id)
            .and_then(|p| p.live.as_ref())
            .is_some_and(|l| l.term.lock().mode().intersects(TermMode::MOUSE_MODE))
    }

    fn mouse_report(&self, id: u64, r: Rect, x: f32, y: f32, button: u8, press: bool) {
        let Some(l) = self.panes.get(&id).and_then(|p| p.live.as_ref()) else { return };
        let (ox, oy) = self.text_origin(r);
        let col = ((x - ox) / self.gfx.cell_w).floor().max(0.0) as usize + 1;
        let row = ((y - oy) / self.gfx.cell_h).floor().max(0.0) as usize + 1;
        let sgr = l.term.lock().mode().contains(TermMode::SGR_MOUSE);
        let bytes = if sgr {
            format!("\x1b[<{};{};{}{}", button, col, row, if press { 'M' } else { 'm' }).into_bytes()
        } else {
            let b = if press { button } else { 3 };
            vec![0x1b, b'[', b'M', 32 + b, (32 + col.min(223)) as u8, (32 + row.min(223)) as u8]
        };
        l.write(bytes);
    }

    /// A press while something is open on top: it goes there. Returns true when it did.
    fn press_on_top(&mut self, x: f32, y: f32, button: u8) -> bool {
        // A picture opened big: a click anywhere closes it.
        if self.ask_mouse(x, y, button, true) || self.keycard_mouse(x, y, button) || self.vim_card_mouse(x, y, button) || self.close_modal() || self.menu_mouse_down(x, y, button) || self.settings_mouse(x, y, button) || self.update_card_mouse_down(x, y, button) || self.share_card_mouse_down(x, y, button) || self.chrome_note_mouse_down(x, y, button) || (self.ui.name_box.is_some() && button != 0) || self.name_box_mouse_down(x, y) {
            return true;
        }
        if self.ui.finder.is_some() {
            self.finder_mouse_down(x, y, button);
        } else if self.ui.find_file.is_some() {
            self.find_file_mouse_down(x, y, button, key(VK_CONTROL));
        } else if self.ui.diff.is_some() {
            self.diff_mouse_down(x, y);
        } else {
            return false;
        }
        true
    }

    pub fn on_mouse_down(&mut self, x: f32, y: f32, button: u8) {
        self.ui.mouse = (x, y);
        let bit = 1 << button.min(7);
        self.ui.press_used &= !bit;
        if self.press_on_top(x, y, button) {
            self.ui.press_used |= bit;
            return;
        }
        self.guess_clear();
        if self.ui.rename.is_some() {
            if self.on_rename(x, y) {
                return;
            }
            self.finish_rename();
        }
        if self.side_mouse_down(x, y, button) {
            return;
        }
        if y < self.bar_h() {
            self.bar_click(x, y, button);
            return;
        }
        for (id, r) in self.ui.jump.clone() {
            if r.contains(x, y) && button == 0 {
                if let Some(l) = self.panes.get(&id).and_then(|p| p.live.as_ref()) {
                    l.term.lock().scroll_display(Scroll::Bottom);
                }
                self.invalidate();
                return;
            }
        }
        if button == 0 {
            for d in &self.ui.dividers {
                let grab = d.rect.inset(-self.s(3.0));
                if grab.contains(x, y) {
                    self.ui.drag = Drag::Divider(d.clone());
                    unsafe { SetCapture(self.hwnd) };
                    return;
                }
            }
        }
        // Click count for word / line selection (also used by the typing box).
        let now = unsafe { windows::Win32::System::SystemInformation::GetTickCount() };
        let count = if button == 0 {
            let (last, lx, ly, n) = self.ui.clicks;
            let dbl = unsafe { GetDoubleClickTime() };
            let c = if now.wrapping_sub(last) <= dbl && (lx - x).abs() < 5.0 && (ly - y).abs() < 5.0 { (n % 3) + 1 } else { 1 };
            self.ui.clicks = (now, x, y, c);
            c
        } else {
            1
        };
        if self.box_mouse_down(x, y, button, key(VK_SHIFT), count) {
            return;
        }
        if button == 0 && self.toolbar_mouse_down(x, y) {
            return;
        }
        if button == 0 {
            if let Some(t) = self.thumb_hit(x, y) {
                let album = self.ui.albums.get(t.album).cloned().unwrap_or_default();
                self.open_modal(t.pv, album);
                return;
            }
            // Copy on a code box in Claude's chat: the exact code from the chat log.
            if let Some(b) = self.ui.code_buttons.iter().find(|b| b.rect.contains(x, y)).cloned() {
                crate::win::set_clipboard_text(self.hwnd, &b.code);
                self.ui.copied = Some((b.key(), Instant::now()));
                let n = b.code.lines().count();
                self.show_toast(format!("Copied {n} line{} of code.", if n == 1 { "" } else { "s" }));
                return;
            }
        }
        let Some((id, r)) = self.pane_at(x, y) else { return };
        self.focus_pane(id);
        if self.file_mouse_down(id, x, y, button, count, key(VK_SHIFT)) {
            self.vim_click(id, r, x, y);
            return;
        }
        if self.welcome_mouse_down(id, x, y, button) || self.git_mouse_down(id, x, y, button, count, key(VK_SHIFT)) {
            return;
        }
        if self.panes.get(&id).is_some_and(|p| p.dormant.is_some()) {
            if button == 0 && !self.setup_link_click(id, x, y) {
                self.resume(id);
            }
            return;
        }
        if button != 0 {
            return;
        }
        self.vim_click(id, r, x, y);
        // A link: Ctrl+click opens it; a click (letting go without moving) shows its menu,
        // a drag still selects text.
        if count == 1 && !key(VK_SHIFT) && x <= r.right() - self.s(12.0) {
            if let Some(link) = self.grid_point(id, r, x, y).and_then(|(pt, _)| self.link_at(id, pt)) {
                if key(VK_CONTROL) {
                    self.open_link(&link.target);
                    return;
                }
                if let Some(p) = self.panes.get(&id) {
                    if let Some(l) = p.live.as_ref() {
                        l.term.lock().selection = None;
                    }
                    p.selmem.forget();
                }
                self.ui.drag = Drag::Pending { id, x, y, link: Some(link.target) };
                unsafe { SetCapture(self.hwnd) };
                self.invalidate();
                return;
            }
        }
        // Claude (fullscreen) uses the mouse itself. Shift always selects here.
        let app_mouse = self.mouse_mode(id) && !key(VK_SHIFT);
        if app_mouse && !self.cfg.mouse_select {
            self.mouse_report(id, r, x, y, 0, true);
            self.ui.drag = Drag::App(id);
            unsafe { SetCapture(self.hwnd) };
            return;
        }
        // Scrollbar strip on the right edge.
        if x > r.right() - self.s(12.0) {
            let has_history = self.panes[&id].live.as_ref().is_some_and(|l| l.term.lock().grid().history_size() > 0);
            if has_history {
                self.ui.drag = Drag::Scroll(id);
                self.scrollbar_drag(id, r, y);
                unsafe { SetCapture(self.hwnd) };
                return;
            }
        }
        if app_mouse && count == 1 {
            // Wait and see: moving the mouse turns this into a text selection; letting go
            // without moving sends Claude a normal click. Double/triple-click select here.
            if let Some(p) = self.panes.get(&id) {
                if let Some(l) = p.live.as_ref() {
                    l.term.lock().selection = None;
                }
                p.selmem.forget();
            }
            self.ui.drag = Drag::Pending { id, x, y, link: None };
            unsafe { SetCapture(self.hwnd) };
            self.invalidate();
            return;
        }
        let Some((pt, side)) = self.grid_point(id, r, x, y) else { return };
        let ty = match count {
            2 => SelectionType::Semantic,
            3 => SelectionType::Lines,
            _ => SelectionType::Simple,
        };
        if let Some(l) = self.panes.get(&id).and_then(|p| p.live.as_ref()) {
            let mut t = l.term.lock();
            if key(VK_SHIFT) && t.selection.is_some() {
                if let Some(s) = &mut t.selection {
                    s.update(pt, side);
                }
            } else {
                t.selection = Some(Selection::new(ty, pt, side));
                drop(t);
                if let Some(p) = self.panes.get_mut(&id) {
                    p.selmem.start(ty, pt, side);
                }
            }
        }
        self.ui.drag = Drag::Select(id);
        unsafe { SetCapture(self.hwnd) };
        self.invalidate();
    }

    fn bar_click(&mut self, x: f32, y: f32, button: u8) {
        if button == 0 && self.git_place_click(x, y) {
            return;
        }
        for (i, t) in self.ui.tabs.clone().iter().enumerate() {
            if !t.rect.contains(x, y) {
                continue;
            }
            match button {
                0 => {
                    if t.close.contains(x, y) {
                        self.press_close(i, false);
                        return;
                    }
                    if t.badge.contains(x, y) && self.refresh_hint(i) {
                        let gain = procmon::fmt_bytes(self.refresh_gain(i));
                        let text = format!("Claude restarts with the same chat (10-20 seconds) and gives back about {gain} of RAM.");
                        self.ask(Question::new("\u{E72C}", "Refresh this chat?", &text, "Refresh"), Confirmed::Refresh(self.tabs[i].id));
                        return;
                    }
                    let now = unsafe { windows::Win32::System::SystemInformation::GetTickCount() };
                    let (last, lx, _, _) = self.ui.clicks;
                    if now.wrapping_sub(last) <= unsafe { GetDoubleClickTime() } && (lx - x).abs() < 5.0 {
                        self.start_rename(i);
                        self.ui.clicks = (0, 0.0, 0.0, 0);
                        return;
                    }
                    self.ui.clicks = (now, x, y, 1);
                    let tab = self.tabs[i].id;
                    if i != self.active {
                        self.ui.drag_from = Some(self.tabs[self.active].id);
                    }
                    self.activate(i);
                    self.ui.drag = Drag::Tab { tab, start_x: x, moved: false };
                    unsafe { SetCapture(self.hwnd) };
                }
                1 => self.press_close(i, true),
                _ => {}
            }
            return;
        }
        if button == 0 && self.ui.plus.contains(x, y) {
            let p = self.cfg.default_profile.clone();
            self.new_tab(&p, None);
        } else if self.ui.menu.contains(x, y) || (button == 2 && self.ui.plus.contains(x, y)) {
            self.profile_menu_at_button();
        }
    }

    /// A press on a tab's × or a middle press on a tab: close it when the button comes up
    /// (on_mouse_up), unless a tab was just closed (the next one slid under the mouse).
    pub fn press_close(&mut self, i: usize, middle: bool) {
        if self.ui.closed_at.is_some_and(|t| t.elapsed().as_millis() < CLOSE_GUARD_MS) {
            return;
        }
        let Some(t) = self.tabs.get(i) else { return };
        self.ui.drag = Drag::TabClose { tab: t.id, middle };
        unsafe { SetCapture(self.hwnd) };
        self.invalidate();
    }

    fn scrollbar_drag(&mut self, id: u64, r: Rect, y: f32) {
        if let Some(l) = self.panes.get(&id).and_then(|p| p.live.as_ref()) {
            let mut t = l.term.lock();
            let hist = t.grid().history_size() as f32;
            let lines = t.screen_lines() as f32;
            let frac = ((y - r.y) / r.h).clamp(0.0, 1.0);
            // frac 0 = top of history, 1 = bottom.
            let target_off = ((1.0 - frac) * (hist + lines) - lines / 2.0).clamp(0.0, hist).round() as i32;
            let cur = t.grid().display_offset() as i32;
            t.scroll_display(Scroll::Delta(target_off - cur));
        }
        self.invalidate();
    }

    pub fn on_mouse_move(&mut self, x: f32, y: f32) {
        self.ui.mouse = (x, y);
        if self.side_drag(x, y) {
            return;
        }
        match self.ui.drag.clone() {
            Drag::Divider(d) => {
                let ratio = if d.vertical { (x - d.parent.x) / d.parent.w } else { (y - d.parent.y) / d.parent.h };
                if let Some(t) = self.tabs.get_mut(self.active) {
                    t.root.set_ratio(&d.path, ratio);
                }
                self.relayout();
                self.invalidate();
                return;
            }
            Drag::Tab { tab, start_x, moved } => {
                if !moved && (x - start_x).abs() < self.s(6.0) && y < self.bar_h() + self.s(6.0) {
                    return;
                }
                self.ui.drag = Drag::Tab { tab, start_x, moved: true };
                if self.tab_over_page(tab, x, y) {
                    return;
                }
                let Some(idx) = self.tab_by_id(tab) else { return };
                // Tabs move inside their project.
                let mate = |i: usize| self.tabs.get(i).is_some_and(|t| t.group == self.tabs[idx].group) && self.ui.tabs[i].rect.w > 0.0;
                let mut to = idx;
                if mate(idx + 1) && x > self.ui.tabs[idx + 1].rect.cx() {
                    to = idx + 1;
                } else if idx > 0 && mate(idx - 1) && x < self.ui.tabs[idx - 1].rect.cx() {
                    to = idx - 1;
                }
                if to != idx {
                    self.tabs.swap(idx, to);
                    self.active = to;
                    self.layout_bar();
                }
                self.invalidate();
                return;
            }
            Drag::Scroll(id) => {
                if self.file_bar(id, y) {
                    return;
                }
                if let Some((_, r)) = self.ui.panes.iter().find(|(p, _)| *p == id).copied() {
                    self.scrollbar_drag(id, r, y);
                }
                return;
            }
            Drag::Compose(id) => {
                self.box_drag(id, x, y);
                return;
            }
            Drag::Pending { id, x: x0, y: y0, .. } => {
                let far = self.s(4.0).max(self.gfx.cell_w * 0.5);
                if (x - x0).abs() < far && (y - y0).abs() < far {
                    return;
                }
                // It is a drag: select text, starting where the button went down.
                if let Some((_, r)) = self.ui.panes.iter().find(|(p, _)| *p == id).copied() {
                    if let Some((pt, side)) = self.grid_point(id, r, x0, y0) {
                        if let Some(l) = self.panes.get(&id).and_then(|p| p.live.as_ref()) {
                            l.term.lock().selection = Some(Selection::new(SelectionType::Simple, pt, side));
                        }
                        if let Some(p) = self.panes.get_mut(&id) {
                            p.selmem.start(SelectionType::Simple, pt, side);
                        }
                    }
                }
                self.ui.drag = Drag::Select(id);
                self.on_mouse_move(x, y);
                return;
            }
            Drag::App(id) => {
                let wants_moves = self.panes.get(&id).and_then(|p| p.live.as_ref()).is_some_and(|l| {
                    l.term.lock().mode().intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION)
                });
                if wants_moves {
                    if let Some((_, r)) = self.ui.panes.iter().find(|(p, _)| *p == id).copied() {
                        self.mouse_report(id, r, x, y, 32, true);
                    }
                }
                return;
            }
            Drag::Select(id) => {
                if let Some((_, r)) = self.ui.panes.iter().find(|(p, _)| *p == id).copied() {
                    self.drag_select(id, r, x, y);
                }
                return;
            }
            Drag::TabClose { .. } | Drag::FileClose { .. } => {
                self.invalidate();
                return;
            }
            Drag::File(id) => {
                self.file_drag(id, x, y);
                return;
            }
            Drag::GitText(id) => {
                self.git_text_drag(id, x, y);
                return;
            }
            // In the sidebar: done above.
            Drag::Project { .. } | Drag::SideTab { .. } | Drag::Sidebar => return,
            Drag::None => {}
        }
        // A question or the card of a shared port is open: only its buttons react.
        if self.ask_hover(x, y) || self.keycard_hover(x, y) || self.vim_card_hover(x, y) || self.update_card_hover(x, y) || self.share_card_hover(x, y) {
            return;
        }
        // A menu is open: only its lines react.
        if self.menu_hover(x, y) || self.chrome_note_open() {
            self.invalidate();
            return;
        }
        if self.settings_hover(x, y) {
            return;
        }
        // A box is open on top: nothing under it reacts.
        if self.side_covered() {
            self.hover_fade.set(0);
            self.ui.preview = None;
            self.ui.link = None;
            self.ui.link_cell = None;
            self.invalidate();
            return;
        }
        // Hover: picture previews, links, tabs.
        let key = self.hover_key(x, y);
        self.hover_fade.set(key);
        self.ui.preview = self.preview_at(x, y);
        self.hover_link(x, y);
        self.invalidate();
    }

    /// The text cell under (x, y) in a pane, when nothing else is on top of it.
    fn text_cell_at(&self, x: f32, y: f32) -> Option<(u64, Point)> {
        if self.side_covered() {
            return None;
        }
        if self.box_at(x, y).is_some() || self.toolbar_at(x, y).is_some() || self.thumb_at(x, y).is_some() {
            return None;
        }
        if self.ui.code_buttons.iter().any(|b| b.rect.contains(x, y)) {
            return None;
        }
        let (id, r) = self.pane_at(x, y)?;
        if x > r.right() - self.s(12.0) {
            return None;
        }
        self.grid_point(id, r, x, y).map(|(pt, _)| (id, pt))
    }

    /// Look up the link under the mouse (only when the mouse moved to another cell).
    fn hover_link(&mut self, x: f32, y: f32) {
        let at = self.text_cell_at(x, y);
        if at == self.ui.link_cell {
            return;
        }
        self.ui.link_cell = at;
        self.ui.link = None;
        let Some((id, pt)) = at else { return };
        if let Some(link) = self.link_at(id, pt) {
            if let Some(l) = self.panes.get(&id).and_then(|p| p.live.as_ref()) {
                self.ui.link_text = links::text_of(&*l.term.lock(), &link);
            }
            self.ui.link = Some((id, link));
        }
    }

    /// The link at a text cell of pane `id`. Short paths are looked for in Claude's folder.
    fn link_at(&self, id: u64, pt: Point) -> Option<Link> {
        let p = self.panes.get(&id)?;
        let cwd = p.stats.claude.as_ref().map(|c| c.cwd.clone()).filter(|c| !c.is_empty()).or_else(|| p.cwd.clone());
        let l = p.live.as_ref()?;
        let t = l.term.lock();
        links::find_at(&*t, pt, cwd.as_deref())
    }

    pub fn on_mouse_up(&mut self, x: f32, y: f32, button: u8) {
        let drag = std::mem::take(&mut self.ui.drag);
        unsafe {
            let _ = ReleaseCapture();
        }
        let bit = 1 << button.min(7);
        if self.ask_mouse(x, y, button, false) {
            self.ui.press_used &= !bit;
            return;
        }
        if self.menu_mouse_up(x, y) {
            self.ui.press_used &= !bit;
            return;
        }
        // The press closed a box: the menu of what was under it stays closed.
        if self.ui.press_used & bit != 0 {
            self.ui.press_used &= !bit;
            return;
        }
        if self.side_mouse_up(x, y, button, &drag) {
            return;
        }
        if button == 2 && self.side_covered() {
            return;
        }
        if button == 2 {
            let (sx, sy) = self.to_screen(x, y);
            if y < self.bar_h() {
                if let Some(i) = self.ui.tabs.iter().position(|t| t.rect.contains(x, y)) {
                    self.tab_menu(i, sx, sy);
                } else if self.ui.plus.contains(x, y) {
                    self.profile_menu_at_button();
                }
            } else if let Some((id, port)) = self.port_at(x, y) {
                self.port_menu(id, port, sx, sy);
            } else if let Some((id, _)) = self.pane_at(x, y) {
                self.pane_menu(id, sx, sy);
            }
            return;
        }
        // Let go on the same tab (on its × for the left button): close it.
        if let Drag::TabClose { tab, middle } = drag {
            if (button == 1) == middle {
                let i = self.tabs.iter().position(|t| t.id == tab);
                let on = |rect: Rect, close: Rect| if middle { rect.contains(x, y) } else { close.inset(-self.s(2.0)).contains(x, y) };
                let still_on = i.and_then(|i| self.ui.tabs.get(i)).is_some_and(|h| on(h.rect, h.close))
                    || self.side_row(x, y).is_some_and(|r| matches!(r.item, crate::sidebar::Item::Tab(id) if id == tab) && on(r.rect, r.button));
                if let (Some(i), true) = (i, still_on) {
                    self.ui.closed_at = Some(Instant::now());
                    self.close_tab(i, true);
                }
            }
            self.invalidate();
            return;
        }
        if let Drag::FileClose { pane, i, middle } = drag {
            if (button == 1) == middle {
                self.file_close_up(pane, i, middle, x, y);
            }
            return;
        }
        if button == 1 {
            return;
        }
        match drag {
            Drag::Tab { tab, .. } if self.tab_drop(tab) => return,
            Drag::File(_) if self.cfg.copy_on_select => self.copy(),
            Drag::Pending { link: Some(target), .. } => {
                // A click on a link: its menu, where the mouse is.
                self.link_menu(target, x, y);
                self.invalidate();
                return;
            }
            Drag::Pending { id, x: x0, y: y0, link: None } => {
                // A plain click: Claude gets the press and the release.
                if let Some((_, r)) = self.ui.panes.iter().find(|(p, _)| *p == id).copied() {
                    self.mouse_report(id, r, x0, y0, 0, true);
                    self.mouse_report(id, r, x0, y0, 0, false);
                }
                self.invalidate();
                return;
            }
            Drag::App(id) => {
                if let Some((_, r)) = self.ui.panes.iter().find(|(p, _)| *p == id).copied() {
                    self.mouse_report(id, r, x, y, 0, false);
                }
                return;
            }
            _ => {}
        }
        if let Drag::Select(id) = drag {
            if let Some(l) = self.panes.get(&id).and_then(|p| p.live.as_ref()) {
                let mut t = l.term.lock();
                if t.selection.as_ref().is_some_and(|s| s.is_empty()) {
                    t.selection = None;
                    drop(t);
                    if let Some(p) = self.panes.get(&id) {
                        p.selmem.forget();
                    }
                }
            }
            if self.cfg.copy_on_select {
                self.copy();
            }
        }
        self.invalidate();
    }

    /// Dragging a selection to (x, y): scroll when the mouse is past the top or bottom,
    /// and move the selection's end.
    fn drag_select(&mut self, id: u64, r: Rect, x: f32, y: f32) {
        self.drag_scroll(id, r, y);
        // In full-screen programs the end follows the mouse while drawing (selmem.rs),
        // because the text under the mouse moves when the program scrolls.
        if !self.panes.get(&id).is_some_and(|p| p.selmem.active()) {
            if let Some((pt, side)) = self.grid_point(id, r, x, y) {
                if let Some(l) = self.panes.get(&id).and_then(|p| p.live.as_ref()) {
                    if let Some(s) = &mut l.term.lock().selection {
                        s.update(pt, side);
                    }
                }
            }
        }
        self.invalidate();
    }

    /// The mouse is past the top or bottom of the text while selecting: scroll one step,
    /// and again every 60 ms while it stays there (`drag_tick`). In Claude, "bottom" is the
    /// end of the chat (its input box is below). Farther away scrolls faster.
    fn drag_scroll(&mut self, id: u64, r: Rect, y: f32) -> bool {
        let (_, oy) = self.text_origin(r);
        let ch = self.gfx.cell_h;
        let Some(p) = self.panes.get(&id) else { return false };
        let Some(l) = p.live.as_ref() else { return false };
        let mode = *l.term.lock().mode();
        let full = mode.contains(TermMode::ALT_SCREEN);
        let bottom = match p.chat_bottom {
            Some(b) if full => oy + b as f32 * ch,
            _ => r.bottom(),
        };
        let (dir, far) = if y < oy {
            (1, oy - y)
        } else if y > bottom {
            (-1, y - bottom)
        } else {
            return false;
        };
        let steps = 1 + ((far / (ch * 3.0)) as i32).min(3);
        if full && mode.intersects(TermMode::MOUSE_MODE) {
            // Claude scrolls its own chat: send it the mouse wheel, over the chat.
            let at = (r.x + r.w / 2.0, oy + ch);
            for _ in 0..steps {
                self.mouse_report(id, r, at.0, at.1, if dir > 0 { 64 } else { 65 }, true);
            }
        } else {
            l.term.lock().scroll_display(Scroll::Delta(dir * steps));
        }
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), TIMER_DRAG, 60, None);
        }
        true
    }

    /// The drag-scroll timer: keep scrolling while the mouse stays past the edge.
    /// Returns false when the timer can stop.
    pub fn drag_tick(&mut self) -> bool {
        if let Drag::File(id) = self.ui.drag {
            return self.file_drag(id, self.ui.mouse.0, self.ui.mouse.1);
        }
        let Drag::Select(id) = self.ui.drag else { return false };
        let Some((_, r)) = self.ui.panes.iter().find(|(p, _)| *p == id).copied() else { return false };
        let (x, y) = self.ui.mouse;
        let (_, oy) = self.text_origin(r);
        let chat_end = self.panes.get(&id).and_then(|p| p.chat_bottom).map(|b| oy + b as f32 * self.gfx.cell_h);
        if !(y < oy || y > r.bottom() || chat_end.is_some_and(|e| y > e)) {
            return false;
        }
        self.drag_select(id, r, x, y);
        true
    }

    /// The selected text of a pane. In full-screen programs part of it may have scrolled
    /// off the screen; selmem.rs kept those rows.
    pub fn selection_text(&self, id: u64) -> Option<String> {
        let p = self.panes.get(&id)?;
        if p.file.is_some() {
            return self.file_selection(id);
        }
        let t = p.live.as_ref()?.term.lock();
        if p.selmem.active() && t.mode().contains(TermMode::ALT_SCREEN) {
            let rows: Vec<Vec<char>> = (0..t.screen_lines() as i32)
                .map(|r| {
                    let row = &t.grid()[Line(r)];
                    (0..t.columns())
                        .map(|c| &row[Column(c)])
                        .map(|c| if c.flags.contains(alacritty_terminal::term::cell::Flags::WIDE_CHAR_SPACER) { '\0' } else { c.c })
                        .collect()
                })
                .collect();
            if let Some(s) = p.selmem.text(&rows) {
                return Some(s);
            }
        }
        t.selection_to_string()
    }

    pub fn on_wheel(&mut self, x: f32, y: f32, delta: i16) {
        if self.asking() || self.keycard_wheel(delta) || self.vim_card_wheel(delta) || self.menu_wheel(x, y, delta) || self.settings_wheel(delta) {
            return;
        }
        if self.update_card_open() || self.share_card_open() || self.chrome_note_open() || self.ui.name_box.is_some() || self.finder_wheel(delta) || self.find_file_wheel(delta) || self.diff_wheel(delta) {
            return;
        }
        if self.side_wheel(x, delta) || self.box_wheel(x, y, delta) {
            return;
        }
        let Some((id, r)) = self.pane_at(x, y) else { return };
        if self.git_wheel(id, x, y, delta) || self.file_wheel(id, delta, key(VK_SHIFT)) {
            return;
        }
        let Some(p) = self.panes.get_mut(&id) else { return };
        if p.live.is_none() {
            return;
        }
        p.scroll_acc += delta as f32 / 120.0 * 3.0;
        let n = p.scroll_acc.trunc() as i32;
        if n == 0 {
            return;
        }
        p.scroll_acc -= n as f32;
        self.ui.link = None;
        self.ui.link_cell = None;
        self.wheel_over(id, r, x, y, n);
        self.invalidate();
    }

    /// Turns the wheel `n` steps up over a pane: its program scrolls, or its old lines do.
    pub(crate) fn wheel_over(&mut self, id: u64, r: Rect, x: f32, y: f32, n: i32) {
        let Some(p) = self.panes.get(&id) else { return };
        let Some(l) = &p.live else { return };
        let mode = *l.term.lock().mode();
        if mode.intersects(TermMode::MOUSE_MODE) {
            let b = if n > 0 { 64 } else { 65 };
            for _ in 0..n.abs() {
                self.mouse_report(id, r, x, y, b, true);
            }
        } else if mode.contains(TermMode::ALT_SCREEN) && mode.contains(TermMode::ALTERNATE_SCROLL) {
            let seq: &[u8] = if n > 0 { b"\x1bOA" } else { b"\x1bOB" };
            let mut out = Vec::new();
            for _ in 0..n.abs() {
                out.extend_from_slice(seq);
            }
            l.write(out);
        } else {
            l.term.lock().scroll_display(Scroll::Delta(n));
        }
    }

    /// Ctrl+click, or "Open" in the link's menu.
    fn open_link(&mut self, t: &Target) {
        match t {
            Target::Url(u) if links::is_web(u) => win::shell_open(u),
            Target::Url(_) => self.show_toast("Grace opens only web and mail links. Click this one to copy it.".into()),
            Target::File { path, line, .. } if self.opens_here(path) && self.cfg.open_files_in != "editor" => self.open_file(path, *line),
            Target::File { path, line, col } => match self.file_open_with(path, *line) {
                links::OpenWith::Editor => win::open_in_editor(&self.cfg.editor, path, *line, *col),
                links::OpenWith::Explorer | links::OpenWith::DefaultApp => win::shell_open(path),
                links::OpenWith::Show => win::show_in_explorer(path),
            },
        }
    }

    /// Code opens in the editor, folders in File Explorer, the rest (PDF, video, pictures)
    /// in the app Windows uses for that kind of file.
    fn file_open_with(&self, path: &str, line: Option<u32>) -> links::OpenWith {
        let is_dir = std::path::Path::new(path).is_dir();
        let has_app = !is_dir && links::ext_of(path).is_some_and(|e| win::default_app(&e).is_some());
        links::open_with(path, line, is_dir, has_app)
    }

    pub(crate) fn editor_name(&self) -> String {
        match self.cfg.editor.trim() {
            "code" => "VS Code".into(),
            "cursor" => "Cursor".into(),
            e => e.to_string(),
        }
    }

    /// The menu for a clicked link: open, copy, and for files "Show in File Explorer".
    /// (x, y): where the click was, in window pixels.
    pub fn link_menu(&mut self, target: Target, x: f32, y: f32) {
        use crate::linkmenu::{Item, I_CODE, I_COPY, I_EXPLORER, I_FOLDER, I_OPEN};
        let mut items: Vec<Item> = Vec::new();
        match &target {
            Target::Url(u) => {
                let local = u.starts_with("http://localhost") || u.starts_with("http://127.0.0.1");
                let app = win::default_app("http").map(|a| format!("Open in {a}")).unwrap_or_else(|| "Open in browser".into());
                if links::is_web(u) {
                    items.push(Item::new(1, I_OPEN, app).hint("Ctrl+Click"));
                }
                items.push(Item::new(3, I_COPY, if local { "Copy address" } else { "Copy link" }));
            }
            Target::File { path, line, .. } => {
                let has_editor = !self.cfg.editor.trim().is_empty();
                // The menu alone does not go to another PC: the name says what it can be.
                let net = links::on_network(path);
                let is_dir = if net { links::ext_of(path).is_none() } else { std::path::Path::new(path).is_dir() };
                let app = links::ext_of(path).and_then(|e| win::default_app(&e));
                let editor = format!("Open in {}", self.editor_name());
                let how = if net { links::open_with(path, *line, is_dir, app.is_some()) } else { self.file_open_with(path, *line) };
                let show = how == links::OpenWith::Show;
                match how {
                    links::OpenWith::Show => {}
                    links::OpenWith::Explorer => items.push(Item::new(1, I_FOLDER, "Open folder").hint("Ctrl+Click")),
                    links::OpenWith::Editor if has_editor => {
                        items.push(Item::new(2, I_CODE, editor).hint("Ctrl+Click"));
                        if let Some(a) = app {
                            items.push(Item::new(1, I_OPEN, format!("Open with {a}")));
                        }
                    }
                    links::OpenWith::Editor => items.push(Item::new(1, I_OPEN, "Open").hint("Ctrl+Click")),
                    links::OpenWith::DefaultApp => {
                        let label = format!("Open with {}", app.unwrap_or_else(|| "its app".into()));
                        items.push(Item::new(1, I_OPEN, label).hint("Ctrl+Click"));
                        if has_editor && !is_dir {
                            items.push(Item::new(2, I_CODE, editor));
                        }
                    }
                }
                if show {
                    items.push(Item::new(4, I_EXPLORER, "Show in File Explorer").hint("Ctrl+Click"));
                    items.push(Item::new(1, I_OPEN, "Run this file"));
                }
                self.file_link_item(path, &mut items);
                items.push(Item::line());
                items.push(Item::new(3, I_COPY, "Copy path"));
                if !show {
                    items.push(Item::new(4, I_EXPLORER, "Show in File Explorer"));
                }
            }
        }
        self.open_link_menu(target, items, x, y + self.s(8.0));
    }

    pub fn link_command(&mut self, cmd: u32) {
        let Some(t) = self.ui.menu_link.clone() else { return };
        match (cmd, &t) {
            (1, Target::File { path, .. }) => win::shell_open(path),
            (1, _) => self.open_link(&t),
            (2, Target::File { path, line, col }) => win::open_in_editor(&self.cfg.editor, path, *line, *col),
            (3, Target::Url(u)) => {
                win::set_clipboard_text(self.hwnd, u);
                self.show_toast("Copied the link.".into());
            }
            (3, Target::File { path, .. }) => {
                win::set_clipboard_text(self.hwnd, path);
                self.show_toast("Copied the path.".into());
            }
            (4, Target::File { path, .. }) => win::show_in_explorer(path),
            (5, Target::File { path, line, .. }) => self.open_file(path, *line),
            _ => {}
        }
    }

    pub fn on_drop(&mut self, files: Vec<String>) {
        if self.asking() || self.file_drop(&files) {
            return;
        }
        let Some(id) = self.focused_id() else { return };
        self.put_files(id, &files);
    }

    /// Files dropped on the window, or copied and pasted: their paths go to pane `id`. Claude Code
    /// makes a picture of the path of a picture.
    fn put_files(&mut self, id: u64, files: &[String]) {
        let text = files.iter().map(|f| if f.contains(' ') { format!("\"{f}\"") } else { f.clone() }).collect::<Vec<_>>().join(" ");
        if self.box_takes_keys() == Some(id) {
            self.box_char(&format!("{text} "), false);
            return;
        }
        if self.panes.get(&id).is_some_and(|p| p.is_claude()) {
            for f in files.iter().filter(|f| images::claude_takes(f)) {
                self.note_picture(id, crate::gfx::PicSource::File(f.clone()));
            }
        }
        self.paste_text(id, text, false);
    }

    pub fn cursor_for(&self, x: f32, y: f32) -> u16 {
        // 0 arrow, 1 ibeam, 2 hand, 3 size-we, 4 size-ns
        if let Some(c) = self.ask_cursor(x, y).or_else(|| self.keycard_cursor(x, y)).or_else(|| self.vim_card_cursor(x, y)) {
            return c;
        }
        if self.menu_open() {
            return 0;
        }
        if let Some(c) = self.settings_cursor(x, y) {
            return c;
        }
        if let Some(c) = self.update_card_cursor(x, y).or_else(|| self.share_card_cursor(x, y)).or_else(|| self.chrome_note_cursor(x, y)) {
            return c;
        }
        if let Some(c) = self.find_file_cursor(x, y) {
            return c;
        }
        if let Some(c) = self.side_cursor(x, y) {
            return c;
        }
        if y < self.bar_h() {
            return 0;
        }
        for d in &self.ui.dividers {
            if d.rect.inset(-self.s(3.0)).contains(x, y) {
                return if d.vertical { 3 } else { 4 };
            }
        }
        if self.ui.link.as_ref().is_some_and(|(id, _)| self.text_cell_at(x, y).is_some_and(|(p, _)| p == *id)) {
            return 2;
        }
        if self.ui.modal.is_some() {
            return 0;
        }
        if let Some(c) = self.git_cursor(x, y).or_else(|| self.file_cursor(x, y)).or_else(|| self.welcome_cursor(x, y)) {
            return c;
        }
        if let Some(b) = self.box_at(x, y) {
            return if b.mic.contains(x, y) || b.send.contains(x, y) { 2 } else { 1 };
        }
        if let Some(t) = self.toolbar_at(x, y) {
            let port = t.ports[..t.n_ports].iter().any(|(r, _)| r.contains(x, y));
            return if t.mic.contains(x, y) || t.rich.contains(x, y) || t.folder.contains(x, y) || t.changes.contains(x, y) || port { 2 } else { 0 };
        }
        if self.thumb_at(x, y).is_some() || self.ui.code_buttons.iter().any(|b| b.rect.contains(x, y)) {
            return 2;
        }
        if let Some((id, r)) = self.pane_at(x, y) {
            if self.panes.get(&id).is_some_and(|p| p.dormant.is_some()) {
                return 2;
            }
            if x > r.right() - self.s(12.0) {
                return 0;
            }
            return 1;
        }
        0
    }
}

/// How wide the strip's tabs are, and how many of the `n` fit, in `room` pixels.
fn strip_fit(room: f32, n: usize, min: f32, max: f32, gap: f32) -> (f32, usize) {
    let n = n.max(1);
    let tw = (room / n as f32 - gap).floor();
    if tw >= min {
        return (tw.min(max), n);
    }
    let fit = (((room + gap) / (min + gap)).floor().max(1.0) as usize).min(n);
    ((room / fit as f32 - gap).floor().clamp(min, max), fit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strip_never_gets_wider_than_its_room() {
        for (room, n) in [(800.0, 3), (800.0, 10), (800.0, 40), (300.0, 12), (60.0, 5), (800.0, 0)] {
            let (tw, fit) = strip_fit(room, n, 56.0, 230.0, 2.0);
            assert!((56.0..=230.0).contains(&tw) && fit >= 1 && fit <= n.max(1));
            assert!(fit as f32 * (tw + 2.0) <= room, "{n} tabs in {room}: {fit} of {tw}");
        }
        assert_eq!(strip_fit(800.0, 3, 56.0, 230.0, 2.0), (230.0, 3));
    }
}
