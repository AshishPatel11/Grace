//! Claude Code or Git is not on this PC. Grace looks where Claude can be all the same, and if it
//! is nowhere, the tab shows what to do instead of an error.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::app::App;
use crate::gfx::{Gfx, Rgb};
use crate::layout::Rect;
use crate::theme::*;

const SETUP_PAGE: &str = "https://code.claude.com/docs/en/setup";

/// The first folder of a PATH that has this file. (Not from a folder like ".": anyone could put a
/// program there.)
fn folder_with(file: &str, path: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(path).find(|d| d.is_absolute() && d.join(file).is_file())
}

fn path_now() -> OsString {
    std::env::var_os("PATH").unwrap_or_default()
}

/// Windows did not find `claude`. It can be there all the same:
/// - You installed it while Grace was open. Then Windows knows a newer PATH than Grace.
/// - Anthropic's installer puts it in `~\.local\bin`, and that is not always in PATH.
/// - npm makes a `claude.cmd`. By itself Windows only finds .exe files, so cmd has to start it.
///
/// Returns the command to run instead. The folder goes in Grace's PATH, so shells find it too.
pub fn claude_elsewhere(cmd: &str) -> Option<String> {
    let (now, mut all) = (path_now(), path_now());
    // The test copy never looks at the real PATH: the real Claude is in it.
    let saved = if crate::dev() { None } else { crate::fresh_user_env() };
    let saved = saved.and_then(|env| env.into_iter().find(|(k, _)| k.eq_ignore_ascii_case("PATH")));
    let own = std::env::var_os("USERPROFILE").map(|home| Path::new(&home).join(r".local\bin").into_os_string());
    for more in saved.map(|(_, v)| v.into()).into_iter().chain(own) {
        all.push(";");
        all.push(more);
    }
    let (dir, run) = find_claude(cmd, &all)?;
    if !std::env::split_paths(&now).any(|d| d == dir) {
        let mut path = now;
        path.push(";");
        path.push(&dir);
        crate::log(&format!("found claude in {}", dir.display()));
        // SAFETY: on Windows the environment can be changed while other threads run.
        unsafe { std::env::set_var("PATH", path) };
    }
    Some(run)
}

/// Where `claude` is, and the command that starts it. None for a command with a whole path: that
/// one says itself where it is.
fn find_claude(cmd: &str, path: &OsStr) -> Option<(PathBuf, String)> {
    let first = cmd.split_whitespace().next()?;
    if first.contains(['\\', '/', '"']) {
        return None;
    }
    if let Some(dir) = folder_with("claude.exe", path) {
        return Some((dir, cmd.into()));
    }
    let dir = folder_with("claude.cmd", path)?;
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    // With /s cmd takes away the first and the last quote and leaves the rest as it is.
    Some((dir, format!(r#"{root}\System32\cmd.exe /d /s /c "{cmd}""#)))
}

/// Does this command start a Claude that is on this PC?
pub fn claude_is_here(cmd: &str) -> bool {
    let cmd = cmd.trim();
    let first = match cmd.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(""),
        None => cmd.split_whitespace().next().unwrap_or(""),
    };
    if first.contains(['\\', '/']) {
        // A folder name can have spaces, also without quotes around it.
        return Path::new(first).is_file() || Path::new(cmd).is_file();
    }
    claude_elsewhere(cmd).is_some()
}

pub fn open_setup_page() {
    crate::win::shell_open(SETUP_PAGE);
}

/// Why `git` gave no answer.
pub fn git_says() -> String {
    if folder_with("git.exe", &path_now()).is_some() {
        "Git did not answer here.".into()
    } else {
        "Git is not on this PC, so Grace cannot show what changed. You can get it at git-scm.com.".into()
    }
}

/// The card of a tab that needs Claude Code. Returns where its link is.
pub fn paint_card(g: &Gfx, r: Rect) -> (Rect, Rect) {
    let s = |v: f32| (v * g.scale).round();
    let (w, h, pad) = (s(420.0).min(r.w - s(40.0)), s(150.0), s(20.0));
    let card = Rect::new(r.cx() - w / 2.0, r.cy() - h / 2.0, w, h);
    g.round(card, s(12.0), CARD, 1.0);
    g.outline(card, s(12.0), BORDER, 1.0);
    let line = |i: f32| Rect::new(card.x + pad, card.y + pad + i * s(24.0), card.w - 2.0 * pad, s(22.0));
    let text = |i: f32, t: &str, bold: bool, c: Rgb| g.text(t, if bold { &g.ui_bold } else { &g.ui }, line(i), c);
    text(0.0, "Claude Code is not on this PC yet", true, TEXT);
    text(1.0, "Grace is only the window for it. Install it first:", false, TEXT_DIM);
    let words = "Open the setup page";
    let mut link = line(2.0);
    link.w = g.measure(words, &g.ui).ceil().min(link.w);
    g.text(words, &g.ui, link, LINK_HOVER);
    g.fill(Rect::new(link.x, link.bottom() - s(3.0), link.w, g.scale.max(1.0).round()), LINK_HOVER.mix(CARD, 0.5));
    text(3.6, "Then press Enter or click here to start", true, ACCENT);
    (card, link)
}

impl App {
    /// A click in a sleeping tab: true when it was on the link to the setup page.
    pub fn setup_link_click(&mut self, id: u64, x: f32, y: f32) -> bool {
        if !self.ui.setup_links.iter().any(|(p, r)| *p == id && r.contains(x, y)) {
            return false;
        }
        open_setup_page();
        self.show_toast("The setup page opens in your browser.".into());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_claude_where_it_can_be() {
        let d = std::env::temp_dir().join(format!("grace-missing-{}", std::process::id()));
        let (npm, own) = (d.join("npm"), d.join("own"));
        for (dir, file) in [(&npm, "claude.cmd"), (&npm, "claude"), (&own, "claude.exe")] {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join(file), "").unwrap();
        }
        let path = |list: &[&PathBuf]| std::env::join_paths(list).unwrap();
        assert_eq!(find_claude("claude -c", &path(&[&d])), None);
        // The program itself wins over npm's small file.
        assert_eq!(find_claude("claude -c", &path(&[&npm, &own])), Some((own.clone(), "claude -c".into())));
        let (dir, run) = find_claude(r#"claude --settings "C:/a b/s.json" -c"#, &path(&[&npm])).unwrap();
        assert_eq!(dir, npm);
        assert!(run.ends_with(r#"\System32\cmd.exe /d /s /c "claude --settings "C:/a b/s.json" -c""#), "{run}");
        // A whole path is meant as it is.
        assert_eq!(find_claude(r"C:\gone\claude.exe", &path(&[&own])), None);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
