//! Projects: every tab belongs to one, so tabs can be grouped.
//!
//! Nothing to set up. A tab's project is the git repo its folder is in (a git worktree
//! counts as its main repo). A folder without git is its own project. Tabs in your home
//! folder go to "Other". "Move to project" on a tab's menu overrides this for that tab.
//!
//! `App::tabs` is always kept sorted by project, so the tabs of one project sit together
//! in the strip, in the sidebar (sidebar.rs) and for Ctrl+Tab.
//!
//! Names, colours, order and folded state live in `%APPDATA%\Grace\projects.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::dialog::Question;
use crate::app::{Alert, App, Confirmed, Deferred, Drag, MenuCtx, SUB_END, SUB_START};
use crate::gfx::Rgb;

/// The project of tabs that belong to none (your home folder, a drive). Always last.
pub const OTHER: &str = "";

/// Project colours: a white letter reads well on each, and none can be mistaken for a
/// status colour (red, amber, green).
pub const COLORS: [(&str, Rgb); 8] = [
    ("Blue", Rgb::hex(0x5682BB)),
    ("Pink", Rgb::hex(0xAD6689)),
    ("Teal", Rgb::hex(0x14938D)),
    ("Orange", Rgb::hex(0xAE6F42)),
    ("Violet", Rgb::hex(0x7F75B8)),
    ("Moss", Rgb::hex(0x668E4F)),
    ("Purple", Rgb::hex(0x9C6BA4)),
    ("Steel", Rgb::hex(0x2B8CAD)),
];
/// What a project's colour looks like in the sidebar. All have the same lightness and
/// strength, so that no project is louder than another.
pub struct Skin {
    /// The light that comes from its icon and fades out in its card.
    pub light: Rgb,
    /// Its icon, from top to bottom.
    pub icon: (Rgb, Rgb),
}

const fn skin(light: u32, top: u32, bottom: u32) -> Skin {
    Skin { light: Rgb::hex(light), icon: (Rgb::hex(top), Rgb::hex(bottom)) }
}

/// In the order of `COLORS`; the last one is for "Other".
pub static SKINS: [Skin; 9] = [
    skin(0x5E91D2, 0x6E95C6, 0x446692),
    skin(0xC27199, 0xBA7D99, 0x87516B),
    skin(0x02A49E, 0x4BA39E, 0x1A736F),
    skin(0xC37B48, 0xBB845F, 0x885836),
    skin(0x8E83CF, 0x9189C3, 0x645C8F),
    skin(0x719E57, 0x7C9E69, 0x506F3F),
    skin(0xAF77B8, 0xAB81B1, 0x7A5580),
    skin(0x299DC2, 0x539DB9, 0x266E87),
    skin(0x83868E, 0x828690, 0x575B64),
];

/// Menu ids: "Move to project" (base + index into `Ui::menu_projects`), and a project's colours.
pub const MOVE_BASE: u32 = 3000;
const COLOR_BASE: u32 = 50;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    /// Its folder, or "" for Other.
    pub root: String,
    /// Your own name for it; None = the folder's name.
    pub name: Option<String>,
    pub color: usize,
    /// You chose the colour yourself: Grace never changes it.
    pub picked: bool,
    /// The Claude account new chats here use; "" = the normal one (accounts.rs).
    pub account: String,
    /// Folded in the sidebar.
    pub collapsed: bool,
    /// Where the Git page opens: 0 in a tab, 1 beside the chat, 2 under it.
    pub git: u8,
    /// The tab you used last here (Ctrl+Shift+number goes back to it).
    #[serde(skip)]
    pub last: u64,
}

impl Project {
    pub fn base_name(&self) -> String {
        match &self.name {
            Some(n) => n.clone(),
            None if self.root == OTHER => "Other".into(),
            None => crate::folders::short_name(&self.root),
        }
    }
}

pub fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// Colours (number, chosen by hand) with no two the same while one of `n` is free. A colour
/// chosen by hand stays.
fn apart(now: &[(usize, bool)], n: usize) -> Vec<usize> {
    let mut out: Vec<usize> = now.iter().map(|c| c.0).collect();
    for i in 0..out.len() {
        let taken = |c: usize, out: &[usize]| out.iter().enumerate().any(|(k, o)| k != i && *o == c && (k < i || now[k].1));
        if !now[i].1 && taken(out[i], &out) {
            if let Some(free) = (0..n).find(|c| !out.contains(c)) {
                out[i] = free;
            }
        }
    }
    out
}

/// One spelling per folder: backslashes, no slash at the end ("J:\" keeps its own).
fn clean(dir: &str) -> String {
    let d = dir.trim().replace('/', "\\");
    let t = d.trim_end_matches('\\');
    if t.len() == 2 && t.ends_with(':') { format!("{t}\\") } else { t.to_string() }
}

/// In a git worktree, `.git` is a small file: "gitdir: C:/work/app/.git/worktrees/fix".
/// Returns the main repo ("C:\work\app"). A submodule's file gives None (it is its own repo).
fn main_of_worktree(git_file: &str) -> Option<String> {
    let g = git_file.trim().strip_prefix("gitdir:")?.trim().replace('/', "\\");
    let at = g.to_ascii_lowercase().rfind("\\.git\\worktrees\\")?;
    Some(g[..at].to_string())
}

/// The project a folder belongs to.
pub fn find_root(dir: &str, home: &str) -> String {
    let dir = clean(dir);
    if dir.is_empty() {
        return OTHER.into();
    }
    if let Some(root) = crate::changes::repo_root(&dir) {
        let git = root.join(".git");
        if git.is_file() {
            if let Some(main) = std::fs::read_to_string(&git).ok().and_then(|t| main_of_worktree(&t)) {
                return clean(&main);
            }
        }
        return clean(&root.to_string_lossy());
    }
    if same(&dir, &clean(home)) || Path::new(&dir).parent().is_none() {
        return OTHER.into();
    }
    dir
}

/// The new order of the tabs: by project rank, and inside a project as they were.
fn grouped(ranks: &[usize]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..ranks.len()).collect();
    order.sort_by_key(|&i| ranks[i]); // a stable sort: equal ranks keep their order
    order
}

/// Which tab needs you next, going down from `from` and around. Tabs that ask something
/// come before tabs that are only done. `state`: 2 = asking, 1 = done, 0 = nothing.
fn next_needing(state: &[u8], from: usize) -> Option<usize> {
    let n = state.len();
    [2, 1].into_iter().find_map(|want| (1..=n).map(|k| (from + k) % n).find(|&i| i != from && state[i] == want))
}

fn file() -> PathBuf {
    crate::config::data_dir().join("projects.json")
}

pub fn load() -> Vec<Project> {
    std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// The place `by` steps from `at` in a list of `n`, round and round.
fn around(at: usize, by: i32, n: usize) -> usize {
    (at as i32 + by).rem_euclid(n.max(1) as i32) as usize
}

impl App {
    pub(crate) fn save_projects(&self) {
        if let Ok(text) = serde_json::to_string_pretty(&self.projects) {
            // A temp file first, so a crash mid-write never leaves a broken file.
            let tmp = file().with_extension("json.tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, file());
            }
        }
    }

    pub fn project(&self, root: &str) -> Option<&Project> {
        self.projects.iter().find(|p| same(&p.root, root))
    }

    fn edit_project(&mut self, root: &str, f: impl FnOnce(&mut Project)) {
        if let Some(p) = self.projects.iter_mut().find(|p| same(&p.root, root)) {
            f(p);
        }
        self.save_projects();
        self.invalidate();
    }

    /// The name to show. Two open projects with the same folder name also show the folder
    /// above it: "web (client-a)", "web (client-b)".
    pub fn project_label(&self, root: &str) -> String {
        let Some(p) = self.project(root) else { return crate::folders::short_name(root) };
        let name = p.base_name();
        let twin = p.name.is_none() && self.open_projects().iter().any(|o| !same(o, root) && self.project(o).is_some_and(|q| same(&q.base_name(), &name)));
        match Path::new(root).parent().filter(|_| twin) {
            Some(up) => format!("{name} ({})", crate::folders::short_name(&up.to_string_lossy())),
            None => name,
        }
    }

    pub fn project_skin(&self, root: &str) -> &'static Skin {
        match self.project(root) {
            Some(p) if p.root != OTHER => &SKINS[p.color % COLORS.len()],
            _ => &SKINS[COLORS.len()],
        }
    }

    /// The projects with open tabs, in sidebar order.
    pub fn open_projects(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for t in &self.tabs {
            if !out.last().is_some_and(|l| same(l, &t.group)) {
                out.push(t.group.clone());
            }
        }
        out
    }

    pub fn tabs_in(&self, root: &str) -> Vec<usize> {
        (0..self.tabs.len()).filter(|&i| same(&self.tabs[i].group, root)).collect()
    }

    /// The tabs the strip shows: with the sidebar open only the current project's, else all.
    pub fn strip_tabs(&self) -> Vec<usize> {
        match self.tabs.get(self.active) {
            Some(t) if self.side_w() > 0.0 => self.tabs_in(&t.group),
            _ => (0..self.tabs.len()).collect(),
        }
    }

    fn root_of(&mut self, dir: &str) -> String {
        if let Some(r) = self.roots.get(dir) {
            return r.clone();
        }
        let home = std::env::var("USERPROFILE").unwrap_or_default();
        let r = find_root(dir, &home);
        self.roots.insert(dir.to_string(), r.clone());
        r
    }

    /// Works out every tab's project and sorts the tabs by project. Returns true when the
    /// order changed. The active tab stays active; everything else names tabs by id.
    pub fn regroup(&mut self) -> bool {
        let mut new_project = false;
        for i in 0..self.tabs.len() {
            let group = match self.tabs[i].project.clone() {
                Some(p) => p,
                None => {
                    // The first pane decides, so moving between split panes changes nothing.
                    let first = self.tabs[i].root.leaves()[0];
                    self.pane_folder(first).map_or(OTHER.into(), |d| self.root_of(&d))
                }
            };
            if self.project(&group).is_none() {
                let taken: Vec<usize> = self.tabs.iter().filter(|t| t.group != OTHER).filter_map(|t| self.project(&t.group)).map(|p| p.color).collect();
                let color = (0..COLORS.len()).find(|c| !taken.contains(c)).unwrap_or(self.projects.len() % COLORS.len());
                self.projects.push(Project { root: group.clone(), color, ..Default::default() });
                new_project = true;
            }
            self.tabs[i].group = group;
        }
        if new_project | self.part_colors() {
            self.save_projects();
        }
        let ranks: Vec<usize> = self
            .tabs
            .iter()
            .map(|t| if t.group == OTHER { usize::MAX } else { self.projects.iter().position(|p| same(&p.root, &t.group)).unwrap_or(usize::MAX - 1) })
            .collect();
        let order = grouped(&ranks);
        if order.iter().enumerate().all(|(a, b)| a == *b) {
            return false;
        }
        let mut old: Vec<Option<crate::app::Tab>> = std::mem::take(&mut self.tabs).into_iter().map(Some).collect();
        self.tabs = order.iter().filter_map(|&i| old[i].take()).collect();
        self.active = order.iter().position(|&i| i == self.active).unwrap_or(0);
        true
    }

    /// Two open projects never have the same colour while there is a free one (a project you
    /// open again can meet a newer one with its colour). Returns true when one changed.
    fn part_colors(&mut self) -> bool {
        // Each project once, in sidebar order (the tabs may not be sorted yet).
        let open: Vec<usize> = (0..self.projects.len()).filter(|&i| self.projects[i].root != OTHER && self.tabs.iter().any(|t| same(&t.group, &self.projects[i].root))).collect();
        let now: Vec<(usize, bool)> = open.iter().map(|&i| (self.projects[i].color % COLORS.len(), self.projects[i].picked)).collect();
        let new = apart(&now, COLORS.len());
        let mut changed = false;
        for (&i, (c, (old, _))) in open.iter().zip(new.iter().zip(&now)) {
            if c != old {
                self.projects[i].color = *c;
                changed = true;
            }
        }
        changed
    }

    pub fn set_project_account(&mut self, root: &str, account: &str) {
        self.edit_project(root, |p| p.account = account.to_string());
    }

    /// This account left Grace: projects that used it go back to the normal one.
    pub fn forget_project_account(&mut self, account: &str) {
        for p in self.projects.iter_mut().filter(|p| same(&p.account, account)) {
            p.account.clear();
        }
        self.save_projects();
    }

    // ---------------- moving around ----------------

    /// Ctrl+Shift+1..9: the project at that place in the sidebar, on the tab you left it at.
    pub fn go_to_project(&mut self, n: usize) {
        let Some(root) = self.open_projects().get(n).cloned() else { return };
        let last = self.project(&root).map_or(0, |p| p.last);
        let tabs = self.tabs_in(&root);
        if let Some(i) = tabs.iter().copied().find(|&i| self.tabs[i].id == last).or(tabs.first().copied()) {
            self.activate(i);
        }
    }

    /// Ctrl+Tab: the next tab of this project (`by` = -1: the one before). It never leaves
    /// the project; Ctrl+` does that.
    pub fn step_tab(&mut self, by: i32) {
        let Some(group) = self.tabs.get(self.active).map(|t| t.group.clone()) else { return };
        let tabs = self.tabs_in(&group);
        if tabs.len() < 2 {
            if self.open_projects().len() > 1 {
                self.show_toast(format!("This is the only tab of {}. Ctrl+` goes to the next project.", self.project_label(&group)));
            }
            return;
        }
        let at = tabs.iter().position(|&i| i == self.active).unwrap_or(0);
        self.activate(tabs[around(at, by, tabs.len())]);
    }

    /// Ctrl+`: the next project in the sidebar, at the tab where you left it.
    pub fn step_project(&mut self, by: i32) {
        let Some(group) = self.tabs.get(self.active).map(|t| t.group.clone()) else { return };
        let open = self.open_projects();
        if open.len() < 2 {
            self.show_toast("Only one project is open.".into());
            return;
        }
        let at = open.iter().position(|p| same(p, &group)).unwrap_or(0);
        self.go_to_project(around(at, by, open.len()));
    }

    /// 2 = asks you something, 1 = finished while you looked elsewhere, 0 = nothing.
    fn needs(&self, i: usize) -> u8 {
        match (self.tab_status(i), self.tabs[i].alert) {
            ("asking", _) => 2,
            (_, Alert::Done) => 1,
            _ => 0,
        }
    }

    pub fn asking_count(&self) -> usize {
        (0..self.tabs.len()).filter(|&i| self.tab_status(i) == "asking").count()
    }

    /// Ctrl+Shift+A: jump to the next tab that needs you.
    pub fn go_to_needing(&mut self) {
        let state: Vec<u8> = (0..self.tabs.len()).map(|i| self.needs(i)).collect();
        match next_needing(&state, self.active) {
            Some(i) => self.activate(i),
            None => self.show_toast("No other chat needs you right now.".into()),
        }
    }

    // ---------------- changing projects ----------------

    pub fn toggle_project(&mut self, root: &str) {
        self.edit_project(root, |p| p.collapsed = !p.collapsed);
        self.layout_bar();
    }

    pub fn rename_project(&mut self, root: &str, name: &str) {
        let name = name.trim().to_string();
        self.edit_project(root, |p| p.name = if name.is_empty() || same(&name, &crate::folders::short_name(&p.root)) { None } else { Some(name) });
    }

    /// Puts `root` before (or after) `next_to` in the order.
    pub fn place_project(&mut self, root: &str, next_to: &str, after: bool) {
        if same(root, next_to) || root == OTHER || next_to == OTHER {
            return;
        }
        let Some(from) = self.projects.iter().position(|p| same(&p.root, root)) else { return };
        let p = self.projects.remove(from);
        let to = self.projects.iter().position(|p| same(&p.root, next_to)).map_or(self.projects.len(), |i| i + after as usize);
        self.projects.insert(to, p);
        self.save_projects();
        self.regroup();
        self.layout_bar();
        self.invalidate();
    }

    fn move_project(&mut self, root: &str, down: bool) {
        let open = self.open_projects();
        let Some(at) = open.iter().position(|o| same(o, root)) else { return };
        let to = if down { at + 1 } else { at.wrapping_sub(1) };
        if let Some(other) = open.get(to).cloned() {
            self.place_project(root, &other, down);
        }
    }

    /// A new Claude chat in this project's folder.
    pub fn new_chat_in(&mut self, root: &str) {
        let prof = self.claude_profile();
        self.new_tab_in_project(&prof, root);
    }

    fn new_tab_in_project(&mut self, profile: &str, root: &str) {
        let home = std::env::var("USERPROFILE").ok();
        let dir = if root == OTHER { home } else { Some(root.to_string()) };
        match dir.filter(|d| Path::new(d).is_dir()) {
            Some(d) => self.new_tab(profile, Some(d)),
            None => self.show_toast(format!("That folder does not exist any more: {root}")),
        }
    }

    // ---------------- menus ----------------

    /// "Move to project ▸" for a tab's right-click menu.
    pub fn move_menu_items(&mut self, i: usize) -> Vec<(u32, String)> {
        let here = self.tabs[i].group.clone();
        let list: Vec<String> = self.open_projects().into_iter().filter(|p| !same(p, &here) && p != OTHER).collect();
        let back = self.tabs[i].project.is_some();
        if list.is_empty() && !back {
            return Vec::new();
        }
        let mut items = vec![(SUB_START, "Move to project".to_string())];
        for (k, p) in list.iter().enumerate() {
            items.push((MOVE_BASE + 1 + k as u32, self.project_label(p)));
        }
        if back {
            items.push((0, String::new()));
            items.push((MOVE_BASE, "Back to its own folder's project".into()));
        }
        items.push((SUB_END, String::new()));
        self.ui.menu_projects = list;
        items
    }

    pub fn move_menu_pick(&mut self, i: usize, cmd: u32) {
        let to = cmd.checked_sub(MOVE_BASE + 1).and_then(|k| self.ui.menu_projects.get(k as usize).cloned());
        if to.is_none() && cmd != MOVE_BASE {
            return;
        }
        self.tabs[i].project = to;
        self.relayout();
        self.invalidate();
    }

    pub fn project_menu(&mut self, root: &str, x: i32, y: i32) {
        let n = self.tabs_in(root).len();
        let other = root == OTHER;
        let mut items = vec![(1, "New Claude chat here".to_string()), (2, "New PowerShell tab here".into()), (3, "Rename project".into())];
        if !other {
            items.push((6, "Show folder in Explorer".into()));
            items.push((SUB_START, "Colour".into()));
            let now = self.project(root).map_or(0, |p| p.color % COLORS.len());
            for (k, (name, _)) in COLORS.iter().enumerate() {
                items.push((COLOR_BASE + k as u32, if k == now { format!("{name}   (now)") } else { name.to_string() }));
            }
            items.push((SUB_END, String::new()));
        }
        items.extend(self.project_account_items(root));
        if !other {
            items.push((7, "Copy folder path".into()));
            let open: Vec<String> = self.open_projects().into_iter().filter(|p| p != OTHER).collect();
            let at = open.iter().position(|p| same(p, root)).unwrap_or(0);
            if at > 0 {
                items.push((4, "Move up".into()));
            }
            if at + 1 < open.len() {
                items.push((5, "Move down".into()));
            }
        }
        items.push((0, String::new()));
        let mem: u64 = self.tabs_in(root).into_iter().map(|i| self.tab_mem(i)).sum();
        items.push((8, if mem > 0 { format!("Sleep all tabs\tfrees {}", crate::procmon::fmt_bytes(mem)) } else { "Sleep all tabs".into() }));
        items.push((9, if n == 1 { "Close its tab…".into() } else { format!("Close all {n} tabs…") }));
        self.ui.menu_project = root.to_string();
        self.pending.push(Deferred::Menu { items, x, y, ctx: MenuCtx::Project });
    }

    pub fn project_command(&mut self, cmd: u32) {
        let root = self.ui.menu_project.clone();
        match cmd {
            c if c >= crate::accounts::PICK_BASE => self.project_account_pick(&root, c),
            1 => self.new_chat_in(&root),
            2 => self.new_tab_in_project("PowerShell", &root),
            3 => {
                self.ui.rename = Some((crate::app::Rename::Project(root.clone()), self.project(&root).map(|p| p.base_name()).unwrap_or_default()));
                self.invalidate();
            }
            4 | 5 => self.move_project(&root, cmd == 5),
            6 => crate::win::shell_open(&root),
            7 => {
                crate::win::set_clipboard_text(self.hwnd, &root);
                self.show_toast("Folder path copied.".into());
            }
            8 => {
                let busy = self.tabs_in(&root).into_iter().filter(|&i| self.tab_status(i) == "busy").count();
                if busy > 0 {
                    let title = format!("Put all tabs of {} to sleep?", self.project_label(&root));
                    let tabs = if busy == 1 { "1 of them".into() } else { format!("{busy} of them") };
                    let text = format!("Claude is still working in {tabs}. Sleep stops that work.");
                    self.ask(Question::stop("\u{E708}", title, &text, "Sleep"), Confirmed::SleepProject(root));
                } else {
                    self.sleep_project(&root);
                }
            }
            9 => {
                let n = self.tabs_in(&root).len();
                let title = format!("Close all {n} tabs of {}?", self.project_label(&root));
                let text = "Everything running in them stops. The chats are kept: Ctrl+Shift+P finds them again.";
                self.ask(Question::stop(crate::app::I_CLOSE, title, text, "Close tabs"), Confirmed::CloseProject(root));
            }
            c if (COLOR_BASE..COLOR_BASE + COLORS.len() as u32).contains(&c) => self.edit_project(&root, |p| {
                p.color = (c - COLOR_BASE) as usize;
                p.picked = true;
            }),
            _ => {}
        }
    }

    pub fn sleep_project(&mut self, root: &str) {
        for i in self.tabs_in(root) {
            self.sleep_tab(i);
        }
        self.relayout();
    }

    pub fn close_project(&mut self, root: &str) {
        for i in self.tabs_in(root).into_iter().rev() {
            self.close_tab(i, false);
        }
    }

    // ---------------- dragging a project in the sidebar ----------------

    /// The project header is dragged to `y`: swap with the neighbour it passed the middle of.
    pub fn drag_project(&mut self, root: &str, y: f32) {
        let spans = self.side_spans();
        let Some(at) = spans.iter().position(|(r, _, _)| same(r, root)) else { return };
        if let Some((up, top, h)) = at.checked_sub(1).map(|i| spans[i].clone()) {
            if y < top + h / 2.0 {
                self.place_project(root, &up, false);
                return;
            }
        }
        if let Some((down, top, h)) = spans.get(at + 1).cloned() {
            // Past its middle, and still past it after the swap (else they would swap back
            // and forth when the two are not the same height).
            if y > top + h / 2.0 && y > spans[at].1 + h {
                self.place_project(root, &down, true);
            }
        }
    }

    pub fn dragging_project(&self) -> Option<&str> {
        match &self.ui.drag {
            Drag::Project { root, moved: true, .. } => Some(root),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_and_round() {
        assert_eq!((around(0, 1, 3), around(2, 1, 3), around(0, -1, 3), around(0, 1, 1)), (1, 0, 2, 0));
    }

    #[test]
    fn worktrees_belong_to_their_main_repo() {
        assert_eq!(main_of_worktree("gitdir: C:/work/app/.git/worktrees/fix\n").as_deref(), Some("C:\\work\\app"));
        assert_eq!(main_of_worktree("gitdir: ../.git/modules/lib"), None, "a submodule is its own repo");
        assert_eq!(main_of_worktree("nonsense"), None);
    }

    #[test]
    fn finds_the_project_of_a_folder() {
        let base = std::env::temp_dir().join(format!("grace-projects-{}", std::process::id()));
        let mk = |p: &str| {
            let d = base.join(p);
            std::fs::create_dir_all(&d).unwrap();
            d.to_string_lossy().to_string()
        };
        let app = mk("app");
        mk("app\\.git\\worktrees\\fix");
        let deep = mk("app\\src\\ui");
        let tree = mk("trees\\fix");
        std::fs::write(Path::new(&tree).join(".git"), format!("gitdir: {}/.git/worktrees/fix", app.replace('\\', "/"))).unwrap();
        let plain = mk("notes");
        let home = mk("home");
        assert_eq!(find_root(&deep, &home), app);
        assert_eq!(find_root(&format!("{}/", app.replace('\\', "/")), &home), app, "one spelling per folder");
        assert_eq!(find_root(&tree, &home), app, "a worktree joins its main repo");
        assert_eq!(find_root(&plain, &home), plain, "no git: the folder itself");
        assert_eq!(find_root(&home, &home), OTHER);
        assert_eq!(find_root("Q:\\", &home), OTHER);
        assert_eq!(find_root("", &home), OTHER);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn tabs_of_a_project_come_together_in_order() {
        // Projects:  B A B other A  (A has rank 0, B rank 1)
        assert_eq!(grouped(&[1, 0, 1, usize::MAX, 0]), vec![1, 4, 0, 2, 3]);
        assert_eq!(grouped(&[0, 0, 1]), vec![0, 1, 2]);
    }

    #[test]
    fn asking_comes_before_done() {
        assert_eq!(next_needing(&[0, 1, 0, 2], 0), Some(3));
        assert_eq!(next_needing(&[2, 0, 0, 2], 3), Some(0), "goes around");
        assert_eq!(next_needing(&[0, 1, 0], 2), Some(1));
        assert_eq!(next_needing(&[2, 0], 0), None, "the tab you are in does not count");
        assert_eq!(next_needing(&[], 0), None);
    }

    #[test]
    fn open_projects_get_different_colours() {
        assert_eq!(apart(&[(0, false), (0, false), (1, false)], 8), [0, 2, 1]);
        assert_eq!(apart(&[(0, false), (0, true)], 8), [1, 0], "your own choice stays");
        assert_eq!(apart(&[(0, true), (0, true)], 8), [0, 0], "twice your own choice: both stay");
        assert_eq!(apart(&[(0, false), (1, false), (0, false)], 2), [0, 1, 0], "none free");
    }

    #[test]
    fn words_read_well_on_every_card() {
        let lin = |v: u8| ((v as f32 / 255.0 + 0.055) / 1.055).powf(2.4);
        let light = |c: Rgb| 0.2126 * lin(c.0) + 0.7152 * lin(c.1) + 0.0722 * lin(c.2);
        let white = Rgb::hex(0xFFFFFF);
        // White words, `a` see-through, on `bg`.
        let contrast = |bg: Rgb, a: f32| (light(bg.mix(white, a)) + 0.05) / (light(bg) + 0.05);
        let glass = Rgb::hex(0x181B21);
        for (k, s) in SKINS.iter().enumerate() {
            // Where the light is strongest.
            let calm = glass.mix(white, 0.03).mix(s.light, 0.24);
            let open = glass.mix(white, 0.055).mix(s.light, 0.38);
            for (what, bg, a, min) in [
                ("letter on the tile", s.icon.0.mix(s.icon.1, 0.5), 1.0, 4.0),
                ("open project: name", open, 0.95, 4.5),
                ("open project: branch", open, 0.72, 4.5),
                // The rows start lower, where the light is half gone.
                ("open tab", glass.mix(white, 0.055).mix(s.light, 0.26).mix(white, 0.07), 0.72, 4.5),
                ("other project: name", calm, 0.92, 4.5),
                ("other project: tab", calm, 0.76, 4.5),
                // At the right end no light is left.
                ("other project: time", glass.mix(white, 0.03).mix(s.light, 0.05), 0.54, 4.5),
            ] {
                let c = contrast(bg, a);
                assert!(c >= min, "colours {k}, {what}: {c:.2}");
            }
        }
    }

    #[test]
    fn names() {
        let p = Project { root: "C:\\Work\\Harbor".into(), ..Default::default() };
        assert_eq!(p.base_name(), "Harbor");
        assert_eq!(Project::default().base_name(), "Other");
        assert_eq!(clean("J:/"), "J:\\");
        assert_eq!(clean("J:\\a\\"), "J:\\a");
    }
}
