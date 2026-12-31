//! Find a clickable link (URL or file path) under the mouse.

use std::path::Path;
use std::sync::OnceLock;

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::Term;
use regex::Regex;

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Url(String),
    File { path: String, line: Option<u32>, col: Option<u32> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub start: Point,
    pub end: Point,
    pub target: Target,
}

fn res() -> &'static [Regex; 3] {
    static R: OnceLock<[Regex; 3]> = OnceLock::new();
    R.get_or_init(|| {
        [
            Regex::new(r#"https?://[^\s<>"'`]+"#).unwrap(),
            Regex::new(r#"(?:[A-Za-z]:[\\/]|\\\\)[^\s<>"'`|*?]+"#).unwrap(),
            Regex::new(r#"(?:\.{1,2}[\\/])?(?:[\w@.\-]+[\\/])+[\w@.\-]+\.[A-Za-z0-9]{1,8}(?::\d+){0,2}"#).unwrap(),
        ]
    })
}

fn trim_end(s: &str) -> &str {
    let mut s = s;
    loop {
        let Some(last) = s.chars().last() else { return s };
        let drop = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '"' | ']' | '}' | '>' => true,
            ')' => s.matches('(').count() < s.matches(')').count(),
            _ => false,
        };
        if !drop {
            return s;
        }
        s = &s[..s.len() - last.len_utf8()];
    }
}

/// "C:\a\b.ts:42:7" -> ("C:\a\b.ts", 42, 7)
pub(crate) fn split_line_col(s: &str) -> (String, Option<u32>, Option<u32>) {
    let mut parts: Vec<&str> = s.rsplitn(3, ':').collect();
    parts.reverse();
    let num = |x: &str| x.parse::<u32>().ok();
    match parts.as_slice() {
        [p, l, c] if num(l).is_some() && num(c).is_some() && p.len() > 2 => (p.to_string(), num(l), num(c)),
        _ => match s.rsplit_once(':') {
            Some((p, l)) if num(l).is_some() && p.len() > 2 => (p.to_string(), num(l), None),
            _ => (s.to_string(), None, None),
        },
    }
}

/// "file:///C:/a%20b.txt" -> "C:\a b.txt". Each %XX is one byte of UTF-8, not one letter:
/// "%C3%A9" is é.
fn file_url_to_path(u: &str) -> String {
    let b = u.trim_start_matches("file:///").trim_start_matches("file://").as_bytes();
    let hex = |i: usize| b.get(i).and_then(|c| (*c as char).to_digit(16));
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if let (b'%', Some(h), Some(l)) = (b[i], hex(i + 1), hex(i + 2)) {
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).replace('/', "\\")
}

/// A path to another PC ("\\server\share\x.png"), with any kind of slashes. Windows goes there
/// when a program only asks if the file exists, and signs you in there: that PC gets a proof of
/// your password it can work on. So a path from a chat's text must not reach the disk when it is
/// one of these. Only your click may do that.
/// "\\?\...", "\\.\..." and "\??\..." can mean the same, so they count too.
pub fn on_network(path: &str) -> bool {
    let b = path.as_bytes();
    let slash = |i: usize| matches!(b.get(i), Some(b'\\' | b'/'));
    slash(0) && (slash(1) || b.get(1) == Some(&b'?'))
}

/// Does it look like "\\server\share..."? (Code has things like "\\d+" in it.)
fn names_a_share(path: &str) -> bool {
    let mut parts = path.get(2..).unwrap_or_default().split(['\\', '/']);
    let name = |p: Option<&str>| p.is_some_and(|p| p.chars().any(char::is_alphanumeric) && p.chars().all(|c| c.is_alphanumeric() || "._-$@".contains(c)));
    name(parts.next()) && name(parts.next())
}

/// A path with spaces in it, over the byte `here`: where it is in `text`, the file, line and column.
///
/// Where such a path ends cannot be seen in the text ("C:\\My Docs\\a.pdf is ready"). So this asks the
/// disk, the longest first. That is never done for another PC (`on_network`).
/// `over`: only a path that goes over this byte (the end of a screen row), with spaces or without.
fn spaced(text: &str, here: usize, cwd: Option<&str>, over: Option<usize>) -> Option<(usize, usize, Target)> {
    // At most so many words are tried after the mouse and before it.
    const AFTER: usize = 14;
    const BEFORE: usize = 8;
    let sep = |c: char| matches!(c, '\\' | '/');
    // No path goes over one of these, or over two spaces (columns, the end of a row).
    let hard = |c: char| "<>\"`|*?".contains(c) || c.is_control() || ('\u{2500}'..='\u{257F}').contains(&c);
    if text[here..].chars().next().is_none_or(hard) {
        return None;
    }
    let before = &text[..here];
    let lo = before.rfind(hard).map_or(0, |i| i + before[i..].chars().next().map_or(1, char::len_utf8)).max(before.rfind("  ").map_or(0, |i| i + 2));
    let after = &text[here..];
    let hi = here + after.find(hard).unwrap_or(after.len()).min(after.find("  ").unwrap_or(after.len()));
    let part = &text[lo..hi];
    let at = here - lo;
    if at >= part.len() {
        return None; // on the blanks between two columns
    }

    let mut ends: Vec<usize> = part.char_indices().filter(|(i, c)| *i > at && " )],;'".contains(*c)).map(|(i, _)| i).take(AFTER).collect();
    if ends.len() < AFTER {
        ends.push(part.len());
    }
    let longest = |from: usize, make: &dyn Fn(&str) -> Option<String>| {
        ends.iter().rev().find_map(|&end| {
            let s = trim_end(part[from..end].trim_end());
            let stop = from + s.len();
            let fits = match over {
                Some(o) => lo + from < o && lo + stop > o,
                None => s.contains(' '),
            };
            if stop <= at || !fits {
                return None;
            }
            let (path, line, col) = split_line_col(s);
            make(&path).map(|path| (lo + from, lo + stop, Target::File { path, line, col }))
        })
    };

    // A full path: from the last drive before the mouse.
    let b = part.as_bytes();
    let drive = |i: usize| b[i].is_ascii_alphabetic() && b.get(i + 1) == Some(&b':') && matches!(b.get(i + 2), Some(b'\\' | b'/')) && (i == 0 || !b[i - 1].is_ascii_alphanumeric());
    let share = |i: usize| b[i] == b'\\' && b.get(i + 1) == Some(&b'\\') && (i == 0 || matches!(b[i - 1], b' ' | b'(' | b'[' | b'\''));
    if let Some(from) = (0..=at).rev().find(|&i| drive(i) || share(i)) {
        if share(from) {
            return None;
        }
        // The folders before the first space must be there. This also keeps a drive that does not
        // answer from being asked again and again.
        let word = part[from..].find(' ').map_or(part.len(), |i| from + i);
        let head = &part[from..=from + part[from..word].rfind(sep)?];
        if Path::new(head).is_dir() {
            if let Some(found) = longest(from, &|p| Path::new(p).exists().then(|| p.to_string())) {
                return Some(found);
            }
        }
    }

    // A path in Claude's folder: its first folder must be there.
    let base = cwd.filter(|c| !on_network(c))?;
    let mut starts: Vec<usize> = part.char_indices().rev().filter(|(_, c)| " ([\'".contains(*c)).map(|(i, _)| i + 1).filter(|i| *i <= at).take(BEFORE).collect();
    if starts.len() < BEFORE {
        starts.push(0);
    }
    starts.into_iter().rev().find_map(|from| {
        let first = &part[from..from + part[from..].find(sep)?];
        if first.is_empty() || first.contains(':') || first.starts_with(' ') || !Path::new(base).join(first).is_dir() {
            return None;
        }
        longest(from, &|p| {
            let full = Path::new(base).join(p.replace('/', "\\"));
            (p.contains(sep) && full.is_file()).then(|| full.to_string_lossy().to_string())
        })
    })
}

/// Image file paths in one screen row that exist on disk (full paths, or paths relative
/// to `cwd`). Used for thumbnails, so nobody clicked: not for paths to another PC.
pub fn image_paths_in(text: &str, cwd: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut full_spans: Vec<(usize, usize)> = Vec::new();
    for (i, re) in res().iter().enumerate().skip(1) {
        for m in re.find_iter(text) {
            // A relative match inside a full path is the same path: skip it.
            if i == 2 && full_spans.iter().any(|(s, e)| m.start() < *e && m.end() > *s) {
                continue;
            }
            let s = trim_end(m.as_str());
            let (path, _, _) = split_line_col(s);
            if !crate::images::is_image_path(&path) {
                continue;
            }
            let full = if i == 2 {
                let Some(base) = cwd else { continue };
                Path::new(base).join(path.replace('/', "\\")).to_string_lossy().to_string()
            } else {
                full_spans.push((m.start(), m.end()));
                path
            };
            if !out.contains(&full) && !on_network(&full) && Path::new(&full).is_file() {
                out.push(full);
            }
        }
    }
    // Names with spaces: from each ".png" and so on back to where the path starts.
    let lower = text.to_ascii_lowercase();
    for ext in crate::images::IMAGE_EXTS {
        for (i, dot) in lower.match_indices(&format!(".{ext}")) {
            if let Some((_, _, Target::File { path, .. })) = spaced(text, i + dot.len() - 1, cwd, None) {
                if crate::images::is_image_path(&path) && !out.contains(&path) && Path::new(&path).is_file() {
                    out.push(path);
                }
            }
        }
    }
    out
}

/// What opening a file does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OpenWith {
    /// A folder: File Explorer.
    Explorer,
    /// Code and text: the editor (VS Code), at the line if there is one.
    Editor,
    /// Everything else (PDF, video, pictures, Office files): the app Windows uses for it.
    DefaultApp,
    /// A program, or a file that Windows runs like one: only shown in File Explorer.
    Show,
}

/// Links that a click may open. A program can put any address behind a word ("\e]8;;..."), and for
/// Windows "open" also means: run this program, or start the app that knows "ms-something:".
pub fn is_web(url: &str) -> bool {
    ["http://", "https://", "mailto:"].iter().any(|s| url.get(..s.len()).is_some_and(|u| u.eq_ignore_ascii_case(s)))
}

/// Does Windows run this kind of file, or change something with it, when it is opened? Its own
/// list (`win::is_dangerous`) misses these.
fn runs(path: &str) -> bool {
    const MORE: &[&str] = &[
        ".exe", ".com", ".scr", ".pif", ".cpl", ".msi", ".msp", ".lnk", ".url", ".hta", ".vbs", ".vbe", ".jse", ".wsf", ".wsh", ".reg", ".inf",
        ".jar", ".jnlp", ".pyw", ".pyz", ".pyc", ".msc", ".chm", ".xll", ".appref-ms", ".application", ".msix", ".msixbundle", ".appx", ".appxbundle",
        ".appinstaller", ".diagcab", ".settingcontent-ms", ".library-ms", ".search-ms", ".searchconnector-ms", ".website", ".theme", ".themepack",
        ".iso", ".img", ".vhd", ".vhdx", ".rdp",
    ];
    ext_of(path).is_some_and(|e| MORE.iter().any(|m| e.trim_end().eq_ignore_ascii_case(m)) || crate::win::is_dangerous(&e))
}

/// Files that are code or plain text. These open in the editor even when Windows has an
/// app for them (Windows thinks ".ts" is a video, for example).
pub fn is_code(path: &str) -> bool {
    const CODE: &[&str] = &[
        "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "py", "go", "java", "kt", "kts", "c", "h", "cc", "cpp", "hpp", "cs", "rb",
        "php", "swift", "dart", "lua", "sh", "bash", "ps1", "psm1", "bat", "cmd", "sql", "json", "jsonc", "jsonl", "toml", "yaml",
        "yml", "ini", "cfg", "conf", "env", "md", "mdx", "txt", "log", "csv", "tsv", "xml", "html", "htm", "css", "scss", "sass",
        "less", "vue", "svelte", "astro", "graphql", "prisma", "proto", "gradle", "lock", "gitignore", "dockerfile", "makefile",
    ];
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path).to_ascii_lowercase();
    let ext = name.rsplit_once('.').map_or(name.as_str(), |(_, e)| e);
    CODE.contains(&ext)
}

/// How to open `path`. `has_app`: Windows has an app set for this kind of file.
pub fn open_with(path: &str, line: Option<u32>, is_dir: bool, has_app: bool) -> OpenWith {
    if is_dir {
        OpenWith::Explorer
    } else if line.is_some() || is_code(path) {
        OpenWith::Editor
    } else if runs(path) {
        OpenWith::Show
    } else if !has_app {
        OpenWith::Editor
    } else {
        OpenWith::DefaultApp
    }
}

/// The file's extension with the dot (".pdf"), for asking Windows about its app.
pub fn ext_of(path: &str) -> Option<String> {
    let name = path.rsplit(['\\', '/']).next()?;
    name.rsplit_once('.').filter(|(b, e)| !b.is_empty() && !e.is_empty()).map(|(_, e)| format!(".{e}"))
}

/// The text a link covers on screen (to tell later whether it is still there).
pub fn text_of<T>(term: &Term<T>, l: &Link) -> String {
    let grid = term.grid();
    let cols = grid.columns();
    let mut s = String::new();
    for line in l.start.line.0..=l.end.line.0 {
        let c0 = if line == l.start.line.0 { l.start.column.0 } else { 0 };
        let c1 = if line == l.end.line.0 { l.end.column.0 } else { cols - 1 };
        for c in c0..=c1.min(cols - 1) {
            let cell = &grid[Line(line)][Column(c)];
            if !cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                s.push(cell.c);
            }
        }
    }
    s
}

pub fn find_at<T>(term: &Term<T>, at: Point, cwd: Option<&str>) -> Option<Link> {
    let grid = term.grid();
    let cols = grid.columns();
    if at.column.0 >= cols || at.line < grid.topmost_line() || at.line > grid.bottommost_line() {
        return None;
    }

    // 1) A real hyperlink sent by the program (OSC 8).
    if let Some(h) = grid[at.line][at.column].hyperlink() {
        let id = h.id().to_string();
        let same = |p: Point| grid[p.line][p.column].hyperlink().is_some_and(|x| x.id() == id);
        let (mut s, mut e) = (at, at);
        while s.column.0 > 0 && same(Point::new(s.line, Column(s.column.0 - 1))) {
            s.column.0 -= 1;
        }
        while e.column.0 + 1 < cols && same(Point::new(e.line, Column(e.column.0 + 1))) {
            e.column.0 += 1;
        }
        let uri = h.uri().to_string();
        let target = if uri.starts_with("file:") {
            let (path, line, col) = split_line_col(&file_url_to_path(&uri));
            Target::File { path, line, col }
        } else {
            Target::Url(uri)
        };
        return Some(Link { start: s, end: e, target });
    }

    // 2) Plain text. Join wrapped rows into one logical line first.
    let wraps = |l: Line| grid[l][Column(cols - 1)].flags.contains(Flags::WRAPLINE);
    let mut top = at.line;
    while top > grid.topmost_line() && wraps(Line(top.0 - 1)) {
        top = Line(top.0 - 1);
    }
    let mut bot = at.line;
    while bot < grid.bottommost_line() && wraps(bot) {
        bot = Line(bot.0 + 1);
    }
    let read = |rows: std::ops::RangeInclusive<i32>| {
        let mut text = String::new();
        let mut map: Vec<(usize, Point)> = Vec::new();
        for l in rows {
            for c in 0..cols {
                let cell = &grid[Line(l)][Column(c)];
                if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    continue;
                }
                map.push((text.len(), Point::new(Line(l), Column(c))));
                text.push(cell.c);
            }
        }
        (text, map)
    };
    let (text, map) = read(top.0..=bot.0);
    let here = map.iter().find(|(_, p)| *p == at)?.0;
    let point_of = |byte: usize| map.iter().rev().find(|(b, _)| *b <= byte).map(|(_, p)| *p);

    let on_web = res()[0].find_iter(&text).any(|m| (m.start()..m.start() + trim_end(m.as_str()).len()).contains(&here));
    if !on_web {
        if let Some((s, e, target)) = spaced(&text, here, cwd, None) {
            return Some(Link { start: point_of(s)?, end: point_of(e - 1)?, target });
        }
    }

    for (i, re) in res().iter().enumerate() {
        for m in re.find_iter(&text) {
            let s = trim_end(m.as_str());
            if here < m.start() || here >= m.start() + s.len() {
                continue;
            }
            let start = point_of(m.start())?;
            let end = point_of(m.start() + s.len() - 1)?;
            let target = if i == 0 {
                Target::Url(s.to_string())
            } else {
                let (path, line, col) = split_line_col(s);
                let full = if i == 2 {
                    let base = cwd?;
                    Path::new(base).join(path.replace('/', "\\")).to_string_lossy().to_string()
                } else {
                    path
                };
                // On another PC: is it there? A click finds out, not the mouse moving over it.
                if if on_network(&full) { !names_a_share(&full) } else { !Path::new(&full).exists() } {
                    continue;
                }
                Target::File { path: full, line, col }
            };
            return Some(Link { start, end, target });
        }
    }

    // 3) Claude breaks long lines by itself, at a space or in the middle of a long word, and starts
    // the next row further in. The terminal does not know that both rows are one line.
    let other = [(top.0 - 1, true), (bot.0 + 1, false)];
    for (row, above) in other.into_iter().filter(|(l, _)| *l >= grid.topmost_line().0 && *l <= grid.bottommost_line().0) {
        let near = read(row..=row);
        let (first, second) = if above { (&near, (&text, &map)) } else { (&(text.clone(), map.clone()), (&near.0, &near.1)) };
        let head = first.0.trim_end();
        let indent = second.0.len() - second.0.trim_start().len();
        let tail = second.0.trim();
        if head.is_empty() || tail.is_empty() {
            continue;
        }
        for gap in [" ", ""] {
            let all = format!("{head}{gap}{tail}");
            let shift = head.len() + gap.len();
            let mut both: Vec<(usize, Point)> = first.1.iter().filter(|(b, _)| *b < head.len()).copied().collect();
            both.extend(second.1.iter().filter(|(b, _)| *b >= indent && *b < indent + tail.len()).map(|(b, p)| (b - indent + shift, *p)));
            let Some(here) = both.iter().find(|(_, p)| *p == at).map(|(b, _)| *b) else { continue };
            // (Over the last letter of the first row and the first one of the second.)
            if let Some((s, e, target)) = spaced(&all, here, cwd, Some(head.len())) {
                let point = |byte: usize| both.iter().rev().find(|(b, _)| *b <= byte).map(|(_, p)| *p);
                return Some(Link { start: point(s)?, end: point(e - 1)?, target });
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_a_path_to_another_pc() {
        for p in [
            r"\\server\share\x.png", "//server/share/x.png", r"\/server\share\x.png", r"/\server/share/x.png", r"\\?\UNC\server\share\x.png",
            "//?/UNC/server/share/x.png", r"\\.\UNC\server\share\x.png", r"\??\UNC\server\share\x.png", r"\\server@SSL\DavWWWRoot\x.png", r"\\", "//",
        ] {
            assert!(on_network(p), "{p}");
        }
        for p in [r"C:\a\x.png", "C:/a/x.png", r"C:\\a\\x.png", r"a\\b\x.png", "a//b/x.png", r"\a\x.png", "/a/x.png", r"..\..\x.png", "x.png", r"\", ""] {
            assert!(!on_network(p), "{p}");
        }
        assert!(names_a_share(r"\\server\share\x.png") && names_a_share("//10.0.0.5/c$") && names_a_share(r"\\wsl$\Ubuntu\x"));
        assert!(!names_a_share(r"\\d+\\w") && !names_a_share(r"\\n") && !names_a_share(r"\\.\pipe\x") && !names_a_share(r"\\server"));
    }

    /// "\\.\C:\..." starts like a path to another PC, but Windows does find the file here. So this
    /// test sees it when somebody asks the disk.
    #[test]
    fn small_pictures_never_ask_another_pc() {
        let dir = std::env::temp_dir().join(format!("grace-links-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("img")).unwrap();
        std::fs::write(dir.join("img").join("x.png"), "x").unwrap();
        let here = dir.to_str().unwrap();
        for start in [r"\\.\", r"\\?\", "//./", r"\/.\"] {
            assert!(Path::new(&format!(r"{start}{here}\img\x.png")).is_file(), "{start}");
        }
        let full = format!(r"{here}\img\x.png");
        assert_eq!(image_paths_in(&format!("see {full}"), None), [full.clone()]);
        assert_eq!(image_paths_in("see img/x.png", Some(here)), [full.clone()]);
        // The same file, by a path that starts with two slashes, or from such a folder.
        for start in [r"\\.\", r"\\?\"] {
            assert!(!image_paths_in(&format!("see {start}{full}"), None).iter().any(|p| on_network(p)), "{start}");
        }
        for start in [r"\\.\", r"\\?\", "//./", r"\/.\"] {
            assert!(image_paths_in(r"see img/x.png and img\x.png", Some(&format!("{start}{here}"))).is_empty(), "{start}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn link_in(text: &str, col: usize, cwd: Option<&str>) -> Option<Target> {
        link_at_row(text, 0, col, cwd)
    }

    fn link_at_row(text: &str, row: i32, col: usize, cwd: Option<&str>) -> Option<Target> {
        use alacritty_terminal::{event::VoidListener, term::test::TermSize, vte::ansi};
        let mut t = Term::new(Default::default(), &TermSize::new(200, 3), VoidListener);
        ansi::Processor::<ansi::StdSyncHandler>::new().advance(&mut t, text.as_bytes());
        find_at(&t, Point::new(Line(row), Column(col)), cwd).map(|l| l.target)
    }

    /// The link is there without a look at the disk: this server does not exist.
    #[test]
    fn a_path_to_another_pc_can_be_clicked() {
        let file = |p: &str| Some(Target::File { path: p.into(), line: None, col: None });
        assert_eq!(link_in(r"see \\grace.invalid\share\x.png", 10, None), file(r"\\grace.invalid\share\x.png"));
        assert_eq!(link_in("see src/a.rs", 6, Some(r"\\grace.invalid\share")), file(r"\\grace.invalid\share\src\a.rs"));
        assert_eq!(link_in(r"a regex: \\d+\\w+ and \\n", 11, None), None);
        assert_eq!(link_in(r"C:\no\such\file.png", 5, None), None);
    }

    #[test]
    fn paths_with_spaces() {
        let dir = std::env::temp_dir().join(format!("grace-spaces-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("My Docs").join("new plans")).unwrap();
        std::fs::create_dir_all(dir.join("src")).unwrap();
        for f in ["My Docs/plan one.md", "My Docs/new plans/Report (1).pdf", "My Docs/Bob's list é.txt", "My Docs/two words.png", "src/app.rs", "src/read me.md"] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        let here = dir.to_str().unwrap();
        let file = |p: &str, line: Option<u32>, col: Option<u32>| Some(Target::File { path: format!(r"{here}\{p}"), line, col });
        // Every letter of the path is the link, and the words around it are not.
        let all = |text: &str, link: &str, want: Option<Target>| {
            let from = text.find(link).unwrap();
            let (c0, n) = (text[..from].chars().count(), link.chars().count());
            for c in 0..text.chars().count() {
                let got = link_in(text, c, Some(here));
                if (c0..c0 + n).contains(&c) {
                    assert_eq!(got, want, "{text} at {c}");
                } else {
                    assert_ne!(got, want, "{text} at {c}");
                }
            }
        };
        let full = |p: &str| format!(r"{here}\{p}");
        for (before, path, after, want) in [
            ("I wrote ", full(r"My Docs\plan one.md"), " and it is ready.", file(r"My Docs\plan one.md", None, None)),
            ("See (", full(r"My Docs\new plans\Report (1).pdf"), "), please", file(r"My Docs\new plans\Report (1).pdf", None, None)),
            ("", full(r"My Docs\Bob's list é.txt"), "", file(r"My Docs\Bob's list é.txt", None, None)),
            ("at '", full(r"My Docs\plan one.md:12:3"), "'.", file(r"My Docs\plan one.md", Some(12), Some(3))),
            ("the folder ", full("My Docs"), " is new", file("My Docs", None, None)),
            ("Update(", r"My Docs/plan one.md".into(), ")", file(r"My Docs\plan one.md", None, None)),
            ("look in My ", "src/read me.md:7".into(), ", then go on", file(r"src\read me.md", Some(7), None)),
            ("and ", "./src/read me.md".into(), " too", file(r".\src\read me.md", None, None)),
        ] {
            all(&format!("{before}{path}{after}"), &path, want);
        }
        // Two paths in one line stay two. A path without spaces ends where it did.
        let two = format!("{} and {}", full(r"src\app.rs"), full(r"My Docs\plan one.md"));
        assert_eq!(link_in(&two, 4, None), file(r"src\app.rs", None, None));
        assert_eq!(link_in(&two, two.len() - 3, None), file(r"My Docs\plan one.md", None, None));
        assert_eq!(link_in(&format!("{} is fine", full("src")), 4, None), file("src", None, None));
        assert_eq!(link_in("see src/app.rs is fine", 6, Some(here)), file(r"src\app.rs", None, None));
        // Not there, or on another PC: no guess.
        assert_eq!(link_in(&full(r"My Docs\no such file.md"), here.len() + 14, None), None);
        assert_eq!(link_in("either this/or that", 9, Some(here)), None);
        assert!(spaced(r"\\grace.invalid\share\My Docs\a.md", 28, None, None).is_none());
        assert!(spaced("My Docs/plan one.md", 3, Some(&format!(r"\\.\{here}")), None).is_none());
        // Small pictures too.
        assert_eq!(image_paths_in(&format!("see {} now", full(r"My Docs\two words.png")), None), [full(r"My Docs\two words.png")]);
        assert_eq!(image_paths_in("My Docs/two words.png", Some(here)), [full(r"My Docs\two words.png")]);

        // Broken over two rows by Claude: at a space, and in the middle of a word.
        for (a, b) in [("  I wrote My Docs/plan", "  one.md for you"), ("  I wrote My", "  Docs/plan one.md for you"), ("  I wrote src/ap", "  p.rs for you")] {
            let want = if a.contains("src") { file(r"src\app.rs", None, None) } else { file(r"My Docs\plan one.md", None, None) };
            let two = format!("{a}\r\n{b}");
            assert_eq!(link_at_row(&two, 0, a.len() - 1, Some(here)), want, "{two}");
            assert_eq!(link_at_row(&two, 1, 3, Some(here)), want, "{two}");
            assert_eq!(link_at_row(&two, 0, 3, Some(here)), None, "{two}");
            assert_eq!(link_at_row(&two, 1, b.len() - 1, Some(here)), None, "{two}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The mouse can be over any letter of any text: that must never crash Grace.
    #[test]
    fn any_text_is_safe() {
        let here = std::env::temp_dir();
        let bits = ["é", " ", "  ", "日本", "C:\\", "\\\\", "/", "\\", "(", "'", "😀", "a", ".png", ":12", "│", "—", "हाँ", ".", "`", "Å:/", "\r\n", "https://é.x/"];
        let mut n: u32 = 7;
        for _ in 0..1500 {
            let text: String = (0..12)
                .map(|_| {
                    n = n.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    bits[(n >> 16) as usize % bits.len()]
                })
                .collect();
            for at in 0..40 {
                link_at_row(&text, at % 3, at as usize, here.to_str());
            }
            image_paths_in(&text, here.to_str());
        }
    }

    #[test]
    fn reads_file_links() {
        assert_eq!(file_url_to_path("file:///C:/a%20b/caf%C3%A9.txt"), "C:\\a b\\café.txt");
        assert_eq!(file_url_to_path("file:///C:/%E6%97%A5%E6%9C%AC.md"), "C:\\日本.md");
        // Broken ones must not crash Grace: a % before a letter of two bytes, at the end...
        assert_eq!(file_url_to_path("file:///C:/%aé.txt"), "C:\\%aé.txt");
        assert_eq!(file_url_to_path("file:///C:/100%"), "C:\\100%");
        assert_eq!(file_url_to_path("file:///C:/a%4"), "C:\\a%4");
        assert_eq!(file_url_to_path("file:///C:/%zz%é%+1"), "C:\\%zz%é%+1");
        assert_eq!(file_url_to_path("file:///C:/%FF"), "C:\\\u{FFFD}");
    }

    #[test]
    fn picks_the_right_app() {
        // PDF, video, Word: the app Windows uses for them.
        assert_eq!(open_with(r"C:\a\report.pdf", None, false, true), OpenWith::DefaultApp);
        assert_eq!(open_with(r"C:\a\clip.mp4", None, false, true), OpenWith::DefaultApp);
        assert_eq!(open_with(r"C:\a\b.docx", None, false, true), OpenWith::DefaultApp);
        // Code: the editor, even when Windows has an app (".ts" is a video for Windows).
        assert_eq!(open_with(r"C:\a\app.ts", None, false, true), OpenWith::Editor);
        assert_eq!(open_with(r"C:\a\README.md", None, false, true), OpenWith::Editor);
        // A line number means "show me this line": the editor.
        assert_eq!(open_with(r"C:\a\x.weird", Some(4), false, true), OpenWith::Editor);
        // No app for it: the editor.
        assert_eq!(open_with(r"C:\a\notes.zzz", None, false, false), OpenWith::Editor);
        assert_eq!(open_with(r"C:\a", None, true, false), OpenWith::Explorer);
        // What Windows would run is only shown, whatever the app for it is. Scripts are text here.
        for f in ["setup.exe", "SETUP.EXE", "page.hta", "x.lnk", "x.vbs", "x.jar", "x.msi", "x.reg", "a.pdf.scr", "disk.iso"] {
            assert_eq!(open_with(&format!(r"C:\a\{f}"), None, false, true), OpenWith::Show, "{f}");
            assert_eq!(open_with(&format!(r"C:\a\{f}"), None, false, false), OpenWith::Show, "{f}");
        }
        assert_eq!(open_with(r"C:\a\run.bat", None, false, true), OpenWith::Editor);
        assert_eq!(open_with(r"C:\a.exe", None, true, false), OpenWith::Explorer);
    }

    #[test]
    fn extensions() {
        assert_eq!(ext_of(r"C:\a.b\file.PDF").as_deref(), Some(".PDF"));
        assert_eq!(ext_of(r"C:\a.b\Makefile"), None);
        assert_eq!(ext_of(r"C:\a\.gitignore"), None);
    }

    /// A program can put any address behind a word.
    #[test]
    fn only_web_and_mail_links_open() {
        for u in ["https://example.com/a", "HTTP://example.com", "http://localhost:3000", "mailto:a@example.com"] {
            assert!(is_web(u), "{u}");
        }
        for u in ["C:\\Windows\\System32\\calc.exe", "calc.exe", "\\\\server\\share\\x.exe", "ms-settings:", "search-ms:query=x", "FILE:///C:/x.exe", " https://a", "https:/a", "http", "", "é"] {
            assert!(!is_web(u), "{u}");
        }
        // Behind a word in the terminal, "\e]8;;<address>\e\\word\e]8;;\e\\".
        let word = |u: &str| link_in(&format!("\x1b]8;;{u}\x1b\\word\x1b]8;;\x1b\\"), 1, None);
        assert_eq!(word("C:\\x\\calc.exe"), Some(Target::Url("C:\\x\\calc.exe".into())));
        assert_eq!(word("file:///C:/x/calc.exe"), Some(Target::File { path: "C:\\x\\calc.exe".into(), line: None, col: None }));
    }
}
