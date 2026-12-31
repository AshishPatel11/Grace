//! Painting the window: tab strip, panes, cards, find box, tooltips.
//!
//! Speed trick: shaping text is the slow part, so each screen row keeps its
//! shaped text (`RowCache`). A row is only re-shaped when its content changes.

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::vte::ansi::CursorShape;
use windows::Win32::Graphics::DirectWrite::IDWriteTextLayout;

use crate::app::{Alert, App, Drag};
use crate::gfx::{Gfx, Rgb};
use crate::layout::Rect;
use crate::procmon::fmt_bytes;
use crate::theme::{self, *};
use crate::win::wstr;

pub struct Seg {
    col: usize,
    layout: IDWriteTextLayout,
    color: Rgb,
    /// Set for symbol/emoji pieces: drawn from a cached picture instead.
    special: Option<(Vec<u16>, usize, bool, bool)>,
    /// Set for a word whose letters join (script.rs).
    word: Option<Word>,
}

struct Word {
    /// See `Gfx::word`.
    squeeze: f32,
    /// Its cells, and the lines under and through them.
    places: usize,
    ul: bool,
    strike: bool,
}

#[derive(Default)]
pub struct RowCache {
    segs: Vec<Seg>,
    boxes: Vec<(usize, char, Rgb)>,
}

/// Shaped rows of one pane, keyed by the row's content.
/// Two generations: rows seen this frame and last frame. Older ones are dropped,
/// so the cache never grows past about two screens.
#[derive(Default)]
pub struct RowCaches {
    cur: std::collections::HashMap<u64, RowCache>,
    prev: std::collections::HashMap<u64, RowCache>,
}

impl RowCaches {
    pub fn clear(&mut self) {
        self.cur.clear();
        self.prev.clear();
    }

    fn get_or_build(&mut self, hash: u64, build: impl FnOnce() -> RowCache) -> &RowCache {
        if !self.cur.contains_key(&hash) {
            let v = self.prev.remove(&hash).unwrap_or_else(build);
            self.cur.insert(hash, v);
        }
        &self.cur[&hash]
    }

    fn end_frame(&mut self) {
        self.prev = std::mem::take(&mut self.cur);
    }
}

/// One visible cell, copied out of the terminal with its final colours.
pub struct VCell {
    pub c: char,
    pub zw: Option<Box<[char]>>,
    pub fg: Rgb,
    pub bg: Rgb,
    pub flags: Flags,
    pub sel: bool,
}

struct Snap {
    rows: Vec<(u64, Line, Vec<VCell>)>,
    cols: usize,
    lines: usize,
    off: i32,
    hist: usize,
    cursor: alacritty_terminal::term::RenderableCursor,
    cursor_char: char,
    cursor_wide: bool,
}

fn mix(h: u64, v: u64) -> u64 {
    (h ^ v).wrapping_mul(0x100000001b3)
}

fn cell_colors(cell: &Cell, colors: &alacritty_terminal::term::color::Colors) -> (Rgb, Rgb) {
    let mut fg = theme::resolve(cell.fg, colors);
    let mut bg = theme::resolve(cell.bg, colors);
    if cell.flags.contains(Flags::DIM) {
        fg = fg.mix(bg, 0.36);
    }
    if cell.flags.contains(Flags::INVERSE) {
        std::mem::swap(&mut fg, &mut bg);
    }
    if cell.flags.contains(Flags::HIDDEN) {
        fg = bg;
    }
    (fg, bg)
}

/// Box-drawing and block characters we draw ourselves, so lines join perfectly
/// between rows (fonts often leave a 1-pixel gap).
pub(crate) fn is_box(c: char) -> bool {
    matches!(c as u32, 0x2500..=0x2503 | 0x250C..=0x254B | 0x2550..=0x2570 | 0x2574..=0x2577 | 0x2580..=0x259F)
}

/// Arms of a line character: (left, right, up, down). 1 light, 2 heavy, 3 double.
fn arms(c: char) -> Option<[u8; 4]> {
    Some(match c as u32 {
        0x2500 => [1, 1, 0, 0],
        0x2501 => [2, 2, 0, 0],
        0x2502 => [0, 0, 1, 1],
        0x2503 => [0, 0, 2, 2],
        0x250C | 0x256D => [0, 1, 0, 1],
        0x2510 | 0x256E => [1, 0, 0, 1],
        0x2514 | 0x2570 => [0, 1, 1, 0],
        0x2518 | 0x256F => [1, 0, 1, 0],
        0x250F => [0, 2, 0, 2],
        0x2513 => [2, 0, 0, 2],
        0x2517 => [0, 2, 2, 0],
        0x251B => [2, 0, 2, 0],
        0x251C => [0, 1, 1, 1],
        0x2524 => [1, 0, 1, 1],
        0x252C => [1, 1, 0, 1],
        0x2534 => [1, 1, 1, 0],
        0x253C => [1, 1, 1, 1],
        0x2523 => [0, 2, 2, 2],
        0x252B => [2, 0, 2, 2],
        0x2533 => [2, 2, 0, 2],
        0x253B => [2, 2, 2, 0],
        0x254B => [2, 2, 2, 2],
        0x2550 => [3, 3, 0, 0],
        0x2551 => [0, 0, 3, 3],
        0x2554 => [0, 3, 0, 3],
        0x2557 => [3, 0, 0, 3],
        0x255A => [0, 3, 3, 0],
        0x255D => [3, 0, 3, 0],
        0x2560 => [0, 3, 3, 3],
        0x2563 => [3, 0, 3, 3],
        0x2566 => [3, 3, 0, 3],
        0x2569 => [3, 3, 3, 0],
        0x256C => [3, 3, 3, 3],
        0x2574 => [1, 0, 0, 0],
        0x2575 => [0, 0, 1, 0],
        0x2576 => [0, 1, 0, 0],
        0x2577 => [0, 0, 0, 1],
        _ => return None,
    })
}

pub(crate) fn draw_box(g: &Gfx, c: char, x: f32, y: f32, w: f32, h: f32, color: Rgb) {
    let th = g.line_th.max(1.0);
    let cx = (x + w / 2.0 - th / 2.0).round();
    let cy = (y + h / 2.0 - th / 2.0).round();
    // Rounded corners ╭ ╮ ╯ ╰: two straight arms joined by a quarter circle.
    if matches!(c as u32, 0x256D..=0x2570) {
        let (mx, my) = (cx + th / 2.0, cy + th / 2.0);
        let r = (w / 2.0).min(h / 2.0).max(2.0);
        let (l, rt, t, b) = (x.round(), (x + w).round(), y.round(), (y + h).round());
        let (pts, cw) = match c as u32 {
            0x256D => ([(mx, b), (mx, my + r), (mx + r, my), (rt, my)], true),
            0x256E => ([(l, my), (mx - r, my), (mx, my + r), (mx, b)], true),
            0x256F => ([(mx, t), (mx, my - r), (mx - r, my), (l, my)], true),
            _ => ([(mx, t), (mx, my - r), (mx + r, my), (rt, my)], false),
        };
        g.corner(pts, r, cw, th, color);
        return;
    }
    if let Some(a) = arms(c) {
        let seg = |weight: u8, horiz: bool, from: f32, to: f32| {
            let t = if weight == 2 { th * 2.0 } else { th };
            if weight == 3 {
                for off in [-th, th] {
                    if horiz {
                        g.fill(Rect::new(from, cy + off, to - from, th), color);
                    } else {
                        g.fill(Rect::new(cx + off, from, th, to - from), color);
                    }
                }
            } else if horiz {
                g.fill(Rect::new(from, cy - (t - th) / 2.0, to - from, t), color);
            } else {
                g.fill(Rect::new(cx - (t - th) / 2.0, from, t, to - from), color);
            }
        };
        let (right, bottom) = ((x + w).round(), (y + h).round());
        let (x, y) = (x.round(), y.round());
        if a[0] > 0 {
            seg(a[0], true, x, cx + th);
        }
        if a[1] > 0 {
            seg(a[1], true, cx, right);
        }
        if a[2] > 0 {
            seg(a[2], false, y, cy + th);
        }
        if a[3] > 0 {
            seg(a[3], false, cy, bottom);
        }
        return;
    }
    // Block shapes (█ ▀ ▌ ▛ ...). Every edge is snapped to a whole pixel, so blocks in
    // next-door cells touch exactly: no thin gap and no blurry seam between them.
    // Claude's logo is made of these.
    let (l, rt, t, b) = (x.round(), (x + w).round(), y.round(), (y + h).round());
    let (mx, my) = ((x + w / 2.0).round(), (y + h / 2.0).round());
    let col = |f: f32| (x + w * f).round();
    let row = |f: f32| (y + h * f).round();
    let fill = |x0: f32, y0: f32, x1: f32, y1: f32| {
        if x1 > x0 && y1 > y0 {
            g.fill(Rect::new(x0, y0, x1 - x0, y1 - y0), color);
        }
    };
    match c as u32 {
        0x2588 => fill(l, t, rt, b),
        0x2580 => fill(l, t, rt, my),
        0x2584 => fill(l, my, rt, b),
        0x258C => fill(l, t, mx, b),
        0x2590 => fill(mx, t, rt, b),
        // ▁ ... ▇: lower 1/8 to 7/8.
        0x2581..=0x2587 => fill(l, row(1.0 - (c as u32 - 0x2580) as f32 / 8.0), rt, b),
        // ▉ ... ▏: left 7/8 to 1/8 (▌ = 4/8 is handled above).
        0x2589..=0x258F => fill(l, t, col((0x2590 - c as u32) as f32 / 8.0), b),
        0x2591..=0x2593 => {
            let a = [0.25, 0.5, 0.75][(c as u32 - 0x2591) as usize];
            g.fill_a(Rect::new(l, t, rt - l, b - t), color, a);
        }
        0x2594 => fill(l, t, rt, row(1.0 / 8.0)),
        0x2595 => fill(col(7.0 / 8.0), t, rt, b),
        // Quadrants ▖ ▗ ▘ ▙ ▚ ▛ ▜ ▝ ▞ ▟: which of the 4 corners are filled.
        0x2596..=0x259F => {
            // Bits: upper-left, upper-right, lower-left, lower-right.
            let q: [bool; 4] = match c as u32 {
                0x2596 => [false, false, true, false],
                0x2597 => [false, false, false, true],
                0x2598 => [true, false, false, false],
                0x2599 => [true, false, true, true],
                0x259A => [true, false, false, true],
                0x259B => [true, true, true, false],
                0x259C => [true, true, false, true],
                0x259D => [false, true, false, false],
                0x259E => [false, true, true, false],
                _ => [false, true, true, true],
            };
            if q[0] {
                fill(l, t, mx, my);
            }
            if q[1] {
                fill(mx, t, rt, my);
            }
            if q[2] {
                fill(l, my, mx, b);
            }
            if q[3] {
                fill(mx, my, rt, b);
            }
        }
        _ => {}
    }
}

impl App {
    pub fn paint(&mut self) {
        if self.gfx.ensure_target(self.hwnd).is_err() {
            return;
        }
        // Windows can say "your size changed" while Grace is in the middle of something, and then
        // nobody hears it. A picture of the old size would be stretched over the window.
        let (w, h) = self.client();
        if self.gfx.target_size().is_some_and(|t| t != (w as u32, h as u32)) && w >= 1.0 && h >= 1.0 {
            self.gfx.resize(w as u32, h as u32);
            self.relayout();
        }
        // Time our drawing work only (not the wait for the screen refresh).
        let t0 = std::time::Instant::now();
        self.layout_bar();
        self.gfx.begin(BAR);
        let page = self.page_rect();
        self.gfx.fill(page, BG);

        self.ui.jump.clear();
        self.ui.cards.clear();
        self.ui.setup_links.clear();
        self.ui.thumbs.clear();
        self.ui.albums.clear();
        self.ui.code_buttons.clear();
        self.blink_needed = false;
        let panes = self.ui.panes.clone();
        let multi = panes.len() > 1;
        let focus = self.focused_id();
        for (id, r) in &panes {
            self.gfx.clip(*r);
            let pics = self.paint_pane(*id, *r, Some(*id) == focus);
            if multi && Some(*id) != focus && !self.panes.get(id).is_some_and(|p| p.shows()) {
                self.gfx.fill_a(*r, BG, 0.28);
            }
            // Thumbnails float over the pane's right edge, on empty space only.
            if let Some(pics) = pics {
                let (ox, oy) = self.text_origin(*r);
                self.paint_thumbs(*id, *r, ox, oy, pics);
            }
            self.paint_waking(*id, *r);
            self.gfx.unclip();
        }
        self.paint_boxes();
        self.paint_toolbars();
        self.paint_vim();
        for d in &self.ui.dividers {
            let hot = matches!(&self.ui.drag, Drag::Divider(x) if x.path == d.path) || d.rect.inset(-self.s(3.0)).contains(self.ui.mouse.0, self.ui.mouse.1);
            let c = if hot { ACCENT.mix(BG, 0.35) } else { BORDER };
            if d.vertical {
                self.gfx.fill(Rect::new(d.rect.cx().round() - 0.5, d.rect.y, 1.0, d.rect.h), c);
            } else {
                self.gfx.fill(Rect::new(d.rect.x, d.rect.cy().round() - 0.5, d.rect.w, 1.0), c);
            }
        }
        self.paint_drop();
        self.paint_search();
        self.gfx.card_edge(page, self.s(10.0), BAR, PAGE_EDGE);
        self.paint_bar();
        self.paint_git_place();
        self.paint_side();
        self.paint_caption();
        if self.hover_fade.busy() {
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), crate::app::TIMER_ANIM, 15, None);
            }
        }
        self.paint_tooltip();
        self.paint_share_tip();
        self.paint_limits_tip();
        self.paint_file_tip();
        self.paint_git_tip();
        self.paint_preview();
        self.paint_diff();
        self.paint_finder();
        self.paint_find_file();
        self.paint_chrome_note();
        self.paint_name_box();
        if self.ui.keycard.is_none() {
            self.paint_settings();
        }
        self.paint_toast();
        self.paint_menu();
        self.paint_share_card();
        self.paint_update_card();
        self.paint_modal();
        self.paint_vim_card();
        self.paint_keycard();
        self.paint_asks();
        self.schedule_blink();
        self.frame_us.push_back(t0.elapsed().as_micros() as u64);
        if self.frame_us.len() > 120 {
            self.frame_us.pop_front();
        }
        if !self.gfx.end() {
            self.gfx.drop_target();
            self.invalidate();
        }
    }

    /// Draws one pane. Returns what each screen row means for thumbnails (only for panes
    /// that show them).
    fn paint_pane(&mut self, id: u64, r: Rect, focused: bool) -> Option<crate::thumbs::ScreenPics> {
        if self.is_file(id) {
            self.paint_file(id, r, focused);
            return None;
        }
        if self.is_git(id) {
            self.paint_git(id, r, focused);
            return None;
        }
        if self.paint_welcome(id, r) {
            return None;
        }
        let (ox, oy) = self.text_origin(r);
        let p = self.panes.get(&id)?;
        if let Some(d) = &p.dormant {
            let d = d.clone();
            let cwd = p.cwd.clone().unwrap_or_default();
            let title = p.display_title();
            self.paint_card(id, r, &d, &cwd, &title);
            return None;
        }
        let live = p.live.as_ref()?;
        let term = live.term.clone();
        let pcols = p.cols.max(1);
        let want_thumbs = self.ui.thumb_panes.contains(&id);
        let chat_pane = p.is_claude();
        let chat = self.cfg.chat_style && chat_pane;
        let session = p.stats.claude.as_ref().map(|c| c.session_id.clone()).unwrap_or_default();

        // Letters we drew before Claude did: drop the ones Claude has drawn by now.
        let (guesses, guess_cursor) = {
            let p = self.panes.get_mut(&id).unwrap();
            if !p.predict.guesses.is_empty() {
                let t = term.lock();
                p.predict.settle(&*t);
            }
            (p.predict.guesses.clone(), p.predict.cursor)
        };

        // 1) Copy what is on screen, then let go of the terminal at once, so the
        //    program can keep printing while we draw. Only visible rows are copied:
        //    this is the "virtual scroll" - history length does not change the cost.
        let t_wait = std::time::Instant::now();
        // While you drag a selection in this pane: where the mouse is.
        let drag_at = match self.ui.drag {
            Drag::Select(d) if d == id => Some(self.ui.mouse),
            _ => None,
        };
        let (cell_w, cell_h) = (self.gfx.cell_w, self.gfx.cell_h);
        // Reading with Vim keys (vim.rs): the cursor is drawn at (row, column).
        let reads = focused && self.vim_reads();
        let mut read_at = None;
        let mut snap = {
            let mut t = term.lock();
            let waited = t_wait.elapsed().as_micros() as u64;
            let t_copy = std::time::Instant::now();
            let cols = t.columns().min(pcols);
            let lines = t.screen_lines();
            let grid = t.grid();
            let off = grid.display_offset() as i32;
            let colors = t.colors();
            let mut rows = Vec::with_capacity(lines);
            for row in 0..lines {
                let line = Line(row as i32 - off);
                let gr = &grid[line];
                let mut hash: u64 = 0xcbf29ce484222325;
                let mut cells = Vec::with_capacity(cols);
                for col in 0..cols {
                    let cell = &gr[Column(col)];
                    let (fg, bg) = cell_colors(cell, colors);
                    hash = mix(hash, cell.c as u64);
                    hash = mix(hash, ((fg.0 as u64) << 16) | ((fg.1 as u64) << 8) | fg.2 as u64);
                    hash = mix(hash, cell.flags.bits() as u64);
                    let zw = cell.zerowidth().map(|z| {
                        for c in z {
                            hash = mix(hash, *c as u64);
                        }
                        z.to_vec().into_boxed_slice()
                    });
                    cells.push(VCell { c: cell.c, zw, fg, bg, flags: cell.flags, sel: false });
                }
                rows.push((hash, line, cells));
            }
            let cursor = t.renderable_content().cursor;
            let cc = &t.grid()[cursor.point.line][cursor.point.column];
            let (cursor_char, cursor_wide) = (cc.c, cc.flags.contains(Flags::WIDE_CHAR));
            let hist = t.grid().history_size();

            // Full-screen programs (Claude) scroll by drawing every row again: move the
            // selection with the text and keep rows that leave the screen (selmem.rs).
            let p = self.panes.get_mut(&id).unwrap();
            let full = t.mode().contains(TermMode::ALT_SCREEN) && off == 0;
            p.chat_bottom = (full && chat_pane).then(|| {
                let end = crate::chat::chrome_from(&rows).max(1);
                // Claude's floating "Jump to bottom" bar does not scroll: the chat ends above it.
                let bar = |r: usize| rows[r].2.iter().map(|c| c.c).collect::<String>().contains("Jump to bottom");
                (end.saturating_sub(3)..end).find(|&r| bar(r)).unwrap_or(end).max(1)
            });
            let mut hide_sel = false;
            let end = p.chat_bottom.unwrap_or(lines).min(lines);
            let selected = full && (t.selection.is_some() || p.selmem.active());
            let hashes: Vec<Option<u64>> = if selected || (full && reads) {
                rows.iter().map(|(h, _, c)| (!c.iter().all(|x| x.c == ' ' && x.bg == BG)).then_some(*h)).collect()
            } else {
                Vec::new()
            };
            let mut vim_end = None;
            if reads {
                let r = self.ui.vim.reader(id, &mut *t, p.chat_bottom);
                if t.mode().contains(TermMode::ALT_SCREEN) {
                    if full {
                        r.follow(&hashes, end);
                    }
                    read_at = Some(r.at());
                    vim_end = r.visual.map(|_| (r.at().0, r.at().1, Side::Right));
                } else {
                    let c = t.vi_mode_cursor.point;
                    read_at = usize::try_from(c.line.0 + off).ok().map(|row| (row, c.column.0));
                }
            } else {
                self.ui.vim.lost(id);
            }
            if selected {
                let texts: Vec<Vec<char>> = rows
                    .iter()
                    .map(|(_, _, c)| c.iter().map(|x| if x.flags.contains(Flags::WIDE_CHAR_SPACER) { '\0' } else { x.c }).collect())
                    .collect();
                // The mouse above the chat selects from the top row's start; below it (over
                // the input box), to the last chat row's end.
                let drag = drag_at.map(|(mx, my)| {
                    let cf = (mx - ox) / cell_w;
                    let col = (cf.floor().max(0.0) as usize).min(cols.saturating_sub(1));
                    let side = if cf - cf.floor() < 0.5 { Side::Left } else { Side::Right };
                    let rf = ((my - oy) / cell_h).floor();
                    if rf < 0.0 {
                        (0, 0, Side::Left)
                    } else if rf as usize >= end {
                        (end - 1, cols.saturating_sub(1), Side::Right)
                    } else {
                        (rf as usize, col, side)
                    }
                });
                let drag = drag.or(vim_end);
                let cur = t.selection.clone();
                let range = cur.as_ref().and_then(|s| s.to_range(&*t)).map(|r| (r.start, r.end));
                let screen = crate::selmem::Screen { hashes: &hashes, cells: &texts, end };
                if let Some(new) = p.selmem.frame(screen, cur.as_ref(), range, drag) {
                    t.selection = new;
                }
                hide_sel = p.selmem.below_screen();
            } else if p.selmem.active() {
                p.selmem.reset();
            }
            let sel = if hide_sel { None } else { t.selection.as_ref().and_then(|s| s.to_range(&*t)) };
            if let Some(s) = &sel {
                for (_, line, cells) in rows.iter_mut() {
                    for (col, c) in cells.iter_mut().enumerate() {
                        c.sel = s.contains(Point::new(*line, Column(col)));
                    }
                }
            }
            self.perf.0 += waited;
            self.perf.1 += t_copy.elapsed().as_micros() as u64;
            Snap { rows, cols, lines, off, hist, cursor, cursor_char, cursor_wide }
        };
        // The link under the mouse, if its text is still where it was (Claude may have
        // scrolled since the mouse last moved).
        let link = self.ui.link.as_ref().filter(|(l, _)| *l == id).map(|(_, l)| l.clone()).filter(|l| {
            let mut s = String::new();
            for (_, line, cells) in &snap.rows {
                if *line < l.start.line || *line > l.end.line {
                    continue;
                }
                let c0 = if *line == l.start.line { l.start.column.0 } else { 0 };
                let c1 = if *line == l.end.line { l.end.column.0 } else { snap.cols.saturating_sub(1) };
                for c in cells.iter().take(c1 + 1).skip(c0) {
                    if !c.flags.contains(Flags::WIDE_CHAR_SPACER) {
                        s.push(c.c);
                    }
                }
            }
            s == self.ui.link_text
        });

        // Claude's chat drawn like a chat app (see chat.rs): what each row is, code boxes.
        let mut deco = None;
        if chat {
            let idx = if session.is_empty() {
                None
            } else {
                let i = self.chat_code.entry(session.clone()).or_insert_with(|| crate::chat::CodeIndex::new(&session));
                i.update();
                Some(&*i)
            };
            let p = self.panes.get_mut(&id).unwrap();
            let d = crate::chat::analyze(&mut snap.rows, idx, &mut p.chat_kinds);
            if crate::dev() {
                p.chat_info = Some(d.summary(&snap.rows));
            }
            deco = Some(d);
        }

        // 2) Draw from the copy.
        let t_draw = std::time::Instant::now();
        let mut shaped = 0u64;
        let g = &self.gfx;
        let (cw, ch) = (g.cell_w, g.cell_h);
        let cols = snap.cols;
        let fast = self.cfg.fast_symbols;
        let p = self.panes.get_mut(&id).unwrap();
        let mut pics = None;
        if want_thumbs {
            let cwd = p.stats.claude.as_ref().map(|c| c.cwd.clone()).filter(|c| !c.is_empty()).or_else(|| p.cwd.clone());
            if p.thumb_rows.len() > 3000 {
                p.thumb_rows.clear();
            }
            let mut rows = Vec::with_capacity(snap.rows.len());
            for (hash, _, cells) in &snap.rows {
                let info = p.thumb_rows.entry(*hash).or_insert_with(|| {
                    let text: String = cells.iter().map(|c| c.c).collect();
                    // Just after the last visible character (a wide one takes two columns).
                    let end = cells
                        .iter()
                        .rposition(|c| !crate::thumbs::is_free(c.c) || c.flags.contains(Flags::WIDE_CHAR_SPACER))
                        .map_or(0, |i| i + 1 + cells[i].flags.contains(Flags::WIDE_CHAR) as usize);
                    crate::thumbs::RowPics { refs: crate::thumbs::scan_row(&text, cwd.as_deref()), end }
                });
                rows.push(info.clone());
            }
            pics = Some(crate::thumbs::ScreenPics { cols, rows });
        }
        let geo = crate::chat::Geo { ox, oy, cw, ch, cols, s: g.scale };
        if let Some(d) = &mut deco {
            crate::chat::paint_under(g, d, &geo);
        }
        for (row, (hash, line, cells)) in snap.rows.iter().enumerate() {
            let y = oy + row as f32 * ch;
            let mut run: Option<(usize, Rgb)> = None;
            for col in 0..=cols {
                let bg = cells.get(col).and_then(|c| {
                    if c.sel {
                        Some(SELECTION)
                    } else if c.bg != BG {
                        Some(c.bg)
                    } else {
                        None
                    }
                });
                match (run, bg) {
                    (Some((_, c)), Some(b)) if c == b => {}
                    (prev, now) => {
                        if let Some((s, c)) = prev {
                            g.fill(Rect::new(ox + s as f32 * cw, y, (col - s) as f32 * cw, ch), c);
                        }
                        run = now.map(|b| (col, b));
                    }
                }
            }
            // The link under the mouse: a soft rounded highlight under the text and a thin
            // underline, both inside the row (nothing drawn over the rows around it).
            if let Some(l) = &link {
                if *line >= l.start.line && *line <= l.end.line {
                    let c0 = if *line == l.start.line { l.start.column.0 } else { 0 };
                    let c1 = if *line == l.end.line { l.end.column.0 } else { cols - 1 };
                    // Over two rows: not under the blanks at the end of one and the start of the other.
                    let blank = |c: &usize| cells.get(*c).is_none_or(|c| c.c == ' ' || c.c == '\0');
                    let c0 = (c0..c1).find(|c| !blank(c)).unwrap_or(c0);
                    let c1 = (c0..=c1).rev().find(|c| !blank(c)).unwrap_or(c1);
                    let (x0, w) = (ox + c0 as f32 * cw, (c1 + 1 - c0) as f32 * cw);
                    let pad = (ch * 0.08).max(1.0);
                    g.round(Rect::new(x0 - cw * 0.25, y + pad, w + cw * 0.5, ch - 2.0 * pad), ch * 0.22, LINK_HOVER, 0.22);
                    let uy = (y + g.underline_y).min(y + ch - pad - g.line_th);
                    g.fill_a(Rect::new(x0, uy, w, g.line_th.max(1.0)), LINK_HOVER, 0.9);
                }
            }
            // The cache is keyed by the row's content, so a line that scrolled up
            // one row is reused instead of being shaped again.
            let rc = p.cache.get_or_build(*hash, || {
                shaped += 1;
                build_row(g, cells)
            });
            let hidden = deco.as_ref().is_some_and(|d| d.hide[row]);
            for s in rc.segs.iter().filter(|_| !hidden) {
                if let Some(w) = &s.word {
                    let x = ox + s.col as f32 * cw;
                    g.draw_word(&(s.layout.clone(), w.squeeze), x, y, s.color);
                    for at in [w.ul.then_some(g.underline_y), w.strike.then_some(g.baseline * 0.68)].into_iter().flatten() {
                        g.fill(Rect::new(x, (y + at).round(), w.places as f32 * cw, g.line_th.max(1.0)), s.color);
                    }
                    continue;
                }
                match s.special.as_ref().filter(|_| fast) {
                    Some((t, f, u, k)) => g.draw_special(t, *f, *u, *k, ox + s.col as f32 * cw, y, s.color),
                    None => g.draw_layout(&s.layout, ox + s.col as f32 * cw, y, s.color),
                }
            }
            for (col, c, color) in &rc.boxes {
                draw_box(g, *c, ox + *col as f32 * cw, y, cw, ch, *color);
            }
        }
        p.cache.end_frame();
        if let Some(d) = &mut deco {
            let copied = self.ui.copied.filter(|c| c.1.elapsed() < std::time::Duration::from_millis(2500)).map(|c| c.0);
            crate::chat::paint_over(g, d, &geo, self.ui.mouse, copied, &mut self.ui.code_buttons);
        }
        self.perf.2 += t_draw.elapsed().as_micros() as u64;
        self.perf.3 += shaped;

        // Letters typed but not drawn by Claude yet (see predict.rs), in Claude's colour.
        for q in &guesses {
            let row = q.line + snap.off;
            if row < 0 || row as usize >= snap.lines {
                continue;
            }
            let (x, y) = (ox + q.col as f32 * cw, oy + row as f32 * ch);
            g.fill(Rect::new(x, y, cw, ch), BG);
            if q.clear_rest {
                g.fill(Rect::new(x + cw, y, (cols.saturating_sub(q.col + 1)) as f32 * cw, ch), BG);
            }
            if q.ch != ' ' {
                if let Some(l) = g.make_layout(&wstr(&q.ch.to_string()), 0, false, false) {
                    g.draw_layout(&l, x, y, q.color);
                }
            }
        }

        // Cursor. Not shown while you type in the box below (the box has its own caret).
        // While guesses wait, it sits after the last guessed letter.
        let (mut cursor, off, lines) = (snap.cursor, snap.off, snap.lines);
        let guessed = guess_cursor.filter(|_| !guesses.is_empty());
        if let Some((l, c)) = guessed {
            cursor.point = Point::new(Line(l), Column(c));
        }
        let crow = cursor.point.line.0 + off;
        let boxed = self.box_takes_keys() == Some(id);
        if let Some((row, col)) = read_at.filter(|(r, c)| *r < lines && *c < snap.cols) {
            // Reading: a copper block. It does not blink, and the program's own cursor rests.
            let cell = &snap.rows[row].2[col];
            let wide = if cell.flags.contains(Flags::WIDE_CHAR) { 2.0 } else { 1.0 };
            let (x, y) = (ox + col as f32 * cw, oy + row as f32 * ch);
            if self.focused {
                let block = Rect::new(x, y, cw * wide, ch);
                g.fill(block, ACCENT);
                letter_under(g, &snap.rows[row].2, col, (ox, y), block, BG);
            } else {
                g.outline(Rect::new(x, y, cw * wide, ch), 0.0, ACCENT.mix(BG, 0.4), 1.0);
            }
        } else if !boxed && cursor.shape != CursorShape::Hidden && crow >= 0 && (crow as usize) < lines {
            let x = ox + cursor.point.column.0 as f32 * cw;
            let y = oy + crow as f32 * ch;
            let wide = if snap.cursor_wide && guessed.is_none() { 2.0 } else { 1.0 };
            let cr = Rect::new(x, y, cw * wide, ch);
            let thin = (2.0 * g.scale).round().max(1.0);
            let live = focused && self.focused;
            // The cursor blinks only where you type. A move (Claude redraws, you type)
            // starts the blink again, so it stays solid while things happen.
            let a = if live {
                let at = (id, cursor.point.line.0, cursor.point.column.0);
                if self.blink_at != Some(at) {
                    self.blink_at = Some(at);
                    self.blink_from = std::time::Instant::now();
                }
                self.blink_needed = true;
                self.cursor_alpha()
            } else {
                1.0
            };
            match (cursor.shape, live) {
                (_, true) if a <= 0.0 => {}
                (CursorShape::Block, true) => {
                    g.fill_a(cr, CURSOR, a);
                    let c = if guessed.is_some() { ' ' } else { snap.cursor_char };
                    if c != ' ' && !is_box(c) {
                        // The letter under the block turns from its own colour to the background.
                        let col = cursor.point.column.0;
                        if let Some((_, _, cells)) = snap.rows.get(crow as usize).filter(|r| col < r.2.len()) {
                            letter_under(g, cells, col, (ox, y), cr, cells[col].fg.mix(BG, a));
                        }
                    }
                }
                (CursorShape::Beam, true) => g.fill_a(Rect::new(x, y, thin, ch), CURSOR, a),
                (CursorShape::Underline, true) => g.fill_a(Rect::new(x, y + ch - thin, cw * wide, thin), CURSOR, a),
                _ => g.outline(cr, 0.0, CURSOR.mix(BG, 0.3), 1.0),
            }
        }

        // Scroll position + "jump to bottom".
        let hist = snap.hist;
        let hover = r.contains(self.ui.mouse.0, self.ui.mouse.1) && self.ui.mouse.0 > r.right() - self.s(14.0);
        if hist > 0 && (off > 0 || hover || matches!(self.ui.drag, Drag::Scroll(x) if x == id)) {
            let total = (hist + lines) as f32;
            let th = (r.h * lines as f32 / total).max(self.s(24.0));
            let frac = (hist as f32 - off as f32) / hist.max(1) as f32;
            let ty = r.y + (r.h - th) * frac;
            let bw = self.s(if hover { 8.0 } else { 5.0 });
            g.round(Rect::new(r.right() - bw - self.s(3.0), ty, bw, th), bw / 2.0, TEXT_DIM, 0.55);
        }
        if off > 0 {
            let label = format!("↓  {off} lines below");
            let w = g.measure(&label, &g.ui_small) + self.s(24.0);
            let cr = Rect::new(r.right() - w - self.s(18.0), r.bottom() - self.s(38.0), w, self.s(26.0));
            g.round(cr, cr.h / 2.0, CARD, 0.96);
            g.outline(cr, cr.h / 2.0, BORDER, 1.0);
            g.text(&label, &g.ui_center, cr, TEXT);
            self.ui.jump.push((id, cr));
        }
        pics
    }

    fn paint_card(&mut self, id: u64, r: Rect, d: &crate::pane::Dormant, cwd: &str, title: &str) {
        let g = &self.gfx;
        if let Some(name) = self.switching_to(id) {
            // Less than a second: its old Claude ends, then the chat opens again.
            g.text(&format!("Switching to {name}…"), &g.ui_center, r, TEXT_DIM);
            return;
        }
        if d.no_claude {
            let (card, link) = crate::missing::paint_card(g, r);
            self.ui.setup_links.push((id, link));
            self.ui.cards.push((id, card));
            return;
        }
        self.paint_sleeping(id, r, d, cwd, title);
    }

    fn paint_search(&self) {
        let Some(s) = &self.ui.search else { return };
        let Some((_, pane)) = self.ui.panes.iter().find(|(id, _)| *id == s.pane) else { return };
        let file = self.file_find_box(s);
        let r = file.as_ref().map_or(pane, |f| &f.0);
        let g = &self.gfx;
        let w = self.s(330.0).min(r.w - self.s(20.0));
        if w < self.s(60.0) {
            return;
        }
        // In a very low pane it goes over the header, not out of the window.
        let y = (r.y + self.s(8.0)).min(pane.bottom() - self.s(38.0)).max(pane.y + self.s(3.0));
        let br = Rect::new(r.right() - w - self.s(14.0), y, w, self.s(32.0));
        // Red only says one thing here: nothing was found.
        let none = s.found == Some(false);
        g.float(br, self.s(8.0), CARD, if none { RED } else { RULE });
        let (label, q) = file.as_ref().map_or(("Find", s.query.as_str()), |f| (f.1, f.2.as_str()));
        let hint = match s.found {
            _ if file.is_some() => file.as_ref().map_or("", |f| &f.3),
            Some(false) => "no match",
            _ => "Enter older · Shift+Enter newer",
        };
        let q = format!("{q}▏");
        let lw = g.measure(label, &g.ui).ceil();
        let x = br.x + self.s(12.0) + lw + self.s(8.0);
        let mut hw = g.measure(hint, &g.ui_small).ceil() + self.s(6.0);
        if file.is_none() && !none && x + g.measure(&q, &g.ui) > br.right() - hw - self.s(12.0) {
            hw = 0.0; // your words need the room of the keys' names
        }
        g.text(label, &g.ui, Rect::new(br.x + self.s(12.0), br.y, lw + 2.0, br.h), TEXT_DIM);
        g.text(&q, &g.ui, Rect::new(x, br.y, (br.right() - hw - self.s(12.0) - x).max(0.0), br.h), TEXT);
        if hw > 0.0 {
            g.text(hint, &g.ui_small, Rect::new(br.right() - hw - self.s(6.0), br.y, hw, br.h), if none { RED } else { TEXT_DIM });
        }
    }

    fn paint_bar(&self) {
        let g = &self.gfx;
        let (mx, my) = self.ui.mouse;
        let s = g.scale;
        // A tab just closed: the others slide into place (and keep drawing until done).
        let slide = self.ui.tab_slide.as_ref().map(|sl| (sl.progress(), sl.gone));
        if slide.is_some_and(|(p, _)| p < 1.0) {
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), crate::app::TIMER_ANIM, 15, None);
            }
        }
        // The closed tab fades out where it was.
        if let Some((p, gone)) = slide.filter(|(p, _)| *p < 1.0) {
            let r = Rect::new(gone.x, gone.y, gone.w * (1.0 - p), gone.h);
            if r.w > 2.0 {
                g.round(r, 8.0 * s, TAB_HOVER, 1.0 - p);
            }
        }
        let closing = match self.ui.drag {
            Drag::TabClose { tab, .. } => Some(tab),
            _ => None,
        };
        // Tabs of more than one project next to each other: each says which one it is in.
        let tiles = self.side_w() <= 0.0 && self.open_projects().len() > 1;
        for (i, hit) in self.ui.tabs.iter().enumerate() {
            if hit.rect.w <= 0.0 {
                continue; // another project's tab: only in the sidebar
            }
            let dx = self.tab_dx(i);
            let shift = |r: Rect| Rect::new(r.x + dx, r.y, r.w, r.h);
            let hit = crate::app::TabHit { rect: shift(hit.rect), close: shift(hit.close), badge: shift(hit.badge) };
            let r = hit.rect;
            let active = i == self.active;
            let fade = self.hover_fade.amount(self.tabs[i].id | 2 << 40);
            let hover = fade > 0.0;
            let under = if active { TAB_ON } else { BAR.mix(TAB_HOVER, fade) };
            if active {
                g.round(r, 8.0 * s, TAB_ON, 1.0);
            } else if hover {
                g.round(r, 8.0 * s, TAB_HOVER, fade);
            }
            // A short line between two resting tabs.
            let next = self.ui.tabs.get(i + 1).filter(|t| t.rect.w > 0.0).map(|_| self.hover_fade.amount(self.tabs[i + 1].id | 2 << 40));
            if let Some(f) = next.filter(|_| !active && i + 1 != self.active) {
                g.fill_a(Rect::new((r.right() + 1.5 * s).round(), r.cy() - 6.0 * s, 1.0, 12.0 * s), TAB_EDGE, 1.0 - fade.max(f));
            }

            // Status dot.
            let alert = self.tabs[i].alert;
            let cy = r.cy();
            let mut tx = r.x + 11.0 * s;
            if tiles {
                let ts = (18.0 * s).round();
                self.paint_tile(&self.tabs[i].group, Rect::new((tx - 5.0 * s).round(), (cy - ts / 2.0).round(), ts, ts), 1.0);
                tx += 21.0 * s;
            }
            self.paint_mark(self.tab_mark(i), tx + 6.0 * s, cy, 1.0);
            tx += 20.0 * s;

            // RAM badge.
            let mem = self.tab_mem(i);
            let warn = self.cfg.ram_warn_mb * 1_048_576;
            // The × only takes room while it shows.
            let shows_close = hit.close.w > 0.0 && (active || hover);
            let mut text_end = if shows_close || hit.badge.w > 0.0 { hit.close.x - 4.0 * s } else { r.right() - 9.0 * s };
            if mem > 0 && hit.badge.w > 0.0 {
                let label = fmt_bytes(mem).replace(" GB", "G").replace(" MB", "M");
                let refresh = self.refresh_hint(i);
                let (fg, bg) = if mem >= warn * 2 {
                    (RED, Some(RED))
                } else if mem >= warn {
                    (AMBER, Some(AMBER))
                } else {
                    (TEXT_DIM, None)
                };
                let b = Rect::new(hit.badge.x, cy - hit.badge.h / 2.0, hit.badge.w, hit.badge.h);
                if let Some(c) = bg {
                    g.round(b, b.h / 2.0, c, 0.18);
                }
                if refresh {
                    // "Refresh frees RAM": a refresh icon before the number.
                    let iw = 11.0 * s;
                    let lw = g.measure(&label, &g.ui_small);
                    let x0 = b.cx() - (iw + 3.0 * s + lw) / 2.0;
                    g.text(crate::linkmenu::I_REFRESH, &g.icons_small, Rect::new(x0, b.y, iw, b.h), fg);
                    g.text(&label, &g.ui_small, Rect::new(x0 + iw + 3.0 * s, b.y, lw + 2.0, b.h), fg);
                } else {
                    g.text(&label, &g.ui_center_small(), b, fg);
                }
                text_end = b.x - 4.0 * s;
            }
            // Its account. With the sidebar open that says it already: only next to a whole title.
            let keep = if self.side_w() > 0.0 { f32::MAX } else { 90.0 * s };
            text_end -= self.paint_account(i, tx, text_end, cy, keep, under, 1.0);

            let title = self.tab_title(i);
            let mut tx = tx;
            if self.tabs[i].zoom.is_some() {
                // One pane shown full size: a full-screen icon before the title.
                g.text(crate::linkmenu::I_ZOOM, &g.icons_small, Rect::new(tx, cy - 6.0 * s, 12.0 * s, 12.0 * s), TEXT_DIM);
                tx += 16.0 * s;
            }
            let title_r = Rect::new(tx, r.y, (text_end - tx).max(10.0), r.h);
            if let Some((crate::app::Rename::Tab(id), text)) = &self.ui.rename {
                if *id == self.tabs[i].id {
                    self.paint_rename(text, Rect::new(tx - 4.0 * s, cy - 11.0 * s, (hit.close.right() - tx).max(40.0), 22.0 * s));
                    continue;
                }
            }
            let tc = if active { HEAD_TEXT } else { TEXT_DIM.mix(TEXT, 0.5 * fade) };
            // Two letters say nothing: a very narrow tab shows its tile and dot only.
            if text_end - tx >= 24.0 * s {
                g.text(&title, if active || alert != Alert::None { &g.ui_bold } else { &g.ui }, title_r, tc);
            }

            if shows_close {
                let c = hit.close;
                let c = Rect::new(c.x, cy - c.h / 2.0, c.w, c.h);
                if closing == Some(self.tabs[i].id) {
                    g.round(c, 5.0 * s, RED, 0.35);
                } else if c.contains(mx, my) {
                    g.round(c, 5.0 * s, TEXT, 0.1);
                }
                let k = 4.0 * s;
                let col = if c.contains(mx, my) { TEXT } else if active { TEXT_DIM } else { under.mix(TEXT_DIM, fade) };
                g.line(c.cx() - k, c.cy() - k, c.cx() + k, c.cy() + k, 1.3 * s, col);
                g.line(c.cx() + k, c.cy() - k, c.cx() - k, c.cy() + k, 1.3 * s, col);
            }
        }

        // + and the ☰ of its menu (sliding with the tabs).
        let pdx = self.ui.tab_slide.as_ref().map_or(0.0, |sl| (sl.plus_x - self.ui.plus.x) * (1.0 - sl.progress()));
        let moved = |r: Rect| Rect::new(r.x + pdx, r.y, r.w, r.h);
        for (r, plus) in [(moved(self.ui.plus), true), (moved(self.ui.menu), false)] {
            let fade = self.hover_fade.amount(if plus { 3 << 40 } else { 4 << 40 });
            if fade > 0.0 {
                g.round(r, 8.0 * s, TAB_HOVER, fade);
            }
            let (cx, cy) = (r.cx(), r.cy());
            if plus {
                let k = 6.0 * s;
                g.line(cx - k, cy, cx + k, cy, 1.5 * s, TEXT_DIM);
                g.line(cx, cy - k, cx, cy + k, 1.5 * s, TEXT_DIM);
            } else {
                for d in [-4.5, 0.0, 4.5] {
                    g.line(cx - 6.0 * s, cy + d * s, cx + 6.0 * s, cy + d * s, 1.5 * s, TEXT_DIM);
                }
            }
        }

        // System RAM meter on the right.
        if self.sys.total > 0 && self.ui.sys.w > 0.0 {
            let r = self.ui.sys;
            let used = self.sys.total - self.sys.avail;
            let frac = used as f32 / self.sys.total as f32;
            let c = if frac >= 0.9 { RED } else if frac >= 0.78 { AMBER } else { GREEN };
            let label = format!("RAM {:.1}/{:.1} GB", used as f64 / 1.073_741_824e9, self.sys.total as f64 / 1.073_741_824e9);
            let cy = r.cy();
            g.text(&label, &g.ui_small, Rect::new(r.x, cy - 10.0 * s, r.w, 14.0 * s), TEXT_DIM);
            let bar = Rect::new(r.x, cy + 6.0 * s, r.w - 6.0 * s, 3.0 * s);
            g.round(bar, 1.5 * s, BORDER, 1.0);
            g.round(Rect::new(bar.x, bar.y, (bar.w * frac).max(2.0), bar.h), 1.5 * s, c, 1.0);
        }
    }

    fn paint_toast(&self) {
        let Some((text, _)) = &self.toast else { return };
        let g = &self.gfx;
        let s = g.scale;
        // In the middle of the page, above the toolbar and the typing box.
        let page = self.page_rect();
        let tw = (g.measure(text, &g.ui) + 36.0 * s).min(page.w - 24.0 * s);
        let floor = self.ui.tools.iter().map(|t| t.rect.y).chain(self.ui.boxes.iter().map(|b| b.rect.y)).fold(page.bottom(), f32::min);
        let y = (floor - 46.0 * s).max(page.y + 12.0 * s);
        let r = Rect::new((page.cx() - tw / 2.0).round(), y.round(), tw, 34.0 * s);
        g.float(r, r.h / 2.0, TAB_ON, RULE);
        g.text(text, &g.ui_center, r, TEXT);
    }

    fn paint_tooltip(&self) {
        let (mx, my) = self.ui.mouse;
        if !matches!(self.ui.drag, Drag::None) || my > self.bar_h() || self.menu_open() {
            return;
        }
        let mut lines: Vec<String> = Vec::new();
        if self.ui.sys.contains(mx, my) && self.sys.total > 0 {
            let gb = |b: u64| b as f64 / 1.073_741_824e9;
            let tabs: u64 = (0..self.tabs.len()).map(|i| self.tab_mem(i)).sum();
            lines.push(format!("Free RAM: {:.1} GB of {:.1} GB", gb(self.sys.avail), gb(self.sys.total)));
            lines.push(format!("Committed: {:.1} of {:.1} GB (RAM + page file)", gb(self.sys.commit_used), gb(self.sys.commit_limit)));
            lines.push(format!("Programs in your tabs: {}", fmt_bytes(tabs)));
            lines.push(format!("Grace itself: {}", fmt_bytes(self.sys.self_mem)));
        } else if let Some(i) = self.ui.tabs.iter().position(|t| t.badge.contains(mx, my) || t.rect.contains(mx, my)) {
            if self.ui.tabs[i].badge.w <= 0.0 {
                // No room for the whole title in the tab: say it here.
                lines.push(self.tab_title(i));
                lines.push(format!("{}  ·  {}", self.project_label(&self.tabs[i].group), fmt_bytes(self.tab_mem(i))));
            } else if !self.ui.tabs[i].badge.inset(-4.0).contains(mx, my) {
                return;
            }
            for id in self.tabs[i].root.leaves() {
                if let Some(p) = self.panes.get(&id) {
                    for (name, b) in &p.stats.top {
                        lines.push(format!("{name}  {}", fmt_bytes(*b)));
                    }
                }
            }
            if let Some(name) = self.tab_account(i) {
                lines.push(format!("Account: {name}"));
            }
            if self.refresh_hint(i) {
                lines.push(format!(
                    "Idle for a while. Click this badge to refresh the chat (frees about {}).",
                    fmt_bytes(self.refresh_gain(i))
                ));
            } else if self.tab_mem(i) >= self.cfg.ram_warn_mb * 1_048_576 {
                lines.push("Right-click the tab > Refresh chat or Sleep to free it.".into());
            }
        }
        if lines.is_empty() {
            return;
        }
        let g = &self.gfx;
        let s = g.scale;
        let (cw, _) = self.client();
        // Never wider than the window: a long line ends in "…".
        let w = (lines.iter().map(|l| g.measure(l, &g.ui)).fold(0.0, f32::max) + 24.0 * s).min((cw - 12.0).max(0.0));
        let h = lines.len() as f32 * 20.0 * s + 14.0 * s;
        let x = (mx - w / 2.0).min(cw - w - 6.0).max(6.0);
        let r = Rect::new(x, self.bar_h() + 4.0 * s, w, h);
        g.float(r, 8.0 * s, CARD, BORDER);
        for (k, l) in lines.iter().enumerate() {
            g.text(l, &g.ui, Rect::new(r.x + 12.0 * s, r.y + 7.0 * s + k as f32 * 20.0 * s, w - 20.0 * s, 20.0 * s), TEXT);
        }
    }
}

impl Gfx {
    /// Its own format: `clone()` of a format only copies the pointer, so changing the
    /// alignment of a clone would centre `ui_small` everywhere.
    fn ui_center_small(&self) -> windows::Win32::Graphics::DirectWrite::IDWriteTextFormat {
        self.ui_small_center.clone()
    }
}

/// Where the word that starts at `from` ends: all its letters join and look the same.
fn word_end(cells: &[VCell], from: usize) -> usize {
    let look = |c: &VCell| (c.fg, c.flags & (Flags::BOLD | Flags::ITALIC | Flags::ALL_UNDERLINES | Flags::STRIKEOUT));
    let more = cells[from..].iter().take_while(|c| crate::script::joins(c.c) && look(c) == look(&cells[from])).count();
    from + more.max(1)
}

/// The word in these cells, ready to draw.
fn word(g: &Gfx, cells: &[VCell], from: usize, end: usize) -> Option<(IDWriteTextLayout, f32)> {
    let text: String = cells[from..end].iter().flat_map(|c| std::iter::once(c.c).chain(c.zw.iter().flat_map(|z| z.iter().copied()))).collect();
    let fl = cells[from].flags;
    let fmt = (fl.contains(Flags::BOLD) as usize) | ((fl.contains(Flags::ITALIC) as usize) << 1);
    let units: Vec<u16> = text.encode_utf16().collect();
    g.word(&units, fmt, end - from, cells.get(end).is_none_or(|c| c.c == ' '))
}

/// The letter under a block cursor, in the colour `c`. `at`: the left end of the row.
fn letter_under(g: &Gfx, cells: &[VCell], col: usize, at: (f32, f32), block: Rect, c: Rgb) {
    let cell = &cells[col];
    if !crate::script::joins(cell.c) {
        if let Some(l) = g.make_layout(&wstr(&cell.c.to_string()), 0, false, false).filter(|_| cell.c != ' ') {
            g.draw_layout(&l, block.x, at.1, c);
        }
        return;
    }
    // A part of a word: the word again, seen only through the block.
    let mut from = 0;
    while word_end(cells, from) <= col {
        from = word_end(cells, from);
    }
    if let Some(w) = word(g, cells, from, word_end(cells, from)) {
        g.clip(block);
        g.draw_word(&w, at.0 + from as f32 * g.cell_w, at.1, c);
        g.unclip();
    }
}

/// Split a row into runs we can shape once and draw many times.
fn build_row(g: &Gfx, cells: &[VCell]) -> RowCache {
    let mut out = RowCache::default();
    #[derive(PartialEq, Clone, Copy)]
    struct Style {
        fg: Rgb,
        fmt: usize,
        ul: bool,
        strike: bool,
        main_font: bool,
    }
    let mut buf: Vec<u16> = Vec::new();
    let mut start = 0usize;
    let mut cur: Option<Style> = None;
    let flush = |buf: &mut Vec<u16>, start: usize, st: Option<Style>, out: &mut RowCache| {
        if let Some(st) = st {
            let mut end = buf.len();
            if !st.ul && !st.strike {
                while end > 0 && buf[end - 1] == b' ' as u16 {
                    end -= 1;
                }
            }
            if end > 0 {
                if let Some(layout) = g.make_layout(&buf[..end], st.fmt, st.ul, st.strike) {
                    let special = (!st.main_font).then(|| (buf[..end].to_vec(), st.fmt, st.ul, st.strike));
                    out.segs.push(Seg { col: start, layout, color: st.fg, special, word: None });
                }
            }
        }
        buf.clear();
    };
    // The first cell behind the word that was put in last.
    let mut behind = 0;
    for (col, cell) in cells.iter().enumerate() {
        if col < behind || cell.flags.contains(Flags::WIDE_CHAR_SPACER) || cell.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER) {
            continue;
        }
        let fg = cell.fg;
        let c = cell.c;
        if crate::script::joins(c) {
            flush(&mut buf, start, cur.take(), &mut out);
            let end = word_end(cells, col);
            if let Some((layout, squeeze)) = word(g, cells, col, end) {
                let (ul, strike) = (cell.flags.intersects(Flags::ALL_UNDERLINES), cell.flags.contains(Flags::STRIKEOUT));
                out.segs.push(Seg { col, layout, color: fg, special: None, word: Some(Word { squeeze, places: end - col, ul, strike }) });
            }
            behind = end;
            continue;
        }
        if is_box(c) {
            flush(&mut buf, start, cur.take(), &mut out);
            out.boxes.push((col, c, fg));
            continue;
        }
        let fl = cell.flags;
        let fmt = (fl.contains(Flags::BOLD) as usize) | ((fl.contains(Flags::ITALIC) as usize) << 1);
        let ul = fl.intersects(Flags::ALL_UNDERLINES);
        let strike = fl.contains(Flags::STRIKEOUT);
        let wide = fl.contains(Flags::WIDE_CHAR);
        let zw = cell.zw.as_deref();
        let main_font = !wide && g.has_glyph(c) && zw.is_none_or(|z| z.iter().all(|x| g.has_glyph(*x)));
        if c == ' ' && !ul && !strike && cur.is_some_and(|s| s.main_font) {
            // Spaces join the current run (keeps runs long and cheap).
            buf.push(b' ' as u16);
            continue;
        }
        let st = Style { fg, fmt, ul, strike, main_font };
        // A character from another font (⏵ ⎿ ✻, emoji) gets its own piece. That font's
        // letters are often wider than our cell, so two in a row would push the second one
        // into the next column (⏵⏵ came out as "⏵ ⏵").
        let alone = wide || !main_font;
        if alone || cur != Some(st) {
            flush(&mut buf, start, cur.take(), &mut out);
            start = col;
            cur = Some(st);
        }
        let mut tmp = [0u16; 2];
        buf.extend_from_slice(c.encode_utf16(&mut tmp));
        if let Some(z) = zw {
            for x in z {
                buf.extend_from_slice(x.encode_utf16(&mut tmp));
            }
        }
        if alone {
            flush(&mut buf, start, cur.take(), &mut out);
        }
    }
    flush(&mut buf, start, cur.take(), &mut out);
    out
}
