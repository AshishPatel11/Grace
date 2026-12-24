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
    let mut text = String::new();
    let mut map: Vec<(usize, Point)> = Vec::new();
    for l in top.0..=bot.0 {
        for c in 0..cols {
            let cell = &grid[Line(l)][Column(c)];
            if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            map.push((text.len(), Point::new(Line(l), Column(c))));
            text.push(cell.c);
        }
    }
    let here = map.iter().find(|(_, p)| *p == at)?.0;
    let point_of = |byte: usize| map.iter().rev().find(|(b, _)| *b <= byte).map(|(_, p)| *p);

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
        use alacritty_terminal::{event::VoidListener, term::test::TermSize, vte::ansi};
        let mut t = Term::new(Default::default(), &TermSize::new(200, 3), VoidListener);
        ansi::Processor::<ansi::StdSyncHandler>::new().advance(&mut t, text.as_bytes());
        find_at(&t, Point::new(Line(0), Column(col)), cwd).map(|l| l.target)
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
