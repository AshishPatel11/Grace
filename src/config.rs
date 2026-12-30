//! Settings file and saved tabs.
//!
//! Settings live in `%APPDATA%\Grace\config.toml`. The first run writes a
//! commented default file, so the user can see every option.
//! Open tabs are saved to `%APPDATA%\Grace\session.json` while Grace runs (saver.rs).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    pub font_family: String,
    /// Font size in points.
    pub font_size: f32,
    /// How many old lines each pane keeps. Older lines are dropped, so memory stays flat.
    pub scrollback_lines: usize,
    /// Name of the profile a new tab uses.
    pub default_profile: String,
    /// The command used to resume a sleeping Claude chat (`--resume <id>` is added).
    pub claude_command: String,
    /// Shell started after a Claude-only tab's chat ends.
    pub fallback_shell: String,
    /// A tab's RAM badge turns amber above this, red above twice this.
    pub ram_warn_mb: u64,
    /// "code" opens files in VS Code at the right line. Empty = the default app.
    pub editor: String,
    /// Where Ctrl+click on a file path opens it: "grace" (next to the chat) or "editor".
    pub open_files_in: String,
    pub copy_on_select: bool,
    pub confirm_multiline_paste: bool,
    pub cursor_blink: bool,
    pub restore_tabs: bool,
    /// Windows popup when Claude finishes or needs you while you look elsewhere.
    pub notify_popup: bool,
    /// Look once a day if there is a newer Grace (update.rs).
    pub check_updates: bool,
    /// Draw symbols and emoji once and reuse the picture (about 30x faster). Turn off if they look wrong.
    pub fast_symbols: bool,
    /// Open the "Rich input" box under each Claude tab from the start: text is edited
    /// there like in Word and sent on Enter. Off = type straight into Claude's own line;
    /// the toolbar button or Ctrl+Shift+I opens the box for one tab.
    pub input_box: bool,
    /// A thin bar under each Claude tab with the mic and "Rich input" buttons.
    pub toolbar: bool,
    /// Claude's status line shows in Grace and not in the chat: the limits of every account in
    /// the sidebar, model and context in the bar under the chat (limits.rs). Off = the chat
    /// has your own status line.
    pub status_in_grace: bool,
    /// Ask Claude for the limits of each account every so many minutes, without a chat
    /// (usage.rs). 0 = never: then they come only with a chat.
    pub limits_every: u32,
    /// Letters typed into Claude's own input line show at once, before Claude draws them
    /// (Claude can stall for a few hundred ms in a long chat).
    pub instant_typing: bool,
    /// Small pictures at the right edge, next to each line with `[Image #N]` or an image
    /// file path. Click one to see it big.
    pub thumbnails: bool,
    /// Claude's chat drawn like a chat app: code in boxes with a Copy button, tool calls
    /// dimmer with a line on the left, bigger headings (see chat.rs).
    pub chat_style: bool,
    /// Drag with the mouse selects text even when the program (Claude) uses the mouse.
    /// A click without dragging still goes to the program.
    pub mouse_select: bool,
    /// The mic button. "auto" = Whisper on this PC (downloaded when you first click
    /// the mic, about 160 MB). Or Windows' own engines: "windows" (modern, else offline), "modern",
    /// "offline", or "win+h" (open Windows' voice typing panel, the old way).
    pub voice_engine: String,
    /// The Whisper model: "base.en" (148 MB, fast) or "small.en" (488 MB, better with
    /// accents and noise, about 3x slower).
    pub voice_model: String,
    /// Language for the modern speech engine, like "en-IN" or "en-US".
    /// "" = Windows' speech language.
    pub voice_language: String,
    /// Push to talk: hold Right Alt to talk, let go to type it. (A quick tap, or Right
    /// Alt used with another key, like AltGr+E, types nothing.)
    pub voice_hold: bool,
    /// Vim keys: in the Rich input box, in open files, in Claude's own line, and to read and copy
    /// from a chat (vim.rs).
    pub vim: bool,
    /// The newer console that Grace brings along (console.rs). false = the one of Windows.
    pub own_console: bool,
    /// Microsoft's dev tunnels tool, for sharing a dev server with a link (share.rs).
    /// "" = Grace finds it. Else the full path of devtunnel.exe.
    pub devtunnel: String,
    /// Your own Vim keys (vimkeys.rs). Any value, because one of the wrong kind would make all
    /// settings fall back to the normal ones.
    pub vim_keys: toml::Value,
    pub profiles: Vec<Profile>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Profile {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub cwd: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        let home = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".into());
        let mut profiles = vec![
            Profile {
                name: "Claude".into(),
                // Claude asks before it changes something. Who does not want that writes it here.
                command: "claude".into(),
                cwd: Some(home.clone()),
            },
            Profile { name: "PowerShell".into(), command: "powershell.exe -NoLogo".into(), cwd: Some(home) },
        ];
        if Path::new("C:\\Program Files\\Git\\bin\\bash.exe").exists() {
            profiles.push(Profile {
                name: "Git Bash".into(),
                command: "\"C:\\Program Files\\Git\\bin\\bash.exe\" --login -i".into(),
                cwd: None,
            });
        }
        profiles.push(Profile { name: "Command Prompt".into(), command: "cmd.exe".into(), cwd: None });
        Config {
            font_family: "Cascadia Mono".into(),
            font_size: 11.0,
            scrollback_lines: 10_000,
            default_profile: "Claude".into(),
            claude_command: "claude".into(),
            fallback_shell: "powershell.exe -NoLogo".into(),
            ram_warn_mb: 1024,
            editor: "code".into(),
            open_files_in: "grace".into(),
            copy_on_select: false,
            confirm_multiline_paste: true,
            cursor_blink: true,
            restore_tabs: true,
            notify_popup: true,
            check_updates: true,
            fast_symbols: true,
            input_box: false,
            toolbar: true,
            status_in_grace: true,
            limits_every: 5,
            instant_typing: true,
            thumbnails: true,
            chat_style: true,
            mouse_select: true,
            voice_engine: "auto".into(),
            voice_model: "base.en".into(),
            voice_language: String::new(),
            voice_hold: true,
            vim: false,
            own_console: true,
            devtunnel: String::new(),
            vim_keys: toml::Value::Table(Default::default()),
            profiles,
        }
    }
}

impl Config {
    pub fn profile(&self, name: &str) -> Profile {
        self.profiles
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .or_else(|| self.profiles.first())
            .cloned()
            .unwrap_or(Profile { name: "PowerShell".into(), command: "powershell.exe -NoLogo".into(), cwd: None })
    }

    /// True when the profile starts Claude directly (no shell under it).
    /// The program of a command, without what it is given.
    pub fn program(command: &str) -> &str {
        let t = command.trim();
        // "C:\Users\Ann Lee\claude.exe" has a space inside the quotes.
        t.strip_prefix('"').map_or_else(|| t.split(' ').next(), |t| t.split('"').next()).unwrap_or("")
    }

    pub fn is_claude_command(command: &str) -> bool {
        let exe = Self::program(command).rsplit(['\\', '/']).next().unwrap_or("").to_ascii_lowercase();
        exe == "claude" || exe == "claude.exe"
    }
}

/// Where Grace keeps its settings and saved tabs. It can be that the folder is not there yet.
pub fn data_path() -> PathBuf {
    // Unit tests run without `--dev`. They must never write in the real folder.
    if cfg!(test) {
        return std::env::temp_dir().join("grace-unit-tests");
    }
    let base = crate::store::folder("APPDATA").unwrap_or_else(|| std::env::var("APPDATA").unwrap_or_else(|_| ".".into()).into());
    base.join(if crate::dev() { "Grace-dev" } else { "Grace" })
}

pub fn data_dir() -> PathBuf {
    let dir = data_path();
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Grace was called PulseTerm before. On the first start after the rename, move the old
/// folders to the new names, so settings, saved tabs, recent folders and the Whisper
/// download carry over. The test copy (`--dev`) moves only its own folder. One from the Store
/// is too new for old folders, and must not touch those of the normal Grace.
pub fn move_old_folders() {
    if crate::store::inside() {
        return;
    }
    let mut moves = vec![("APPDATA", "PulseTerm-dev", "Grace-dev")];
    if !crate::dev() {
        moves = vec![("APPDATA", "PulseTerm", "Grace"), ("LOCALAPPDATA", "PulseTerm", "Grace")];
    }
    for (var, old, new) in moves {
        let Ok(base) = std::env::var(var) else { continue };
        let (from, to) = (Path::new(&base).join(old), Path::new(&base).join(new));
        if !from.is_dir() || to.exists() {
            continue;
        }
        // A rename is instant. If something holds a file open, copy instead.
        let how = if std::fs::rename(&from, &to).is_ok() {
            "moved"
        } else if copy_dir(&from, &to).is_ok() {
            "copied"
        } else {
            "could not move"
        };
        crate::log(&format!("rename: {how} {} to {}", from.display(), to.display()));
    }
}

pub fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let dest = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &dest)?;
        } else {
            std::fs::copy(e.path(), dest)?;
        }
    }
    Ok(())
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.toml")
}

/// What is in config.toml now. No file: nothing. Err: there is one, but it cannot be read. Then
/// nobody may write a new one over it.
pub fn read_text() -> Result<String, String> {
    match std::fs::read_to_string(config_path()) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        r => r.map_err(|e| {
            crate::log(&format!("config.toml cannot be read: {e}"));
            "it cannot be read".to_string()
        }),
    }
}

/// The settings in this text. Err: what is wrong with it, in one line.
pub fn parse(text: &str) -> Result<Config, String> {
    // Some editors put this invisible sign at the start.
    let text = text.trim_start_matches('\u{FEFF}');
    toml::from_str(text).map_err(|e| {
        let line = e.span().and_then(|s| Some(text.get(..s.start)?.matches('\n').count() + 1));
        let what = e.message().lines().next().unwrap_or("it cannot be read").to_string();
        line.map_or(what.clone(), |n| format!("{what} (line {n})"))
    })
}

/// There was no settings file: Grace runs for the first time.
static NEW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Nobody used Grace on this PC before. (GRACE_FIRST: so says a test.)
pub fn first_start() -> bool {
    let test = crate::dev() && std::env::var_os("GRACE_FIRST").is_some();
    test || (NEW.load(std::sync::atomic::Ordering::Relaxed) && load_session().is_none())
}

pub fn load_config() -> Config {
    let path = config_path();
    match std::fs::read_to_string(&path) {
        Ok(text) => parse(&text).unwrap_or_else(|e| {
            crate::log(&format!("config.toml has an error, using defaults: {e}"));
            Config::default()
        }),
        // It is there but cannot be read (locked, or not saved as UTF-8). Never write over it.
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            crate::log(&format!("config.toml cannot be read, using defaults: {e}"));
            Config::default()
        }
        Err(_) => {
            let cfg = Config::default();
            let _ = std::fs::write(&path, default_file_text(&cfg));
            NEW.store(true, std::sync::atomic::Ordering::Relaxed);
            cfg
        }
    }
}

fn default_file_text(cfg: &Config) -> String {
    let body = toml::to_string_pretty(cfg).unwrap_or_default();
    format!(
        "# Grace settings. Ctrl+, shows them in Grace. You can also change them here: Grace reads this file\n\
         # again when you come back to its window.\n\
         #\n\
         # font_size        : points. Ctrl+= / Ctrl+- also change it for this run.\n\
         # scrollback_lines : old lines kept per pane. More lines = more RAM.\n\
         # ram_warn_mb      : tab RAM badge turns amber above this, red above twice this.\n\
         # editor           : \"code\" opens clicked files in VS Code at the line. \"\" = default app.\n\
         # open_files_in    : Ctrl+click on a path: \"grace\" shows it next to the chat, \"editor\" opens your editor.\n\
         # status_in_grace  : limits, model and context show in Grace. false = your own status line in the chat.\n\
         # limits_every     : ask Claude for the limits of each account every so many minutes. No message is sent. 0 = never.\n\
         # voice_engine     : the mic. \"auto\" = Whisper on this PC (downloaded when you first click the mic, about 160 MB).\n\
         #                    Or Windows' engines: \"windows\", \"modern\", \"offline\", \"win+h\".\n\
         # voice_model      : Whisper model: \"base.en\" (fast) or \"small.en\" (better, 488 MB, slower).\n\
         # voice_language   : like \"en-IN\" for Windows' modern engine. \"\" = Windows' speech language.\n\
         # voice_hold       : hold Right Alt to talk, let go to type it (push to talk).\n\
         # check_updates    : look once a day if there is a newer Grace. false = never.\n\
         # vim              : true = Vim keys. The menu next to + turns them on and off, and shows all keys.\n\
         # vim_keys         : your own ones, like half_down = \"<C-j>\". \"Change the Vim keys\" in that menu writes them.\n\
         # own_console      : the newer console part from Microsoft that Grace brings along. false = the one of Windows.\n\
         # devtunnel        : full path of devtunnel.exe (sharing a dev server). \"\" = Grace finds it.\n\
         # profiles         : what a new tab runs. default_profile picks the one for Ctrl+Shift+T.\n\n{body}"
    )
}

// ---------- saved tabs ----------

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct SavedSession {
    pub window: Option<SavedWindow>,
    pub tabs: Vec<SavedTab>,
    pub active: usize,
    /// The project sidebar: open or not, and its width.
    #[serde(default)]
    pub sidebar: Option<(bool, f32)>,
    /// The limits under the projects are open.
    #[serde(default)]
    pub limits_open: bool,
    /// Only the first page was open (welcome.rs), so it comes back.
    #[serde(default)]
    pub welcome: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct SavedWindow {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub maximized: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SavedTab {
    pub title: Option<String>,
    /// Set by "Move to project" (projects.rs); None = its folder decides.
    #[serde(default)]
    pub project: Option<String>,
    pub layout: SavedNode,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub enum SavedNode {
    Leaf(SavedPane),
    Split { vertical: bool, ratio: f32, a: Box<SavedNode>, b: Box<SavedNode> },
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct SavedPane {
    pub profile: String,
    pub cwd: Option<String>,
    pub claude_session: Option<String>,
    pub claude_name: Option<String>,
    /// What runs here when that chat is not on disk (nothing was written in it yet).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub without_chat: Option<String>,
    /// See `Pane::account` and `Pane::agreed`. Not written for the normal account.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub account: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agreed: Option<String>,
    /// A file pane's files (path, first line on screen), and which one is open.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<(String, u32)>,
    #[serde(default)]
    pub file: usize,
    /// The Git page: the repo it shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git: Option<String>,
}

/// The open tabs, twice with the same content (saver.rs). The first one that is whole counts.
pub const SESSION_FILES: [&str; 2] = ["session.json", "session.copy.json"];

pub fn load_session() -> Option<SavedSession> {
    crate::saver::read(&data_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// New users: Claude asks before it changes something, and starts in their own folder.
    #[test]
    fn a_first_start_is_safe() {
        let c = Config::default();
        assert_eq!((c.claude_command.as_str(), c.profile("Claude").command.as_str()), ("claude", "claude"));
        assert_eq!(c.profile("Claude").cwd, std::env::var("USERPROFILE").ok());
        assert!(!default_file_text(&c).contains("dangerously"));
    }

    #[test]
    fn a_mistake_says_its_line() {
        assert_eq!(parse("\u{FEFF}font_size = 14.0\n").unwrap().font_size, 14.0);
        assert!(parse("\u{FEFF}# é\nfont_size = 12.0\nvim = \"yes\"\n").unwrap_err().ends_with("(line 3)"));
        assert!(parse("vim = \n").unwrap_err().ends_with("(line 1)"));
    }

    #[test]
    fn a_settings_file_keeps_what_is_in_it() {
        let own = "claude_command = \"claude --dangerously-skip-permissions\"\n[[profiles]]\nname = \"Claude\"\ncommand = \"claude --model opus\"\n";
        let c: Config = toml::from_str(own).unwrap();
        assert_eq!(c.claude_command, "claude --dangerously-skip-permissions");
        assert_eq!(c.profile("Claude").command, "claude --model opus");
    }

    #[test]
    fn knows_a_claude_command() {
        for yes in ["claude", "claude --resume 1", "CLAUDE.exe", r"C:\x\claude.exe -c", r#""C:\Users\Ann Lee\.local\bin\claude.exe" -c"#] {
            assert!(Config::is_claude_command(yes), "{yes}");
        }
        for no in ["", "\"", "claudette", "powershell.exe -NoLogo", r#""C:\claude x\cmd.exe" claude"#] {
            assert!(!Config::is_claude_command(no), "{no}");
        }
    }
}
