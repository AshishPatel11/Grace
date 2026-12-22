//! Open any file of the project by typing a part of its name: Ctrl+P (or the ⌄ menu next to +).
//!
//! With nothing typed it lists what changed since the last commit (what Claude just worked
//! on), then the files you opened before. Then type: "log for" finds LoginForm.tsx,
//! "app.rs:120" opens at line 120, and a pasted full path opens any file on this PC.
//! Enter opens it, Ctrl+Enter puts it in the chat as an @mention.
//!
//! Where the list comes from: git (`git ls-files`: it knows what is ignored), on background
//! threads each time the box opens. A folder without git is walked, up to a limit. The list
//! is freed when the box closes, so it costs no RAM the rest of the time.
//!
//! The window's own thread never asks the disk if a file exists: a network drive that is away
//! can take 20 seconds to say no, and Grace would stand still.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::Instant;

use crate::app::App;
use crate::changes::{changed_files, repo_root, Changed};
use crate::layout::Rect;
use crate::theme::*;

/// Rows shown at once in the box.
const ROWS: usize = 10;
/// Results listed at most.
const MAX_HITS: usize = 200;
const MAX_RECENT: usize = 40;
/// Folders without git: files listed at most, and folders not looked into.
const MAX_WALK: usize = 20_000;
const SKIP: &[&str] = &[
    ".git", "node_modules", "target", "dist", "build", "out", ".next", ".nuxt", ".venv", "venv", "__pycache__", ".cache", "vendor", "bin", "obj", "appdata",
    "$recycle.bin", "system volume information", ".gradle", ".idea",
];

// ---------------- the list of files ----------------

/// Every file of a project, as one text (a String for each of 60,000 files would waste RAM).
#[derive(Default)]
struct Files {
    /// Paths from the project's folder, with "/", one after the other.
    names: String,
    /// The same in small letters (only A-Z change, so every byte keeps its place).
    low: String,
    /// Where each path ends.
    ends: Vec<u32>,
    /// Which letters are in each path (see `letters`): most files are ruled out by this alone.
    has: Vec<u32>,
}

/// One bit for each of a-z, one for digits, one for "/", one for ".".
fn letters(low: &[u8]) -> u32 {
    low.iter().fold(0, |m, b| {
        m | match b {
            b'a'..=b'z' => 1 << (b - b'a'),
            b'0'..=b'9' => 1 << 26,
            b'/' => 1 << 27,
            b'.' => 1 << 28,
            _ => 0,
        }
    })
}

/// The first place of `w` in `s`. (Faster than `str::find` for texts as short as a path.)
fn find_in(s: &[u8], w: &[u8]) -> Option<usize> {
    let first = *w.first()?;
    (0..(s.len() + 1).checked_sub(w.len())?).find(|&i| s[i] == first && &s[i..i + w.len()] == w)
}

impl Files {
    fn push(&mut self, path: &str) {
        self.names.push_str(path);
        self.ends.push(self.names.len() as u32);
    }

    fn finish(mut self) -> Files {
        self.names.shrink_to_fit();
        self.ends.shrink_to_fit();
        self.low = self.names.to_ascii_lowercase();
        self.has = (0..self.len()).map(|i| letters(self.low[self.span(i)].as_bytes())).collect();
        self
    }

    fn len(&self) -> usize {
        self.ends.len()
    }

    fn span(&self, i: usize) -> std::ops::Range<usize> {
        let a = if i == 0 { 0 } else { self.ends[i - 1] as usize };
        a..self.ends[i] as usize
    }
}

/// A file that differs from the last commit.
struct Edit {
    path: String,
    lines: Option<(u32, u32)>,
    /// Deleted: there is nothing to open.
    gone: bool,
}

/// git's list (sorted by path) with one entry per file. Git's "D" can also mean "only taken
/// out of git" or a merge conflict, so for those the disk decides (`on_disk`).
fn edits(list: Vec<Changed>, on_disk: impl Fn(&str) -> bool) -> Vec<Edit> {
    let mut out: Vec<Edit> = Vec::with_capacity(list.len());
    // A path with "/" at the end is a git repo inside this one, not a file.
    for c in list.into_iter().filter(|c| !c.path.ends_with('/')) {
        if let Some(twin) = out.last_mut().filter(|e| e.path == c.path) {
            // "D " and "??": taken out of git, and still there.
            twin.lines = twin.lines.or(c.lines);
            continue;
        }
        let gone = c.status.contains('D') && !on_disk(&c.path);
        out.push(Edit { path: c.path, lines: c.lines, gone });
    }
    out
}

/// In `Found::marks`: opened before. The other bits: 0, or a place in `Found::changed` + 1.
const OPENED: u32 = 1 << 31;

/// What is known about each file of the list, so a search only has to look at a number.
fn marks(files: &Files, changed: &[Edit], opened: &[String]) -> Vec<u32> {
    let at: HashMap<&str, u32> = changed.iter().enumerate().map(|(i, e)| (e.path.as_str(), i as u32 + 1)).collect();
    let opened: HashSet<&str> = opened.iter().map(|s| s.as_str()).collect();
    (0..files.len())
        .map(|i| {
            let rel = &files.names[files.span(i)];
            at.get(rel).copied().unwrap_or(0) | if opened.contains(rel) { OPENED } else { 0 }
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Gone,
    File,
    Folder,
}

/// Filled by the background threads.
#[derive(Default)]
struct Found {
    files: Option<Arc<Files>>,
    changed: Option<Arc<Vec<Edit>>>,
    /// One for each file (see `marks`).
    marks: Vec<u32>,
    /// What the disk said about whole paths, and the paths still to ask, per drive.
    there: HashMap<String, Kind>,
    asking: HashMap<String, Vec<String>>,
    /// Grows on every change, so the open box knows to search again.
    version: u64,
}

type Shared = Arc<Mutex<Found>>;

fn git(root: &Path, args: &[&str]) -> Option<String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The files git knows and the new ones, then single files it ignores (".env"), but not
/// what is inside ignored folders (node_modules). None: git is not there or did not answer.
fn git_files(root: &Path) -> Option<Files> {
    let known = git(root, &["ls-files", "-co", "--exclude-standard", "-z"])?;
    let ignored = git(root, &["ls-files", "-oi", "--exclude-standard", "--directory", "-z"]).unwrap_or_default();
    let mut f = Files::default();
    let mut last = "";
    for p in known.split('\0').chain(ignored.split('\0').filter(|p| !p.ends_with('/')).take(2000)) {
        // A file with a merge conflict is listed up to three times.
        if !p.is_empty() && p != last {
            f.push(p);
        }
        last = p;
    }
    Some(f.finish())
}

/// Every file below `root`, near ones first, without the folders in `SKIP`. `go`: asked now
/// and then, false = nobody waits for the answer any more.
fn walk(root: &Path, max: usize, go: impl Fn() -> bool) -> Files {
    let mut f = Files::default();
    let mut todo = std::collections::VecDeque::from([(root.to_path_buf(), String::new())]);
    while let Some((dir, rel)) = todo.pop_front() {
        if !go() {
            break;
        }
        let Ok(list) = std::fs::read_dir(&dir) else { continue };
        for e in list.flatten() {
            let Ok(kind) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            if kind.is_dir() {
                if !SKIP.contains(&name.to_ascii_lowercase().as_str()) {
                    todo.push_back((e.path(), format!("{rel}{name}/")));
                }
            } else if kind.is_file() {
                f.push(&format!("{rel}{name}"));
                if f.len() >= max {
                    return f.finish();
                }
            }
        }
    }
    f.finish()
}

/// Puts in the files, or what changed. The two are matched here, not while you type.
fn put(to: &Weak<Mutex<Found>>, files: Option<Arc<Files>>, changed: Option<Arc<Vec<Edit>>>, opened: &[String]) {
    loop {
        // None: the box is closed.
        let Some(to) = to.upgrade() else { return };
        let Ok((f, c)) = to.lock().map(|l| (files.clone().or(l.files.clone()), changed.clone().or(l.changed.clone()))) else { return };
        let m = f.as_ref().map(|f| marks(f, c.as_ref().map_or(&[], |c| c), opened)).unwrap_or_default();
        let Ok(mut l) = to.lock() else { return };
        if (l.files.is_some() && f.is_none()) || (l.changed.is_some() && c.is_none()) {
            continue; // the other part came in just now
        }
        (l.files, l.changed, l.marks) = (f, c, m);
        l.version += 1;
        break;
    }
    crate::pane::redraw_soon();
}

/// Reads the list on background threads and draws again when a part is there. `opened`: the
/// files of this project that were opened before.
fn load(root: PathBuf, is_git: bool, to: &Shared, opened: Vec<String>) {
    // The threads do not keep the list alive: it goes when the box closes.
    let (r, t, o) = (root.clone(), Arc::downgrade(to), opened.clone());
    let _ = std::thread::Builder::new().name("file-list".into()).spawn(move || {
        let files = is_git.then(|| git_files(&r)).flatten().unwrap_or_else(|| walk(&r, MAX_WALK, || t.strong_count() > 0));
        put(&t, Some(Arc::new(files)), None, &o);
    });
    if is_git {
        let t = Arc::downgrade(to);
        let _ = std::thread::Builder::new().name("file-changes".into()).spawn(move || {
            let list = edits(changed_files(&root).unwrap_or_default(), |p| root.join(p).symlink_metadata().is_ok());
            put(&t, None, Some(Arc::new(list)), &opened);
        });
    } else if let Ok(mut l) = to.lock() {
        l.changed = Some(Arc::default());
    }
}

/// "c:" or "\\server\share": what is slow or away as one.
fn drive_of(path: &str) -> String {
    match path.strip_prefix("\\\\") {
        Some(p) => p.splitn(3, '\\').take(2).collect::<Vec<_>>().join("\\"),
        None => path.chars().take(2).collect(),
    }
    .to_lowercase()
}

/// Asks the disk about these paths, on one background thread per drive. The newest first.
fn ask(to: &Shared, paths: &[String]) {
    let Ok(mut l) = to.lock() else { return };
    for p in paths.iter().filter(|p| !p.is_empty()) {
        if l.there.contains_key(p) {
            continue;
        }
        let drive = drive_of(p);
        if let Some(q) = l.asking.get_mut(&drive) {
            q.retain(|x| x != p);
            q.push(p.clone());
            continue;
        }
        l.asking.insert(drive.clone(), vec![p.clone()]);
        let t = Arc::downgrade(to);
        let _ = std::thread::Builder::new().name("file-there".into()).spawn(move || loop {
            let next = || {
                let to = t.upgrade()?;
                let mut l = to.lock().ok()?;
                let p = l.asking.get_mut(&drive)?.pop();
                if p.is_none() {
                    l.asking.remove(&drive);
                }
                p
            };
            let Some(p) = next() else { return };
            let kind = match std::fs::metadata(&p) {
                Ok(m) if m.is_dir() => Kind::Folder,
                Ok(_) => Kind::File,
                // It is there, only not for you: opening it says so.
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Kind::File,
                Err(_) => Kind::Gone,
            };
            let Some(to) = t.upgrade() else { return };
            if let Ok(mut l) = to.lock() {
                l.there.insert(p, kind);
                l.version += 1;
            }
            crate::pane::redraw_soon();
        });
    }
}

// ---------------- files opened before ----------------

fn recent_path() -> PathBuf {
    crate::config::data_dir().join("recent_files.json")
}

fn load_recent() -> Vec<String> {
    std::fs::read_to_string(recent_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Puts a file first in the list of files opened before.
pub fn remember(path: &str) {
    let mut list = load_recent();
    list.retain(|p| !p.eq_ignore_ascii_case(path));
    list.insert(0, path.to_string());
    list.truncate(MAX_RECENT);
    if let Ok(s) = serde_json::to_string_pretty(&list) {
        let _ = std::fs::write(recent_path(), s);
    }
}

// ---------------- what you typed ----------------

/// "app.rs:120" -> ("app.rs", 120). Also ":120:7", "(120,7)" (compilers), "#L120" (GitHub),
/// and "app.rs:" while the number is still being typed.
fn split_line(q: &str) -> (&str, Option<u32>) {
    let q = q.trim();
    let num = |s: &str| s.parse::<u32>().ok().filter(|_| s.bytes().all(|b| b.is_ascii_digit()));
    if let Some((p, l)) = q.rsplit_once("#L") {
        if let Some(n) = num(l.split(['-', 'C']).next().unwrap_or(l)) {
            return (p, Some(n));
        }
    }
    if let Some((p, l)) = q.strip_suffix(')').and_then(|r| r.rsplit_once('(')) {
        if let Some(n) = num(l.split(',').next().unwrap_or(l)) {
            return (p, Some(n));
        }
    }
    let Some((p, l)) = q.rsplit_once(':') else { return (q, None) };
    if l.is_empty() {
        // Not the ":" of a drive.
        return if p.len() > 1 { (p, None) } else { (q, None) };
    }
    let Some(n) = num(l) else { return (q, None) };
    match p.rsplit_once(':') {
        Some((p2, l2)) if num(l2).is_some() => (p2, num(l2)),
        _ => (p, Some(n)),
    }
}

/// A whole path, as Explorer's "Copy as path" gives it (with or without quotes). It may not
/// exist: the disk is asked in the background.
fn full_path(q: &str) -> Option<String> {
    let q = q.trim().trim_matches('"');
    let b = q.as_bytes();
    let drive = b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/');
    let share = q.starts_with("\\\\") && q[2..].matches('\\').count() >= 2;
    (drive || share).then(|| q.replace('/', "\\"))
}

/// Does a word start at byte `i`? After a sign ("my-file"), or a big letter in "LoginForm".
fn edge(name: &[u8], i: usize) -> bool {
    i == 0 || !name[i - 1].is_ascii_alphanumeric() || (name[i].is_ascii_uppercase() && !name[i - 1].is_ascii_uppercase()) || (name[i].is_ascii_digit() && !name[i - 1].is_ascii_digit())
}

/// The letters of `w` in `s`, in order but not together ("lgf" in "LoginForm"). None when
/// most of them are inside words: that is not what you meant.
fn loose(w: &[u8], s: &[u8], low: &[u8]) -> Option<i32> {
    let mut all = low.iter();
    if w.len() < 2 || !w.iter().all(|c| all.any(|x| x == c)) {
        return None;
    }
    let (mut at, mut good) = (0, 0);
    for (k, c) in w.iter().enumerate() {
        let rest = at..low.len();
        if k > 0 && low.get(at) == Some(c) {
            good += 1;
            at += 1;
            continue;
        }
        let word = rest.clone().find(|&i| low[i] == *c && edge(s, i));
        let i = match word {
            Some(i) => {
                good += 1;
                i
            }
            None => rest.clone().find(|&i| low[i] == *c)?,
        };
        at = i + 1;
    }
    (good * 3 >= w.len() * 2).then(|| 40 + 100 * good as i32 / w.len() as i32)
}

/// How well one word fits a path, and where it is in it. Bigger is better: the file's name
/// beats its folders, a whole word beats a part, a part beats loose letters.
fn rate(w: &str, path: &str, low: &str, name_at: usize) -> Option<(i32, Option<(usize, usize)>)> {
    let (s, name) = (path.as_bytes(), &low[name_at..]);
    if let Some(p) = find_in(name.as_bytes(), w.as_bytes()) {
        let rest = &name[p + w.len()..];
        // At the start of a word if it is anywhere there ("form" in "platform-form.ts").
        let p = if edge(s, name_at + p) { p } else { name.match_indices(w).map(|m| m.0).find(|&q| edge(s, name_at + q)).unwrap_or(p) };
        let score = match (p == 0, edge(s, name_at + p)) {
            (true, _) if rest.is_empty() => 1000,
            (true, _) if rest.starts_with('.') => 950,
            (true, _) => 800,
            (_, true) => 650,
            _ => 450,
        };
        return Some((score, Some((name_at + p, name_at + p + w.len()))));
    }
    let mut from = 0;
    let mut dir = None;
    while let Some(p) = find_in(&low.as_bytes()[from..], w.as_bytes()) {
        // The last one: the folder nearest to the file.
        dir = Some(from + p);
        from += p + 1;
    }
    if let Some(p) = dir {
        let end = low.as_bytes().get(p + w.len());
        let score = match (p == 0 || s[p - 1] == b'/', end) {
            (true, Some(b'/')) => 400,
            (true, _) => 350,
            _ => 250,
        };
        return Some((score, Some((p, p + w.len()))));
    }
    loose(w.as_bytes(), &s[name_at..], name.as_bytes())
        .map(|x| x + 60)
        .or_else(|| loose(w.as_bytes(), s, low.as_bytes()))
        .map(|x| (x, None))
}

/// How well a path fits all words (each must be in it); shorter paths win between equals.
fn score(words: &[String], path: &str, low: &str) -> Option<i32> {
    let name_at = path.rfind('/').map_or(0, |i| i + 1);
    let mut sum = 0;
    for w in words {
        sum += rate(w, path, low, name_at)?.0;
    }
    let (name, dirs) = (path.len() - name_at, path[..name_at].matches('/').count());
    Some(sum * 16 / words.len().max(1) as i32 - (name.min(80) * 4 + dirs * 6 + path.len().min(240) / 8) as i32)
}

fn words(q: &str) -> Vec<String> {
    let q = q.trim_matches('"').replace('\\', "/").to_ascii_lowercase();
    q.split_whitespace().map(|w| w.trim_start_matches("./").to_string()).filter(|w| !w.is_empty()).collect()
}

/// What the end of a row says about its file.
#[derive(Clone, Debug, PartialEq)]
enum Note {
    None,
    /// Changed since the last commit: lines added and removed (None = a new or binary file).
    Changed(Option<(u32, u32)>),
    Recent,
    /// A path you pasted.
    Path,
}

#[derive(Clone, Debug)]
struct Hit {
    /// As shown: from the project's folder, with "/".
    shown: String,
    full: String,
    note: Note,
}

/// `path` from the project's folder on, when it is in there. With "/".
fn inside(root: &Path, path: &str) -> Option<String> {
    let home = format!("{}\\", root.to_string_lossy().trim_end_matches('\\'));
    path.get(..home.len()).filter(|h| h.eq_ignore_ascii_case(&home) && path.len() > home.len())?;
    Some(path[home.len()..].replace('\\', "/"))
}

/// The rows for what is typed.
fn search(f: &Found, root: &Path, recent: &[String], q: &str) -> Vec<Hit> {
    let full = |rel: &str| root.join(rel.replace('/', "\\")).to_string_lossy().into_owned();
    if let Some(p) = full_path(q) {
        let there = f.there.get(&p) == Some(&Kind::File);
        return there.then(|| Hit { shown: p.replace('\\', "/"), full: p, note: Note::Path }).into_iter().collect();
    }
    let words = words(q);
    let changed: &[Edit] = f.changed.as_ref().map_or(&[], |c| c);
    // What a file's mark says (none: the list is only just coming in).
    let mark = |i: usize| f.marks.get(i).copied().unwrap_or(0);
    let edit = |m: u32| changed.get((m & !OPENED).wrapping_sub(1) as usize);
    // Files opened before: the ones of this project by their path in it, the others whole.
    // One that turned out to be gone is left out.
    let recent: Vec<(String, &String)> =
        recent.iter().filter(|p| f.there.get(*p) != Some(&Kind::Gone)).map(|p| (inside(root, p).unwrap_or_else(|| p.replace('\\', "/")), p)).collect();
    if words.is_empty() {
        let there = changed.iter().filter(|c| !c.gone).take(MAX_HITS);
        let mut out: Vec<Hit> = there.map(|c| Hit { shown: c.path.clone(), full: full(&c.path), note: Note::Changed(c.lines) }).collect();
        // This project's first.
        let (here, elsewhere): (Vec<_>, Vec<_>) = recent.iter().partition(|(r, p)| r.len() < p.len());
        let old = here.into_iter().chain(elsewhere).filter(|(r, _)| !changed.iter().any(|c| c.path == *r));
        out.extend(old.map(|(r, p)| Hit { shown: r.clone(), full: p.to_string(), note: Note::Recent }));
        if let (true, Some(files)) = (out.len() < ROWS, &f.files) {
            // Little to show (a new project): its first files.
            for i in 0..files.len().min(MAX_HITS) {
                let rel = &files.names[files.span(i)];
                if !edit(mark(i)).is_some_and(|c| c.gone) && !out.iter().any(|h| h.shown == rel) {
                    out.push(Hit { shown: rel.into(), full: full(rel), note: Note::None });
                }
            }
        }
        out.truncate(MAX_HITS);
        return out;
    }
    // Nothing yet from another project either: it would be the first row for a moment.
    let Some(files) = &f.files else { return Vec::new() };
    // (score, which file): files of the list, then (from `far` up) files from elsewhere.
    let mut best: Vec<(i32, usize)> = Vec::new();
    let far = usize::MAX / 2;
    {
        let need = letters(words.concat().as_bytes());
        let part = |range: std::ops::Range<usize>| -> Vec<(i32, usize)> {
            let fits = |i: usize| {
                let r = files.span(i);
                let s = score(&words, &files.names[r.clone()], &files.low[r])?;
                // Between files that fit about as well, the ones being worked on come first.
                let m = mark(i);
                match edit(m) {
                    Some(c) if c.gone => None,
                    Some(_) => Some((s + 400, i)),
                    None => Some((s + if m & OPENED != 0 { 250 } else { 0 }, i)),
                }
            };
            range.filter(|i| files.has[*i] & need == need).filter_map(fits).collect()
        };
        if files.len() < 8000 {
            best = part(0..files.len());
        } else {
            // A big project: four threads, each a quarter.
            let step = files.len().div_ceil(4);
            std::thread::scope(|s| {
                let jobs: Vec<_> = (0..4).map(|k| s.spawn(move || part(k * step..((k + 1) * step).min(files.len())))).collect();
                jobs.into_iter().for_each(|j| best.extend(j.join().unwrap_or_default()));
            });
        }
    }
    for (i, (r, p)) in recent.iter().enumerate() {
        if r.len() == p.len() {
            // By its name and folder only: a long path has nearly every letter somewhere.
            let near = &r[r.rmatch_indices('/').nth(1).map_or(0, |m| m.0 + 1)..];
            if let Some(s) = score(&words, near, &near.to_ascii_lowercase()) {
                best.push((s - 800, far + i));
            }
        }
    }
    let order = |a: &(i32, usize), b: &(i32, usize)| b.0.cmp(&a.0).then(a.1.cmp(&b.1));
    if best.len() > MAX_HITS {
        best.select_nth_unstable_by(MAX_HITS, order);
        best.truncate(MAX_HITS);
    }
    best.sort_unstable_by(order);
    let hit = |i: usize| {
        if i >= far {
            let (r, p) = &recent[i - far];
            return Hit { shown: r.clone(), full: p.to_string(), note: Note::Recent };
        }
        let rel = &files.names[files.span(i)];
        let note = match edit(mark(i)) {
            Some(c) => Note::Changed(c.lines),
            None if mark(i) & OPENED != 0 => Note::Recent,
            None => Note::None,
        };
        Hit { shown: rel.into(), full: full(rel), note }
    };
    best.into_iter().map(|(_, i)| hit(i)).collect()
}

/// How a file is named in a chat: "@src/app.rs ". From the chat's own folder when it is in it.
pub fn mention(path: &str, chat_dir: Option<&str>, line: Option<u32>) -> String {
    let home = chat_dir.map(|d| format!("{}\\", d.replace('/', "\\").trim_end_matches('\\')));
    let inside = home.filter(|h| path.len() > h.len() && path.is_char_boundary(h.len()) && path[..h.len()].eq_ignore_ascii_case(h));
    let p = inside.map_or(path, |h| &path[h.len()..]).replace('\\', "/");
    let at = if p.contains(' ') { format!("@\"{p}\" ") } else { format!("@{p} ") };
    match line {
        Some(l) => format!("{at}(line {l}) "),
        None => at,
    }
}

// ---------------- the box ----------------

pub struct FindFile {
    query: String,
    sel: usize,
    top: usize,
    hits: Vec<Hit>,
    root: PathBuf,
    recent: Vec<String>,
    found: Shared,
    /// The version of `found` that `hits` came from.
    seen: u64,
    /// Enter was pressed before the list was there, or a file was picked and the disk has not
    /// answered yet: (with Ctrl, the file). It goes on when the answer is there.
    waiting: Option<(bool, Option<Hit>)>,
    /// Rows drawn in the last frame: (rect, index in `hits`). Empty after `hits` changed.
    rows: Vec<(Rect, usize)>,
    /// How many rows fit in the window (from the last frame).
    fits: usize,
    card: Rect,
    /// Where the mouse was when the keys last moved the choice: until it moves, it does
    /// not take the choice back.
    mouse: (f32, f32),
    /// How long the last search took (milliseconds, for tests).
    took: f32,
}

impl FindFile {
    /// Is the first row the one it stays? Until then Enter waits.
    fn settled(&self) -> bool {
        let q = split_line(&self.query).0;
        self.found.lock().is_ok_and(|f| match full_path(q) {
            Some(p) => f.there.contains_key(&p),
            // With nothing typed, what changed comes first.
            None => f.files.is_some() && (f.changed.is_some() || !words(q).is_empty()),
        })
    }

    fn kind(&self, path: &str) -> Option<Kind> {
        self.found.lock().ok()?.there.get(path).copied()
    }

    fn wheel(&mut self, delta: i16) {
        // The list moves under the mouse, and the choice with it.
        let last = self.hits.len().saturating_sub(self.fits);
        self.top = if delta < 0 { self.top + 3 } else { self.top.saturating_sub(3) }.min(last);
        self.sel = self.sel.max(self.top).min(self.top + self.fits - 1).min(self.hits.len().saturating_sub(1));
        self.mouse = (f32::NAN, f32::NAN);
    }

    /// New rows. `keep`: the list grew under the same words, so the choice stays.
    fn set_hits(&mut self, hits: Vec<Hit>, keep: bool) {
        let old = self.hits.get(self.sel).map(|h| h.full.clone()).filter(|_| keep && self.sel > 0);
        self.hits = hits;
        self.sel = old.and_then(|o| self.hits.iter().position(|h| h.full == o)).unwrap_or(0);
        self.top = if keep { self.top.min(self.hits.len().saturating_sub(self.fits)) } else { 0 };
        // What was drawn is not what is in the list any more: a click has to wait for the
        // next frame.
        self.rows.clear();
    }
}

impl App {
    /// Does Ctrl+P open the box here? Full-screen programs that are not Claude (vim, less)
    /// have their own Ctrl+P.
    pub fn find_file_wants_key(&self) -> bool {
        use alacritty_terminal::term::TermMode;
        let Some(p) = self.focused_pane() else { return true };
        let full = p.live.as_ref().is_some_and(|l| l.term.lock().mode().contains(TermMode::ALT_SCREEN));
        !full || p.is_claude()
    }

    /// Opens the box for the project of the open tab (or closes it).
    pub fn open_find_file(&mut self) {
        if self.ui.find_file.take().is_some() {
            self.invalidate();
            return;
        }
        // The folder Claude really works in: in a git worktree that is the worktree.
        let dir = self.focused_id().and_then(|id| self.pane_folder(id)).unwrap_or_else(|| std::env::var("USERPROFILE").unwrap_or_default());
        let repo = repo_root(&dir);
        let is_git = repo.is_some();
        let root = repo.unwrap_or_else(|| PathBuf::from(&dir));
        let recent = load_recent();
        let found = Shared::default();
        load(root.clone(), is_git, &found, recent.iter().filter_map(|p| inside(&root, p)).collect());
        ask(&found, &recent);
        self.ui.finder = None;
        self.ui.preview = None;
        self.ui.link = None;
        self.ui.link_cell = None;
        self.ui.find_file = Some(FindFile {
            query: String::new(),
            sel: 0,
            top: 0,
            hits: Vec::new(),
            root,
            recent,
            found,
            seen: 0,
            waiting: None,
            rows: Vec::new(),
            fits: ROWS,
            card: Rect::default(),
            mouse: self.ui.mouse,
            took: 0.0,
        });
        self.find_file_search(false);
    }

    /// Fills the rows. `keep`: the list grew under the same words, so the choice stays.
    fn find_file_search(&mut self, keep: bool) {
        let Some(b) = &mut self.ui.find_file else { return };
        let t = Instant::now();
        let q = split_line(&b.query).0;
        if let Some(p) = full_path(q) {
            ask(&b.found, &[p]);
        }
        let got = b.found.lock().ok().map(|f| (search(&f, &b.root, &b.recent, q), f.version));
        if let Some((hits, version)) = got {
            b.set_hits(hits, keep);
            b.seen = version;
        }
        b.mouse = self.ui.mouse;
        b.took = t.elapsed().as_secs_f32() * 1000.0;
        self.invalidate();
    }

    /// From `drain`: a background thread brought a part of the list.
    pub fn find_file_tick(&mut self) {
        let Some(b) = &self.ui.find_file else { return };
        if b.found.lock().is_ok_and(|f| f.version == b.seen) {
            return;
        }
        self.find_file_search(true);
        let Some(b) = &mut self.ui.find_file else { return };
        let answered = match &b.waiting {
            Some((_, Some(hit))) => b.kind(&hit.full).is_some(),
            Some((_, None)) => b.settled(),
            None => false,
        };
        match b.waiting.take_if(|_| answered) {
            Some((chat, Some(hit))) => self.find_file_go(hit, chat),
            Some((chat, None)) => self.find_file_pick(None, chat),
            None => {}
        }
    }

    /// Keys while the box is open. Returns true when used (letters come as characters; so
    /// `ctrl` is false for AltGr, which types \, @ or { on many keyboards).
    pub fn find_file_key(&mut self, vk: u16, ctrl: bool, shift: bool) -> bool {
        use crate::input::*;
        let mouse = self.ui.mouse;
        let Some(b) = &mut self.ui.find_file else { return false };
        let n = b.hits.len();
        match vk {
            VK_ESCAPE => self.ui.find_file = None,
            VK_RETURN => self.find_file_pick(None, ctrl),
            VK_DOWN | VK_UP | VK_NEXT | VK_PRIOR => {
                let by = if matches!(vk, VK_NEXT | VK_PRIOR) { b.fits.max(2) - 1 } else { 1 };
                b.sel = if matches!(vk, VK_DOWN | VK_NEXT) { (b.sel + by).min(n.saturating_sub(1)) } else { b.sel.saturating_sub(by) };
                b.mouse = mouse;
                b.waiting = None;
            }
            VK_BACK => {
                if ctrl {
                    let t = b.query.trim_end_matches([' ', '/', '\\', ':']).len();
                    let cut = b.query[..t].rfind([' ', '/', '\\', ':']).map_or(0, |i| i + 1);
                    b.query.truncate(cut);
                } else {
                    b.query.pop();
                }
                b.waiting = None;
                self.find_file_search(false);
            }
            0x56 if ctrl => {
                // Ctrl+V: the first line of what was copied.
                let text = crate::win::clipboard_text(self.hwnd).unwrap_or_default();
                let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_string();
                self.find_file_type(&line);
            }
            0x50 if ctrl => {
                // Ctrl+P again closes it; Ctrl+Shift+P goes on to the chats.
                self.ui.find_file = None;
                if shift {
                    self.open_finder();
                }
            }
            _ => return ctrl,
        }
        self.invalidate();
        true
    }

    fn find_file_type(&mut self, s: &str) {
        let Some(b) = &mut self.ui.find_file else { return };
        b.query.push_str(s);
        b.waiting = None;
        self.find_file_search(false);
    }

    pub fn find_file_char(&mut self, s: &str) -> bool {
        if self.ui.find_file.is_none() {
            return false;
        }
        if !s.chars().any(|c| c.is_control()) {
            self.find_file_type(s);
        }
        true
    }

    /// Mouse press while the box is open: a row opens it (with Ctrl: into the chat); a press
    /// outside closes the box.
    pub fn find_file_mouse_down(&mut self, x: f32, y: f32, button: u8, ctrl: bool) {
        let Some(b) = &self.ui.find_file else { return };
        if let Some((_, i)) = b.rows.iter().find(|(r, _)| r.contains(x, y)) {
            if button == 0 {
                self.find_file_pick(Some(*i), ctrl);
            }
        } else if !b.card.contains(x, y) {
            self.ui.find_file = None;
        }
        self.invalidate();
    }

    pub fn find_file_wheel(&mut self, delta: i16) -> bool {
        let Some(b) = &mut self.ui.find_file else { return false };
        b.wheel(delta);
        self.invalidate();
        true
    }

    /// The mouse pointer while the box is open: a hand on its rows.
    pub fn find_file_cursor(&self, x: f32, y: f32) -> Option<u16> {
        let b = self.ui.find_file.as_ref()?;
        Some(if b.rows.iter().any(|(r, _)| r.contains(x, y)) { 2 } else { 0 })
    }

    /// Opens row `i` (None = the chosen one, with Enter), or puts it into the chat.
    fn find_file_pick(&mut self, i: Option<usize>, chat: bool) {
        let Some(b) = &mut self.ui.find_file else { return };
        // Typed faster than git answers: the first row can still become another file. A row
        // you click is the one you saw.
        if i.is_none() && !b.settled() {
            b.waiting = Some((chat, None));
            return self.invalidate();
        }
        if let Some(hit) = b.hits.get(i.unwrap_or(b.sel)).cloned() {
            self.find_file_go(hit, chat);
        }
    }

    fn find_file_go(&mut self, hit: Hit, chat: bool) {
        let Some(b) = &mut self.ui.find_file else { return };
        let line = split_line(&b.query).1;
        if chat {
            self.ui.find_file = None;
            self.find_file_mention(&hit.full, line);
            return;
        }
        let kind = b.kind(&hit.full);
        if kind.is_none() {
            ask(&b.found, std::slice::from_ref(&hit.full));
            b.waiting = Some((chat, Some(hit)));
            return self.invalidate();
        }
        if kind == Some(Kind::Gone) {
            return self.show_toast(format!("That file is gone: {}", hit.shown));
        }
        self.ui.find_file = None;
        remember(&hit.full);
        if kind == Some(Kind::Folder) || !crate::filetext::can_show(&hit.full) {
            let name = crate::folders::short_name(&hit.full);
            self.show_toast(format!("Opening {name} in its own app."));
            crate::win::shell_open(&hit.full);
        } else {
            self.open_file(&hit.full, line);
        }
        self.invalidate();
    }

    /// Types "@path " into the Claude chat of this tab. Nothing is sent.
    fn find_file_mention(&mut self, path: &str, line: Option<u32>) {
        let is_chat = |id: &u64| self.panes.get(id).is_some_and(|p| p.live.is_some() && p.is_claude());
        let in_tab = || self.tabs.get(self.active)?.root.leaves().into_iter().find(|id| is_chat(id));
        let Some(id) = self.focused_id().filter(|id| is_chat(id)).or_else(in_tab) else {
            self.show_toast("There is no running Claude chat in this tab.".into());
            return;
        };
        let text = mention(path, self.pane_folder(id).as_deref(), line);
        self.focus_pane(id);
        if self.box_takes_keys() == Some(id) {
            self.box_insert(id, &text);
        } else {
            self.paste_text(id, text, false);
        }
        self.invalidate();
    }

    pub fn paint_find_file(&mut self) {
        let Some(mut b) = self.ui.find_file.take() else { return };
        let g = &self.gfx;
        let s = g.scale;
        let (w, h) = self.client();
        g.fill_a(Rect::new(0.0, 0.0, w, h), BAR, 0.55);
        let cw = (680.0 * s).min(w - 40.0 * s).round();
        let row_h = (34.0 * s).round();
        let input_h = (48.0 * s).round();
        let foot_h = (30.0 * s).round();
        let gap = (6.0 * s).round();
        let y0 = (self.bar_h() + 36.0 * s).round();
        // In a low window fewer rows fit.
        let fits = (((h - y0 - input_h - foot_h - 2.0 * gap - 12.0 * s) / row_h).floor().max(1.0) as usize).min(ROWS);
        b.fits = fits;
        let shown = b.hits.len().min(fits);
        let list_h = shown.max(1) as f32 * row_h + 2.0 * gap;
        let card = Rect::new(((w - cw) / 2.0).round(), y0, cw, input_h + list_h + foot_h);
        b.card = card;
        g.float(card, 12.0 * s, CARD, BORDER);

        // The line you type in, and what it searches.
        let pad = (18.0 * s).round();
        let project = crate::folders::short_name(&b.root.to_string_lossy());
        let (count, ready) = b.found.lock().map_or((0, true), |f| (f.files.as_ref().map_or(0, |x| x.len()), f.files.is_some()));
        let status = match (ready, count) {
            // The disk or git is slow: Enter was heard.
            _ if b.waiting.is_some() => "opening…".to_string(),
            (false, _) => "reading files…".to_string(),
            (_, 1) => "1 file".into(),
            (_, n) if n >= 10_000 => format!("{},{:03} files", n / 1000, n % 1000),
            (_, n) => format!("{n} files"),
        };
        let sw = g.measure(&status, &g.ui_small);
        g.text(&status, &g.ui_small, Rect::new(card.right() - pad - sw, card.y, sw + 2.0, input_h), TEXT_DIM);
        let room = card.w - 2.0 * pad - sw - 16.0 * s;
        let q = if b.query.is_empty() {
            format!("Open a file in {project}")
        } else {
            // Too long (a pasted path): the end is what you are typing.
            let mut q = format!("{}\u{200A}▏", b.query);
            loop {
                let (long, n) = (g.measure(&q, &g.heads[1]) - room, q.chars().count());
                if long <= 0.0 || n < 9 {
                    break;
                }
                let cut = (long * n as f32 / (long + room)) as usize + 2;
                q = format!("…{}", q.chars().skip(cut).collect::<String>());
            }
            q
        };
        g.text(&q, &g.heads[1], Rect::new(card.x + pad, card.y, room, input_h), if b.query.is_empty() { TEXT_DIM } else { TEXT });
        g.fill(Rect::new(card.x, card.y + input_h, card.w, 1.0), BORDER);

        // The rows: keep the chosen one in view.
        if b.sel < b.top {
            b.top = b.sel;
        }
        if b.sel >= b.top + fits {
            b.top = b.sel + 1 - fits;
        }
        b.top = b.top.min(b.hits.len().saturating_sub(fits));
        b.rows.clear();
        let (mx, my) = self.ui.mouse;
        let ly = card.y + input_h + gap;
        if b.hits.is_empty() {
            let msg = match (ready, b.query.is_empty()) {
                _ if full_path(split_line(&b.query).0).is_some() => "No file with this path yet.",
                (false, _) => "Reading the files of this project…",
                (_, true) => "This folder has no files.",
                _ => "No file has these letters. You can also paste a full path.",
            };
            g.text(msg, &g.ui, Rect::new(card.x + pad, ly, card.w - 2.0 * pad, row_h), TEXT_DIM);
        }
        let words = words(split_line(&b.query).0);
        for (k, i) in (b.top..b.hits.len()).take(fits).enumerate() {
            let hit = &b.hits[i];
            let r = Rect::new(card.x + 8.0 * s, ly + k as f32 * row_h, card.w - 16.0 * s, row_h);
            if r.contains(mx, my) && (mx, my) != b.mouse {
                b.sel = i;
                b.mouse = (f32::NAN, f32::NAN);
            }
            b.rows.push((r, i));
            if i == b.sel {
                g.round(r.inset(1.0 * s), 7.0 * s, SELECTION, 0.55);
            }
            // The end of the row: what happened to it.
            let mut right = r.right() - 10.0 * s;
            let mut put = |t: &str, c| {
                let tw = g.measure(t, &g.ui_small);
                right -= tw;
                g.text(t, &g.ui_small, Rect::new(right, r.y, tw + 2.0, r.h), c);
                right -= 6.0 * s;
            };
            match hit.note {
                Note::Changed(Some((a, d))) => {
                    if d > 0 {
                        put(&format!("−{d}"), RED.mix(CARD, 0.15));
                    }
                    if a > 0 || d == 0 {
                        put(&format!("+{a}"), GREEN.mix(CARD, 0.1));
                    }
                }
                Note::Changed(None) => put("new", GREEN.mix(CARD, 0.1)),
                Note::Recent => put("opened before", TEXT_DIM),
                Note::Path => put("full path", TEXT_DIM),
                Note::None => {}
            }
            // Its name (the letters you typed stand out), then its folder.
            let cut = hit.shown.rfind('/').map_or(0, |i| i + 1);
            let (dir, name) = hit.shown.split_at(cut);
            let low = hit.shown.to_ascii_lowercase();
            let mark = words.iter().filter_map(|w| rate(w, &hit.shown, &low, cut)?.1).find(|(a, _)| *a >= cut).map(|(a, e)| (a - cut, e - cut));
            let mut x = r.x + 10.0 * s;
            let end = right - 8.0 * s;
            let plain = if mark.is_some() { TEXT.mix(TEXT_DIM, 0.25) } else { TEXT };
            let parts = match mark.filter(|(a, e)| name.is_char_boundary(*a) && name.is_char_boundary(*e)) {
                Some((a, e)) => [(&name[..a], plain, false), (&name[a..e], HEAD_TEXT, true), (&name[e..], plain, false)],
                None => [(name, plain, false), ("", plain, false), ("", plain, false)],
            };
            for (t, c, bold) in parts {
                if t.is_empty() || x >= end {
                    continue;
                }
                let f = if bold { &g.ui_bold } else { &g.ui };
                let tw = g.measure(t, f);
                g.text(t, f, Rect::new(x, r.y, (tw + 1.0).min(end - x), r.h), c);
                x += tw;
            }
            x += 8.0 * s;
            let dir = dir.trim_end_matches('/');
            if !dir.is_empty() && end - x > 30.0 * s {
                // Too long: the folders next to the file say more than the first ones.
                let mut d = dir.to_string();
                while g.measure(&d, &g.ui_small) > end - x {
                    let Some(p) = d.trim_start_matches("…/").find('/').map(|p| p + d.len() - d.trim_start_matches("…/").len()) else { break };
                    d = format!("…{}", &d[p..]);
                }
                g.text(&d, &g.ui_small, Rect::new(x, r.y, end - x, r.h), TEXT_DIM);
            }
        }
        // Where you are in a long list.
        if b.hits.len() > fits {
            let track = Rect::new(card.right() - 5.0 * s, ly, 3.0 * s, shown as f32 * row_h);
            let th = (track.h * fits as f32 / b.hits.len() as f32).max(18.0 * s);
            let ty = track.y + (track.h - th) * b.top as f32 / (b.hits.len() - fits) as f32;
            g.round(Rect::new(track.x, ty, track.w, th), 1.5 * s, TEXT_DIM, 0.4);
        }

        let fy = card.bottom() - foot_h;
        g.fill(Rect::new(card.x, fy, card.w, 1.0), BORDER);
        let tips: &[&str] = &["Enter open · Ctrl+Enter add to the chat · name:120 opens at a line · Esc close", "Enter open · Ctrl+Enter add to the chat · Esc close", "Enter open · Esc close"];
        let tip = tips.iter().find(|t| g.measure(t, &g.ui_small) <= card.w - 2.0 * pad).unwrap_or(&tips[2]);
        g.text(tip, &g.ui_small, Rect::new(card.x + pad, fy, card.w - 2.0 * pad, foot_h), TEXT_DIM);
        self.ui.find_file = Some(b);
    }

    /// For tests, over the pipe: {"cmd":"find_file","query":"app:12"} opens the box with that
    /// text, "pick":0 opens a row ("chat":true = into the chat), "open":false closes it.
    /// Always answers with what the box shows.
    pub fn find_file_ipc(&mut self, j: &serde_json::Value) -> serde_json::Value {
        use serde_json::json;
        if j.get("open").and_then(|v| v.as_bool()) == Some(false) {
            self.ui.find_file = None;
        }
        if let Some(q) = j.get("query").and_then(|v| v.as_str()) {
            if self.ui.find_file.is_none() {
                self.open_find_file();
            }
            if let Some(b) = &mut self.ui.find_file {
                b.query.clear();
            }
            self.find_file_type(q);
        }
        let mut picked = None;
        if let Some(i) = j.get("pick").and_then(|v| v.as_u64()) {
            picked = self.ui.find_file.as_ref().and_then(|b| Some(json!([b.hits.get(i as usize)?.full, split_line(&b.query).1])));
            self.find_file_pick(Some(i as usize), j.get("chat").and_then(|v| v.as_bool()).unwrap_or(false));
        }
        self.invalidate();
        let toast = self.toast.as_ref().map(|t| t.0.clone());
        let Some(b) = &self.ui.find_file else { return json!({"ok": true, "open": false, "picked": picked, "toast": toast}) };
        let f = b.found.lock().unwrap();
        let r4 = |r: Rect| json!([r.x, r.y, r.w, r.h]);
        json!({
            "ok": true, "open": true, "root": b.root, "waiting": b.waiting.is_some(), "fresh": f.version == b.seen, "fits": b.fits, "query": b.query, "line": split_line(&b.query).1, "sel": b.sel, "top": b.top,
            "files": f.files.as_ref().map(|x| x.len()), "changed": f.changed.as_ref().map(|c| c.len()), "count": b.hits.len(), "search_ms": b.took,
            "hits": b.hits.iter().take(12).map(|h| json!([h.shown, format!("{:?}", h.note)])).collect::<Vec<_>>(),
            "card": r4(b.card), "rows": b.rows.iter().map(|(r, _)| r4(*r)).collect::<Vec<_>>(), "toast": toast,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(list: &[&str]) -> Files {
        let mut f = Files::default();
        list.iter().for_each(|p| f.push(p));
        f.finish()
    }

    /// As the threads put it together. Paths with "gone" in them are not on the disk.
    fn found(list: &[&str], changed: Vec<Changed>, root: &Path, recent: &[String]) -> Found {
        let (f, c) = (files(list), edits(changed, |p| !p.contains("gone")));
        let m = marks(&f, &c, &recent.iter().filter_map(|p| inside(root, p)).collect::<Vec<_>>());
        Found { files: Some(Arc::new(f)), changed: Some(Arc::new(c)), marks: m, version: 1, ..Default::default() }
    }

    fn change(path: &str, status: &str, lines: Option<(u32, u32)>) -> Changed {
        Changed { path: path.into(), status: status.into(), lines }
    }

    fn find(list: &[&str], q: &str) -> Vec<String> {
        let w = Path::new("C:\\w");
        search(&found(list, vec![], w, &[]), w, &[], q).into_iter().map(|h| h.shown).collect()
    }

    fn the_box(hits: usize) -> FindFile {
        let hit = |i: usize| Hit { shown: format!("f{i}"), full: format!("C:\\w\\f{i}"), note: Note::None };
        FindFile {
            query: String::new(),
            sel: 0,
            top: 0,
            hits: (0..hits).map(hit).collect(),
            root: "C:\\w".into(),
            recent: vec![],
            found: Shared::default(),
            seen: 0,
            waiting: None,
            rows: vec![],
            fits: ROWS,
            card: Rect::default(),
            mouse: (0.0, 0.0),
            took: 0.0,
        }
    }

    #[test]
    fn reads_the_line_after_the_name() {
        assert_eq!(split_line("app.rs:120"), ("app.rs", Some(120)));
        assert_eq!(split_line(" app.rs:120:7 "), ("app.rs", Some(120)));
        assert_eq!(split_line("app.rs(120,7)"), ("app.rs", Some(120)));
        assert_eq!(split_line("src/app.rs#L10-L20"), ("src/app.rs", Some(10)));
        assert_eq!(split_line("app.rs:"), ("app.rs", None));
        assert_eq!(split_line("C:\\a\\b.rs:3"), ("C:\\a\\b.rs", Some(3)));
        assert_eq!(split_line("C:\\a\\b.rs"), ("C:\\a\\b.rs", None));
        assert_eq!(split_line("C:"), ("C:", None));
        assert_eq!(split_line("a b"), ("a b", None));
        assert_eq!(split_line("page(home).tsx"), ("page(home).tsx", None));
    }

    #[test]
    fn a_pasted_path_is_the_file_itself() {
        assert_eq!(full_path("C:/w/a.rs"), Some("C:\\w\\a.rs".into()));
        assert_eq!(full_path(" \"C:\\my files\\a.rs\" "), Some("C:\\my files\\a.rs".into()));
        assert_eq!(full_path("\\\\server\\share\\a.rs"), Some("\\\\server\\share\\a.rs".into()));
        for no in ["app.rs", "src/a.rs", "\\\\server", "C:", "c:\\", ""] {
            assert_eq!(full_path(no), None, "{no}");
        }
        // It is a row when the disk said yes. Until then, and when it said no, there is none.
        let w = Path::new("C:\\w");
        let mut f = found(&["x/a.rs"], vec![], w, &[]);
        let rows = |f: &Found| search(f, w, &[], "\"D:/x/a.rs\"").into_iter().map(|h| (h.full, h.note)).collect::<Vec<_>>();
        assert_eq!(rows(&f), []);
        f.there.insert("D:\\x\\a.rs".into(), Kind::Gone);
        assert_eq!(rows(&f), []);
        f.there.insert("D:\\x\\a.rs".into(), Kind::File);
        assert_eq!(rows(&f), [("D:\\x\\a.rs".into(), Note::Path)]);
    }

    #[test]
    fn the_disk_is_asked_in_the_background() {
        assert_eq!((drive_of("C:\\a\\b"), drive_of("\\\\Srv\\Share\\a\\b")), ("c:".into(), "srv\\share".into()));
        let me = std::env::current_exe().unwrap();
        let p = |p: &Path| p.to_string_lossy().into_owned();
        let all = [p(&me), p(me.parent().unwrap()), p(&me.join("no")), "C:\\a?b".into(), String::new()];
        let to = Shared::default();
        ask(&to, &all);
        ask(&to, &all[..2]);
        for _ in 0..200 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            if to.lock().unwrap().asking.is_empty() {
                break;
            }
        }
        let l = to.lock().unwrap();
        assert_eq!(all[..4].iter().map(|p| l.there[p]).collect::<Vec<_>>(), [Kind::File, Kind::Folder, Kind::Gone, Kind::Gone]);
        assert!(l.asking.is_empty() && l.there.len() == 4 && l.version >= 4);
    }

    #[test]
    fn enter_waits_for_the_first_row_to_be_sure() {
        let mut b = the_box(3);
        let set = |b: &FindFile, files: bool, changed: bool| {
            let mut l = b.found.lock().unwrap();
            l.files = files.then(Arc::default);
            l.changed = changed.then(Arc::default);
        };
        assert!(!b.settled());
        set(&b, true, false);
        assert!(!b.settled()); // nothing typed: what changed will be on top
        b.query = "app".into();
        assert!(b.settled());
        set(&b, false, true);
        assert!(!b.settled());
        b.query = "\"C:\\w\\a.rs\":12".into();
        assert!(!b.settled());
        b.found.lock().unwrap().there.insert("C:\\w\\a.rs".into(), Kind::File);
        assert!(b.settled()); // a whole path does not need the list
        // Before the files are there, a file of another project is not offered.
        let far = vec!["D:\\other\\app.rs".to_string()];
        assert_eq!(search(&Found::default(), Path::new("C:\\w"), &far, "app").len(), 0);
        assert_eq!(search(&found(&[], vec![], Path::new("C:\\w"), &far), Path::new("C:\\w"), &far, "app").len(), 1);
    }

    #[test]
    fn a_shorter_list_never_breaks_the_wheel() {
        for (before, after) in [(200, 5), (200, 0), (200, 15), (0, 0), (3, 200)] {
            for keep in [true, false] {
                for turn in [120, -120] {
                    let mut b = the_box(before);
                    b.fits = 7;
                    (0..80).for_each(|_| b.wheel(-120));
                    assert_eq!(b.top, before.saturating_sub(7));
                    b.rows = vec![(Rect::default(), 150)];
                    b.set_hits(the_box(after).hits, keep);
                    assert!(b.rows.is_empty());
                    b.wheel(turn);
                    assert!(b.sel < after.max(1) && b.top <= b.sel && b.sel < b.top + 7, "{before} {after} {} {}", b.top, b.sel);
                }
            }
        }
    }

    #[test]
    fn deleted_means_not_on_the_disk() {
        let list = [("a", "D "), ("a", "??"), ("b.gone", "D "), ("c.gone", " D"), ("d.gone", "AD"), ("e.gone", "MD"), ("f", "UD"), ("g", "DU"), ("h", "M "), ("sub/", "??")];
        let l = edits(list.iter().map(|(p, s)| change(p, s, (*p == "a" && *s == "D ").then_some((0, 9)))).collect(), |p| !p.contains("gone"));
        assert_eq!(l.iter().map(|e| (e.path.as_str(), e.gone)).collect::<Vec<_>>(),
            [("a", false), ("b.gone", true), ("c.gone", true), ("d.gone", true), ("e.gone", true), ("f", false), ("g", false), ("h", false)]);
        assert_eq!(l[0].lines, Some((0, 9)));
    }

    #[test]
    fn the_name_beats_the_folder_and_words_beat_letters() {
        let l = ["src/login/index.ts", "src/pages/login.ts", "docs/login-notes.md", "src/blogins.ts", "src/pages/LoginForm.tsx", "src/lib/logging.ts"];
        // The last one only has the letters, nearly together: also how a typing mistake finds it.
        let want = ["src/pages/login.ts", "docs/login-notes.md", "src/pages/LoginForm.tsx", "src/blogins.ts", "src/login/index.ts", "src/lib/logging.ts"];
        assert_eq!(find(&l, "login"), want);
        // The first letters of its words.
        assert_eq!(find(&l, "lf"), ["src/pages/LoginForm.tsx"]);
        // Every word must fit, in any order; big letters do not matter.
        assert_eq!(find(&l, "FORM pages"), ["src/pages/LoginForm.tsx"]);
        assert_eq!(find(&l, "login index"), ["src/login/index.ts"]);
        assert_eq!(find(&l, "src\\login\\in"), ["src/login/index.ts"]);
        assert_eq!(find(&l, "xyz"), Vec::<String>::new());
    }

    #[test]
    fn short_beats_long_and_letters_inside_words_do_not_count() {
        assert_eq!(find(&["a/b/c/app.rs", "app.rs", "a/app.rs"], "app.rs"), ["app.rs", "a/app.rs", "a/b/c/app.rs"]);
        assert_eq!(find(&["src/application.rs", "src/app.rs", "src/my_app.rs"], "app"), ["src/app.rs", "src/application.rs", "src/my_app.rs"]);
        // "tmc" is spread inside these words: not a match.
        assert_eq!(find(&["src/automatic.ts", "src/TeamMemberCard.tsx"], "tmc"), ["src/TeamMemberCard.tsx"]);
        assert_eq!(find(&["platform/form.ts"], "form"), ["platform/form.ts"]);
        // Other alphabets are found as they are written.
        assert_eq!(find(&["docs/über café.md", "日本/語.txt"], "caf"), ["docs/über café.md"]);
        assert_eq!(find(&["docs/über café.md", "日本/語.txt"], "語"), ["日本/語.txt"]);
    }

    #[test]
    fn changed_files_come_first_then_files_opened_before() {
        let w = Path::new("C:\\w");
        let show = |f: &Found, recent: &[String], q: &str| search(f, w, recent, q).into_iter().map(|h| (h.shown, h.note)).collect::<Vec<_>>();
        let recent = ["C:\\W\\old.rs", "C:\\w\\lost.rs", "C:\\w\\b.rs"].map(String::from);
        let changed = vec![change("b.rs", " M", Some((3, 1))), change("gone.rs", " D", Some((0, 9))), change("new.rs", "??", None)];
        let mut f = found(&["a.rs", "b.rs", "gone.rs", "old.rs"], changed, w, &recent);
        let (b, new, old) = (("b.rs".into(), Note::Changed(Some((3, 1)))), ("new.rs".into(), Note::Changed(None)), ("old.rs".into(), Note::Recent));
        // Not asked yet: shown. The disk said it is gone: left out.
        assert_eq!(show(&f, &recent, ""), [b.clone(), new.clone(), old.clone(), ("lost.rs".into(), Note::Recent), ("a.rs".into(), Note::None)]);
        f.there.insert(recent[1].clone(), Kind::Gone);
        assert_eq!(show(&f, &recent, ""), [b, new, old, ("a.rs".into(), Note::None)]);
        assert_eq!(search(&f, w, &recent, "")[2].full, recent[0]);
        // A deleted file is still in git's list; there is nothing to open.
        let f = found(&["gone.rs", "going.rs"], vec![change("gone.rs", " D", None)], w, &[]);
        assert_eq!(show(&f, &[], "go"), [("going.rs".into(), Note::None)]);
        // Between two that fit the same, the changed one is first.
        let f = found(&["a/index.ts", "b/index.ts"], vec![change("b/index.ts", " M", Some((1, 0)))], w, &[]);
        assert_eq!(show(&f, &[], "index")[0].0, "b/index.ts");
        // Files from other projects come after this one's.
        let far = vec!["D:\\other\\index.ts".to_string()];
        assert_eq!(show(&f, &far, "index")[2], ("D:/other/index.ts".into(), Note::Recent));
        let far = vec!["D:\\team\\work\\box\\docs\\guide.pdf".to_string()];
        assert_eq!(show(&f, &far, "todo").len(), 0);
        assert_eq!(show(&f, &far, "docs guide").len(), 1);
    }

    /// 900 files fit "index" a little better; the one being worked on must still be there.
    #[test]
    fn a_changed_file_is_never_cut_off() {
        let w = Path::new("C:\\w");
        let many: Vec<String> = (0..900).map(|i| format!("p{i:03}/index.ts")).chain(["some/deep/folder/of/this/index.ts".into(), "z/old/index.ts".into()]).collect();
        let many: Vec<&str> = many.iter().map(|s| s.as_str()).collect();
        let recent = vec!["C:\\w\\z\\old\\index.ts".to_string()];
        let f = found(&many, vec![change("some/deep/folder/of/this/index.ts", " M", None)], w, &recent);
        let hits = search(&f, w, &recent, "index");
        assert_eq!(hits.len(), MAX_HITS);
        assert_eq!((hits[0].shown.as_str(), &hits[0].note), ("some/deep/folder/of/this/index.ts", &Note::Changed(None)));
        assert_eq!((hits[1].shown.as_str(), &hits[1].note), ("z/old/index.ts", &Note::Recent));
    }

    #[test]
    fn a_big_project_gives_the_same_rows_as_a_small_one() {
        let many: Vec<String> = (0..9001).map(|i| format!("src/part{}/file{i}.ts", i % 50)).chain(["src/zoo/LoginForm.tsx".into()]).collect();
        let many: Vec<&str> = many.iter().map(|s| s.as_str()).collect();
        assert_eq!(find(&many, "login"), ["src/zoo/LoginForm.tsx"]);
        assert_eq!(find(&many, "file8999"), ["src/part49/file8999.ts"]);
        assert_eq!(find(&many, "file").len(), MAX_HITS);
    }

    #[test]
    fn names_a_file_in_the_chat() {
        assert_eq!(mention("C:\\w\\src\\a.rs", Some("c:/w"), None), "@src/a.rs ");
        assert_eq!(mention("C:\\w\\my file.rs", Some("C:\\w\\"), Some(12)), "@\"my file.rs\" (line 12) ");
        assert_eq!(mention("D:\\x\\a.rs", Some("C:\\w"), None), "@D:/x/a.rs ");
        assert_eq!(mention("C:\\web2\\a.rs", Some("C:\\web"), None), "@C:/web2/a.rs ");
    }

    #[test]
    fn walks_a_folder_without_git() {
        let f = walk(Path::new(env!("CARGO_MANIFEST_DIR")), 5000, || true);
        assert!(f.names.contains("src/app.rs") && !f.names.contains(".git/"));
        assert_eq!(f.span(0).start, 0);
        assert_eq!(walk(Path::new(env!("CARGO_MANIFEST_DIR")), 3, || true).len(), 3);
        assert_eq!(walk(Path::new(env!("CARGO_MANIFEST_DIR")), 5000, || false).len(), 0);
    }

    /// Odd letters must not panic (a crash here would close Grace).
    #[test]
    fn survives_anything() {
        let l = ["é/日本🙂.rs", "a", "a/b", "İ/ẞ.ts", ".env", "x y/z w.md", "-"];
        for q in ["é", "日", "🙂.", "a/", "/", "\\", "\"", "::", ":1", "#L", "(", ")", "()", "(1)", "İ", "ẞ", ". .", "\\\\a\\b\\c", "z:\\", "é:", "a  b"] {
            find(&l, split_line(q).0);
            mention(q, Some(q), Some(1));
        }
    }
}
