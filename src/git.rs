//! Git, without any drawing: which repos are in a folder, their commits as lines of a graph, what
//! is not committed yet, and the actions (commit, pull, push, branches). The page is gitview.rs.
//!
//! - Everything runs your own `git`, with your own config. Each repo has its own name, e-mail and
//!   servers, so nothing here sets or remembers any of that.
//! - Looking never locks the repo (`GIT_OPTIONAL_LOCKS=0`): Claude can commit at the same time.
//! - What can lose work is asked first (gitview.rs). Reset, rebase and forced pushes are not here.

use std::collections::HashMap;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::changes::parse_numstat;

/// Commits read at once. More come when you scroll down.
pub const PAGE: usize = 400;
/// Folders looked into, and repos found, at most.
const MAX_DIRS: usize = 4000;
const MAX_REPOS: usize = 40;
const DEPTH: usize = 4;
/// Folders that never hold your own repos, but thousands of files.
const SKIP: [&str; 12] = ["node_modules", "target", "dist", "build", "out", "bin", "obj", "venv", "__pycache__", "vendor-cache", "Pods", "packages-cache"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Own,
    /// A repo inside another one, at a fixed commit.
    Submodule,
    /// A second folder of the same repo.
    Worktree,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Repo {
    pub path: PathBuf,
    pub name: String,
    pub kind: Kind,
}

/// What a repo's card says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Head {
    /// "main", or a short id when no branch is checked out.
    pub branch: String,
    pub detached: bool,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub files: Vec<File>,
}

/// A file that is not committed yet.
#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub path: String,
    /// The name before it was renamed.
    pub old: Option<String>,
    /// Two letters from `git status`.
    pub status: String,
    pub lines: Option<(u32, u32)>,
}

impl File {
    pub fn letter(&self) -> char {
        match self.status.as_str() {
            s if conflict(s) => '!',
            "??" => 'N',
            s if s.contains('A') => 'N',
            s if s.contains('D') => 'D',
            s if s.contains('R') => 'R',
            _ => 'M',
        }
    }
    pub fn name(&self) -> &str {
        self.path.trim_end_matches('/').rsplit('/').next().unwrap_or(&self.path)
    }
}

/// Both sides changed it, and git could not put them together.
fn conflict(s: &str) -> bool {
    s.contains('U') || s == "AA" || s == "DD"
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ref {
    /// The branch you are on.
    Here(String),
    Branch(String),
    Remote(String),
    Tag(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Commit {
    pub id: String,
    pub parents: Vec<String>,
    pub who: String,
    pub at: i64,
    pub refs: Vec<Ref>,
    pub words: String,
}

/// One row of the graph.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub lane: usize,
    /// The colour of the line it is on (an index in the page's colours).
    pub color: usize,
    /// It is on the line of the branch you are on.
    pub mine: bool,
    /// Lines that go straight past: lane, colour, mine.
    pub past: Vec<(usize, usize, bool)>,
    /// Lines from above that end in this commit.
    pub from: Vec<(usize, usize, bool)>,
    /// Lines that start here and go down.
    pub to: Vec<(usize, usize, bool)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Branch {
    pub name: String,
    pub remote: bool,
    pub here: bool,
    pub ahead: u32,
    pub behind: u32,
    /// Its server branch does not exist any more.
    pub gone: bool,
    /// Everything in it is in the branch you are on, too.
    pub merged: bool,
}

/// All of one repo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub head: Head,
    pub commits: Vec<Commit>,
    /// Only the commits of this branch. None: of all branches.
    pub only: Option<String>,
    /// There are older commits than these.
    pub more: bool,
    pub branches: Vec<Branch>,
    /// Put aside: "stash@{0}", its words, when.
    pub stashes: Vec<(String, String, i64)>,
    pub remotes: Vec<String>,
    /// The name and e-mail that a commit gets here.
    pub me: (String, String),
    /// "merge", "revert" or "cherry-pick": one that waits for you to solve its conflicts.
    pub halfway: Option<&'static str>,
    /// Changes when a commit, branch or tag does.
    pub print: String,
}

/// The files of a commit, and all of its words.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    pub body: String,
    pub files: Vec<(String, Option<(u32, u32)>)>,
}

// ---------------- running git ----------------

fn command(root: &Path, args: &[&str]) -> Command {
    let mut c = Command::new("git");
    c.arg("-C").arg(root).args(["-c", "log.showSignature=false", "-c", "core.quotePath=false", "-c", "color.ui=false"]).args(args);
    // No question can be answered here: git must say no and not wait for ever. (The window that
    // asks for a GitHub sign-in is not git's own, and still works.) File names are names, no patterns.
    c.env("GIT_TERMINAL_PROMPT", "0").env("GIT_EDITOR", "true").env("GIT_SEQUENCE_EDITOR", "true").env("GIT_LITERAL_PATHSPECS", "1").env("LC_ALL", "C");
    c.creation_flags(0x0800_0000); // no window
    c
}

/// Only looks.
fn look(root: &Path, args: &[&str]) -> Option<String> {
    let out = command(root, args).env("GIT_OPTIONAL_LOCKS", "0").stdin(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Changes something. Err: what git says.
fn act(root: &Path, args: &[&str], input: Option<&str>) -> Result<String, String> {
    let mut c = command(root, args);
    c.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { "git is not installed.".to_string() } else { e.to_string() })?;
    if let (Some(t), Some(mut p)) = (input, child.stdin.take()) {
        let _ = p.write_all(t.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let text = |b: &[u8]| String::from_utf8_lossy(b).trim().to_string();
    if out.status.success() {
        return Ok(text(&out.stdout));
    }
    let (err, said) = (text(&out.stderr), text(&out.stdout));
    Err(if err.is_empty() { said } else if said.is_empty() { err } else { format!("{err}\n{said}") })
}

/// The one line of git's answer that says what is wrong, without "fatal:".
pub fn short_error(e: &str) -> String {
    let lines = || e.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("hint:"));
    let l = lines().find(|l| ["error:", "fatal:", "CONFLICT", "! [rejected]"].iter().any(|p| l.starts_with(p))).or(lines().next()).unwrap_or("git gave no reason");
    let l = l.trim_start_matches("error:").trim_start_matches("fatal:").trim();
    let mut out: String = l.chars().filter(|c| !c.is_control()).take(180).collect();
    if let Some(f) = out.get(..1) {
        out = f.to_uppercase() + &out[1..];
    }
    out
}

// ---------------- the repos of a folder ----------------

fn repo_at(dir: &Path, top: &Path) -> Option<Repo> {
    let git = dir.join(".git");
    let kind = if git.is_dir() {
        // An empty folder with this name is no repo.
        git.join("HEAD").is_file().then_some(Kind::Own)?
    } else {
        let t = std::fs::read_to_string(&git).ok()?.replace('\\', "/");
        let to = t.strip_prefix("gitdir:")?;
        if to.contains("/worktrees/") { Kind::Worktree } else if to.contains("/modules/") { Kind::Submodule } else { Kind::Own }
    };
    let name = match dir.strip_prefix(top) {
        Ok(p) if p.as_os_str().is_empty() => crate::folders::short_name(&dir.to_string_lossy()),
        Ok(p) => p.to_string_lossy().replace('\\', "/"),
        Err(_) => crate::folders::short_name(&dir.to_string_lossy()),
    };
    Some(Repo { path: dir.to_path_buf(), name, kind })
}

/// The repo that `folder` is in, and every one inside it.
pub fn find_repos(folder: &Path) -> Vec<Repo> {
    let top = crate::changes::repo_root(&folder.to_string_lossy()).unwrap_or_else(|| folder.to_path_buf());
    let mut out: Vec<Repo> = repo_at(&top, &top).into_iter().collect();
    let mut todo = std::collections::VecDeque::from([(top.clone(), 0usize)]);
    let mut seen = 0;
    while let Some((dir, depth)) = todo.pop_front() {
        let Ok(list) = std::fs::read_dir(&dir) else { continue };
        let mut subs: Vec<PathBuf> = Vec::new();
        for e in list.flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            // A link can lead out of the folder, or in a circle.
            let real = e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink());
            if real && !name.starts_with('.') && !SKIP.iter().any(|s| s.eq_ignore_ascii_case(&name)) {
                subs.push(e.path());
            }
        }
        subs.sort();
        for d in subs {
            seen += 1;
            if seen > MAX_DIRS || out.len() >= MAX_REPOS {
                return out;
            }
            if let Some(r) = repo_at(&d, &top) {
                out.push(r);
            }
            if depth + 1 < DEPTH {
                todo.push_back((d, depth + 1));
            }
        }
    }
    out
}

// ---------------- reading one repo ----------------

/// "## main...origin/main [ahead 1, behind 2]", and the files.
fn read_status(out: &str) -> Head {
    let mut h = Head::default();
    let mut parts = out.split('\0');
    while let Some(e) = parts.next() {
        if let Some(b) = e.strip_prefix("## ") {
            let b = b.strip_prefix("No commits yet on ").unwrap_or(b);
            let (names, track) = b.split_once(" [").map_or((b, ""), |(n, t)| (n, t.trim_end_matches(']')));
            if names.starts_with("HEAD (no branch)") {
                h.detached = true;
            } else {
                let (own, up) = names.split_once("...").map_or((names, None), |(a, b)| (a, Some(b.to_string())));
                (h.branch, h.upstream) = (own.into(), up);
            }
            (h.ahead, h.behind) = read_track(track);
            continue;
        }
        let (Some(st), Some(path)) = (e.get(..2), e.get(3..)) else { continue };
        let old = if st.contains('R') || st.contains('C') { parts.next().map(String::from) } else { None };
        h.files.push(File { path: path.into(), old: old.filter(|_| st.contains('R')), status: st.into(), lines: None });
    }
    h
}

/// "ahead 1, behind 2"
fn read_track(t: &str) -> (u32, u32) {
    let n = |w: &str| t.split(", ").find_map(|p| p.strip_prefix(w)?.trim().parse().ok()).unwrap_or(0);
    (n("ahead"), n("behind"))
}

/// Branch and changed files. `count`: also how many lines changed.
pub fn read_head(root: &Path, count: bool) -> Result<Head, String> {
    let out = command(root, &["status", "--porcelain=v1", "--branch", "-z", "--untracked-files=normal"])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { "git is not installed.".to_string() } else { e.to_string() })?;
    if !out.status.success() {
        return Err(short_error(&String::from_utf8_lossy(&out.stderr)));
    }
    let mut h = read_status(&String::from_utf8_lossy(&out.stdout));
    if h.detached {
        h.branch = look(root, &["rev-parse", "--short", "HEAD"]).map_or("?".into(), |s| s.trim().into());
    }
    if count && !h.files.is_empty() {
        let n: HashMap<String, Option<(u32, u32)>> = parse_numstat(&look(root, &["diff", "HEAD", "--numstat", "-z", "-M"]).unwrap_or_default()).into_iter().collect();
        for f in &mut h.files {
            f.lines = n.get(&f.path).copied().flatten();
        }
    }
    // Conflicts first, then by name.
    h.files.sort_by(|a, b| (a.letter() != '!', a.path.to_lowercase()).cmp(&(b.letter() != '!', b.path.to_lowercase())));
    Ok(h)
}

fn read_refs(d: &str) -> Vec<Ref> {
    let mut out: Vec<Ref> = d
        .split(", ")
        .filter_map(|r| {
            if let Some(b) = r.strip_prefix("HEAD -> refs/heads/") {
                return Some(Ref::Here(b.into()));
            }
            if let Some(t) = r.strip_prefix("tag: refs/tags/") {
                return Some(Ref::Tag(t.into()));
            }
            if let Some(b) = r.strip_prefix("refs/heads/") {
                return Some(Ref::Branch(b.into()));
            }
            r.strip_prefix("refs/remotes/").filter(|b| !b.ends_with("/HEAD")).map(|b| Ref::Remote(b.into()))
        })
        .collect();
    out.sort_by_key(|r| match r {
        Ref::Here(_) => 0,
        Ref::Branch(_) => 1,
        Ref::Remote(_) => 2,
        Ref::Tag(_) => 3,
    });
    out
}

fn read_log(out: &str) -> Vec<Commit> {
    out.split('\x1e')
        .filter_map(|e| {
            let f: Vec<&str> = e.trim_end_matches(['\n', '\r']).splitn(6, '\x1f').collect();
            let [id, parents, who, at, refs, words] = f[..] else { return None };
            Some(Commit {
                id: id.into(),
                parents: parents.split_whitespace().map(String::from).collect(),
                who: who.into(),
                at: at.parse().unwrap_or(0),
                refs: read_refs(refs),
                words: words.into(),
            })
        })
        .collect()
}

/// Commits, branches, stashes: what only changes with a commit or a branch. `n`: commits at most.
/// `only`: of this branch; all of them when it is gone.
pub fn read_state(root: &Path, n: usize, only: Option<&str>) -> Result<State, String> {
    let head = read_head(root, true)?;
    let mut s = State { print: print_of(root), ..State::default() };
    let max = format!("--max-count={}", n + 1);
    // Without a commit there is no HEAD, and this says nothing.
    let log = |which: &[&str]| look(root, &[&["log"], which, &["--date-order", "--decorate=full", &max, "--format=%x1e%H%x1f%P%x1f%an%x1f%at%x1f%D%x1f%s", "--"]].concat());
    let one = only.filter(|b| !b.starts_with('-')).and_then(|b| log(&[b]));
    s.only = only.filter(|_| one.is_some()).map(String::from);
    let log = one.or_else(|| log(&["--branches", "--remotes", "--tags", "HEAD"]));
    s.commits = read_log(&log.unwrap_or_default());
    s.more = s.commits.len() > n;
    s.commits.truncate(n);
    let merged: Vec<String> = look(root, &["for-each-ref", "--merged=HEAD", "--format=%(refname:short)", "refs/heads"]).unwrap_or_default().lines().map(String::from).collect();
    let list = look(root, &["for-each-ref", "--sort=-committerdate", "--format=%(refname)%1f%(HEAD)%1f%(upstream:track,nobracket)", "refs/heads", "refs/remotes"]).unwrap_or_default();
    for l in list.lines() {
        let f: Vec<&str> = l.split('\x1f').collect();
        let [name, here, track] = f[..] else { continue };
        let (short, remote) = match name.strip_prefix("refs/heads/") {
            Some(n) => (n, false),
            None => (name.trim_start_matches("refs/remotes/"), true),
        };
        if remote && short.ends_with("/HEAD") {
            continue;
        }
        let (ahead, behind) = read_track(track);
        let here = here == "*";
        s.branches.push(Branch { name: short.into(), remote, here, ahead, behind, gone: track == "gone", merged: !remote && !here && merged.iter().any(|m| m == short) });
    }
    s.branches.sort_by_key(|b| (!b.here, b.remote));
    s.stashes = look(root, &["stash", "list", "--format=%gd%x1f%gs%x1f%at"])
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\x1f').collect();
            let [id, words, at] = f[..] else { return None };
            // "On main: half of the menu", "WIP on main: 1234567 Words"
            let words = words.split_once(": ").map_or(words, |w| w.1);
            Some((id.into(), words.into(), at.parse().unwrap_or(0)))
        })
        .collect();
    s.remotes = look(root, &["remote"]).unwrap_or_default().lines().map(String::from).collect();
    let conf = |k: &str| look(root, &["config", k]).unwrap_or_default().trim().to_string();
    s.me = (conf("user.name"), conf("user.email"));
    s.halfway = halfway(root);
    s.head = head;
    Ok(s)
}

fn halfway(root: &Path) -> Option<&'static str> {
    let dir = look(root, &["rev-parse", "--absolute-git-dir"])?;
    let dir = PathBuf::from(dir.trim());
    [("MERGE_HEAD", "merge"), ("REVERT_HEAD", "revert"), ("CHERRY_PICK_HEAD", "cherry-pick")].iter().find(|(f, _)| dir.join(f).exists()).map(|f| f.1)
}

/// Where every branch and tag stands. Another text: something happened.
pub fn print_of(root: &Path) -> String {
    let refs = look(root, &["for-each-ref", "--format=%(objectname:short)%(refname)%(upstream:track)"]).unwrap_or_default();
    let head = look(root, &["rev-parse", "HEAD", "--symbolic-full-name", "HEAD"]).unwrap_or_default();
    format!("{head}{refs}{}", halfway(root).unwrap_or(""))
}

pub fn read_details(root: &Path, c: &Commit) -> Details {
    let body = look(root, &["log", "-1", "--format=%b", &c.id]).unwrap_or_default().trim().to_string();
    let out = match c.parents.first() {
        Some(p) => look(root, &["diff-tree", "-r", "-M", "--numstat", "-z", p, &c.id]),
        None => look(root, &["diff-tree", "--root", "--no-commit-id", "-r", "--numstat", "-z", &c.id]),
    };
    Details { body, files: parse_numstat(&out.unwrap_or_default()) }
}

/// What a commit changed in one file, as git writes it.
pub fn commit_diff(root: &Path, parent: Option<&str>, id: &str, path: &str) -> Option<String> {
    let show = ["--no-color", "--no-ext-diff", "-U3", "-M"];
    match parent {
        Some(p) => look(root, &[&["diff"], &show[..], &[p, id, "--", path]].concat()),
        None => look(root, &[&["show", "--format="], &show[..], &[id, "--", path]].concat()),
    }
}

// ---------------- the lines of the graph ----------------

/// Is main (or master) here?
fn at_main(c: &Commit) -> bool {
    let main = |n: &str| n == "main" || n == "master";
    c.refs.iter().any(|r| match r {
        Ref::Here(b) | Ref::Branch(b) => main(b),
        Ref::Remote(b) => b.split_once('/').is_some_and(|x| main(x.1)),
        Ref::Tag(_) => false,
    })
}

/// The colour of a line that starts with this commit: main has the first one, the branch you are
/// on the second, all others one by their name.
fn color_of(c: &Commit, n: usize) -> usize {
    let name = c.refs.iter().find_map(|r| match r {
        Ref::Here(b) | Ref::Branch(b) => Some(b.as_str()),
        Ref::Remote(b) => b.split_once('/').map(|x| x.1),
        Ref::Tag(_) => None,
    });
    let name = name.unwrap_or(&c.id);
    if at_main(c) {
        return 0;
    }
    if c.refs.iter().any(|r| matches!(r, Ref::Here(_))) {
        return 1;
    }
    2 + name.bytes().fold(7usize, |h, b| h.wrapping_mul(31).wrapping_add(b as usize)) % (n - 2)
}

/// A colour that no line beside it has, if there is one. (The first two are taken.)
fn another(mut color: usize, used: &[usize], colors: usize) -> usize {
    for _ in 2..colors {
        if !used.contains(&color) {
            break;
        }
        color = if color + 1 < colors { color + 1 } else { 2 };
    }
    color
}

/// `colors`: how many there are. The first commit is on top.
pub fn graph(commits: &[Commit], colors: usize) -> Vec<Row> {
    #[derive(Clone)]
    struct Lane {
        wants: String,
        color: usize,
        mine: bool,
    }
    let mut lanes: Vec<Option<Lane>> = Vec::new();
    let free = |lanes: &mut Vec<Option<Lane>>| match lanes.iter().position(|l| l.is_none()) {
        Some(i) => i,
        None => {
            lanes.push(None);
            lanes.len() - 1
        }
    };
    let mut rows = Vec::with_capacity(commits.len());
    for c in commits {
        let ends: Vec<usize> = (0..lanes.len()).filter(|i| lanes[*i].as_ref().is_some_and(|l| l.wants == c.id)).collect();
        let head = c.refs.iter().any(|r| matches!(r, Ref::Here(_)));
        // The line of the branch you are on wins, then the one furthest left.
        let own = ends.iter().copied().find(|i| lanes[*i].as_ref().is_some_and(|l| l.color == 0)).or(ends.first().copied());
        let (lane, color, mine) = match own {
            Some(i) => {
                let l = lanes[i].as_ref().unwrap();
                (i, l.color, l.mine || head)
            }
            None => {
                let i = free(&mut lanes);
                let mut color = color_of(c, colors);
                // Not the same as a line next to it.
                let used: Vec<usize> = lanes.iter().flatten().map(|l| l.color).collect();
                if color > 1 {
                    color = another(color, &used, colors);
                }
                (i, color, head)
            }
        };
        // Your branch began at main: from here on it is main's line, and the light ends.
        let (color, mine) = if color != 0 && at_main(c) { (0, head) } else { (color, mine) };
        let from = ends.iter().map(|i| lanes[*i].as_ref().map(|l| (*i, l.color, l.mine)).unwrap()).collect();
        for i in &ends {
            lanes[*i] = None;
        }
        let past: Vec<_> = lanes.iter().enumerate().filter_map(|(i, l)| l.as_ref().map(|l| (i, l.color, l.mine))).collect();
        let mut to = Vec::new();
        // While its place is taken, a second parent does not get it.
        lanes.resize(lanes.len().max(lane + 1), None);
        for (k, p) in c.parents.iter().enumerate() {
            if k == 0 {
                lanes[lane] = Some(Lane { wants: p.clone(), color, mine });
                to.push((lane, color, mine));
            } else if let Some(i) = lanes.iter().position(|l| l.as_ref().is_some_and(|l| l.wants == *p)) {
                let l = lanes[i].as_ref().unwrap();
                to.push((i, l.color, l.mine));
            } else {
                let i = free(&mut lanes);
                let tip = commits.iter().find(|x| x.id == *p).cloned().unwrap_or(Commit { id: p.clone(), ..Commit::default() });
                let used: Vec<usize> = lanes.iter().flatten().map(|l| l.color).collect();
                let color = another(color_of(&tip, colors).max(2), &used, colors);
                lanes[i] = Some(Lane { wants: p.clone(), color, mine: false });
                to.push((i, color, false));
            }
        }
        while lanes.last().is_some_and(|l| l.is_none()) {
            lanes.pop();
        }
        rows.push(Row { lane, color, mine, past, from, to });
    }
    rows
}

// ---------------- actions ----------------

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    /// These files (all others stay as they are), these words, and push after it.
    Commit { files: Vec<File>, words: String, push: bool },
    Fetch,
    Pull,
    /// Both sides have new commits, and you agreed to put them together.
    PullMerge,
    Push,
    Switch(Branch),
    NewBranch { name: String, at: Option<String> },
    DeleteBranch(String),
    Merge(String),
    Revert(Commit),
    /// Back to the last commit.
    Undo(File),
    Stash,
    Unstash(String),
    DropStash(String),
    /// Ends a merge or revert that is halfway, as if it never began.
    Stop(&'static str),
}

/// What happened, to say it. Err: why not.
pub fn run(root: &Path, what: &Do) -> Result<String, String> {
    let go = |a: &[&str]| act(root, a, None);
    let quiet = |r: Result<String, String>, say: String| r.map(|_| say);
    match what {
        Do::Commit { files, words, push } => {
            // "Solved" by mistake: git's marks would go into the commit.
            let marked = |f: &&File| conflict(&f.status) && std::fs::read_to_string(root.join(&f.path)).is_ok_and(|t| t.lines().any(|l| l.starts_with("<<<<<<< ") || l.starts_with(">>>>>>> ")));
            if let Some(f) = files.iter().find(marked) {
                return Err(format!("{} still has git's conflict marks (<<<<<<<) in it.", f.name()));
            }
            let mut list = String::new();
            // One whose end git knows already ("git rm", "git mv") is not found by "git add".
            let new: String = files.iter().filter(|f| f.status != "D ").map(|f| format!("{}\0", f.path)).collect();
            for f in files {
                list += &format!("{}\0", f.path);
                if let Some(o) = &f.old {
                    list += &format!("{o}\0");
                }
            }
            let from = ["--pathspec-from-file=-", "--pathspec-file-nul"];
            if !new.is_empty() {
                act(root, &[&["add", "-A"], &from[..]].concat(), Some(&new)).map_err(|e| short_error(&e))?;
            }
            if halfway(root).is_some() {
                // The end of a merge takes all that is ready; git does not allow only some files.
                go(&["commit", "-m", words]).map_err(|e| short_error(&e))?;
            } else {
                act(root, &[&["commit", "--only", "-m", words], &from[..]].concat(), Some(&list)).map_err(|e| short_error(&e))?;
            }
            let n = files.len();
            let done = format!("Committed {n} file{}.", if n == 1 { "" } else { "s" });
            if *push {
                run(root, &Do::Push).map_err(|e| format!("Committed, but not pushed: {e}"))?;
                return Ok(format!("{} And pushed.", done));
            }
            Ok(done)
        }
        Do::Fetch => quiet(go(&["fetch", "--all", "--prune", "--quiet"]), "Looked for news on the server.".into()),
        Do::Pull => match go(&["pull", "--ff-only", "--quiet"]) {
            Ok(_) => Ok("Pulled.".into()),
            Err(e) if e.contains("Not possible to fast-forward") || e.contains("diverging") || e.contains("Diverging") => Err(DIVERGED.into()),
            Err(e) => Err(short_error(&e)),
        },
        Do::PullMerge => match go(&["pull", "--no-rebase", "--no-edit", "--no-ff", "--quiet"]) {
            Ok(_) => Ok("Pulled, and put both sides together.".into()),
            Err(_) if halfway(root).is_some() => Err(CONFLICT.into()),
            Err(e) => Err(short_error(&e)),
        },
        Do::Push => {
            let h = read_head(root, false)?;
            if h.detached {
                return Err("You are on no branch, so there is nothing to push. Make a branch first.".into());
            }
            let r = if h.upstream.is_some() {
                go(&["push", "--quiet"])
            } else {
                let remotes = look(root, &["remote"]).unwrap_or_default();
                let to = remotes.lines().find(|r| *r == "origin").or(remotes.lines().next()).ok_or("This repo has no server to push to.")?;
                go(&["push", "--quiet", "-u", to, "HEAD"])
            };
            match r {
                Ok(_) => Ok("Pushed.".into()),
                Err(e) if e.contains("[rejected]") || e.contains("non-fast-forward") || e.contains("fetch first") => Err("The server has commits that you do not have yet. Pull first.".into()),
                Err(e) => Err(short_error(&e)),
            }
        }
        Do::Switch(b) => {
            let own = b.name.split_once('/').map_or(b.name.as_str(), |x| x.1);
            let has = b.remote && look(root, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{own}")]).is_some();
            let r = if !b.remote { go(&["switch", "--quiet", &b.name]) } else if has { go(&["switch", "--quiet", own]) } else { go(&["switch", "--quiet", "--track", &b.name]) };
            match r {
                Ok(_) => Ok(format!("You are on {} now.", if b.remote { own } else { &b.name })),
                Err(e) if e.contains("would be overwritten") => Err("Files you changed are different there. Commit them or put them aside first.".into()),
                Err(e) => Err(short_error(&e)),
            }
        }
        Do::NewBranch { name, at } => {
            let mut a = vec!["switch", "--quiet", "--no-track", "-c", name.as_str()];
            a.extend(at.as_deref());
            quiet(go(&a).map_err(|e| short_error(&e)), format!("Made {name}. You are on it now."))
        }
        Do::DeleteBranch(n) => match go(&["branch", "-d", "--", n]) {
            Ok(_) => Ok(format!("Deleted {n}.")),
            Err(e) if e.contains("not fully merged") => Err(format!("{n} has commits that are nowhere else, so git keeps it.")),
            Err(e) => Err(short_error(&e)),
        },
        Do::Merge(n) => match go(&["merge", "--no-edit", "--quiet", n]) {
            Ok(_) => Ok(format!("Merged {n}.")),
            Err(_) if halfway(root).is_some() => Err(CONFLICT.into()),
            Err(e) => Err(short_error(&e)),
        },
        Do::Revert(c) => {
            // A merge has two parents: back to how your side was.
            let r = if c.parents.len() > 1 { go(&["revert", "--no-edit", "-m", "1", &c.id]) } else { go(&["revert", "--no-edit", &c.id]) };
            match r {
                Ok(_) => Ok("Made a new commit that takes it back.".into()),
                Err(_) if halfway(root).is_some() => Err(CONFLICT.into()),
                Err(e) => Err(short_error(&e)),
            }
        }
        Do::Undo(f) => {
            if f.status == "??" || f.status.starts_with('A') {
                // Nothing of it is in git: the recycle bin keeps it.
                if f.status != "??" {
                    go(&["rm", "--cached", "--quiet", "-r", "--", &f.path]).map_err(|e| short_error(&e))?;
                }
                return if crate::win::to_recycle_bin(&root.join(&f.path)) { Ok(format!("{} is in the recycle bin.", f.name())) } else { Err(format!("{} could not be moved to the recycle bin.", f.name())) };
            }
            let mut a = vec!["restore", "--source=HEAD", "--staged", "--worktree", "--"];
            a.extend(f.old.as_deref());
            if f.old.is_some() {
                go(&["rm", "--quiet", "-f", "--", &f.path]).map_err(|e| short_error(&e))?;
            } else {
                a.push(&f.path);
            }
            quiet(go(&a).map_err(|e| short_error(&e)), format!("{} is as in the last commit.", f.name()))
        }
        Do::Stash => quiet(go(&["stash", "push", "--include-untracked", "--quiet"]).map_err(|e| short_error(&e)), "Put aside. It is in the list of branches.".into()),
        Do::Unstash(id) => match go(&["stash", "pop", "--quiet", id]) {
            Ok(_) => Ok("Your changes are back.".into()),
            Err(e) if e.contains("would be overwritten") => Err("You changed the same files since then. Commit them first.".into()),
            Err(e) if e.contains("CONFLICT") => Err("Both sides changed the same lines. Solve them in the files marked with “!”. It also stays put aside.".into()),
            Err(e) => Err(short_error(&e)),
        },
        Do::DropStash(id) => quiet(go(&["stash", "drop", "--quiet", id]).map_err(|e| short_error(&e)), "Deleted.".into()),
        Do::Stop(what) => quiet(go(&[what, "--abort"]).map_err(|e| short_error(&e)), "Stopped. Everything is as before.".into()),
    }
}

pub const DIVERGED: &str = "diverged";
pub const CONFLICT: &str = "Both sides changed the same lines. The files marked with “!” need you.";

/// The changes of these files as text for Claude, not too long.
pub fn diff_for_words(root: &Path, files: &[File]) -> String {
    let mut a = vec!["diff", "HEAD", "--no-color", "--no-ext-diff", "-U2", "-M", "--"];
    a.extend(files.iter().filter(|f| f.status != "??").map(|f| f.path.as_str()));
    let mut t = if a.len() > 7 { look(root, &a).unwrap_or_default() } else { String::new() };
    for f in files.iter().filter(|f| f.status == "??").take(20) {
        t += &format!("\nnew file {}\n", f.path);
        let p = root.join(&f.path);
        if p.metadata().is_ok_and(|m| m.is_file() && m.len() < 40_000) {
            t += &std::fs::read_to_string(p).unwrap_or_default().chars().take(3000).collect::<String>();
        }
    }
    t.chars().take(60_000).collect()
}

/// Can a branch have this name? (git's rules that people meet.)
pub fn good_name(n: &str) -> bool {
    !n.is_empty()
        && n.len() < 200
        && !n.starts_with(['-', '/', '.'])
        && !n.ends_with(['/', '.'])
        && !n.ends_with(".lock")
        && !n.contains("..")
        && !n.contains("//")
        && !n.contains("/.")
        && !n.contains("@{")
        && n != "@"
        && n != "HEAD"
        && !n.contains(|c: char| c.is_control() || c.is_whitespace() || "~^:?*[\\".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(id: &str, parents: &str, refs: &str) -> Commit {
        Commit { id: id.into(), parents: parents.split_whitespace().map(String::from).collect(), refs: read_refs(refs), ..Commit::default() }
    }

    #[test]
    fn lines_of_a_merge() {
        // e merges d into main: a - b - e, a - c - d - e. You are on main.
        let all = [c("e", "b d", "HEAD -> refs/heads/main"), c("d", "c", "refs/heads/cart"), c("c", "a", ""), c("b", "a", ""), c("a", "", "")];
        let g = graph(&all, 6);
        assert_eq!(g.iter().map(|r| r.lane).collect::<Vec<_>>(), [0, 1, 1, 0, 0]);
        assert_eq!((g[0].color, g[0].to.len()), (0, 2));
        assert!(g[1].color != 0 && g[1].color == g[0].to[1].1 && g[1].color == g[2].color);
        assert!(g[0].mine && g[3].mine && g[4].mine && !g[1].mine && !g[2].mine);
        assert_eq!(g[4].from.len(), 2, "both lines end in the first commit");
        assert_eq!(g[1].past, [(0, 0, true)]);
        assert!(g[4].to.is_empty() && g[4].past.is_empty());
    }

    #[test]
    fn a_branch_from_main() {
        // You are on login (l2 - l1 - a); main went on (m - a).
        let all = [c("l2", "l1", "HEAD -> refs/heads/login"), c("m", "a", "refs/heads/main, refs/remotes/origin/main"), c("l1", "a", ""), c("a", "", "")];
        let g = graph(&all, 6);
        assert_eq!(g.iter().map(|r| r.lane).collect::<Vec<_>>(), [0, 1, 0, 1], "the first commit is on main's line");
        assert!(g[0].mine && g[2].mine && !g[1].mine && !g[3].mine);
        assert_eq!((g[1].color, g[3].color), (0, 0));
        // Nobody worked on main meanwhile: one line, and the light ends where main is.
        let one = [c("l2", "l1", "HEAD -> refs/heads/login"), c("l1", "m", ""), c("m", "a", "refs/heads/main"), c("a", "", "")];
        let g = graph(&one, 6);
        assert_eq!(g.iter().map(|r| (r.lane, r.color, r.mine)).collect::<Vec<_>>(), [(0, 1, true), (0, 1, true), (0, 0, false), (0, 0, false)]);
        assert_eq!(g[2].from, [(0, 1, true)]);
        // Nothing breaks when the log ends in the middle, or has strange ids.
        assert_eq!(graph(&all[..2], 6).len(), 2);
        assert!(graph(&[], 6).is_empty());
    }

    #[test]
    fn many_heads_do_no_harm() {
        let all: Vec<Commit> = (0..60).map(|i| c(&format!("h{i}"), if i % 3 == 0 { "x y z" } else { "x" }, "")).chain([c("x", "y", ""), c("y", "", ""), c("z", "", "")]).collect();
        let g = graph(&all, 6);
        assert!(g.iter().all(|r| r.color < 6) && g.len() == 63);
        assert!(g[62].past.is_empty() && g[62].to.is_empty());
    }

    #[test]
    fn reads_status() {
        let h = read_status("## fix/login...origin/fix/login [ahead 2, behind 1]\0 M a.rs\0R  new.rs\0old.rs\0?? dir/\0UU both.rs\0");
        assert_eq!((h.branch.as_str(), h.upstream.as_deref(), h.ahead, h.behind), ("fix/login", Some("origin/fix/login"), 2, 1));
        assert_eq!(h.files.iter().map(|f| f.letter()).collect::<String>(), "MRN!");
        assert_eq!((h.files[1].old.as_deref(), h.files[2].name()), (Some("old.rs"), "dir"));
        assert_eq!(read_status("## No commits yet on main\0").branch, "main");
        assert!(read_status("## HEAD (no branch)\0").detached);
        assert_eq!(read_status("## main\0").upstream, None);
    }

    #[test]
    fn names_and_errors() {
        assert!(good_name("fix/login-2") && good_name("ümlaut"));
        for n in ["", "-x", "a b", "a..b", "a/", "x.lock", "a~1", "HEAD", "a\\b", "/a", "a/.b"] {
            assert!(!good_name(n), "{n}");
        }
        assert_eq!(short_error("hint: x\nfatal: not a thing\n"), "Not a thing");
        assert_eq!(short_error(""), "Git gave no reason");
    }

    /// Real little repos. What counts here is in their own config.
    #[test]
    fn a_whole_day_with_git() {
        let base = std::env::temp_dir().join(format!("grace-git-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (web, api, server) = (base.join("shop/web"), base.join("shop/api"), base.join("server.git"));
        for d in [&web, &api, &server, &base.join("shop/node_modules/x/.git")] {
            std::fs::create_dir_all(d).unwrap();
        }
        let git = |d: &Path, a: &[&str]| act(d, a, None).unwrap_or_else(|e| panic!("{a:?}: {e}"));
        git(&server, &["init", "--bare", "-q", "-b", "main"]);
        for (d, n) in [(&web, "Mira"), (&api, "Jon")] {
            git(d, &["init", "-q", "-b", "main"]);
            for (k, v) in [("user.name", n), ("user.email", "x@shop.example"), ("commit.gpgsign", "false"), ("core.autocrlf", "false"), ("core.hooksPath", "none")] {
                git(d, &["config", k, v]);
            }
        }
        // The folder has no repo itself, but two inside. Each has its own name.
        let repos = find_repos(&base.join("shop"));
        assert_eq!(repos.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["api", "web"]);
        // From inside a repo: that one.
        std::fs::create_dir_all(web.join("src")).unwrap();
        assert_eq!(find_repos(&web.join("src"))[0].path, web);
        let read = |d: &Path| read_state(d, 50, None).unwrap();
        assert_eq!((read(&web).me.0, read(&api).me.0), ("Mira".into(), "Jon".into()));
        assert_eq!((read(&web).commits.len(), read(&web).head.branch), (0, "main".into()));

        // Only the ticked files go in, also in the very first commit.
        std::fs::write(web.join("a.txt"), "one\n").unwrap();
        std::fs::write(web.join("b [1].txt"), "two\n").unwrap();
        let file = |d: &Path, p: &str| read_head(d, true).unwrap().files.into_iter().find(|f| f.path == p).unwrap_or_else(|| panic!("{p} is not changed"));
        run(&web, &Do::Commit { files: vec![file(&web, "b [1].txt")], words: "-first \"words\"\n\nmore".into(), push: false }).unwrap();
        let s = read(&web);
        assert_eq!((s.commits.len(), s.commits[0].words.as_str(), s.commits[0].who.as_str()), (1, "-first \"words\"", "Mira"));
        assert_eq!(s.head.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["a.txt"]);
        let d = read_details(&web, &s.commits[0]);
        assert_eq!((d.body.as_str(), d.files), ("more", vec![("b [1].txt".into(), Some((1, 0)))]));
        assert!(commit_diff(&web, None, &s.commits[0].id, "b [1].txt").unwrap().contains("+two"));

        // Push without a server says so. Then with one, and the branch gets its place there.
        assert!(run(&web, &Do::Push).unwrap_err().contains("no server"));
        git(&web, &["remote", "add", "origin", &server.to_string_lossy()]);
        run(&web, &Do::Commit { files: vec![file(&web, "a.txt")], words: "second".into(), push: true }).unwrap();
        assert_eq!(read(&web).head.upstream.as_deref(), Some("origin/main"));

        // A branch, and back. Its colour of the graph is not main's.
        run(&web, &Do::NewBranch { name: "fix/x".into(), at: None }).unwrap();
        std::fs::write(web.join("a.txt"), "one\nfix\n").unwrap();
        assert_eq!(file(&web, "a.txt").lines, Some((1, 0)));
        run(&web, &Do::Commit { files: vec![file(&web, "a.txt")], words: "fix".into(), push: false }).unwrap();
        let s = read(&web);
        assert!(matches!(&s.commits[0].refs[..], [Ref::Here(b)] if b == "fix/x"));
        let main = s.branches.iter().find(|b| b.name == "main").unwrap().clone();
        assert!(main.merged && s.branches[0].here);
        // One branch alone, one from a server, and one that does not exist: all of them then.
        let only = |b: &str| { let s = read_state(&web, 50, Some(b)).unwrap(); (s.commits.len(), s.only) };
        assert_eq!([only("main"), only("origin/main"), only("fix/x")], [(2, Some("main".into())), (2, Some("origin/main".into())), (3, Some("fix/x".into()))]);
        assert_eq!([only("gone"), only("--all")], [(3, None), (3, None)]);
        run(&web, &Do::Switch(main.clone())).unwrap();
        assert!(run(&web, &Do::DeleteBranch("fix/x".into())).unwrap_err().contains("nowhere else"));

        // Someone else pushes. Both have news: git asks, and the same line makes a conflict.
        let other = base.join("other");
        git(&base, &["clone", "-q", &server.to_string_lossy(), "other"]);
        git(&other, &["config", "user.name", "Jon"]);
        git(&other, &["config", "user.email", "j@shop.example"]);
        git(&other, &["config", "commit.gpgsign", "false"]);
        std::fs::write(other.join("a.txt"), "theirs\n").unwrap();
        run(&other, &Do::Commit { files: vec![file(&other, "a.txt")], words: "theirs".into(), push: true }).unwrap();
        std::fs::write(web.join("a.txt"), "ours\n").unwrap();
        run(&web, &Do::Commit { files: vec![file(&web, "a.txt")], words: "ours".into(), push: false }).unwrap();
        assert!(run(&web, &Do::Push).unwrap_err().contains("Pull first"));
        assert_eq!(run(&web, &Do::Pull).unwrap_err(), DIVERGED);
        assert_eq!(run(&web, &Do::PullMerge).unwrap_err(), CONFLICT);
        let s = read(&web);
        assert_eq!((s.halfway, s.head.files[0].letter()), (Some("merge"), '!'));
        run(&web, &Do::Stop("merge")).unwrap();
        assert_eq!((read(&web).halfway, std::fs::read_to_string(web.join("a.txt")).unwrap().as_str()), (None, "ours\n"));
        run(&web, &Do::PullMerge).unwrap_err();
        std::fs::write(web.join("a.txt"), "both\n").unwrap();
        run(&web, &Do::Commit { files: vec![file(&web, "a.txt")], words: "together".into(), push: true }).unwrap();
        let s = read(&web);
        assert_eq!((s.commits[0].parents.len(), s.halfway, s.head.ahead), (2, None, 0));

        // Take a commit back, undo a file, put work aside.
        run(&web, &Do::Revert(s.commits[0].clone())).unwrap();
        assert_eq!(std::fs::read_to_string(web.join("a.txt")).unwrap(), "ours\n");
        std::fs::write(web.join("a.txt"), "oops\n").unwrap();
        run(&web, &Do::Undo(file(&web, "a.txt"))).unwrap();
        assert_eq!(std::fs::read_to_string(web.join("a.txt")).unwrap(), "ours\n");
        std::fs::write(web.join("a.txt"), "later\n").unwrap();
        run(&web, &Do::Stash).unwrap();
        let s = read(&web);
        assert_eq!((s.head.files.len(), s.stashes.len()), (0, 1));
        run(&web, &Do::Unstash(s.stashes[0].0.clone())).unwrap();
        assert_eq!(std::fs::read_to_string(web.join("a.txt")).unwrap(), "later\n");
        assert!(diff_for_words(&web, &read(&web).head.files).contains("+later"));

        // A renamed file goes in as one.
        run(&web, &Do::Undo(file(&web, "a.txt"))).unwrap();
        git(&web, &["mv", "a.txt", "c.txt"]);
        let f = file(&web, "c.txt");
        assert_eq!((f.letter(), f.old.as_deref()), ('R', Some("a.txt")));
        run(&web, &Do::Commit { files: vec![f], words: "rename".into(), push: false }).unwrap();
        assert!(read(&web).head.files.is_empty());
        git(&web, &["rm", "-q", "c.txt"]);
        run(&web, &Do::Commit { files: vec![file(&web, "c.txt")], words: "gone".into(), push: false }).unwrap();
        assert!(read(&web).head.files.is_empty());
        let old = print_of(&web);
        run(&web, &Do::NewBranch { name: "z".into(), at: Some(read(&web).commits[2].id.clone()) }).unwrap();
        assert_ne!(old, print_of(&web));
        let _ = std::fs::remove_dir_all(&base);
    }
}
