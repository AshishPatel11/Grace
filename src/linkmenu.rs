//! The menu that opens when you click a link: what it offers, and its top (icon, name, where
//! it points). The card itself is drawn by menu.rs, like every menu. The actions are in
//! `App::link_command`.

use crate::app::{App, MenuCtx};
use crate::links::Target;
use crate::menu::{Head, Ink, Row, Tile};

/// Icons from Windows' icon font (Segoe Fluent Icons / Segoe MDL2 Assets).
pub const I_OPEN: char = '\u{E8A7}';
pub const I_CODE: char = '\u{E943}';
pub const I_COPY: char = '\u{E8C8}';
pub const I_FOLDER: char = '\u{E8B7}';
pub const I_EXPLORER: char = '\u{EC50}';
/// As text, for `Gfx::text`.
pub const I_REFRESH: &str = "\u{E72C}";
pub const I_ZOOM: &str = "\u{E740}";
pub const I_OPEN_SMALL: &str = "\u{E8A7}";
const I_GLOBE: char = '\u{E774}';
pub const I_DOC: char = '\u{E8A5}';
const I_PHOTO: char = '\u{EB9F}';
const I_VIDEO: char = '\u{E714}';
const I_MUSIC: char = '\u{E8D6}';

pub struct Item {
    /// What it does (`App::link_command`); 0 = a dividing line.
    pub cmd: u32,
    pub icon: char,
    pub label: String,
    /// Shown on the right as a small key cap ("Ctrl+Click").
    pub hint: String,
}

impl Item {
    pub fn new(cmd: u32, icon: char, label: impl Into<String>) -> Item {
        Item { cmd, icon, label: label.into(), hint: String::new() }
    }
    pub fn hint(mut self, h: &str) -> Item {
        self.hint = h.into();
        self
    }
    pub fn line() -> Item {
        Item::new(0, ' ', "")
    }
}

/// The icon, name and second line for the top of the card.
fn header(t: &Target) -> (char, String, String) {
    match t {
        Target::Url(u) => {
            let rest = u.split_once("://").map_or(u.as_str(), |(_, r)| r);
            let host = rest.split(['/', '?', '#']).next().unwrap_or(rest).trim_start_matches("www.");
            (I_GLOBE, host.to_string(), u.clone())
        }
        Target::File { path, line, .. } => {
            let p = std::path::Path::new(path);
            let name = p.file_name().map_or(path.clone(), |n| n.to_string_lossy().into_owned());
            let name = match line {
                Some(l) => format!("{name}  ·  line {l}"),
                None => name,
            };
            let folder = p.parent().map_or(String::new(), |d| d.to_string_lossy().into_owned());
            let ext = crate::links::ext_of(path).unwrap_or_default().to_ascii_lowercase();
            let icon = if !crate::links::on_network(path) && p.is_dir() {
                I_FOLDER
            } else if crate::images::is_image_path(path) || matches!(ext.as_str(), ".ico" | ".svg" | ".heic") {
                I_PHOTO
            } else if matches!(ext.as_str(), ".mp4" | ".mkv" | ".mov" | ".avi" | ".webm" | ".wmv" | ".m4v") {
                I_VIDEO
            } else if matches!(ext.as_str(), ".mp3" | ".wav" | ".flac" | ".m4a" | ".ogg" | ".aac") {
                I_MUSIC
            } else if crate::links::is_code(path) {
                I_CODE
            } else {
                I_DOC
            };
            (icon, name, folder)
        }
    }
}

/// The top of the menu of a link or a file.
pub fn head(t: &Target) -> Head {
    let (icon, title, sub) = header(t);
    let sub = if matches!(t, Target::File { .. }) { crate::menu::short_path(&sub, 40) } else { sub };
    Head { tile: Tile::Glyph(icon), title, sub }
}

impl App {
    pub fn open_link_menu(&mut self, target: Target, items: Vec<Item>, x: f32, y: f32) {
        let rows = items.iter().map(|i| if i.cmd == 0 { Row::Line } else { Row::item(i.cmd, Ink::Glyph(i.icon), &i.label, &i.hint) }).collect();
        let head = head(&target);
        self.ui.menu_link = Some(target);
        self.show_menu(MenuCtx::Link, Some(head), rows, x, y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_header() {
        let (i, t, s) = header(&Target::Url("https://www.example.com/docs/page?x=1".into()));
        assert_eq!((i, t.as_str(), s.as_str()), (I_GLOBE, "example.com", "https://www.example.com/docs/page?x=1"));
        let (i, t, s) = header(&Target::File { path: r"C:\a\report.pdf".into(), line: None, col: None });
        assert_eq!((i, t.as_str(), s.as_str()), (I_DOC, "report.pdf", r"C:\a"));
        let (i, t, _) = header(&Target::File { path: r"C:\a\app.rs".into(), line: Some(42), col: None });
        assert_eq!((i, t.as_str()), (I_CODE, "app.rs  ·  line 42"));
        let (i, _, _) = header(&Target::File { path: r"C:\a\clip.mp4".into(), line: None, col: None });
        assert_eq!(i, I_VIDEO);
    }
}
