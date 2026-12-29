//! The Git page: the repos of a folder, their commits as a graph, a box to commit, and branches.
//! What talks to git is in git.rs.
//!
//! It is a pane like a chat or a file, so it can be a tab of its own or stand beside or under a
//! chat (gitplace.rs). It fits itself to its place: two columns when it is wide, one when it is narrow.
//!
//! Light shows where you are: only the line of the branch you are on, the commit you opened and
//! the repo you are in shine. Everything else is quiet.
//!
//! git runs on other threads. While the page is on screen, it looks every few seconds if something
//! changed; one that is not on screen does nothing.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use windows::Win32::Graphics::DirectWrite::DWRITE_HIT_TEST_METRICS;

use crate::app::{App, Confirmed, Deferred, Drag, MenuCtx};
use crate::changes::Changed;
use crate::compose::Compose;
use crate::dialog::Question;
use crate::gfx::{Gfx, Rgb};
use crate::git::{self, Branch, Commit, Details, Do, File, Head, Kind, Ref, Repo, Row, State};
use crate::input::*;
use crate::layout::Rect;
use crate::pane::AppEvent;
use crate::projects::SKINS;
use crate::theme::*;
use crate::win;

/// The hover keys (fade.rs).
pub const KEY: u64 = 18 << 40;
const QUIET: Rgb = Rgb::hex(0x9AA1AD);
const SOFT: Rgb = Rgb::hex(0xAEB5C2);
const WHITE: Rgb = Rgb::hex(0xFFFFFF);
const WARM: Rgb = Rgb::hex(0xFFDDBE);
const PLUS: Rgb = Rgb::hex(0x72AE87);
const MINUS: Rgb = Rgb::hex(0xD36C66);
const GLIDE_MS: f32 = 260.0;
const SCROLL_MS: f32 = 180.0;
/// Look again after this, while the page is on screen. The other repos: less often.
const LOOK: Duration = Duration::from_secs(3);
const LOOK_ALL: Duration = Duration::from_secs(20);
/// The projects' own colours, main's first (blue), then copper, teal, pink, violet, green.
const LINES: [usize; 6] = [0, 3, 2, 1, 4, 5];
/// The files of an open commit that are listed.
const FILES: usize = 8;

const I_BRANCH: &str = "\u{E71B}";
const I_SEARCH: &str = "\u{E721}";
const I_FETCH: &str = "\u{E72C}";
const I_DOWN: &str = "\u{E74B}";
const I_UP: &str = "\u{E74A}";
const I_FILE: &str = "\u{E8A5}";
const I_CHAT: &str = "\u{E8BD}";
const I_COPY: &str = "\u{E8C8}";
const I_BACK: &str = "\u{E7A7}";
const I_MORE: &str = "\u{E712}";
const I_PLUS: &str = "\u{E710}";
const I_CHECK: &str = "\u{E73E}";
const I_BOX: &str = "\u{E7B8}";
const I_FLASH: &str = "\u{E945}";
const I_OPEN: &str = "\u{E70D}";
const I_CLOSE: &str = "\u{E711}";

fn light(c: usize) -> Rgb {
    SKINS[LINES[c % LINES.len()]].light
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// "20 min", "3 h", "yesterday", "5 days", then the date.
fn age(at: i64, now: i64) -> String {
    match (now - at).max(0) / 60 {
        0 => "now".into(),
        m @ 1..=59 => format!("{m} min"),
        m @ 60..=1439 => format!("{} h", m / 60),
        m @ 1440..=2879 => {
            let _ = m;
            "yesterday".into()
        }
        m @ 2880..=43199 => format!("{} days", m / 1440),
        m @ 43200..=525599 => match m / 43200 {
            1 => "1 month".into(),
            n => format!("{n} months"),
        },
        m => match m / 525600 {
            1 => "1 year".into(),
            n => format!("{n} years"),
        },
    }
}

fn ease(since: Instant, ms: f32) -> f32 {
    if !win::animations() {
        return 1.0;
    }
    1.0 - (1.0 - (since.elapsed().as_secs_f32() * 1000.0 / ms).clamp(0.0, 1.0)).powi(3)
}

/// What answers a click.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Repo(usize),
    MoreRepos,
    Branches,
    /// Which branches the graph shows.
    Which,
    Search,
    Fetch,
    Pull,
    Push,
    /// A commit of the graph, by its place in the list. (Row 0 can be "not committed yet".)
    Row(usize),
    CommitFile(usize),
    See,
    Ask,
    Copy,
    Revert,
    CommitMore,
    Tick(usize),
    TickAll,
    Changed(usize),
    Undo(usize),
    Aside,
    Message,
    Words,
    Commit,
    CommitPush,
    Branch(usize),
    BranchMore(usize),
    NewBranch,
    Stash(usize),
    /// Conflicts: let Claude solve them, or stop the merge.
    Solve,
    Stop,
    NameOk,
    NameCancel,
}

impl Hit {
    fn key(self) -> u64 {
        use Hit::*;
        let (a, i) = match self {
            Repo(i) => (1, i),
            MoreRepos => (2, 0),
            Branches => (3, 0),
            Which => (32, 0),
            Search => (4, 0),
            Fetch => (5, 0),
            Pull => (6, 0),
            Push => (7, 0),
            Row(i) => (8, i),
            CommitFile(i) => (9, i),
            See => (10, 0),
            Ask => (11, 0),
            Copy => (12, 0),
            Revert => (13, 0),
            CommitMore => (14, 0),
            Tick(i) => (15, i),
            TickAll => (16, 0),
            Changed(i) => (17, i),
            Undo(i) => (18, i),
            Aside => (19, 0),
            Message => (20, 0),
            Words => (21, 0),
            Commit => (22, 0),
            CommitPush => (23, 0),
            Branch(i) => (24, i),
            BranchMore(i) => (25, i),
            NewBranch => (26, 0),
            Stash(i) => (27, i),
            Solve => (28, 0),
            Stop => (29, 0),
            NameOk => (30, 0),
            NameCancel => (31, 0),
        };
        KEY | a << 24 | i as u64
    }

    /// Words for the small buttons that have only an icon.
    fn tip(self) -> &'static str {
        match self {
            Hit::Branches => "Switch to another branch",
            Hit::Which => "Which branches the graph shows",
            Hit::Search => "Find a commit",
            Hit::Fetch => "Look for news on the server",
            Hit::Copy => "Copy the commit's id",
            Hit::Revert => "Take it back: a new commit that undoes this one",
            Hit::CommitMore | Hit::BranchMore(_) => "More",
            Hit::Aside => "Put all changes aside for later",
            Hit::NewBranch => "New branch",
            Hit::Undo(_) => "Undo this file's changes",
            Hit::Pull => "Get the server's new commits",
            Hit::Push => "Send your commits to the server",
            _ => "",
        }
    }
}

/// A line of one of the page's menus.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Repo(usize),
    /// The graph shows this branch only, or all.
    Only(Option<String>),
    Do(Do),
    /// Name a new branch, that starts at this commit.
    Name(Option<String>),
    Copy(String),
    Drop(String),
    Delete(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Typing {
    /// Keys go through the commits.
    #[default]
    Graph,
    Message,
    Search,
    Name,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Zone {
    #[default]
    Graph,
    Files,
    Branches,
}

/// Pixels scrolled, gliding.
#[derive(Clone, Copy, Debug)]
struct Glide {
    to: f32,
    from: f32,
    since: Instant,
}

impl Default for Glide {
    fn default() -> Self {
        Glide { to: 0.0, from: 0.0, since: Instant::now() }
    }
}

impl Glide {
    fn at(&self) -> f32 {
        self.to + (self.from - self.to) * (1.0 - ease(self.since, SCROLL_MS))
    }
    fn go(&mut self, to: f32, max: f32) {
        let to = to.clamp(0.0, max.max(0.0));
        if (to - self.to).abs() > 0.5 {
            *self = Glide { from: self.at(), to, since: Instant::now() };
        }
    }
    fn moving(&self) -> bool {
        (self.at() - self.to).abs() > 0.3
    }
}

#[derive(Default)]
pub struct GitView {
    /// The folder it was opened for.
    pub folder: PathBuf,
    repos: Vec<Repo>,
    heads: HashMap<PathBuf, Head>,
    cur: usize,
    /// This repo opens when the list is there (from the last start).
    wanted: Option<PathBuf>,
    state: Option<State>,
    /// The commits on screen: with "not committed yet" on top, or only what was searched.
    list: Vec<Commit>,
    rows: Vec<Row>,
    /// Which commit goes to which: row, row of the parent (or none on the page), lane, colour, mine.
    edges: Vec<(usize, Option<usize>, usize, usize, bool)>,
    lanes: usize,
    /// The graph shows only this branch. None: all.
    only: Option<String>,
    /// Read this many commits.
    pages: usize,
    error: Option<String>,
    open: Option<String>,
    opened: Option<Instant>,
    details: HashMap<String, Details>,
    /// Files that do not go into the next commit.
    off: HashSet<String>,
    message: Compose,
    typing: Typing,
    query: String,
    searching: bool,
    /// The name of a new branch, and the commit it starts at.
    name: Option<(String, Option<String>)>,
    scroll: [Glide; 3],
    /// How far each part can scroll, and where it is on screen.
    zones: [(Rect, f32); 3],
    /// What git does now, to say it on the button.
    doing: Option<(Hit, Instant)>,
    writing: bool,
    reading: bool,
    looked: Option<Instant>,
    looked_all: Option<Instant>,
    /// How long the last look took: a slow repo is asked less often.
    took: Duration,
    hits: Vec<(Rect, Hit)>,
    /// The message's text on screen, for the mouse.
    text: Rect,
    text_scroll: f32,
    /// Bring the open commit into view at the next picture.
    show: bool,
}

#[derive(Debug)]
pub enum News {
    Repos(Vec<Repo>),
    Head(PathBuf, Head),
    /// All of a repo, and how long it took.
    State(PathBuf, Result<Box<State>, String>, Duration),
    /// Nothing changed but maybe the files.
    Same(PathBuf, Head, Duration),
    Details(String, Details),
    Done(PathBuf, Do, Result<String, String>),
    Words(Result<String, String>),
}

#[derive(Debug)]
pub struct GitEvent {
    pane: u64,
    news: News,
}

/// The id of the row for files that are not committed.
const LOOSE: &str = "*";

impl GitView {
    pub fn new(folder: &str, repo: Option<String>) -> GitView {
        GitView { folder: folder.into(), wanted: repo.map(PathBuf::from), pages: 1, ..GitView::default() }
    }

    fn repo(&self) -> Option<&Repo> {
        self.repos.get(self.cur)
    }

    /// For the next start.
    pub fn save(&self) -> String {
        self.repo().map(|r| r.path.clone()).or(self.wanted.clone()).unwrap_or(self.folder.clone()).to_string_lossy().into_owned()
    }

    fn files(&self) -> &[File] {
        self.state.as_ref().map_or(&[], |s| &s.head.files)
    }

    fn ticked(&self) -> Vec<File> {
        self.files().iter().filter(|f| !self.off.contains(&f.path)).cloned().collect()
    }

    /// The rows for the state, or for what was searched.
    fn arrange(&mut self) {
        let Some(s) = &self.state else { return };
        let q = self.query.trim().to_lowercase();
        self.list.clear();
        if self.searching && !q.is_empty() {
            // Found commits are far apart: a plain list, without lines.
            let fits = |c: &&Commit| c.words.to_lowercase().contains(&q) || c.who.to_lowercase().contains(&q) || c.id.starts_with(&q) || c.refs.iter().any(|r| ref_name(r).to_lowercase().contains(&q));
            self.list = s.commits.iter().filter(fits).cloned().collect();
            let color = |c: &Commit| self.rows_of_all().get(&c.id).copied().unwrap_or((0, false));
            self.rows = self.list.iter().map(color).map(|(color, mine)| Row { color, mine, ..Row::default() }).collect();
            self.edges.clear();
            self.lanes = 1;
            return;
        }
        let here = s.commits.iter().find(|c| c.refs.iter().any(|r| matches!(r, Ref::Here(_))));
        if let Some(h) = here.filter(|_| !s.head.files.is_empty()) {
            let n = s.head.files.len();
            let words = format!("{n} file{} not committed yet", if n == 1 { "" } else { "s" });
            self.list.push(Commit { id: LOOSE.into(), parents: vec![h.id.clone()], refs: vec![Ref::Here(s.head.branch.clone())], words, at: now(), ..Commit::default() });
        }
        self.list.extend(s.commits.iter().cloned());
        self.rows = git::graph(&self.list, LINES.len());
        let at: HashMap<&str, usize> = self.list.iter().enumerate().map(|(i, c)| (c.id.as_str(), i)).collect();
        self.edges.clear();
        for (i, r) in self.rows.iter().enumerate() {
            for (k, (lane, color, mine)) in r.to.iter().enumerate() {
                let end = self.list[i].parents.get(k).and_then(|p| at.get(p.as_str()).copied());
                self.edges.push((i, end, *lane, *color, *mine));
            }
        }
        self.lanes = self.rows.iter().flat_map(|r| r.past.iter().map(|p| p.0).chain([r.lane])).max().unwrap_or(0) + 1;
    }

    /// The colour of each commit's line in the whole graph.
    fn rows_of_all(&self) -> HashMap<String, (usize, bool)> {
        let Some(s) = &self.state else { return HashMap::new() };
        git::graph(&s.commits, LINES.len()).into_iter().zip(&s.commits).map(|(r, c)| (c.id.clone(), (r.color, r.mine))).collect()
    }

    fn opened_row(&self) -> Option<usize> {
        let id = self.open.as_ref()?;
        self.list.iter().position(|c| c.id == *id)
    }

    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits.iter().rev().find(|h| h.0.contains(x, y)).map(|h| h.1)
    }

    fn set_state(&mut self, s: State) {
        let same = self.state.as_ref().is_some_and(|o| *o == s);
        self.error = None;
        self.off.retain(|p| s.head.files.iter().any(|f| f.path == *p));
        if let Some(r) = self.repos.get(self.cur) {
            self.heads.insert(r.path.clone(), s.head.clone());
        }
        if !same {
            self.state = Some(s);
            self.arrange();
        }
    }
}

fn ref_name(r: &Ref) -> &str {
    match r {
        Ref::Here(n) | Ref::Branch(n) | Ref::Remote(n) | Ref::Tag(n) => n,
    }
}

impl App {
    pub fn is_git(&self, id: u64) -> bool {
        self.panes.get(&id).is_some_and(|p| p.git.is_some())
    }

    fn gitv(&self, id: u64) -> Option<&GitView> {
        self.panes.get(&id)?.git.as_deref()
    }

    fn gitv_mut(&mut self, id: u64) -> Option<&mut GitView> {
        self.panes.get_mut(&id)?.git.as_deref_mut()
    }

    /// Runs on a thread of its own; its answer comes to `on_git`.
    fn git_job(&self, pane: u64, job: impl FnOnce(&dyn Fn(News)) + Send + 'static) {
        let tx = self.tx.clone();
        let _ = std::thread::Builder::new().name("git".into()).stack_size(1024 * 1024).spawn(move || {
            job(&|news| {
                let _ = tx.send(AppEvent::Git(GitEvent { pane, news }));
                crate::pane::wake();
            })
        });
    }

    /// Finds the repos of the page's folder again.
    pub fn git_start(&mut self, id: u64) {
        let Some(v) = self.gitv(id) else { return };
        let folder = v.folder.clone();
        self.git_job(id, move |say| say(News::Repos(git::find_repos(&folder))));
    }

    /// Reads all of the open repo.
    fn git_read(&mut self, id: u64) {
        let Some(v) = self.gitv_mut(id) else { return };
        let Some(root) = v.repo().map(|r| r.path.clone()) else { return };
        let (n, only) = (v.pages.max(1) * git::PAGE, v.only.clone());
        v.reading = true;
        v.looked = Some(Instant::now());
        self.git_job(id, move |say| {
            let t = Instant::now();
            let s = git::read_state(&root, n, only.as_deref()).map(Box::new);
            say(News::State(root, s, t.elapsed()));
        });
    }

    /// Once a second.
    pub fn git_tick(&mut self) {
        let shown: Vec<u64> = self.ui.panes.iter().map(|p| p.0).filter(|id| self.is_git(*id)).collect();
        if !self.focused || shown.is_empty() {
            return;
        }
        for id in shown {
            let Some(v) = self.gitv_mut(id) else { continue };
            if v.repos.is_empty() || v.reading || v.doing.is_some() {
                continue;
            }
            let wait = LOOK.max(v.took * 20);
            if v.looked.is_some_and(|t| t.elapsed() < wait) {
                continue;
            }
            let Some(root) = v.repo().map(|r| r.path.clone()) else { continue };
            let print = v.state.as_ref().map(|s| s.print.clone());
            let (n, only) = (v.pages.max(1) * git::PAGE, v.only.clone());
            let others: Vec<PathBuf> = if v.looked_all.is_none_or(|t| t.elapsed() > LOOK_ALL) {
                v.looked_all = Some(Instant::now());
                v.repos.iter().map(|r| r.path.clone()).filter(|p| *p != root).collect()
            } else {
                Vec::new()
            };
            (v.reading, v.looked) = (true, Some(Instant::now()));
            self.git_job(id, move |say| {
                let t = Instant::now();
                if print.as_deref() == Some(&git::print_of(&root)) {
                    if let Ok(h) = git::read_head(&root, true) {
                        say(News::Same(root, h, t.elapsed()));
                    } else {
                        let s = git::read_state(&root, n, only.as_deref()).map(Box::new);
                        say(News::State(root, s, t.elapsed()));
                    }
                } else {
                    let s = git::read_state(&root, n, only.as_deref()).map(Box::new);
                    say(News::State(root, s, t.elapsed()));
                }
                for p in others {
                    if let Ok(h) = git::read_head(&p, false) {
                        say(News::Head(p, h));
                    }
                }
            });
        }
    }

    /// True: draw again.
    pub fn on_git(&mut self, ev: GitEvent) -> bool {
        let id = ev.pane;
        let Some(v) = self.gitv_mut(id) else { return false };
        let here = v.repo().map(|r| r.path.clone());
        match ev.news {
            News::Repos(list) => {
                let want = here.or(v.wanted.take());
                v.cur = want.and_then(|w| list.iter().position(|r| r.path == w)).unwrap_or(0);
                v.error = list.is_empty().then(|| "There is no git repo in this folder.".into());
                v.repos = list;
                // Every card says its branch at once.
                let others: Vec<PathBuf> = v.repos.iter().enumerate().filter(|r| r.0 != v.cur).map(|r| r.1.path.clone()).collect();
                v.looked_all = Some(Instant::now());
                self.git_job(id, move |say| {
                    for p in others {
                        if let Ok(h) = git::read_head(&p, false) {
                            say(News::Head(p, h));
                        }
                    }
                });
                self.git_read(id);
                true
            }
            News::Head(p, h) => {
                let new = v.heads.get(&p) != Some(&h);
                v.heads.insert(p, h);
                new
            }
            News::State(p, s, took) => {
                if here != Some(p) {
                    return false;
                }
                (v.reading, v.took) = (false, took);
                match s {
                    // Asked before you picked another branch.
                    Ok(s) if s.only.is_some() && s.only != v.only => self.git_read(id),
                    Ok(s) => {
                        // Without it here: that branch is gone.
                        v.only = s.only.clone();
                        v.set_state(*s);
                    }
                    Err(e) => v.error = Some(e),
                }
                true
            }
            News::Same(p, h, took) => {
                if here != Some(p) {
                    return false;
                }
                (v.reading, v.took) = (false, took);
                let Some(s) = v.state.clone() else { return false };
                if s.head == h {
                    return false;
                }
                v.set_state(State { head: h, ..s });
                true
            }
            News::Details(c, d) => {
                v.details.insert(c, d);
                true
            }
            News::Words(r) => {
                v.writing = false;
                match r {
                    Ok(t) => {
                        v.message.set(t.encode_utf16().collect());
                        v.typing = Typing::Message;
                    }
                    Err(e) => self.show_toast(format!("Claude could not write it: {e}")),
                }
                true
            }
            News::Done(p, what, r) => {
                v.doing = None;
                if here.as_ref() == Some(&p) {
                    if let (Do::Commit { .. }, Ok(_)) = (&what, &r) {
                        v.message.take();
                        v.off.clear();
                        v.open = None;
                    } else if let (Do::Commit { .. }, Err(e)) = (&what, &r) {
                        // The commit is made; only its push did not work.
                        if e.starts_with("Committed") {
                            v.message.take();
                        }
                    }
                }
                v.looked_all = None;
                self.git_read(id);
                match (what, r) {
                    (Do::Pull, Err(e)) if e == git::DIVERGED => {
                        let text = "You and the server both have new commits. Git can put them together with one more commit, a merge.\n\nIf both changed the same lines, you decide which ones stay.";
                        self.ask(Question::new(I_DOWN, "Put both sides together?", text, "Pull and merge"), Confirmed::Git(id, p, Box::new(Do::PullMerge)));
                    }
                    (_, Ok(t)) | (_, Err(t)) => self.show_toast(t),
                }
                true
            }
        }
    }

    /// Does something in the open repo. `hit`: the button that shows it is working.
    pub fn git_do(&mut self, id: u64, hit: Hit, what: Do) {
        let Some(v) = self.gitv_mut(id) else { return };
        let Some(root) = v.repo().map(|r| r.path.clone()) else { return };
        if v.doing.is_some() {
            return self.show_toast("One moment: git is still busy.".into());
        }
        v.doing = Some((hit, Instant::now()));
        self.git_job(id, move |say| {
            let r = git::run(&root, &what);
            say(News::Done(root, what, r));
        });
        self.invalidate();
    }

    /// The same for a repo by its folder, after a question.
    pub fn git_agreed(&mut self, id: u64, root: PathBuf, what: Do) {
        if self.gitv(id).and_then(|v| v.repo()).is_some_and(|r| r.path == root) {
            let hit = if what == Do::PullMerge { Hit::Pull } else { Hit::Commit };
            self.git_do(id, hit, what);
        }
    }

    fn git_ask_first(&mut self, id: u64, q: Question, what: Do) {
        let Some(root) = self.gitv(id).and_then(|v| v.repo()).map(|r| r.path.clone()) else { return };
        self.ask(q, Confirmed::Git(id, root, Box::new(what)));
    }

    // ---------------- clicks ----------------

    fn git_show_repo(&mut self, id: u64, i: usize) {
        let Some(v) = self.gitv_mut(id) else { return };
        if i == v.cur || i >= v.repos.len() || v.doing.is_some() {
            return;
        }
        v.cur = i;
        v.pages = 1;
        v.only = None;
        (v.state, v.open, v.name, v.error) = (None, None, None, None);
        (v.list, v.rows, v.edges) = (Vec::new(), Vec::new(), Vec::new());
        (v.searching, v.typing) = (false, Typing::Graph);
        v.query.clear();
        v.off.clear();
        v.details.clear();
        v.scroll = Default::default();
        self.git_read(id);
    }

    fn git_open_commit(&mut self, id: u64, i: usize) {
        let Some(v) = self.gitv_mut(id) else { return };
        let Some(c) = v.list.get(i).cloned() else { return };
        v.typing = Typing::Graph;
        if v.open.as_ref() == Some(&c.id) {
            v.open = None;
            return self.invalidate();
        }
        v.open = Some(c.id.clone());
        v.opened = Some(Instant::now());
        v.show = true;
        if c.id != LOOSE && !v.details.contains_key(&c.id) {
            if let Some(root) = v.repo().map(|r| r.path.clone()) {
                self.git_job(id, move |say| say(News::Details(c.id.clone(), git::read_details(&root, &c))));
            }
        }
        self.invalidate();
    }

    /// The commit that is open. (Not the row of loose files.)
    fn git_opened(&self, id: u64) -> Option<Commit> {
        let v = self.gitv(id)?;
        v.list.get(v.opened_row()?).filter(|c| c.id != LOOSE).cloned()
    }

    /// Shows what changed: in a commit, or since the last one.
    fn git_see(&mut self, id: u64, file: usize) {
        let Some(v) = self.gitv(id) else { return };
        let Some(root) = v.repo().map(|r| r.path.clone()) else { return };
        match self.git_opened(id) {
            Some(c) => {
                let Some(d) = self.gitv(id).and_then(|v| v.details.get(&c.id)).filter(|d| !d.files.is_empty()) else {
                    return self.show_toast("This commit changed no files.".into());
                };
                let files = d.files.iter().map(|(p, l)| Changed { path: p.clone(), status: "M ".into(), lines: *l }).collect();
                self.show_diff_of(root, files, file, Some((c.parents.first().cloned(), c.id.clone(), c.words.clone())));
            }
            None => self.git_see_loose(id, file),
        }
    }

    fn git_see_loose(&mut self, id: u64, file: usize) {
        let Some(v) = self.gitv(id) else { return };
        let Some(root) = v.repo().map(|r| r.path.clone()) else { return };
        let files: Vec<Changed> = v.files().iter().map(|f| Changed { path: f.path.clone(), status: f.status.clone(), lines: f.lines }).collect();
        if !files.is_empty() {
            self.show_diff_of(root, files, file, None);
        }
    }

    /// Puts words into a Claude chat of this project. Nothing is sent: you press Enter there.
    fn git_to_claude(&mut self, id: u64, text: String) {
        let Some(ti) = self.tab_of(id) else { return };
        let group = self.tabs[ti].group.clone();
        let chat = |p: &u64| self.panes.get(p).is_some_and(|p| p.live.is_some() && p.is_claude());
        let mut tabs = vec![ti];
        tabs.extend(self.tabs_in(&group));
        // The one beside the page first, then the one used last.
        let last = self.project(&group).map(|p| p.last);
        tabs.sort_by_key(|t| (*t != ti, Some(self.tabs[*t].id) != last));
        let Some(to) = tabs.iter().flat_map(|t| self.tabs[*t].root.leaves()).find(chat) else {
            return self.show_toast("Open a Claude chat in this project first.".into());
        };
        if let Some(t) = self.tab_of(to).filter(|t| *t != self.active) {
            self.activate(t);
        }
        self.focus_pane(to);
        if self.box_takes_keys() == Some(to) {
            self.box_insert(to, &text);
        } else {
            self.paste_text(to, text, false);
        }
        self.show_toast("It is in your message. Add your question and press Enter.".into());
    }

    fn git_commit(&mut self, id: u64, push: bool) {
        let Some(v) = self.gitv_mut(id) else { return };
        let (files, words) = (v.ticked(), v.message.string().trim().to_string());
        let half = v.state.as_ref().and_then(|s| s.halfway);
        let named = v.state.as_ref().is_some_and(|s| !s.me.0.is_empty() && !s.me.1.is_empty());
        if files.is_empty() && half.is_none() {
            return self.show_toast("Tick at least one file.".into());
        }
        let words = if words.is_empty() && half.is_some() { format!("Finish the {}", half.unwrap()) } else { words };
        if words.is_empty() {
            v.typing = Typing::Message;
            return self.show_toast("Say in a few words what changed. Or let Claude write it.".into());
        }
        if !named {
            return self.show_toast("Git does not know your name yet. Run: git config user.name \"Your name\" and git config user.email".into());
        }
        self.git_do(id, if push { Hit::CommitPush } else { Hit::Commit }, Do::Commit { files, words, push });
    }

    /// Claude writes the words of the commit, from the ticked changes. It gets no tools, and the
    /// chat is not kept.
    fn git_words(&mut self, id: u64) {
        let account = self.panes.get(&id).map(|p| p.account.clone()).unwrap_or_default();
        let cmd = self.cfg.claude_command.clone();
        let Some(v) = self.gitv_mut(id) else { return };
        let (files, Some(root)) = (v.ticked(), v.repo().map(|r| r.path.clone())) else { return };
        if v.writing {
            return;
        }
        if files.is_empty() {
            return self.show_toast("Tick at least one file.".into());
        }
        let last: Vec<String> = v.state.iter().flat_map(|s| s.commits.iter().take(6).map(|c| c.words.clone())).collect();
        v.writing = true;
        self.git_job(id, move |say| say(News::Words(ask_claude(&cmd, &account, &root, &files, &last))));
        self.invalidate();
    }

    fn git_press(&mut self, id: u64, hit: Hit) {
        let Some(v) = self.gitv_mut(id) else { return };
        if !matches!(hit, Hit::Message | Hit::Words | Hit::Commit | Hit::CommitPush | Hit::Search | Hit::NameOk) {
            v.typing = Typing::Graph;
        }
        match hit {
            Hit::Repo(i) => self.git_show_repo(id, i),
            Hit::MoreRepos => {
                let items = v.repos.iter().enumerate().map(|(i, r)| (Pick::Repo(i), r.name.clone())).collect();
                self.git_menu(id, items);
            }
            Hit::Branches => {
                let list = v.state.iter().flat_map(|s| s.branches.iter()).filter(|b| !b.here).take(200);
                let mut items: Vec<(Pick, String)> = list.map(|b| (Pick::Do(Do::Switch(b.clone())), if b.remote { format!("{}\tserver", b.name) } else { b.name.clone() })).collect();
                items.push((Pick::Name(None), "New branch…".into()));
                self.git_menu(id, items);
            }
            Hit::Which => {
                let Some(s) = &v.state else { return };
                let mut items = vec![(Pick::Only(None), format!("All branches{}", if v.only.is_none() { "\tshown" } else { "" }))];
                // The one you are on stands first in the list.
                items.extend(s.branches.iter().take(200).map(|b| {
                    let note = if v.only.as_ref() == Some(&b.name) { "\tshown" } else if b.remote { "\tserver" } else { "" };
                    (Pick::Only(Some(b.name.clone())), format!("Only {}{note}", b.name))
                }));
                self.git_menu(id, items);
            }
            Hit::Search => {
                v.searching = !v.searching;
                v.query.clear();
                v.typing = if v.searching { Typing::Search } else { Typing::Graph };
                v.scroll[0] = Glide::default();
                v.arrange();
            }
            Hit::Fetch => self.git_do(id, hit, Do::Fetch),
            Hit::Pull => self.git_do(id, hit, Do::Pull),
            Hit::Push => self.git_do(id, hit, Do::Push),
            Hit::Row(i) => self.git_open_commit(id, i),
            Hit::CommitFile(i) => self.git_see(id, i),
            Hit::See => self.git_see(id, 0),
            Hit::Ask => self.git_ask_about(id),
            Hit::Copy => {
                if let Some(c) = self.git_opened(id) {
                    win::set_clipboard_text(self.hwnd, &c.id);
                    self.show_toast(format!("Copied {}.", short(&c.id)));
                }
            }
            Hit::Revert => {
                if let Some(c) = self.git_opened(id) {
                    let text = format!("“{}”\n\nGit makes a new commit that undoes it. The old one stays in the history, so nothing is lost.", c.words);
                    self.git_ask_first(id, Question::new(I_BACK, "Take this commit back?", &text, "Take it back"), Do::Revert(c));
                }
            }
            Hit::CommitMore => {
                let Some(c) = self.git_opened(id) else { return };
                let mut items = vec![(Pick::Name(Some(c.id.clone())), "New branch from here…".into())];
                items.extend(c.refs.iter().filter_map(|r| match r {
                    Ref::Branch(b) => Some((Pick::Do(Do::Switch(Branch { name: b.clone(), ..Branch::default() })), format!("Switch to {b}"))),
                    _ => None,
                }));
                items.push((Pick::Copy(c.words.clone()), "Copy its words".into()));
                self.git_menu(id, items);
            }
            Hit::Tick(i) => {
                if let Some(p) = v.files().get(i).map(|f| f.path.clone()) {
                    if !v.off.remove(&p) {
                        v.off.insert(p);
                    }
                }
            }
            Hit::TickAll => {
                if v.off.is_empty() {
                    v.off = v.files().iter().map(|f| f.path.clone()).collect();
                } else {
                    v.off.clear();
                }
            }
            Hit::Changed(i) => self.git_see_loose(id, i),
            Hit::Undo(i) => {
                let Some(f) = v.files().get(i).cloned() else { return };
                let new = f.letter() == 'N';
                let text = if new { "It is new and not in any commit. It goes to the recycle bin." } else { "It goes back to the last commit. Your changes in it cannot be brought back." };
                let q = Question::stop(I_BACK, if new { format!("Remove {}?", f.name()) } else { format!("Undo the changes in {}?", f.name()) }, text, if new { "Remove" } else { "Undo changes" });
                self.git_ask_first(id, q, Do::Undo(f));
            }
            Hit::Aside => self.git_do(id, hit, Do::Stash),
            Hit::Message => v.typing = Typing::Message,
            Hit::Words => self.git_words(id),
            Hit::Commit => self.git_commit(id, false),
            Hit::CommitPush => self.git_commit(id, true),
            Hit::Branch(i) => {
                let Some(b) = v.state.as_ref().and_then(|s| s.branches.get(i)).cloned() else { return };
                if !b.here {
                    self.git_do(id, hit, Do::Switch(b));
                }
            }
            Hit::BranchMore(i) => self.git_branch_menu(id, i),
            Hit::NewBranch => self.git_name(id, None),
            Hit::Stash(i) => {
                let Some((s, _, _)) = v.state.as_ref().and_then(|s| s.stashes.get(i)).cloned() else { return };
                self.git_menu(id, vec![(Pick::Do(Do::Unstash(s.clone())), "Bring the changes back".into()), (Pick::Drop(s), "Delete…".into())]);
            }
            Hit::Solve => {
                let list: Vec<String> = v.files().iter().filter(|f| f.letter() == '!').map(|f| f.path.clone()).collect();
                let Some((half, r)) = v.state.as_ref().and_then(|s| s.halfway).zip(v.repo()) else { return };
                let text = format!("The {half} in {} has conflicts in: {}. Please solve them so that both changes work. Do not commit.\n", r.path.display(), list.join(", "));
                self.git_to_claude(id, text);
            }
            Hit::Stop => {
                let Some(half) = v.state.as_ref().and_then(|s| s.halfway) else { return };
                let text = "Everything goes back to how it was before. What you already solved is gone.";
                self.git_ask_first(id, Question::stop(I_CLOSE, format!("Stop the {half}?"), text, "Stop it"), Do::Stop(half));
            }
            Hit::NameOk => self.git_name_ok(id),
            Hit::NameCancel => v.name = None,
        }
        self.invalidate();
    }

    fn git_ask_about(&mut self, id: u64) {
        let (Some(c), Some(r)) = (self.git_opened(id), self.gitv(id).and_then(|v| v.repo()).map(|r| r.path.clone())) else { return };
        let text = format!("About commit {} (“{}”) in {}: ", short(&c.id), c.words, r.display());
        self.git_to_claude(id, text);
    }

    fn git_branch_menu(&mut self, id: u64, i: usize) {
        let Some(s) = self.gitv(id).and_then(|v| v.state.as_ref()) else { return };
        let Some(b) = s.branches.get(i).cloned() else { return };
        let mut items = Vec::new();
        if !b.here {
            items.push((Pick::Do(Do::Switch(b.clone())), "Switch to it".to_string()));
            items.push((Pick::Do(Do::Merge(b.name.clone())), format!("Merge it into {}", s.head.branch)));
        }
        items.push((Pick::Name(Some(b.name.clone())), "New branch from it…".into()));
        items.push((Pick::Copy(b.name.clone()), "Copy its name".into()));
        if !b.here && !b.remote {
            items.push((Pick::Delete(b.name.clone()), "Delete…".into()));
        }
        self.git_menu(id, items);
    }

    fn git_menu(&mut self, id: u64, items: Vec<(Pick, String)>) {
        // Under the button that opens it, or where the mouse is.
        let (mx, my) = self.ui.mouse;
        let button = self.gitv(id).and_then(|v| v.hits.iter().find(|h| matches!(h.1, Hit::Branches | Hit::Which | Hit::MoreRepos) && h.0.contains(mx, my)).map(|h| h.0));
        let (x, y) = button.map_or((mx, my), |b| (b.x, b.bottom() + self.s(4.0)));
        let (x, y) = self.to_screen(x, y);
        let lines = items.iter().enumerate().map(|(i, l)| (i as u32 + 1, l.1.clone())).collect();
        self.ui.git_picks = items.into_iter().map(|i| i.0).collect();
        self.pending.push(Deferred::Menu { items: lines, x, y, ctx: MenuCtx::Git(id) });
    }

    pub fn git_command(&mut self, id: u64, cmd: u32) {
        let Some(p) = self.ui.git_picks.get((cmd as usize).wrapping_sub(1)).cloned() else { return };
        match p {
            Pick::Repo(i) => self.git_show_repo(id, i),
            Pick::Do(d) => self.git_do(id, Hit::Branches, d),
            Pick::Only(b) => self.git_only(id, b),
            Pick::Name(at) => self.git_name(id, at),
            Pick::Copy(t) => win::set_clipboard_text(self.hwnd, &t),
            Pick::Drop(s) => self.git_ask_first(id, Question::stop(I_BOX, "Delete these changes?", "They were put aside and are in no commit. They cannot be brought back.", "Delete"), Do::DropStash(s)),
            Pick::Delete(b) => {
                let text = "Its commits stay if they are in another branch. If not, git refuses.";
                self.git_ask_first(id, Question::stop(I_BRANCH, format!("Delete the branch {b}?"), text, "Delete"), Do::DeleteBranch(b))
            }
        }
        self.invalidate();
    }

    /// The graph shows only this branch, or all.
    pub fn git_only(&mut self, id: u64, b: Option<String>) {
        let Some(v) = self.gitv_mut(id) else { return };
        (v.only, v.pages, v.open) = (b, 1, None);
        v.scroll[0] = Glide::default();
        self.git_read(id);
        self.invalidate();
    }

    fn git_name(&mut self, id: u64, at: Option<String>) {
        let Some(v) = self.gitv_mut(id) else { return };
        v.name = Some((String::new(), at));
        v.typing = Typing::Name;
        self.invalidate();
    }

    fn git_name_ok(&mut self, id: u64) {
        let Some(v) = self.gitv_mut(id) else { return };
        let Some((name, at)) = v.name.clone() else { return };
        // Spaces are the usual mistake.
        let name = name.trim().replace(' ', "-");
        if !git::good_name(&name) {
            return self.show_toast("A branch cannot have this name. Use letters, numbers, - and /.".into());
        }
        (v.name, v.typing) = (None, Typing::Graph);
        self.git_do(id, Hit::Branches, Do::NewBranch { name, at });
    }

    pub fn git_mouse_down(&mut self, id: u64, x: f32, y: f32, button: u8, count: u32, shift: bool) -> bool {
        let Some(v) = self.gitv(id) else { return false };
        let hit = v.hit(x, y);
        if button == 2 {
            return true; // its menu comes when the button goes up
        }
        if button != 0 {
            return true;
        }
        match hit {
            Some(Hit::Message) => {
                let pos = self.git_text_pos(id, x, y);
                let Some(v) = self.gitv_mut(id) else { return true };
                v.typing = Typing::Message;
                match count {
                    2 => {
                        let (a, e) = v.message.word_at(pos);
                        v.message.select(a, e);
                    }
                    3 => v.message.select_all(),
                    _ => {
                        v.message.move_to(pos, shift);
                        self.ui.drag = Drag::GitText(id);
                        unsafe { windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(self.hwnd) };
                    }
                }
                self.blink_reset();
                self.invalidate();
            }
            Some(h) => self.git_press(id, h),
            None => {
                if let Some(v) = self.gitv_mut(id) {
                    v.typing = Typing::Graph;
                }
                self.invalidate();
            }
        }
        true
    }

    /// The right button: the menu of a branch or a commit. False: the pane's own menu.
    pub fn git_right_click(&mut self, id: u64, x: f32, y: f32) -> bool {
        let Some(v) = self.gitv(id) else { return false };
        match v.hit(x, y) {
            Some(Hit::Branch(i) | Hit::BranchMore(i)) => self.git_branch_menu(id, i),
            Some(Hit::Row(i)) if v.list.get(i).is_some_and(|c| c.id != LOOSE) => {
                if v.opened_row() != Some(i) {
                    self.git_open_commit(id, i);
                }
                self.git_press(id, Hit::CommitMore);
            }
            _ => return false,
        }
        true
    }

    pub fn git_text_drag(&mut self, id: u64, x: f32, y: f32) {
        let pos = self.git_text_pos(id, x, y);
        if let Some(v) = self.gitv_mut(id) {
            v.message.move_to(pos, true);
        }
        self.invalidate();
    }

    fn git_text_pos(&self, id: u64, x: f32, y: f32) -> usize {
        let Some(v) = self.gitv(id) else { return 0 };
        let Some(l) = self.gfx.wrapped_ui(&v.message.text, v.text.w) else { return 0 };
        crate::composebox::hit(&l, &v.message.text, x - v.text.x, (y - v.text.y + v.text_scroll).max(0.0))
    }

    pub fn git_wheel(&mut self, id: u64, x: f32, y: f32, delta: i16) -> bool {
        let step = self.s(90.0) * delta as f32 / 120.0;
        let Some(v) = self.gitv_mut(id) else { return false };
        // The part under the mouse, if it can scroll; else the graph.
        let i = [Zone::Files, Zone::Branches].into_iter().map(|z| z as usize).find(|i| v.zones[*i].0.contains(x, y) && v.zones[*i].1 > 0.0).unwrap_or(0);
        let max = v.zones[i].1;
        let to = v.scroll[i].to - step;
        v.scroll[i].go(to, max);
        // Near the end: older commits.
        if i == 0 && to > max - 800.0 && v.state.as_ref().is_some_and(|s| s.more) && !v.reading && !v.searching {
            v.pages += 1;
            self.git_read(id);
        }
        self.invalidate();
        true
    }

    pub fn git_hover_key(&self, x: f32, y: f32) -> Option<u64> {
        let (id, _) = self.pane_at(x, y)?;
        Some(self.gitv(id)?.hit(x, y).map_or(0, Hit::key))
    }

    pub fn git_cursor(&self, x: f32, y: f32) -> Option<u16> {
        let (id, _) = self.pane_at(x, y)?;
        Some(match self.gitv(id)?.hit(x, y) {
            Some(Hit::Message) => 1,
            Some(_) => 2,
            None => 0,
        })
    }

    // ---------------- keys ----------------

    /// True: used.
    pub fn git_key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> bool {
        let Some(id) = self.focused_id().filter(|id| self.is_git(*id)) else { return false };
        // AltGr types letters. Ctrl+Shift and Alt are Grace's own shortcuts.
        if alt || (ctrl && shift) {
            return false;
        }
        let hwnd = self.hwnd;
        let Some(v) = self.gitv_mut(id) else { return false };
        match (v.typing, vk) {
            (_, 0x74) => self.git_start(id), // F5
            (_, 0x46) if ctrl => {
                if !v.searching {
                    self.git_press(id, Hit::Search);
                } else {
                    v.typing = Typing::Search;
                }
            }
            (Typing::Message, VK_RETURN) if ctrl => self.git_commit(id, false),
            (Typing::Message, _) => {
                let m = &mut v.message;
                match vk {
                    VK_RETURN => m.insert("\n"),
                    VK_ESCAPE => v.typing = Typing::Graph,
                    VK_BACK => m.backspace(ctrl),
                    VK_DELETE => m.delete(ctrl),
                    VK_LEFT => m.left(ctrl, shift),
                    VK_RIGHT => m.right(ctrl, shift),
                    VK_HOME | VK_END | VK_UP | VK_DOWN => return self.git_message_move(id, vk, ctrl, shift),
                    0x41 if ctrl => m.select_all(),
                    0x43 if ctrl => {
                        if let Some(t) = m.selected_text() {
                            win::set_clipboard_text(hwnd, &t);
                        }
                    }
                    0x58 if ctrl => {
                        if let Some(t) = m.cut() {
                            win::set_clipboard_text(hwnd, &t);
                        }
                    }
                    0x56 if ctrl => {
                        if let Some(t) = win::clipboard_text(hwnd) {
                            m.insert(&t.replace("\r\n", "\n"));
                        }
                    }
                    0x5A if ctrl => m.undo(),
                    0x59 if ctrl => m.redo(),
                    _ => return false,
                }
            }
            (Typing::Search | Typing::Name, _) => {
                let name = v.typing == Typing::Name;
                let mut add = None;
                match vk {
                    VK_ESCAPE if name => (v.name, v.typing) = (None, Typing::Graph),
                    VK_ESCAPE => {
                        self.git_press(id, Hit::Search);
                        return true;
                    }
                    VK_RETURN if name => {
                        self.git_name_ok(id);
                        return true;
                    }
                    VK_RETURN | VK_DOWN => {
                        v.typing = Typing::Graph;
                        if !v.list.is_empty() {
                            self.git_open_commit(id, 0);
                        }
                        return true;
                    }
                    VK_BACK => add = Some(None),
                    0x56 if ctrl => add = win::clipboard_text(hwnd).map(|t| Some(t.lines().next().unwrap_or("").to_string())),
                    _ => return false,
                }
                if let Some(a) = add {
                    git_type(v, a.as_deref(), ctrl);
                }
            }
            (Typing::Graph, _) => {
                let n = v.list.len();
                let at = v.opened_row();
                let to = match vk {
                    VK_DOWN => Some(at.map_or(0, |a| a + 1)),
                    VK_UP => Some(at.map_or(0, |a| a.saturating_sub(1))),
                    VK_HOME => Some(0),
                    VK_END => Some(n.saturating_sub(1)),
                    VK_NEXT | VK_PRIOR => {
                        let page = v.zones[0].0.h * 0.8;
                        let to = v.scroll[0].to + if vk == VK_NEXT { page } else { -page };
                        let max = v.zones[0].1;
                        v.scroll[0].go(to, max);
                        None
                    }
                    VK_ESCAPE if v.open.is_some() => {
                        v.open = None;
                        None
                    }
                    VK_ESCAPE if v.searching => {
                        self.git_press(id, Hit::Search);
                        return true;
                    }
                    VK_RETURN if v.open.is_some() => {
                        self.git_see(id, 0);
                        return true;
                    }
                    0x43 if ctrl => {
                        self.git_press(id, Hit::Copy);
                        return true;
                    }
                    _ => return false,
                };
                if let Some(t) = to.filter(|t| *t < n && Some(*t) != at) {
                    self.git_open_commit(id, t);
                }
            }
        }
        self.blink_reset();
        self.invalidate();
        true
    }

    /// Up, Down, Home and End go by the lines you see.
    fn git_message_move(&mut self, id: u64, vk: u16, ctrl: bool, shift: bool) -> bool {
        let Some(v) = self.gitv(id) else { return true };
        let text = v.message.text.clone();
        let Some(l) = self.gfx.wrapped_ui(&text, v.text.w) else { return true };
        let lines = crate::composebox::lines_of(&l);
        let (x, y) = crate::composebox::caret_xy(&l, &lines, &text, v.message.caret);
        let h = crate::composebox::text_height(&l) / lines.len().max(1) as f32;
        let to = match vk {
            VK_HOME if ctrl => 0,
            VK_END if ctrl => text.len(),
            VK_HOME => crate::composebox::hit(&l, &text, 0.0, y + h / 2.0),
            VK_END => crate::composebox::hit(&l, &text, 1.0e6, y + h / 2.0),
            VK_UP if y < h / 2.0 => 0,
            VK_UP => crate::composebox::hit(&l, &text, x, y - h / 2.0),
            _ if y + h * 1.5 > lines.len() as f32 * h + 1.0 => text.len(),
            _ => crate::composebox::hit(&l, &text, x, y + h * 1.5),
        };
        if let Some(v) = self.gitv_mut(id) {
            v.message.move_to(to, shift);
        }
        self.blink_reset();
        self.invalidate();
        true
    }

    /// Typed letters. True: the page has the keyboard.
    pub fn git_char(&mut self, s: &str) -> bool {
        let Some(id) = self.focused_id().filter(|id| self.is_git(*id)) else { return false };
        let Some(v) = self.gitv_mut(id) else { return true };
        if s.chars().any(|c| c.is_control()) {
            return true;
        }
        match v.typing {
            Typing::Message => v.message.insert(s),
            Typing::Search | Typing::Name => git_type(v, Some(s), false),
            Typing::Graph if s == "/" => self.git_press(id, Hit::Search),
            Typing::Graph => {}
        }
        self.blink_reset();
        self.invalidate();
        true
    }

    /// For the tests, and for scripts.
    pub fn git_state(&self) -> Value {
        let Some(id) = self.ui.panes.iter().map(|p| p.0).find(|id| self.is_git(*id)) else { return json!({"ok": true, "open": false}) };
        let v = self.gitv(id).unwrap();
        let r = |r: &Rect| json!([r.x, r.y, r.w, r.h]);
        json!({
            "ok": true, "open": true, "pane": id, "tab": self.tab_of(id).map(|t| t + 1), "alone": self.ui.panes.len() == 1, "rect": self.ui.panes.iter().find(|p| p.0 == id).map(|p| r(&p.1)),
            "repos": v.repos.iter().map(|x| json!({"name": x.name, "kind": format!("{:?}", x.kind), "head": v.heads.get(&x.path).map(|h| json!([h.branch, h.files.len(), h.ahead, h.behind]))})).collect::<Vec<_>>(),
            "repo": v.repo().map(|x| x.name.clone()), "branch": v.state.as_ref().map(|s| s.head.branch.clone()), "error": v.error,
            "me": v.state.as_ref().map(|s| s.me.0.clone()), "halfway": v.state.as_ref().and_then(|s| s.halfway), "only": v.only,
            "files": v.files().iter().map(|f| json!([f.letter().to_string(), f.path, !v.off.contains(&f.path)])).collect::<Vec<_>>(),
            "commits": v.list.iter().zip(&v.rows).take(60).map(|(c, w)| json!([c.words, w.lane, w.color, w.mine, c.refs.iter().map(ref_name).collect::<Vec<_>>()])).collect::<Vec<_>>(),
            "branches": v.state.iter().flat_map(|s| s.branches.iter()).map(|b| json!([b.name, b.here, b.remote])).collect::<Vec<_>>(),
            "stashes": v.state.as_ref().map_or(0, |s| s.stashes.len()), "open_commit": v.open, "details": v.open.as_ref().and_then(|o| v.details.get(o)).map(|d| d.files.len()),
            "message": v.message.string(), "typing": format!("{:?}", v.typing), "query": v.query, "naming": v.name.as_ref().map(|n| n.0.clone()), "busy": v.doing.is_some() || v.reading, "writing": v.writing,
            "scroll": v.scroll[0].to, "max": v.zones[0].1, "hits": v.hits.iter().map(|(b, h)| json!([format!("{h:?}"), r(b)])).collect::<Vec<_>>(),
            "place": self.ui.git_place.iter().map(r).collect::<Vec<_>>(), "drop": self.ui.drop.map(|d| format!("{:?}", d.1)),
        })
    }
}

fn git_type(v: &mut GitView, add: Option<&str>, all: bool) {
    let t = match (v.typing, &mut v.name) {
        (Typing::Name, Some(n)) => &mut n.0,
        _ => &mut v.query,
    };
    match add {
        Some(s) => t.push_str(s),
        None if all => t.clear(),
        None => drop(t.pop()),
    }
    if v.typing == Typing::Search {
        v.scroll[0] = Glide::default();
        v.open = None;
        v.arrange();
    }
}

pub fn short(id: &str) -> &str {
    id.get(..7).unwrap_or(id)
}

fn ask_claude(cmd: &str, account: &str, root: &Path, files: &[File], last: &[String]) -> Result<String, String> {
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    // Only the program: your own options are for chats.
    let t = cmd.trim();
    let first = t.strip_prefix('"').map_or_else(|| t.split(' ').next(), |t| t.split('"').next()).unwrap_or("claude");
    let exe = win::find_program(first).ok_or("Claude Code was not found")?;
    let prompt = format!(
        "Write a git commit message for the changes on standard input. First line: what changed, under 70 letters, in plain words, no full stop. Then, only if it helps, an empty line and one to three short lines why. Answer with the message only. Earlier ones in this repo, for the style:\n{}",
        last.iter().map(|l| format!("- {l}\n")).collect::<String>()
    );
    let mut c = std::process::Command::new(exe);
    c.args(["-p", "--no-session-persistence", "--strict-mcp-config", "--model", "haiku", "--tools", "", "--", &prompt]);
    c.current_dir(root).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).creation_flags(0x0800_0000);
    let mut env = HashMap::new();
    crate::accounts::add_env(&mut env, account, false);
    let mut child = c.envs(env).spawn().map_err(|e| e.to_string())?;
    if let Some(mut p) = child.stdin.take() {
        let _ = p.write_all(git::diff_for_words(root, files).as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let text = clean_words(&String::from_utf8_lossy(&out.stdout));
    if !out.status.success() || text.is_empty() {
        let e = String::from_utf8_lossy(&out.stderr).lines().chain(text.lines()).find(|l| !l.trim().is_empty()).unwrap_or("no answer").chars().take(160).collect();
        return Err(e);
    }
    Ok(text)
}

/// Without the ``` around it, that Claude adds sometimes.
fn clean_words(t: &str) -> String {
    let t = t.replace("\r\n", "\n");
    let t = t.trim();
    let t = t.strip_prefix("```").map_or(t, |r| r.split_once('\n').map_or(r, |x| x.1).trim_end_matches('`'));
    t.trim().chars().filter(|c| *c == '\n' || !c.is_control()).take(4000).collect()
}

// ---------------- drawing ----------------

/// The places on the page for a pane of this size. All in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Plan {
    repos: Rect,
    /// Tall cards, or only one line for each repo.
    cards: bool,
    tools: Rect,
    graph: Rect,
    commit: Rect,
    /// No height: no room for it. The button over the graph has the branches, too.
    branches: Rect,
    /// Two short lines for each commit instead of one long one.
    narrow: bool,
}

/// `need`: how high the commit box wants to be.
fn plan(r: Rect, s: f32, repos: usize, need: f32) -> Plan {
    let px = |n: f32| (n * s).round();
    let (m, gap) = (px(14.0), px(12.0));
    let two = r.w >= 780.0 * s;
    let low = r.h < 460.0 * s;
    let inner = Rect::new(r.x + m, r.y + px(12.0), r.w - 2.0 * m, r.h - px(24.0));
    let cards = two && !low;
    let rh = if repos < 2 { 0.0 } else if cards { px(64.0) } else { px(34.0) };
    let top = inner.y + if rh > 0.0 { rh + gap } else { 0.0 };
    let bottom = inner.bottom();
    let tools = |w: f32| Rect::new(inner.x, top, w, px(34.0));
    if two {
        let side = (inner.w * 0.33).clamp(300.0 * s, 388.0 * s).round();
        let left = inner.w - side - gap;
        let t = tools(left);
        let graph = Rect::new(inner.x, t.bottom() + px(6.0), left, (bottom - t.bottom() - px(6.0)).max(0.0));
        let right = Rect::new(inner.right() - side, top, side, (bottom - top).max(0.0));
        // The branches get what is left, when that is enough for a few.
        let least = 150.0 * s;
        let h = if right.h - need - gap >= least { need } else if right.h >= need.min(300.0 * s) + gap + least { right.h - gap - least } else { right.h };
        let commit = Rect::new(right.x, right.y, side, h.min(right.h).round());
        let rest = right.bottom() - commit.bottom() - gap;
        let branches = Rect::new(right.x, commit.bottom() + gap, side, if rest >= least - 1.0 { rest } else { 0.0 });
        return Plan { repos: Rect::new(inner.x, inner.y, inner.w, rh), cards, tools: t, graph, commit, branches, narrow: false };
    }
    let t = tools(inner.w);
    // One column: the box first, and at least half of the page for the graph.
    let room = bottom - t.bottom() - gap;
    let h = need.min(room * 0.5).max(px(48.0)).round();
    let commit = Rect::new(inner.x, t.bottom() + gap, inner.w, h);
    let graph = Rect::new(inner.x, commit.bottom() + px(6.0), inner.w, (bottom - commit.bottom() - px(6.0)).max(0.0));
    Plan { repos: Rect::new(inner.x, inner.y, inner.w, rh), cards, tools: t, graph, commit, branches: Rect::default(), narrow: true }
}

/// Plain dark glass.
fn glass(g: &Gfx, r: Rect, radius: f32, white: f32, top: f32) {
    g.round(r, radius, WHITE, white);
    g.lit_edge(r, radius, top, top * 0.38, 1.0, 1.0);
}

/// Draws the parts and notes where they are.
struct Pen<'a> {
    g: &'a Gfx,
    fade: &'a crate::fade::HoverFade,
    hits: Vec<(Rect, Hit)>,
    doing: Option<(Hit, f32)>,
}

impl Pen<'_> {
    fn lit(&self, h: Hit) -> f32 {
        self.fade.amount(h.key())
    }

    /// A small round while git works, in place of an icon.
    fn wheel(&self, r: Rect, turn: f32) {
        self.g.comet(r.cx(), r.cy(), 6.0 * self.g.scale, 1.6 * self.g.scale, turn, TEXT_DIM, HEAD_TEXT);
    }

    /// Only an icon; it gets a plate when the mouse is on it.
    fn icon(&mut self, h: Hit, glyph: &str, r: Rect, c: Rgb) {
        let f = self.lit(h);
        self.g.round(r, 9.0 * self.g.scale, WHITE, 0.08 * f);
        match self.doing.filter(|d| d.0 == h) {
            Some((_, t)) => self.wheel(r, t),
            None => self.g.text(glyph, &self.g.icons, r, c.mix(HEAD_TEXT, f)),
        }
        self.hits.push((r, h));
    }

    /// How wide a button with these words is.
    fn wide(&self, glyph: &str, t: &str, n: u32) -> f32 {
        let g = self.g;
        let s = g.scale;
        let badge = if n > 0 { (g.measure(&n.to_string(), &g.ui_small) + 11.0 * s).max(18.0 * s) + 8.0 * s } else { 0.0 };
        (g.measure(t, &g.ui) + 26.0 * s + if glyph.is_empty() { 0.0 } else { 21.0 * s } + badge).round()
    }

    fn button(&mut self, h: Hit, glyph: &str, t: &str, n: u32, r: Rect) {
        let g = self.g;
        let s = g.scale;
        let f = self.lit(h);
        glass(g, r, 10.0 * s, 0.06 + 0.05 * f, 0.10);
        let mut x = r.x + 12.0 * s;
        if !glyph.is_empty() {
            let i = Rect::new(x, r.y, 14.0 * s, r.h);
            match self.doing.filter(|d| d.0 == h) {
                Some((_, turn)) => self.wheel(i, turn),
                None => g.text(glyph, &g.icons, i, SOFT.mix(HEAD_TEXT, f)),
            }
            x += 21.0 * s;
        }
        let w = g.measure(t, &g.ui);
        g.text(t, &g.ui, Rect::new(x, r.y, w + 2.0, r.h), TEXT.mix(HEAD_TEXT, 0.5 + 0.5 * f));
        if n > 0 {
            let t = n.to_string();
            let bw = (g.measure(&t, &g.ui_small) + 11.0 * s).max(18.0 * s);
            let b = Rect::new(x + w + 8.0 * s, r.cy() - 9.0 * s, bw, 18.0 * s);
            g.round(b, 9.0 * s, WHITE, 0.10);
            g.text(&t, &g.ui_small_center, b, HEAD_TEXT);
        }
        self.hits.push((r, h));
    }

    /// The one button that matters here: soft copper.
    fn main(&mut self, h: Hit, t: &str, r: Rect, on: bool) {
        let g = self.g;
        let s = g.scale;
        let f = if on { self.lit(h) } else { 0.0 };
        let a = if on { 1.0 } else { 0.45 };
        g.blend(r, 10.0 * s, (ACCENT, (0.27 + 0.08 * f) * a), (ACCENT, (0.16 + 0.08 * f) * a), 1.0);
        g.lit_edge(r, 10.0 * s, 0.18 * a, 0.05 * a, 1.0, 1.0);
        match self.doing.filter(|d| d.0 == h) {
            Some((_, turn)) => self.wheel(r, turn),
            None => g.text(t, &g.ui_center, r, HEAD_TEXT.mix(TEXT_DIM, if on { 0.0 } else { 0.6 })),
        }
        self.hits.push((r, h));
    }

    /// A name in a small round plate. Returns its width.
    fn pill(&self, t: &str, x: f32, cy: f32, room: f32, color: Option<Rgb>) -> f32 {
        let g = self.g;
        let s = g.scale;
        let w = (g.measure(t, &g.ui_small) + 18.0 * s).min(room).round();
        if w < 34.0 * s {
            return 0.0;
        }
        let r = Rect::new(x, (cy - 10.5 * s).round(), w, (21.0 * s).round());
        match color {
            Some(c) => {
                g.round(r, 10.5 * s, c, 0.28);
                g.blend_edge(r, 10.5 * s, (c, 0.6), (c, 0.35), 1.0, 1.0);
            }
            None => g.round(r, 10.5 * s, WHITE, 0.055),
        }
        g.text(t, &g.ui_small_center, Rect::new(r.x + 5.0 * s, r.y, r.w - 10.0 * s, r.h), if color.is_some() { HEAD_TEXT } else { SOFT });
        w
    }

    /// "+34 −6", from the right. Returns its left end.
    fn counts(&self, lines: Option<(u32, u32)>, right: f32, y: f32, h: f32) -> f32 {
        let g = self.g;
        let s = g.scale;
        let Some((a, d)) = lines else { return right };
        let dw = if d > 0 { g.measure(&format!("−{d}"), &g.ui_sub) } else { 0.0 };
        if d > 0 {
            g.text(&format!("−{d}"), &g.ui_sub, Rect::new(right - dw, y, dw + 2.0, h), MINUS);
        }
        let x = right - (dw + 8.0 * s).max(32.0 * s);
        let aw = g.measure(&format!("+{a}"), &g.ui_sub);
        if a > 0 {
            g.text(&format!("+{a}"), &g.ui_sub, Rect::new(x - aw, y, aw + 2.0, h), PLUS);
        }
        x - aw
    }

    /// A file's name, and its folder more quietly.
    fn file(&self, path: &str, r: Rect, c: Rgb) {
        let g = self.g;
        let s = g.scale;
        let p = path.trim_end_matches('/');
        let (dir, name) = p.rsplit_once('/').map_or(("", p), |(d, n)| (d, n));
        let w = g.measure(name, &g.ui).min(r.w);
        g.text(name, &g.ui, Rect::new(r.x, r.y, w + 2.0, r.h), c);
        if r.w - w > 40.0 * s {
            g.text(dir, &g.ui_sub, Rect::new(r.x + w + 8.0 * s, r.y + 0.5 * s, r.w - w - 8.0 * s, r.h), TEXT_DIM.mix(QUIET, 0.4));
        }
    }
}

impl App {
    pub fn paint_git(&mut self, id: u64, r: Rect, focused: bool) {
        let Some(mut v) = self.panes.get_mut(&id).and_then(|p| p.git.take()) else { return };
        let busy = self.draw_git(&mut v, r, focused);
        if let Some(p) = self.panes.get_mut(&id) {
            p.git = Some(v);
        }
        if busy {
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), crate::app::TIMER_ANIM, 15, None);
            }
        }
    }

    /// True: something still moves.
    fn draw_git(&mut self, v: &mut GitView, r: Rect, focused: bool) -> bool {
        let g = &self.gfx;
        let s = g.scale;
        let px = |n: f32| (n * s).round();
        let doing = v.doing.map(|(h, t)| (h, t.elapsed().as_secs_f32() * 1.1));
        let mut p = Pen { g, fade: &self.hover_fade, hits: Vec::new(), doing };
        let caret = focused && self.focused;
        let mut blink = false;

        if v.repos.is_empty() || (v.state.is_none() && v.error.is_some()) {
            let t = v.error.clone().unwrap_or("Reading…".into());
            g.text(&t, &g.ui_center, Rect::new(r.x, r.y + r.h * 0.42, r.w, 24.0 * s), QUIET);
            v.hits.clear();
            v.zones = Default::default();
            if v.repos.len() > 1 {
                let row = Rect::new(r.x + px(14.0), r.y + px(12.0), r.w - px(28.0), px(34.0));
                draw_repos(&mut p, v, row, false);
            }
            v.hits = p.hits;
            return false;
        }
        let Some(st) = v.state.clone() else {
            // The first look takes a moment.
            if v.repos.len() > 1 {
                let l = plan(r, s, v.repos.len(), 0.0);
                draw_repos(&mut p, v, l.repos, l.cards);
            }
            v.hits = p.hits;
            return false;
        };

        // How high the box for the commit wants to be.
        let n = st.head.files.len();
        let half = st.halfway;
        let row_h = px(31.0);
        let head_h = px(58.0);
        let need = if n == 0 && half.is_none() { head_h + px(6.0) } else { head_h + n.min(9) as f32 * row_h + if half.is_some() { px(44.0) } else { 0.0 } + px(92.0) + px(14.0) + px(38.0) + px(34.0) };
        let l = plan(r, s, v.repos.len(), need);
        if l.repos.h > 0.0 {
            draw_repos(&mut p, v, l.repos, l.cards);
        }

        // ---- the tools over the graph
        let t = l.tools;
        if let Some((name, at)) = &v.name {
            let ok = Rect::new(t.right() - px(104.0) - px(42.0), t.y, px(104.0), t.h);
            let f = Rect::new(t.x, t.y, ok.x - px(8.0) - t.x, t.h);
            g.round(f, 10.0 * s, Rgb::hex(0x0B0D10), 0.75);
            g.blend_edge(f, 10.0 * s, (ACCENT, 0.55), (ACCENT, 0.28), 1.0, 1.0);
            let from = at.as_deref().map_or(st.head.branch.clone(), |a| if a.len() == 40 { short(a).into() } else { a.into() });
            let hint = format!("Name of the new branch, from {from}");
            typed(g, name, &hint, Rect::new(f.x + px(13.0), f.y, f.w - px(24.0), f.h), caret);
            p.main(Hit::NameOk, "Make it", ok, !name.trim().is_empty());
            p.icon(Hit::NameCancel, I_CLOSE, Rect::new(t.right() - px(34.0), t.y, px(34.0), t.h), SOFT);
        } else {
            let right = t.right();
            let tight = t.w < 430.0 * s;
            let (pw, lw) = (p.wide(I_UP, "Push", st.head.ahead), p.wide(I_DOWN, "Pull", st.head.behind));
            let push = Rect::new(right - pw, t.y, pw, t.h);
            let pull = Rect::new(push.x - px(8.0) - lw, t.y, lw, t.h);
            p.button(Hit::Push, I_UP, "Push", st.head.ahead, push);
            p.button(Hit::Pull, I_DOWN, "Pull", st.head.behind, pull);
            let mut end = pull.x - px(6.0);
            if !tight {
                p.icon(Hit::Fetch, I_FETCH, Rect::new(end - px(34.0), t.y, px(34.0), t.h), SOFT);
                end -= px(42.0);
            }
            // The branch you are on, with the light of its line.
            let color = v.rows.iter().find(|r| r.mine).map_or(!matches!(st.head.branch.as_str(), "main" | "master") as usize, |r| r.color);
            let room = end - t.x - px(82.0);
            let bw = (g.measure(&st.head.branch, &g.ui_bold) + 52.0 * s).min(room).max(px(60.0)).round();
            let b = Rect::new(t.x, t.y, bw, t.h);
            glass(g, b, 10.0 * s, 0.06 + 0.05 * p.lit(Hit::Branches), 0.10);
            match doing.filter(|d| d.0 == Hit::Branches) {
                Some((_, turn)) => p.wheel(Rect::new(b.x + px(10.0), b.y, px(14.0), b.h), turn),
                None => {
                    g.disc(b.x + px(17.0), b.cy(), 7.5 * s, light(color), 0.22);
                    g.disc(b.x + px(17.0), b.cy(), 4.0 * s, light(color).mix(WHITE, 0.2), 1.0);
                }
            }
            g.text(&st.head.branch, &g.ui_bold, Rect::new(b.x + px(28.0), b.y, b.w - px(48.0), b.h), HEAD_TEXT);
            g.text(I_OPEN, &g.icons_small, Rect::new(b.right() - px(21.0), b.y, px(12.0), b.h), QUIET);
            p.hits.push((b, Hit::Branches));
            let mut sx = b.right() + px(8.0);
            // Which branches the graph shows. In a narrow page only its icon.
            if !v.searching {
                let words = v.only.as_ref().map_or("All branches".to_string(), |b| format!("Only {b}"));
                let free = end - sx - px(44.0);
                let on = v.only.is_some();
                if free >= px(118.0) {
                    let w = (g.measure(&words, &g.ui) + 58.0 * s).min(free).min(px(230.0)).round();
                    let r = Rect::new(sx, t.y, w, t.h);
                    let f = p.lit(Hit::Which);
                    if on {
                        glass(g, r, 10.0 * s, 0.06 + 0.05 * f, 0.10);
                    } else {
                        g.round(r, 10.0 * s, WHITE, 0.07 * f);
                    }
                    let ink = SOFT.mix(HEAD_TEXT, f.max(if on { 0.8 } else { 0.0 }));
                    g.text(I_BRANCH, &g.icons, Rect::new(r.x + px(10.0), r.y, px(14.0), r.h), ink);
                    g.text(&words, &g.ui, Rect::new(r.x + px(31.0), r.y, r.w - px(53.0), r.h), ink);
                    g.text(I_OPEN, &g.icons_small, Rect::new(r.right() - px(21.0), r.y, px(12.0), r.h), QUIET);
                    p.hits.push((r, Hit::Which));
                    sx = r.right() + px(6.0);
                } else if free >= px(30.0) {
                    p.icon(Hit::Which, I_BRANCH, Rect::new(sx, t.y, px(34.0), t.h), if on { WARM } else { SOFT });
                    sx += px(40.0);
                }
            }
            if v.searching {
                let f = Rect::new(sx, t.y, end - sx - px(2.0), t.h);
                g.round(f, 10.0 * s, Rgb::hex(0x0B0D10), 0.75);
                g.text(I_SEARCH, &g.icons, Rect::new(f.x + px(10.0), f.y, px(16.0), f.h), QUIET);
                typed(g, &v.query, "Words, a person or an id", Rect::new(f.x + px(33.0), f.y, f.w - px(62.0), f.h), caret && v.typing == Typing::Search);
                p.icon(Hit::Search, I_CLOSE, Rect::new(f.right() - px(30.0), f.y + px(3.0), px(28.0), px(28.0)), QUIET);
            } else {
                p.icon(Hit::Search, I_SEARCH, Rect::new(sx, t.y, px(34.0), t.h), SOFT);
            }
        }

        // ---- the graph
        draw_graph(&mut p, v, &l);

        // ---- the box to commit
        blink |= draw_commit(&mut p, v, &st, l.commit, caret, row_h, head_h);
        if l.branches.h > 0.0 {
            draw_branches(&mut p, v, &st, l.branches);
        } else {
            v.zones[Zone::Branches as usize] = Default::default();
        }
        v.hits = p.hits;
        if blink {
            self.blink_needed = true;
        }
        let grows = v.opened.is_some_and(|t| t.elapsed().as_secs_f32() * 1000.0 < GLIDE_MS) && v.open.is_some();
        v.scroll.iter().any(|g| g.moving()) || grows || v.doing.is_some() || v.writing
    }

    /// Words for the small buttons.
    pub fn paint_git_tip(&self) {
        let (x, y) = self.ui.mouse;
        if self.menu_open() || self.side_covered() || !matches!(self.ui.drag, Drag::None) {
            return;
        }
        let g = &self.gfx;
        let s = g.scale;
        let (b, t) = if let Some(i) = self.ui.git_place.iter().position(|r| r.contains(x, y)) {
            (self.ui.git_place[i], ["Git in its own tab", "Git beside the chat", "Git under the chat"][i])
        } else {
            let Some((id, _)) = self.pane_at(x, y) else { return };
            let Some(v) = self.gitv(id) else { return };
            let Some((b, h)) = v.hits.iter().rev().find(|h| h.0.contains(x, y)) else { return };
            if h.tip().is_empty() {
                return;
            }
            (*b, h.tip())
        };
        let (w, h) = ((g.measure(t, &g.ui) + 24.0 * s).round(), (30.0 * s).round());
        let (cw, ch) = self.client();
        let x = (b.cx() - w / 2.0).min(cw - w - 6.0 * s).max(6.0 * s).round();
        let y = if b.bottom() + h + 8.0 * s > ch { b.y - h - 6.0 * s } else { b.bottom() + 6.0 * s };
        let r = Rect::new(x, y.round(), w, h);
        g.float(r, 8.0 * s, CARD, BORDER);
        g.text(t, &g.ui_center, r, TEXT);
    }
}

/// One line that you type in, with its hint.
fn typed(g: &Gfx, t: &str, hint: &str, r: Rect, caret: bool) {
    let shown = if caret { format!("{t}\u{200A}▏") } else { t.to_string() };
    if t.is_empty() {
        g.text(if caret { "▏" } else { "" }, &g.ui, r, WARM);
        g.text(hint, &g.ui, Rect::new(r.x + 5.0 * g.scale, r.y, r.w - 5.0 * g.scale, r.h), TEXT_DIM);
        return;
    }
    // A long one shows its end.
    let w = g.measure(&shown, &g.ui);
    g.clip(r);
    g.text(&shown, &g.ui, Rect::new(r.x - (w - r.w).max(0.0), r.y, w.max(r.w) + 4.0, r.h), HEAD_TEXT);
    g.unclip();
}

fn draw_repos(p: &mut Pen, v: &GitView, r: Rect, cards: bool) {
    let g = p.g;
    let s = g.scale;
    let gap = (if cards { 12.0 } else { 7.0 } * s).round();
    let n = v.repos.len();
    // The open one is wider. Those that find no room are in a menu.
    let (least, big) = if cards { (176.0 * s, 1.5) } else { (0.0, 1.0) };
    let mut widths: Vec<f32> = Vec::new();
    let mut shown: Vec<usize> = Vec::new();
    let more_w = (58.0 * s).round();
    if cards {
        let fit = (((r.w + gap) / (least + gap)) - (big - 1.0)).floor().max(1.0) as usize;
        let k = if n <= fit { n } else { (((r.w - more_w) / (least + gap)) - (big - 1.0)).floor().max(1.0) as usize };
        let first = if v.cur < k { 0 } else { v.cur + 1 - k };
        shown.extend(first..(first + k).min(n));
        let all = r.w - gap * (shown.len() - 1) as f32 - if k < n { more_w + gap } else { 0.0 };
        let unit = (all / (shown.len() as f32 - 1.0 + big)).min(330.0 * s);
        widths.extend(shown.iter().map(|i| (if *i == v.cur { unit * big } else { unit }).round()));
    } else {
        let one = |i: usize| {
            let h = v.heads.get(&v.repos[i].path);
            (g.measure(&v.repos[i].name, &g.ui_bold) + g.measure(&marks(h), &g.ui_sub) + 32.0 * s).min(220.0 * s).round()
        };
        // The open one always shows.
        let mut x = one(v.cur) + gap;
        let mut keep = vec![v.cur];
        for i in (0..n).filter(|i| *i != v.cur) {
            let w = one(i) + gap;
            if x + w > r.w - more_w {
                break;
            }
            x += w;
            keep.push(i);
        }
        keep.sort();
        widths.extend(keep.iter().map(|i| one(*i)));
        shown = keep;
    }
    let mut x = r.x;
    for (i, w) in shown.iter().zip(&widths) {
        let (i, repo) = (*i, &v.repos[*i]);
        let on = i == v.cur;
        let b = Rect::new(x, r.y, *w, r.h);
        x += w + gap;
        let h = v.heads.get(&repo.path);
        let f = p.lit(Hit::Repo(i));
        let skin = &SKINS[i % (SKINS.len() - 1)];
        let rad = if cards { 15.0 } else { 10.0 } * s;
        g.round(b, rad, WHITE, if on { 0.045 } else { 0.022 + 0.035 * f });
        if on {
            g.glow(b, rad, (b.x + 32.0 * s, b.y + 22.0 * s), (if cards { 225.0 } else { 120.0 } * s, if cards { 120.0 } else { 60.0 } * s), skin.light, 0.30);
        }
        g.lit_edge(b, rad, if on { 0.22 } else { 0.09 + 0.05 * f }, if on { 0.08 } else { 0.04 }, 1.0, 1.0);
        p.hits.push((b, Hit::Repo(i)));
        let m = marks(h);
        let mw = g.measure(&m, &g.ui_sub);
        if !cards {
            g.text(&repo.name, &g.ui_bold, Rect::new(b.x + 12.0 * s, b.y, b.w - mw - 28.0 * s, b.h), if on { HEAD_TEXT } else { SOFT.mix(HEAD_TEXT, f) });
            g.text(&m, &g.ui_sub, Rect::new(b.right() - mw - 11.0 * s, b.y, mw + 2.0, b.h), if on { WARM } else { SOFT });
            continue;
        }
        let k = (if on { 36.0 } else { 28.0 } * s).round();
        let tile = Rect::new(b.x + 14.0 * s, (b.cy() - k / 2.0).round(), k, k);
        let name = repo.name.rsplit('/').next().unwrap_or(&repo.name);
        let letter = name.chars().find(|c| c.is_alphanumeric()).unwrap_or('?').to_uppercase().to_string();
        let (top, low) = skin.icon;
        let a = if on { 1.0 } else { 0.6 + 0.25 * f };
        g.blend(tile, k * 0.29, (top, a), (low, a), 1.0);
        g.lit_edge(tile, k * 0.29, 0.30 * a, 0.05, 1.0, 1.0);
        g.text(&letter, if on { &g.ui_center } else { &g.ui_small_center }, tile, WHITE.mix(TEXT_DIM, 1.0 - a));
        let tx = tile.right() + 12.0 * s;
        let sub = match (repo.kind, h) {
            (_, None) => String::new(),
            (Kind::Own, Some(h)) => h.branch.clone(),
            (Kind::Submodule, Some(h)) => format!("{} · submodule", h.branch),
            (Kind::Worktree, Some(h)) => format!("{} · worktree", h.branch),
        };
        let files = h.map_or(0, |h| h.files.len());
        let many = if on && files > 0 { format!("{files} file{} to commit", if files == 1 { "" } else { "s" }) } else { String::new() };
        let rw = g.measure(&many, &g.ui_sub).max(mw);
        let tw = b.right() - tx - 14.0 * s;
        g.text(name, if on { &g.ui_title } else { &g.ui_bold }, Rect::new(tx, b.y + 12.0 * s, tw - mw - 6.0 * s, 21.0 * s), HEAD_TEXT.mix(SOFT, if on { 0.0 } else { 0.35 * (1.0 - f) }));
        g.text(&sub, &g.ui_sub, Rect::new(tx, b.y + 33.0 * s, tw - if many.is_empty() { 0.0 } else { rw + 8.0 * s }, 17.0 * s), QUIET);
        let rx = b.right() - 14.0 * s;
        g.text(&m, &g.ui_sub, Rect::new(rx - mw, b.y + 14.0 * s, mw + 2.0, 17.0 * s), if on { HEAD_TEXT } else { SOFT });
        let w = g.measure(&many, &g.ui_sub);
        g.text(&many, &g.ui_sub, Rect::new(rx - w, b.y + 33.0 * s, w + 2.0, 17.0 * s), WARM);
    }
    if shown.len() < n {
        let b = Rect::new(x, r.y, more_w, r.h);
        let f = p.lit(Hit::MoreRepos);
        glass(g, b, if cards { 15.0 } else { 10.0 } * s, 0.022 + 0.035 * f, 0.09);
        g.text(&format!("+{}", n - shown.len()), &g.ui_center, b, SOFT.mix(HEAD_TEXT, f));
        p.hits.push((b, Hit::MoreRepos));
    }
}

/// "↑2 ↓1", and a dot when files changed.
fn marks(h: Option<&Head>) -> String {
    let Some(h) = h else { return String::new() };
    let mut out = Vec::new();
    if !h.files.is_empty() {
        out.push(h.files.len().to_string());
    }
    if h.ahead > 0 {
        out.push(format!("↑{}", h.ahead));
    }
    if h.behind > 0 {
        out.push(format!("↓{}", h.behind));
    }
    out.join(" ")
}

fn draw_graph(p: &mut Pen, v: &mut GitView, l: &Plan) {
    let g = p.g;
    let s = g.scale;
    let px = |n: f32| (n * s).round();
    let area = l.graph;
    let h = px(if l.narrow { 48.0 } else { 45.0 });
    // Many lines side by side stand closer together.
    let many = v.lanes.clamp(1, 12) as f32;
    let step = if l.narrow { (84.0 / many).clamp(11.0, 21.0) } else { (124.0 / many).clamp(13.0, 30.0) } * s;
    let ball = (step * 0.5 - 1.0 * s).clamp(4.0 * s, if l.narrow { 9.0 } else { 11.0 } * s);
    let x0 = area.x + px(if l.narrow { 20.0 } else { 32.0 });
    let lane = |n: usize| x0 + n.min(12) as f32 * step;
    let tx = lane(v.lanes.min(12) - 1) + ball + px(22.0);

    // The open commit is higher: its files and buttons.
    let open = v.opened_row();
    let loose = open.is_some_and(|i| v.list[i].id == LOOSE);
    let details = open.filter(|_| !loose).and_then(|i| v.details.get(&v.list[i].id)).cloned();
    let body: Vec<String> = details.as_ref().map_or(Vec::new(), |d| {
        let w = area.right() - tx - px(18.0);
        d.body.lines().filter(|l| !l.trim().is_empty() && !l.contains("-by: ")).flat_map(|l| crate::chrome::wrap(l, w, |t| g.measure(t, &g.ui_sub))).take(4).collect()
    });
    let files = details.as_ref().map_or(0, |d| d.files.len());
    let listed = if files > FILES { FILES - 1 } else { files };
    let extra = if open.is_none() || loose {
        0.0
    } else {
        let list = listed as f32 * px(28.0) + if files > FILES { px(28.0) } else { 0.0 };
        (body.len() as f32 * px(17.0) + if body.is_empty() { 0.0 } else { px(6.0) } + list + px(54.0)) * v.opened.map_or(1.0, |t| ease(t, GLIDE_MS))
    };
    let top_of = |i: usize| i as f32 * h + if open.is_some_and(|o| i > o) { extra + px(8.0) } else { 0.0 };
    let n = v.list.len();
    let all = top_of(n) + px(10.0);
    let max = (all - area.h).max(0.0);
    let z = Zone::Graph as usize;
    if std::mem::take(&mut v.show) {
        if let Some(o) = open {
            let (a, e) = (top_of(o), top_of(o) + h + px(230.0).min(area.h - h));
            let at = v.scroll[z].to;
            if a < at {
                v.scroll[z].go(a - px(4.0), f32::MAX);
            } else if e > at + area.h {
                v.scroll[z].go((e - area.h).min(a), f32::MAX);
            }
        }
    }
    if v.scroll[z].to > max && !v.opened.is_some_and(|t| ease(t, GLIDE_MS) < 1.0) {
        v.scroll[z].go(max, max);
    }
    v.zones[z] = (area, max);
    let y0 = area.y - v.scroll[z].at();
    let mid = |i: usize| y0 + top_of(i) + h / 2.0;
    let node = mid;
    let seen = |i: usize| y0 + top_of(i + 1) > area.y - h && y0 + top_of(i) < area.bottom() + h;
    if n == 0 {
        let t = if v.searching { "No commit has these words." } else { "No commit yet. Write the first one." };
        g.text(t, &g.ui_center, Rect::new(area.x, area.y + area.h * 0.3, area.w, 24.0 * s), QUIET);
        return;
    }
    g.clip(area);

    // The open commit's card, under the lines. The light comes from its place on the line.
    if let Some(o) = open.filter(|_| !loose) {
        let c = light(v.rows[o].color);
        let b = Rect::new(area.x, y0 + top_of(o), area.w, h + extra);
        g.shadow(b, 15.0 * s, 8.0 * s, 24.0 * s, 0.30);
        g.round(b, 15.0 * s, BG, 1.0);
        g.round(b, 15.0 * s, WHITE, 0.05);
        g.glow(b, 15.0 * s, (lane(v.rows[o].lane), node(o)), (430.0 * s, 190.0 * s), c, 0.34);
        g.lit_edge(b, 15.0 * s, 0.26, 0.085, 1.0, 1.0);
    }

    // The lines: from each commit to the one before it. Quiet ones first, yours on top.
    let line = |i: usize, end: Option<usize>, ln: usize| -> Vec<(f32, f32)> {
        let (xa, xl) = (lane(v.rows[i].lane), lane(ln));
        let ya = node(i);
        let bend = (h * 0.62).min(30.0 * s);
        let mut pts = vec![(xa, ya)];
        if xa != xl {
            curve(&mut pts, (xa, ya), (xl, ya + bend), true);
        }
        let (yb, xb) = end.map_or((y0 + top_of(n) + h, xl), |j| (node(j), lane(v.rows[j].lane)));
        if xb != xl {
            pts.push((xl, yb - bend));
            curve(&mut pts, (xl, yb - bend), (xb, yb), false);
        } else {
            pts.push((xl, yb));
        }
        // Far outside of the picture nothing is needed.
        let (lo, hi) = (area.y - 80.0 * s, area.bottom() + 80.0 * s);
        pts.iter().map(|q| (q.0, q.1.clamp(lo, hi))).collect()
    };
    let near = |i: usize, e: Option<usize>| y0 + top_of(i) < area.bottom() && e.is_none_or(|j| y0 + top_of(j + 1) > area.y);
    for (i, e, ln, c, mine) in v.edges.iter().copied().filter(|q| near(q.0, q.1)) {
        if !mine {
            g.stroke(&line(i, e, ln), 1.5 * s, light(c), 0.42);
        }
    }
    // Yours is one long line, so that its glow has no seams.
    let mut chains: Vec<(Vec<(f32, f32)>, usize)> = Vec::new();
    let mut at: Option<usize> = None;
    for (i, e, ln, c, _) in v.edges.iter().copied().filter(|q| q.4) {
        let pts = line(i, e, ln);
        if v.list[i].id == LOOSE {
            dashes(g, &pts, light(c).mix(WHITE, 0.5), 0.6);
            continue;
        }
        match chains.last_mut().filter(|_| at == Some(i)) {
            Some(last) => last.0.extend(pts.into_iter().skip(1)),
            None => chains.push((pts, c)),
        }
        at = e;
    }
    for (pts, c) in &chains {
        for (w, a) in [(38.0, 0.022), (27.0, 0.034), (17.0, 0.056), (9.0, 0.10)] {
            g.stroke(pts, w * s, light(*c), a);
        }
        g.stroke(pts, 1.7 * s, light(*c).mix(WHITE, 0.55), 0.88);
    }

    // The commits.
    let time = now();
    for i in (0..n).filter(|i| seen(*i)) {
        let (c, r) = (&v.list[i], &v.rows[i]);
        let (cx, cy) = (lane(r.lane), node(i));
        let on = open == Some(i);
        let row = Rect::new(area.x, y0 + top_of(i), area.w, h);
        let f = p.lit(Hit::Row(i));
        if !on || loose {
            g.round(row.inset(2.0 * s), 11.0 * s, WHITE, if on { 0.05 } else { 0.035 * f });
        }
        // Not over the edge of the list: its tools are there.
        let part = Rect::new(row.x, row.y.max(area.y), row.w, row.bottom().min(area.bottom()) - row.y.max(area.y));
        p.hits.push((part, Hit::Row(i)));
        let col = light(r.color);
        if c.id == LOOSE {
            g.disc(cx, cy, 6.5 * s, BG, 1.0);
            for k in 0..8 {
                g.arc(cx, cy, 6.0 * s, 1.5 * s, 0.07, col.mix(WHITE, 0.5), 0.0);
                let a = k as f32 * std::f32::consts::TAU / 8.0;
                g.disc(cx + a.cos() * 6.0 * s, cy + a.sin() * 6.0 * s, 1.0 * s, col.mix(WHITE, 0.5), 0.9);
            }
        } else {
            let k = if on { ball + (2.0 * s).min(step * 0.1) } else { ball };
            let b = Rect::new(cx - k, cy - k, 2.0 * k, 2.0 * k);
            let who = c.who.chars().next().unwrap_or('?').to_uppercase().to_string();
            if r.mine {
                for (e, a) in if on { &[(18.0, 0.07), (12.0, 0.10), (6.0, 0.15)][..] } else { &[(5.0, 0.09)][..] } {
                    g.disc(cx, cy, k + e * s, col, *a);
                }
                let skin = &SKINS[LINES[r.color % LINES.len()]];
                g.blend(b, k, (skin.icon.0, 1.0), (skin.icon.1, 1.0), 1.0);
                g.lit_edge(b, k, 0.5, 0.08, 1.0, 1.0);
            } else {
                g.disc(cx, cy, k, Rgb::hex(0x1D2027), 1.0);
                g.ring(cx, cy, k - 0.6 * s, 1.3 * s, col, 0.7);
            }
            if k >= 8.0 * s {
                g.text(&who, &g.ui_small_center, b, if r.mine { WHITE } else { TEXT });
            }
        }
        // Its words, names and age.
        let right = area.right() - px(18.0);
        let when = if c.id == LOOSE { "now".to_string() } else { age(c.at, time) };
        let ww = g.measure(&when, &g.ui_sub);
        let line_y = if l.narrow { row.y + 5.0 * s } else { row.y };
        let line_h = if l.narrow { 20.0 * s } else { row.h };
        let mut x = tx;
        let mut room = right - x - if l.narrow { 0.0 } else { ww + 14.0 * s };
        let fmt = if on && !loose { &g.ui_bold } else { &g.ui };
        let ink = if c.id == LOOSE { QUIET.mix(HEAD_TEXT, 0.5 * f) } else if on { HEAD_TEXT } else { TEXT.mix(HEAD_TEXT, 0.35 + 0.65 * f) };
        let names: Vec<(&str, Option<Rgb>)> = if c.id == LOOSE {
            Vec::new()
        } else {
            // "origin/main" beside "main" says nothing new.
            let own: Vec<&str> = c.refs.iter().filter(|r| matches!(r, Ref::Here(_) | Ref::Branch(_))).map(ref_name).collect();
            c.refs.iter().filter(|r| !matches!(r, Ref::Remote(n) if n.split_once('/').is_some_and(|x| own.contains(&x.1)))).take(4).map(|r| (ref_name(r), matches!(r, Ref::Here(_)).then_some(col))).collect()
        };
        let need: f32 = names.iter().map(|n| (g.measure(n.0, &g.ui_small) + 26.0 * s).min(170.0 * s)).sum();
        let tw = g.measure(&c.words, fmt).min((room - need).max(room * 0.45));
        g.text(&c.words, fmt, Rect::new(x, line_y, tw + 2.0, line_h), ink);
        x += tw + 10.0 * s;
        room -= tw + 10.0 * s;
        for (t, c) in names {
            let w = p.pill(t, x, line_y + line_h / 2.0, room.min(162.0 * s), c);
            x += w + 8.0 * s;
            room -= w + 8.0 * s;
        }
        if l.narrow {
            let t = if c.id == LOOSE { "now".to_string() } else { format!("{} · {when}", c.who) };
            g.text(&t, &g.ui_sub, Rect::new(tx, row.y + 25.0 * s, right - tx, 17.0 * s), QUIET.mix(TEXT, if on { 0.6 } else { 0.0 }));
        } else {
            g.text(&when, &g.ui_sub, Rect::new(right - ww, row.y, ww + 2.0, row.h), QUIET.mix(TEXT, if on { 0.6 } else { 0.0 }));
        }
    }

    // What the open one holds.
    if let Some(o) = open.filter(|_| !loose) {
        let card = Rect::new(area.x, y0 + top_of(o), area.w, h + extra);
        let part = Rect::new(card.x, card.y.max(area.y), card.w, (card.bottom().min(area.bottom()) - card.y.max(area.y)).max(0.0));
        g.clip(part);
        let right = area.right() - px(18.0);
        let mut y = card.y + h - px(4.0);
        let inside = |r: Rect| r.y >= area.y - 1.0 && r.bottom() <= part.bottom() + 1.0;
        for t in &body {
            g.text(t, &g.ui_sub, Rect::new(tx, y, right - tx, px(17.0)), SOFT);
            y += px(17.0);
        }
        if !body.is_empty() {
            y += px(6.0);
        }
        if let Some(d) = &details {
            for (k, (path, lines)) in d.files.iter().take(listed).enumerate() {
                let r = Rect::new(tx - px(8.0), y, right - tx + px(16.0), px(28.0));
                g.round(r, 7.0 * s, WHITE, 0.05 * p.lit(Hit::CommitFile(k)));
                g.text(I_FILE, &g.icons, Rect::new(tx - px(2.0), y, px(16.0), r.h), SOFT);
                let left = p.counts(*lines, right, y, r.h);
                p.file(path, Rect::new(tx + px(22.0), y, left - tx - px(34.0), r.h), TEXT.mix(HEAD_TEXT, 0.6));
                if inside(r) {
                    p.hits.push((r, Hit::CommitFile(k)));
                }
                y += r.h;
            }
            if files > FILES {
                g.text(&format!("and {} more", files - listed), &g.ui_sub, Rect::new(tx + px(22.0), y, 200.0 * s, px(28.0)), QUIET);
                y += px(28.0);
            }
        }
        y += px(10.0);
        let bh = px(32.0);
        let tight = right - tx < 330.0 * s;
        let mut buttons = vec![(Hit::See, I_FILE, "See changes")];
        buttons.push((Hit::Ask, I_CHAT, "Ask Claude"));
        let mut x = tx;
        for (hit, icon, t) in buttons {
            let w = p.wide(if tight { "" } else { icon }, t, 0);
            let r = Rect::new(x, y, w, bh);
            p.button(hit, if tight { "" } else { icon }, t, 0, r);
            if !inside(r) {
                p.hits.pop();
            }
            x += w + px(8.0);
        }
        let mut x = right + px(8.0);
        for (hit, icon) in [(Hit::CommitMore, I_MORE), (Hit::Revert, I_BACK), (Hit::Copy, I_COPY)] {
            x -= bh + px(4.0);
            let r = Rect::new(x, y, bh, bh);
            p.icon(hit, icon, r, SOFT);
            if !inside(r) {
                p.hits.pop();
            }
        }
        g.unclip();
    }
    g.unclip();
    if max > 1.0 {
        let bar = (area.h * area.h / all).max(26.0 * s);
        let y = area.y + (area.h - bar) * (v.scroll[z].at() / max).clamp(0.0, 1.0);
        g.round(Rect::new(area.right() + 3.0 * s, y, 4.0 * s, bar), 2.0 * s, TEXT_DIM, 0.4);
    }
}

/// Points of a soft S from `a` to `b`. `out`: it leaves to the side first, then goes down.
fn curve(pts: &mut Vec<(f32, f32)>, a: (f32, f32), b: (f32, f32), out: bool) {
    let h = b.1 - a.1;
    let (c1, c2) = if out { ((a.0, a.1 + h * 0.75), (b.0, a.1 + h * 0.25)) } else { ((a.0, b.1 - h * 0.25), (b.0, b.1 - h * 0.75)) };
    for k in 1..=14 {
        let t = k as f32 / 14.0;
        let u = 1.0 - t;
        let at = |p0: f32, p1: f32, p2: f32, p3: f32| u * u * u * p0 + 3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t * p3;
        pts.push((at(a.0, c1.0, c2.0, b.0), at(a.1, c1.1, c2.1, b.1)));
    }
}

/// A line of small dots.
fn dashes(g: &Gfx, pts: &[(f32, f32)], c: Rgb, a: f32) {
    let s = g.scale;
    let mut left = 9.0 * s;
    for w in pts.windows(2) {
        let (dx, dy) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
        let len = (dx * dx + dy * dy).sqrt();
        let mut at = left;
        while at < len {
            g.disc(w[0].0 + dx * at / len, w[0].1 + dy * at / len, 1.0 * s, c, a);
            at += 6.0 * s;
        }
        left = at - len;
    }
}

/// True: the caret blinks in it.
fn draw_commit(p: &mut Pen, v: &mut GitView, st: &State, b: Rect, caret: bool, row_h: f32, head_h: f32) -> bool {
    let g = p.g;
    let s = g.scale;
    let px = |n: f32| (n * s).round();
    let z = Zone::Files as usize;
    glass(g, b, 16.0 * s, 0.028, 0.12);
    let (x, right) = (b.x + px(18.0), b.right() - px(18.0));
    let n = st.head.files.len();
    let ticked = n - v.off.len().min(n);
    let bad = st.head.files.iter().filter(|f| f.letter() == '!').count();
    let title = match (st.halfway, bad) {
        (Some(h), 0) => format!("Finish the {h}"),
        (Some(_), k) => format!("{k} file{} need you", if k == 1 { "" } else { "s" }),
        (None, _) if n == 0 => "Nothing to commit".into(),
        _ => "Ready to commit".into(),
    };
    let me = &st.me;
    let (sub, sc) = if me.0.is_empty() || me.1.is_empty() { ("git does not know your name yet".to_string(), AMBER) } else { (format!("as {}, {}", me.0, me.1), SOFT) };
    let mut end = right;
    if n > 0 && st.halfway.is_none() {
        let r = Rect::new(right - px(26.0), b.y + px(12.0), px(32.0), px(32.0));
        p.icon(Hit::Aside, I_BOX, r, SOFT);
        end = r.x - px(8.0);
        let t = format!("{ticked} of {n}");
        let w = g.measure(&t, &g.ui_sub);
        let r = Rect::new(end - w - px(6.0), b.y + px(16.0), w + px(12.0), px(24.0));
        g.round(r, 7.0 * s, WHITE, 0.06 * p.lit(Hit::TickAll));
        g.text(&t, &g.ui_sub, Rect::new(r.x + px(6.0), r.y, w + 2.0, r.h), SOFT);
        p.hits.push((r, Hit::TickAll));
        end = r.x - px(6.0);
    }
    g.text(&title, &g.ui_title, Rect::new(x, b.y + px(11.0), end - x, px(22.0)), HEAD_TEXT);
    g.text(&sub, &g.ui_sub, Rect::new(x, b.y + px(33.0), end - x, px(17.0)), sc);
    if n == 0 && st.halfway.is_none() {
        v.zones[z] = Default::default();
        v.text = Rect::default();
        return false;
    }

    // From the bottom: the buttons, the words. The files get the rest.
    let mut low = b.bottom() - px(16.0);
    let bh = px(36.0).min(b.h * 0.3);
    let row = Rect::new(x, low - bh, right - x, bh);
    let pw = p.wide(I_UP, "and push", 0);
    let on = st.halfway.is_some() && bad == 0 || (ticked > 0 && !v.message.is_empty());
    let label = if st.halfway.is_some() { "Commit".to_string() } else { format!("Commit {ticked} file{}", if ticked == 1 { "" } else { "s" }) };
    p.main(Hit::Commit, &label, Rect::new(row.x, row.y, row.w - pw - px(8.0), row.h), on);
    p.button(Hit::CommitPush, I_UP, "and push", 0, Rect::new(row.right() - pw, row.y, pw, row.h));
    low = row.y - px(12.0);
    let room = low - b.y - head_h;
    let mh = px(92.0).min(room * 0.55).max(px(38.0));
    let m = Rect::new(x - px(2.0), low - mh, right - x + px(4.0), mh);
    low = m.y - px(8.0);

    // Halfway through a merge: what to do.
    if st.halfway.is_some() {
        let r = Rect::new(x, low - px(34.0), right - x, px(34.0));
        low = r.y - px(8.0);
        let mut bx = r.x;
        if bad > 0 {
            let w = p.wide(I_CHAT, "Ask Claude to solve it", 0).min(r.w * 0.62);
            p.button(Hit::Solve, I_CHAT, "Ask Claude to solve it", 0, Rect::new(bx, r.y, w, r.h));
            bx += w + px(8.0);
        }
        let w = p.wide("", "Stop it", 0);
        p.button(Hit::Stop, "", "Stop it", 0, Rect::new(bx, r.y, w, r.h));
    }

    // The files.
    let list = Rect::new(b.x + px(8.0), b.y + head_h, b.w - px(16.0), (low - b.y - head_h).max(0.0));
    let max = (n as f32 * row_h - list.h).max(0.0);
    if v.scroll[z].to > max {
        v.scroll[z].go(max, max);
    }
    v.zones[z] = (list, max);
    g.clip(list);
    let y0 = list.y - v.scroll[z].at();
    for (i, f) in st.head.files.iter().enumerate() {
        let r = Rect::new(list.x, y0 + i as f32 * row_h, list.w, row_h);
        if r.bottom() < list.y || r.y > list.bottom() {
            continue;
        }
        let whole = r.y >= list.y - row_h * 0.4 && r.bottom() <= list.bottom() + row_h * 0.4;
        let hot = p.lit(Hit::Changed(i)).max(p.lit(Hit::Tick(i))).max(p.lit(Hit::Undo(i)));
        g.round(r.inset(1.0), 8.0 * s, WHITE, 0.045 * hot);
        let tick = !v.off.contains(&f.path);
        let k = Rect::new(x, (r.cy() - 8.0 * s).round(), px(16.0), px(16.0));
        if tick {
            g.round(k, 5.0 * s, ACCENT, 0.24);
            g.text(I_CHECK, &g.icons_small, k, WARM);
        } else {
            g.outline(k, 5.0 * s, CARD.mix(HEAD_TEXT, 0.22 + 0.15 * hot), 1.0);
        }
        let left = p.counts(f.lines, right - px(26.0) * hot.min(1.0), r.y, r.h);
        let (word, c) = match f.letter() {
            '!' => ("conflict", RED),
            'N' if f.lines.is_none() => ("new", PLUS),
            'D' => ("deleted", MINUS),
            _ => ("", TEXT),
        };
        let mut left = left;
        if !word.is_empty() {
            let w = g.measure(word, &g.ui_sub);
            left = if f.lines.is_some() { left - px(8.0) } else { right - px(26.0) * hot.min(1.0) };
            g.text(word, &g.ui_sub, Rect::new(left - w, r.y, w + 2.0, r.h), c);
            left -= w;
        }
        p.file(&f.path, Rect::new(x + px(26.0), r.y, left - x - px(38.0), r.h), if tick { HEAD_TEXT.mix(TEXT, 0.3) } else { QUIET });
        if whole {
            p.hits.push((r, Hit::Changed(i)));
            p.hits.push((Rect::new(r.x, r.y, px(32.0), r.h), Hit::Tick(i)));
            if hot > 0.02 && f.letter() != '!' {
                let u = Rect::new(right - px(20.0), r.y + px(3.0), px(24.0), r.h - px(6.0));
                g.text_a(I_BACK, &g.icons, u, QUIET.mix(HEAD_TEXT, p.lit(Hit::Undo(i))), hot.min(1.0));
                p.hits.push((u, Hit::Undo(i)));
            }
        }
    }
    g.unclip();
    if max > 1.0 {
        let bar = (list.h * list.h / (n as f32 * row_h)).max(20.0 * s);
        let y = list.y + (list.h - bar) * (v.scroll[z].at() / max).clamp(0.0, 1.0);
        g.round(Rect::new(b.right() - 7.0 * s, y, 3.0 * s, bar), 1.5 * s, TEXT_DIM, 0.45);
    }

    // The words.
    let has = v.typing == Typing::Message;
    g.round(m, 11.0 * s, Rgb::hex(0x0B0D10), 0.62);
    if has && caret {
        g.blend_edge(m, 11.0 * s, (ACCENT, 0.42), (ACCENT, 0.22), 1.0, 1.0);
    } else {
        g.lit_edge(m, 11.0 * s, 0.05, 0.08, 1.0, 1.0);
    }
    p.hits.push((m, Hit::Message));
    let small = m.h < px(70.0);
    let t = Rect::new(m.x + px(13.0), m.y + px(if small { 9.0 } else { 10.0 }), m.w - px(26.0), m.h - px(if small { 14.0 } else { 36.0 }));
    v.text = t;
    let mut blinks = false;
    if v.message.is_empty() && !has {
        g.text("What did you change?", &g.ui, Rect::new(t.x, t.y, t.w, px(20.0)), TEXT_DIM);
    }
    if let Some(lay) = g.wrapped_ui(&v.message.text, t.w) {
        let lines = crate::composebox::lines_of(&lay);
        let (cx, cy) = crate::composebox::caret_xy(&lay, &lines, &v.message.text, v.message.caret);
        let ch = crate::composebox::text_height(&lay) / lines.len().max(1) as f32;
        // The line with the caret stays in view.
        let most = (lines.len() as f32 * ch - t.h).max(0.0);
        if has {
            v.text_scroll = v.text_scroll.max(cy + ch - t.h).min(cy);
        }
        v.text_scroll = v.text_scroll.clamp(0.0, most.max(0.0));
        g.clip(Rect::new(t.x - 2.0, t.y, t.w + 4.0, t.h));
        let oy = t.y - v.text_scroll;
        if let Some((a, e)) = v.message.selection().filter(|_| has) {
            let mut k = 0u32;
            unsafe {
                let _ = lay.HitTestTextRange(a as u32, (e - a) as u32, t.x, oy, None, &mut k);
                let mut h = vec![DWRITE_HIT_TEST_METRICS::default(); k as usize];
                if lay.HitTestTextRange(a as u32, (e - a) as u32, t.x, oy, Some(&mut h), &mut k).is_ok() {
                    for h in &h {
                        g.fill(Rect::new(h.left, h.top, h.width.max(g.cell_w * 0.5), h.height.max(ch)), SELECTION);
                    }
                }
            }
        }
        g.draw_layout(&lay, t.x, oy, HEAD_TEXT);
        if has && caret {
            blinks = true;
            g.fill_a(Rect::new((t.x + cx).round(), oy + cy + 1.0, (1.5 * s).round().max(1.0), ch - 2.0), WARM, 1.0);
        }
        g.unclip();
    }
    if !small {
        let words = if v.writing { "Claude is writing…" } else { "Let Claude write it" };
        let w = g.measure(words, &g.ui_sub);
        let f = p.lit(Hit::Words);
        let r = Rect::new(m.right() - w - px(36.0), m.bottom() - px(29.0), w + px(31.0), px(24.0));
        g.round(r, 8.0 * s, ACCENT, 0.12 * f);
        let i = Rect::new(r.x + px(6.0), r.y, px(14.0), r.h);
        if v.writing {
            let turn = std::time::SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| (d.as_millis() % 100_000) as f32 / 900.0);
            p.wheel(i, turn);
        } else {
            g.text(I_FLASH, &g.icons, i, WARM.mix(QUIET, 0.35 * (1.0 - f)));
        }
        g.text(words, &g.ui_sub, Rect::new(r.x + px(24.0), r.y, w + 2.0, r.h), WARM.mix(QUIET, 0.35 * (1.0 - f)));
        p.hits.push((r, Hit::Words));
    }
    blinks
}

fn draw_branches(p: &mut Pen, v: &mut GitView, st: &State, b: Rect) {
    let g = p.g;
    let s = g.scale;
    let px = |n: f32| (n * s).round();
    let z = Zone::Branches as usize;
    glass(g, b, 16.0 * s, 0.028, 0.12);
    let (x, right) = (b.x + px(18.0), b.right() - px(18.0));
    let own = st.branches.iter().filter(|b| !b.remote).count();
    let mut sub = format!("{own} here");
    if !st.stashes.is_empty() {
        sub += &format!(", {} put aside", st.stashes.len());
    }
    g.text("Branches", &g.ui_title, Rect::new(x, b.y + px(11.0), b.w * 0.6, px(22.0)), HEAD_TEXT);
    g.text(&sub, &g.ui_sub, Rect::new(x, b.y + px(33.0), b.w * 0.7, px(17.0)), SOFT);
    p.icon(Hit::NewBranch, I_PLUS, Rect::new(right - px(26.0), b.y + px(12.0), px(32.0), px(32.0)), SOFT);

    enum Line<'a> {
        Branch(usize, &'a Branch),
        Stash(usize),
        Words(&'static str),
    }
    let here = |n: &str| st.branches.iter().any(|b| !b.remote && b.name == n);
    let mut lines: Vec<Line> = st.branches.iter().enumerate().filter(|b| !b.1.remote).map(|(i, b)| Line::Branch(i, b)).collect();
    lines.extend((0..st.stashes.len()).map(Line::Stash));
    let far: Vec<Line> = st.branches.iter().enumerate().filter(|b| b.1.remote && !here(b.1.name.split_once('/').map_or("", |x| x.1))).map(|(i, b)| Line::Branch(i, b)).collect();
    if !far.is_empty() {
        lines.push(Line::Words("Only on the server"));
        lines.extend(far);
    }
    let row_h = px(35.0);
    let list = Rect::new(b.x + px(8.0), b.y + px(56.0), b.w - px(16.0), b.h - px(64.0));
    let max = (lines.len() as f32 * row_h - list.h).max(0.0);
    if v.scroll[z].to > max {
        v.scroll[z].go(max, max);
    }
    v.zones[z] = (list, max);
    let color: HashMap<&str, usize> = v.list.iter().zip(&v.rows).flat_map(|(c, r)| c.refs.iter().map(move |n| (ref_name(n), r.color))).collect();
    g.clip(list);
    let y0 = list.y - v.scroll[z].at();
    for (k, l) in lines.iter().enumerate() {
        let r = Rect::new(list.x, y0 + k as f32 * row_h, list.w, row_h);
        if r.bottom() < list.y || r.y > list.bottom() {
            continue;
        }
        let whole = r.y >= list.y - row_h * 0.4 && r.bottom() <= list.bottom() + row_h * 0.4;
        match l {
            Line::Words(t) => g.text(t, &g.ui_sub_bold, Rect::new(x, r.y + px(6.0), r.w, r.h - px(6.0)), QUIET),
            Line::Branch(i, br) => {
                let f = p.lit(Hit::Branch(*i)).max(p.lit(Hit::BranchMore(*i)));
                g.round(r.inset(1.0), 9.0 * s, WHITE, 0.045 * f);
                let c = light(color.get(br.name.as_str()).copied().unwrap_or(5));
                let (dx, dy) = (x + px(5.0), r.cy());
                match p.doing.filter(|d| d.0 == Hit::Branch(*i)) {
                    Some((_, turn)) => p.wheel(Rect::new(dx - px(7.0), r.y, px(14.0), r.h), turn),
                    None if br.here => {
                        g.disc(dx, dy, 10.0 * s, c, 0.13);
                        g.disc(dx, dy, 7.0 * s, c, 0.20);
                        g.disc(dx, dy, 4.5 * s, c.mix(WHITE, 0.2), 1.0);
                    }
                    None => g.disc(dx, dy, 4.0 * s, c, 0.5),
                }
                let t = match br {
                    b if b.here => "you are here".to_string(),
                    b if b.gone => "gone from the server".into(),
                    b if b.ahead + b.behind > 0 => [(b.ahead, "to push"), (b.behind, "to pull")].iter().filter(|x| x.0 > 0).map(|x| format!("{} {}", x.0, x.1)).collect::<Vec<_>>().join(", "),
                    b if b.merged => "merged".into(),
                    _ => String::new(),
                };
                let more = if br.here { 0.0 } else { px(28.0) * f };
                let w = g.measure(&t, &g.ui_sub);
                g.text(&t, &g.ui_sub, Rect::new(right - w - more, r.y, w + 2.0, r.h), QUIET);
                g.text(&br.name, if br.here { &g.ui_bold } else { &g.ui }, Rect::new(x + px(22.0), r.y, right - w - more - x - px(30.0), r.h), if br.here { HEAD_TEXT } else { TEXT.mix(HEAD_TEXT, f) });
                if whole {
                    p.hits.push((r, Hit::Branch(*i)));
                    if f > 0.02 && !br.here {
                        let m = Rect::new(right - px(20.0), r.y + px(4.0), px(26.0), r.h - px(8.0));
                        g.round(m, 7.0 * s, WHITE, 0.07 * p.lit(Hit::BranchMore(*i)));
                        g.text_a(I_MORE, &g.icons, m, SOFT, f);
                        p.hits.push((m, Hit::BranchMore(*i)));
                    }
                }
            }
            Line::Stash(i) => {
                let f = p.lit(Hit::Stash(*i));
                g.round(r.inset(1.0), 9.0 * s, WHITE, 0.045 * f);
                g.text(I_BOX, &g.icons, Rect::new(x - px(3.0), r.y, px(16.0), r.h), QUIET);
                let (_, words, at) = &st.stashes[*i];
                let t = format!("put aside · {}", age(*at, now()));
                let w = g.measure(&t, &g.ui_sub);
                g.text(&t, &g.ui_sub, Rect::new(right - w, r.y, w + 2.0, r.h), QUIET);
                g.text(words, &g.ui, Rect::new(x + px(22.0), r.y, right - w - x - px(30.0), r.h), SOFT.mix(HEAD_TEXT, f));
                if whole {
                    p.hits.push((r, Hit::Stash(*i)));
                }
            }
        }
    }
    g.unclip();
    if max > 1.0 {
        let bar = (list.h * list.h / (lines.len() as f32 * row_h)).max(20.0 * s);
        let y = list.y + (list.h - bar) * (v.scroll[z].at() / max).clamp(0.0, 1.0);
        g.round(Rect::new(b.right() - 7.0 * s, y, 3.0 * s, bar), 1.5 * s, TEXT_DIM, 0.45);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_fits_every_place() {
        for s in [1.0, 1.25, 2.0] {
            for (w, h) in [(1190.0, 820.0), (800.0, 600.0), (700.0, 820.0), (420.0, 700.0), (1190.0, 380.0), (1190.0, 200.0), (300.0, 240.0)] {
                for need in [64.0, 330.0, 700.0] {
                    let r = Rect::new(300.0, 40.0, w * s, h * s);
                    let l = plan(r, s, 3, need * s);
                    let why = format!("{w} x {h} at {s}, {need}: {l:?}");
                    for b in [l.repos, l.tools, l.graph, l.commit] {
                        assert!(b.x >= r.x && b.right() <= r.right() + 0.5 && b.w > 100.0, "{why}");
                    }
                    assert!(l.commit.bottom() <= r.bottom() + 0.5 && l.graph.bottom() <= r.bottom() + 0.5, "{why}");
                    assert!(l.repos.bottom() <= l.tools.y && l.tools.bottom() <= l.graph.y, "{why}");
                    if l.narrow {
                        assert!(l.commit.bottom() <= l.graph.y, "{why}");
                    } else {
                        assert!(l.graph.right() < l.commit.x && (l.branches.h == 0.0 || l.commit.bottom() < l.branches.y && l.branches.bottom() <= r.bottom()), "{why}");
                    }
                }
            }
        }
        // In a tab of its own there is room for everything.
        let l = plan(Rect::new(0.0, 0.0, 1194.0, 822.0), 1.0, 4, 330.0);
        assert!(l.cards && !l.narrow && l.branches.h > 200.0);
        // One repo needs no cards.
        assert_eq!(plan(Rect::new(0.0, 0.0, 1194.0, 822.0), 1.0, 1, 330.0).repos.h, 0.0);
    }

    #[test]
    fn ages() {
        let at = |m: i64| age(1_000_000_000 - m * 60, 1_000_000_000);
        assert_eq!([at(0), at(20), at(180), at(1500), at(5 * 1440), at(40 * 1440), at(400 * 1440)], ["now", "20 min", "3 h", "yesterday", "5 days", "1 month", "1 year"]);
        assert_eq!(at(-5), "now", "another PC's clock is ahead");
    }

    #[test]
    fn only_the_words_of_claude() {
        assert_eq!(clean_words("```\nFix the door\n\nIt was open.\n```\n"), "Fix the door\n\nIt was open.");
        assert_eq!(clean_words("  Fix `x`\r\n"), "Fix `x`");
        assert_eq!(clean_words("```text\nFix\n```"), "Fix");
    }

    #[test]
    fn rows_and_search() {
        let c = |id: &str, p: &str, who: &str, words: &str, refs: Vec<Ref>| Commit { id: id.into(), parents: p.split_whitespace().map(String::from).collect(), who: who.into(), words: words.into(), refs, at: 0 };
        let commits = vec![c("aaa", "bbb", "Mira", "Second", vec![Ref::Here("main".into())]), c("bbb", "", "Jon", "First", vec![])];
        let mut v = GitView { repos: vec![Repo { path: "x".into(), name: "x".into(), kind: Kind::Own }], ..GitView::default() };
        let head = |n: usize| Head { branch: "main".into(), files: (0..n).map(|i| File { path: format!("f{i}"), old: None, status: " M".into(), lines: None }).collect(), ..Head::default() };
        v.set_state(State { commits: commits.clone(), head: head(2), ..State::default() });
        assert_eq!(v.list.iter().map(|c| c.words.as_str()).collect::<Vec<_>>(), ["2 files not committed yet", "Second", "First"]);
        assert_eq!(v.edges, [(0, Some(1), 0, 0, true), (1, Some(2), 0, 0, true)]);
        // A file that is gone is not kept as "off".
        v.off = ["f0".to_string(), "f1".into()].into();
        v.set_state(State { commits, head: head(1), ..State::default() });
        assert_eq!((v.off.len(), v.ticked().len()), (1, 0));
        (v.searching, v.query) = (true, "jon".into());
        v.arrange();
        assert_eq!((v.list.len(), v.list[0].words.as_str(), v.edges.len()), (1, "First", 0));
    }
}
