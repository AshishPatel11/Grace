//! Where the Git page stands: in a tab of its own, beside a chat or under it.
//!
//! The three small buttons in the title bar move it. Every tab can also be dragged down into the
//! page: a soft copper area shows where it will be when you let go. Nothing restarts by that.

use crate::app::{App, Deferred, Drag, MenuCtx, Tab};
use crate::gitview::{GitView, KEY};
use crate::layout::{Node, Rect};
use crate::theme::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    /// The edge of `r` that is nearest to a point in it.
    fn near(r: Rect, x: f32, y: f32) -> Edge {
        let (u, v) = ((x - r.x) / r.w.max(1.0), (y - r.y) / r.h.max(1.0));
        let all = [(u, Edge::Left), (1.0 - u, Edge::Right), (v, Edge::Top), (1.0 - v, Edge::Bottom)];
        all.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1
    }

    fn half(self, r: Rect) -> Rect {
        let (w, h) = ((r.w / 2.0).round(), (r.h / 2.0).round());
        match self {
            Edge::Left => Rect::new(r.x, r.y, w, r.h),
            Edge::Right => Rect::new(r.right() - w, r.y, w, r.h),
            Edge::Top => Rect::new(r.x, r.y, r.w, h),
            Edge::Bottom => Rect::new(r.x, r.bottom() - h, r.w, h),
        }
    }
}

/// The split right above a pane: does it stand side by side? None: the pane is alone.
fn side_by_side(n: &Node, id: u64) -> Option<bool> {
    let Node::Split { vertical, a, b, .. } = n else { return None };
    let is = |n: &Node| matches!(n, Node::Leaf(x) if *x == id);
    if is(a) || is(b) { Some(*vertical) } else { side_by_side(a, id).or(side_by_side(b, id)) }
}

impl App {
    /// Opens the Git page of the project you are in, or goes to it.
    pub fn open_git(&mut self) {
        let Some(from) = self.focused_id() else { return };
        if self.is_git(from) {
            return;
        }
        let Some(folder) = self.pane_folder(from) else {
            return self.show_toast("This tab has no folder.".into());
        };
        let group = self.tabs[self.active].group.clone();
        let there = self.tabs_in(&group).into_iter().find_map(|t| self.tabs[t].root.leaves().into_iter().find(|p| self.is_git(*p)).map(|p| (t, p)));
        if let Some((t, p)) = there {
            self.activate(t);
            self.focus_pane(p);
            return;
        }
        let account = self.panes.get(&from).map(|p| p.account.clone()).unwrap_or_default();
        let repo = crate::changes::repo_root(&folder).map(|r| r.to_string_lossy().into_owned());
        let id = self.add_pane("Git", Some(folder.clone()));
        if let Some(p) = self.panes.get_mut(&id) {
            p.account = account;
            p.git = Some(Box::new(GitView::new(&folder, repo)));
        }
        let place = self.project(&group).map_or(0, |p| p.git);
        if place == 0 {
            let (tid, project) = (self.id(), self.tabs[self.active].project.clone());
            self.tabs.insert(self.active + 1, Tab { project, ..Tab::new(tid, Node::Leaf(id)) });
            self.activate(self.active + 1);
        } else {
            let tab = &mut self.tabs[self.active];
            tab.zoom = None;
            tab.root.split(from, id, place == 1);
            tab.focus = id;
            self.relayout();
        }
        self.git_start(id);
        self.invalidate();
    }

    /// The Git page of the open tab, and where it stands: 0 tab, 1 beside, 2 under.
    pub fn git_here(&self) -> Option<(u64, usize)> {
        let t = self.tabs.get(self.active)?;
        let id = t.root.leaves().into_iter().find(|id| self.is_git(*id))?;
        Some((id, side_by_side(&t.root, id).map_or(0, |v| if v { 1 } else { 2 })))
    }

    pub fn git_place(&mut self, id: u64, to: usize) {
        let Some(ti) = self.tab_of(id) else { return };
        let now = side_by_side(&self.tabs[ti].root, id).map_or(0, |v| if v { 1 } else { 2 });
        if now == to {
            return;
        }
        let group = self.tabs[ti].group.clone();
        if to == 0 {
            self.detach_pane(id);
        } else {
            // Next to what it stood beside, or to the tab you were in before.
            let home = if now == 0 {
                self.other_tab(ti).map(|t| self.tabs[t].focus)
            } else {
                let home = self.tabs[ti].root.leaves().into_iter().find(|p| *p != id);
                self.detach_pane(id);
                home
            };
            let Some(home) = home else {
                return self.show_toast("Open a chat in this project first. Then Git can stand beside it.".into());
            };
            let Some(src) = self.tab_of(id) else { return };
            self.join_tab(src, home, to == 1);
            self.focus_pane(id);
        }
        self.git_remember(&group, to);
        self.invalidate();
    }

    /// The next time it opens in this project, it opens there.
    fn git_remember(&mut self, group: &str, to: usize) {
        if let Some(p) = self.projects.iter_mut().find(|p| crate::projects::same(&p.root, group)) {
            p.git = to as u8;
        }
        self.save_projects();
    }

    /// Another tab of the same project: the one you were in before, or the nearest.
    fn other_tab(&self, ti: usize) -> Option<usize> {
        let mates: Vec<usize> = self.tabs_in(&self.tabs[ti].group).into_iter().filter(|t| *t != ti).collect();
        let before = self.ui.drag_from.and_then(|id| self.tab_by_id(id)).filter(|t| mates.contains(t));
        before.or_else(|| mates.into_iter().min_by_key(|t| t.abs_diff(ti)))
    }

    pub fn git_place_menu(&mut self, id: u64, x: i32, y: i32) {
        let items = vec![(1001, "In its own tab".into()), (1002, "Beside the chat".into()), (1003, "Under the chat".into()), (0, String::new()), (1004, "Look again\tF5".into()), (1005, "Close\tCtrl+Shift+W".into())];
        self.pending.push(Deferred::Menu { items, x, y, ctx: MenuCtx::Git(id) });
    }

    pub fn git_place_command(&mut self, id: u64, cmd: u32) {
        match cmd {
            1001..=1003 => self.git_place(id, (cmd - 1001) as usize),
            1004 => self.git_start(id),
            1005 => self.close_pane(id, false),
            _ => self.git_command(id, cmd),
        }
    }

    // ---------------- the three buttons ----------------

    /// Puts them left of the meter. Returns how much room they take.
    pub fn git_place_room(&self) -> f32 {
        if self.git_here().is_some() { self.s(3.0 * 32.0 + 6.0) } else { 0.0 }
    }

    pub fn git_place_layout(&mut self, right: f32, room: f32) {
        self.ui.git_place = [Rect::default(); 3];
        if room <= 0.0 {
            return;
        }
        let s = self.gfx.scale;
        for i in 0..3 {
            self.ui.git_place[i] = Rect::new((right - (3 - i) as f32 * 32.0 * s).round(), (5.0 * s).round(), (30.0 * s).round(), (30.0 * s).round());
        }
    }

    pub fn git_place_click(&mut self, x: f32, y: f32) -> bool {
        let Some(i) = self.ui.git_place.iter().position(|r| r.contains(x, y)) else { return false };
        if let Some((id, _)) = self.git_here() {
            self.git_place(id, i);
        }
        true
    }

    pub fn git_place_hover(&self, x: f32, y: f32) -> Option<u64> {
        self.ui.git_place.iter().position(|r| r.contains(x, y)).map(|i| KEY | 90 << 24 | i as u64)
    }

    pub fn paint_git_place(&self) {
        let Some((_, on)) = self.git_here() else { return };
        let g = &self.gfx;
        let s = g.scale;
        for (i, r) in self.ui.git_place.iter().enumerate().filter(|r| r.1.w > 0.0) {
            let f = self.hover_fade.amount(KEY | 90 << 24 | i as u64);
            let a = if on == i { 0.10 } else { 0.0 } + 0.06 * f;
            if a > 0.0 {
                g.round(*r, 8.0 * s, HEAD_TEXT, a);
            }
            let c = TEXT_DIM.mix(HEAD_TEXT, if on == i { 1.0 } else { 0.25 + 0.6 * f });
            let (w, h) = ((14.0 * s).round(), (11.0 * s).round());
            let b = Rect::new((r.cx() - w / 2.0).round() + 0.5, (r.cy() - h / 2.0).round() + 0.5, w, h);
            g.outline(b, 2.5 * s, c, 1.2 * s);
            match i {
                1 => g.line(b.x + (8.5 * s).round(), b.y, b.x + (8.5 * s).round(), b.bottom(), 1.2 * s, c),
                2 => g.line(b.x, b.y + (6.5 * s).round(), b.right(), b.y + (6.5 * s).round(), 1.2 * s, c),
                _ => g.line(b.x, b.y + (3.5 * s).round(), b.right(), b.y + (3.5 * s).round(), 1.2 * s, c),
            }
        }
    }

    // ---------------- a tab dragged into the page ----------------

    /// The tab is held over the page. True: yes, so it does not move in its strip.
    pub fn tab_over_page(&mut self, tab: u64, x: f32, y: f32) -> bool {
        let page = self.page_rect();
        if y < page.y + self.s(12.0) || !page.contains(x, y) {
            if self.ui.drop.take().is_some() {
                if let Some(i) = self.tab_by_id(tab) {
                    self.activate(i);
                }
            }
            return false;
        }
        let Some(ti) = self.tab_by_id(tab) else { return false };
        if self.active == ti {
            // Under it shows the tab it can go into.
            let Some(other) = self.other_tab(ti) else { return false };
            self.activate(other);
        }
        let Some((id, r)) = self.ui.panes.iter().find(|p| p.1.contains(x, y)).copied() else { return true };
        self.ui.drop = Some((id, Edge::near(r, x, y)));
        self.invalidate();
        true
    }

    /// The button came up. True: the tab went into the page.
    pub fn tab_drop(&mut self, tab: u64) -> bool {
        let Some((target, edge)) = self.ui.drop.take() else { return false };
        let Some(src) = self.tab_by_id(tab) else { return false };
        let git = self.tabs[src].root.leaves().into_iter().find(|p| self.is_git(*p));
        let group = self.tabs[src].group.clone();
        let vertical = matches!(edge, Edge::Left | Edge::Right);
        let first = matches!(edge, Edge::Left | Edge::Top);
        let focus = self.tabs[src].focus;
        if self.join_tab(src, target, vertical) {
            if first {
                let t = self.active;
                self.tabs[t].root.swap_beside(target);
                self.relayout();
            }
            self.focus_pane(focus);
            if git.is_some() {
                self.git_remember(&group, if vertical { 1 } else { 2 });
            }
        }
        self.invalidate();
        true
    }

    pub fn paint_drop(&self) {
        let Some((id, edge)) = self.ui.drop else { return };
        if !matches!(self.ui.drag, Drag::Tab { .. }) {
            return;
        }
        let Some((_, r)) = self.ui.panes.iter().find(|p| p.0 == id) else { return };
        let g = &self.gfx;
        let s = g.scale;
        let b = edge.half(*r).inset(8.0 * s);
        g.fill_a(*r, BG, 0.35);
        g.blend(b, 14.0 * s, (ACCENT, 0.13), (ACCENT, 0.05), 1.0);
        g.blend_edge(b, 14.0 * s, (ACCENT, 0.42), (ACCENT, 0.18), 1.0, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_edge() {
        let r = Rect::new(100.0, 50.0, 800.0, 400.0);
        assert_eq!([(120.0, 250.0), (880.0, 250.0), (500.0, 60.0), (500.0, 440.0)].map(|(x, y)| Edge::near(r, x, y)), [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom]);
        assert_eq!(Edge::Right.half(r).x, 500.0);
        assert_eq!(Edge::Bottom.half(r).y, 250.0);
    }

    #[test]
    fn how_it_stands() {
        let mut n = Node::Leaf(1);
        assert_eq!(side_by_side(&n, 1), None);
        n.split(1, 2, true);
        n.split(2, 3, false);
        assert_eq!((side_by_side(&n, 1), side_by_side(&n, 3)), (Some(true), Some(false)));
        n.swap_beside(2);
        assert_eq!(n.leaves(), [1, 3, 2]);
    }
}
