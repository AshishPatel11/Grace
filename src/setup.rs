//! The installer, inside grace.exe itself: one small file to download, no admin rights.
//!
//! - Started by hand from any folder but the installed one, Grace asks: install (or update), or
//!   only run. "Only run" is remembered for that folder, so it asks once.
//! - `grace --install` and `grace --uninstall` skip the question. With `--quiet` they show no
//!   window at all (for winget and scripts) and say what happened with the exit codes below.
//! - What it makes: `%LOCALAPPDATA%\Programs\Grace\grace.exe`, a shortcut in the Start menu, and a
//!   line in Windows' list of apps (Settings > Apps). Nothing else, and only for this user.
//! - A running Grace is never closed, because chats run in it. Windows lets you rename the file of
//!   a running program: an update moves it aside, and the next start of Grace is the new one.
//! - Claude Code's own folders (`~\.claude` and those of extra accounts) are not Grace's. Removing
//!   Grace leaves them alone.
//! - Grace from the Microsoft Store never comes here: Windows installs and removes that one (store.rs).
//! - The test copy (`--dev`) has its own folder, shortcut and line: "Grace-dev".

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows::core::{w, Interface, BOOL, HRESULT, HSTRING, PCSTR, PCWSTR};
use windows::Win32::Foundation::{FreeLibrary, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::{
    FindResourceW, GetProcAddress, LoadLibraryExW, LoadResource, LockResource, SizeofResource, LOAD_LIBRARY_AS_DATAFILE,
    LOAD_LIBRARY_AS_IMAGE_RESOURCE, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Registry::{RegDeleteTreeW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD, REG_SZ};
use windows::Win32::UI::Controls::{
    TASKDIALOGCONFIG, TASKDIALOG_BUTTON, TASKDIALOG_NOTIFICATIONS, TDCBF_CANCEL_BUTTON, TDCBF_CLOSE_BUTTON, TDF_ALLOW_DIALOG_CANCELLATION,
    TDF_NO_SET_FOREGROUND, TDF_USE_COMMAND_LINKS, TDF_USE_HICON_MAIN, TDN_CREATED,
};
use windows::Win32::UI::HiDpi::{GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, SetWindowPos, HWND_BOTTOM, IDOK, MB_OKCANCEL, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
};

/// What `--install` and `--uninstall` end with.
pub const DONE: i32 = 0;
pub const FAILED: i32 = 1;
/// You closed the question.
pub const CANCELLED: i32 = 2;
/// Grace is open, so it cannot be removed now.
pub const IN_USE: i32 = 3;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const EXE: &str = "grace.exe";
/// An update gives the old file this name (and a number) until no Grace runs from it.
const ASIDE: &str = "grace.replaced";

type Res<T> = Result<T, String>;

/// Everything the installer makes or removes, and where it is.
struct Place {
    name: &'static str,
    dir: PathBuf,
    shortcut: PathBuf,
    /// Under HKEY_CURRENT_USER.
    key: String,
    settings: PathBuf,
    /// The speech engine of the mic: a download, not a setting (whisper.rs).
    speech: PathBuf,
}

impl Place {
    fn here() -> Res<Place> {
        let var = |k: &str| {
            let p = std::env::var_os(k).map(PathBuf::from).filter(|p| p.is_absolute());
            p.ok_or(format!("Windows did not say where the folder {k} is."))
        };
        let name = if crate::dev() { "Grace-dev" } else { "Grace" };
        let local = var("LOCALAPPDATA")?;
        Ok(Place {
            name,
            dir: local.join("Programs").join(name),
            shortcut: var("APPDATA")?.join(r"Microsoft\Windows\Start Menu\Programs").join(format!("{name}.lnk")),
            key: format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{name}"),
            settings: crate::config::data_path(),
            speech: local.join(name).join("whisper"),
        })
    }

    fn exe(&self) -> PathBuf {
        self.dir.join(EXE)
    }

    /// Grace's own files in its folder: grace.exe, older ones, and what belongs to them.
    fn files(&self, start: &str) -> Vec<PathBuf> {
        let own = |n: &str| n.starts_with(start) && (n.ends_with(".exe") || n.ends_with(".pdb"));
        let all = std::fs::read_dir(&self.dir).into_iter().flatten().flatten();
        all.filter(|e| own(&e.file_name().to_string_lossy().to_lowercase())).map(|e| e.path()).collect()
    }
}

fn me() -> Res<PathBuf> {
    std::env::current_exe().map_err(|e| format!("Grace could not find its own file: {e}"))
}

fn same_path(a: &Path, b: &Path) -> bool {
    matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

// ---------------- the question at the start ----------------

/// The version of a grace.exe: four numbers that build.rs put in the file.
fn version_of(exe: &Path) -> Option<[u16; 4]> {
    unsafe {
        let file = LoadLibraryExW(&HSTRING::from(exe), None, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE).ok()?;
        let read = || {
            const RT_VERSION: PCWSTR = PCWSTR(16 as _);
            let at = FindResourceW(Some(file), PCWSTR(1 as _), RT_VERSION);
            let data = LockResource(LoadResource(Some(file), at).ok()?) as *const u8;
            let size = SizeofResource(Some(file), at) as usize;
            if data.is_null() {
                return None;
            }
            let data = std::slice::from_raw_parts(data, size);
            // VS_FIXEDFILEINFO starts with this number. Two numbers of 32 bits follow at 8.
            let start = data.windows(4).position(|b| b == 0xFEEF_04BDu32.to_le_bytes())?;
            let n = |i: usize| Some(u16::from_le_bytes(data.get(start + i..start + i + 2)?.try_into().ok()?));
            Some([n(10)?, n(8)?, n(14)?, n(12)?])
        };
        let v = read();
        let _ = FreeLibrary(file);
        v
    }
}

/// Built here with cargo (`target\release\grace.exe`): a developer knows what to do with it.
fn is_build(exe: &Path) -> bool {
    exe.ancestors().skip(1).any(|d| d.file_name().is_some_and(|n| n.eq_ignore_ascii_case("target")))
}

fn run_only_file(p: &Place) -> PathBuf {
    p.settings.join("run_only.json")
}

/// The folders whose grace.exe only runs, because you said so.
fn run_only(p: &Place) -> Vec<String> {
    std::fs::read_to_string(run_only_file(p)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn remember_run_only(p: &Place, dir: &Path) {
    let mut list = run_only(p);
    list.push(dir.to_string_lossy().into());
    let _ = std::fs::create_dir_all(&p.settings);
    let _ = std::fs::write(run_only_file(p), serde_json::json!(list).to_string());
}

#[derive(Debug, PartialEq)]
enum Offer {
    Nothing,
    Install,
    /// From this version.
    Update([u16; 4]),
}

/// What to ask when `exe` (of version `new`) is started by hand.
fn offer(exe: &Path, new: [u16; 4], p: &Place) -> Offer {
    let Some(dir) = exe.parent() else { return Offer::Nothing };
    if same_path(dir, &p.dir) || is_build(exe) || run_only(p).iter().any(|d| crate::projects::same(d, &dir.to_string_lossy())) {
        return Offer::Nothing;
    }
    if !p.exe().exists() {
        return Offer::Install;
    }
    // One whose version cannot be read is damaged or very old.
    match version_of(&p.exe()).unwrap_or_default() {
        old if old < new => Offer::Update(old),
        _ => Offer::Nothing,
    }
}

/// Grace was started by hand. True: go on and run this file. False: it was installed, and the
/// installed one runs now, or you closed the question.
pub fn at_start() -> bool {
    if crate::store::inside() {
        return true;
    }
    let (Ok(exe), Ok(p)) = (me(), Place::here()) else { return true };
    if exe.parent().is_some_and(|d| same_path(d, &p.dir)) {
        tidy(&p);
        return true;
    }
    let (head, text, yes) = match offer(&exe, version_of(&exe).unwrap_or_default(), &p) {
        Offer::Nothing => return true,
        Offer::Install => (
            "Install Grace?".to_string(),
            format!("Grace {VERSION} is a light terminal for Claude Code."),
            "Install\nPuts Grace in your Start menu. No admin rights needed. You can remove it in Windows Settings, under Apps.",
        ),
        Offer::Update([a, b, c, _]) => (
            format!("Update Grace to {VERSION}?"),
            format!("Version {a}.{b}.{c} is installed now. Your settings and tabs stay."),
            "Update\nAn open Grace stays open, so your chats go on.",
        ),
    };
    const YES: i32 = 100;
    const RUN: i32 = 101;
    let only = "Only run it\nInstalls nothing. Grace does not ask again for this folder.";
    match show(&p, &head, &text, &[(YES, yes), (RUN, only)], true, None).0 {
        YES => {
            install_and_open(&exe, &p);
            false
        }
        RUN => {
            // Before anything makes the settings folder: that one would stop the move.
            crate::config::move_old_folders();
            remember_run_only(&p, exe.parent().unwrap_or(&p.dir));
            true
        }
        _ => false,
    }
}

/// `--install` and `--uninstall`. None: something else was asked. Else the exit code.
pub fn command(args: &[String]) -> Option<i32> {
    let has = |a: &str| args.iter().any(|x| x == a);
    let (install_it, quiet) = (has("--install"), has("--quiet"));
    if !install_it && !has("--uninstall") {
        return None;
    }
    if crate::store::inside() {
        crate::attach_console();
        println!("This Grace is from the Microsoft Store: Windows installs and removes it (Settings > Apps).");
        return Some(FAILED);
    }
    // Windows does not remove a folder while a program is "in" it, like this one can be.
    let _ = std::env::set_current_dir(std::env::temp_dir());
    let done = me().and_then(|exe| Ok((exe, Place::here()?))).and_then(|(exe, p)| match (install_it, quiet) {
        (true, true) => {
            install(&exe, &p)?;
            let more = if crate::ipc::running() { " Close the open Grace and start it again to use it." } else { "" };
            Ok((DONE, format!("Grace {VERSION} is installed.{more}")))
        }
        (true, false) => Ok((install_and_open(&exe, &p), String::new())),
        (false, true) if crate::ipc::running() => Ok((IN_USE, "Grace is open. Close it first, then remove it.".into())),
        (false, true) => uninstall(&p, false).map(|_| (DONE, format!("Grace is removed. Your settings are still in {}.", p.settings.display()))),
        (false, false) => ask_uninstall(&p).map(|code| (code, String::new())),
    });
    let (code, text) = done.unwrap_or_else(|e| (FAILED, e));
    if quiet {
        crate::attach_console();
        println!("{text}");
    } else if !text.is_empty() {
        tell("That did not work", &text);
    }
    Some(code)
}

/// Installs, then opens Grace. When an older Grace is open, says how the update gets finished.
fn install_and_open(exe: &Path, p: &Place) -> i32 {
    if let Err(e) = install(exe, p) {
        tell("Grace could not be installed", &e);
        return FAILED;
    }
    if crate::ipc::running() {
        tell(
            &format!("Grace {VERSION} is installed"),
            "The Grace window that is open now is still the old version, so your chats go on. When they are done, close it and start Grace again.",
        );
        return DONE;
    }
    let mut c = Command::new(p.exe());
    if crate::dev() {
        c.arg("--dev");
    }
    if let Some(home) = std::env::var_os("USERPROFILE").filter(|h| Path::new(h).is_dir()) {
        c.current_dir(home);
    }
    if let Err(e) = c.spawn() {
        tell(&format!("Grace {VERSION} is installed"), &format!("It could not be opened: {e}\n\nTry it from the Start menu."));
    }
    DONE
}

// ---------------- install ----------------

fn install(from: &Path, p: &Place) -> Res<()> {
    let exe = p.exe();
    // Started from the installed file itself: only the shortcut and Windows' list are made again.
    if !same_path(from, &exe) {
        let fail = |e: std::io::Error| format!("Grace could not be put in {}: {e}", p.dir.display());
        std::fs::create_dir_all(&p.dir).map_err(fail)?;
        // Read and written, not copied: a copy keeps the mark "from the internet", and then
        // Windows warns at every start. You already said yes to this file.
        let new = p.dir.join("grace.new.exe");
        std::fs::read(from).and_then(|b| std::fs::write(&new, b)).map_err(fail)?;
        put_in_place(&new, &exe).map_err(fail)?;
    }
    tidy(p);
    make_shortcut(p).map_err(|e| format!("The Start menu shortcut could not be made: {e}"))?;
    register(p).map_err(|e| format!("Grace could not be added to Windows' list of apps: {e}"))
}

/// `new` becomes `exe`. The old one moves aside, which also works while it runs.
fn put_in_place(new: &Path, exe: &Path) -> std::io::Result<()> {
    let aside = (0..).map(|n| exe.with_file_name(format!("{ASIDE}{n}.exe"))).find(|f| !f.exists()).unwrap();
    let had = exe.exists();
    let done = if had { std::fs::rename(exe, &aside) } else { Ok(()) };
    done.and_then(|_| {
        std::fs::rename(new, exe).inspect_err(|_| {
            if had {
                let _ = std::fs::rename(&aside, exe);
            }
        })
    })
    .inspect_err(|_| {
        let _ = std::fs::remove_file(new);
    })
}

/// Deletes the files of earlier updates. One that still runs cannot be deleted: next time.
fn tidy(p: &Place) {
    for f in p.files(ASIDE) {
        let _ = std::fs::remove_file(f);
    }
}

fn make_shortcut(p: &Place) -> windows::core::Result<()> {
    let _ = std::fs::create_dir_all(p.shortcut.parent().unwrap_or(&p.dir));
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let done = (|| {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(p.exe().as_path()))?;
            link.SetDescription(w!("A light terminal for Claude Code"))?;
            if crate::dev() {
                link.SetArguments(w!("--dev"))?;
            }
            // Tabs without a folder of their own start where Grace starts.
            if let Some(home) = std::env::var_os("USERPROFILE") {
                link.SetWorkingDirectory(&HSTRING::from(home.as_os_str()))?;
            }
            link.cast::<IPersistFile>()?.Save(&HSTRING::from(p.shortcut.as_path()), true)
        })();
        if com {
            CoUninitialize();
        }
        done
    }
}

/// Grace's line in Settings > Apps. winget reads it too.
fn register(p: &Place) -> windows::core::Result<()> {
    let (key, exe) = (HSTRING::from(&p.key), p.exe());
    let set = |name: &str, kind: u32, data: &[u8]| unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, &key, &HSTRING::from(name), kind, Some(data.as_ptr() as *const _), data.len() as u32).ok()
    };
    let remove = format!("\"{}\"{} --uninstall", exe.display(), if crate::dev() { " --dev" } else { "" });
    for (name, text) in [
        ("DisplayName", p.name),
        ("DisplayVersion", VERSION),
        ("Publisher", "Grace"),
        ("DisplayIcon", &exe.to_string_lossy()),
        ("InstallLocation", &p.dir.to_string_lossy()),
        ("URLInfoAbout", env!("CARGO_PKG_REPOSITORY")),
        ("UninstallString", &remove),
        ("QuietUninstallString", &format!("{remove} --quiet")),
    ] {
        let wide: Vec<u8> = crate::win::wide(text).iter().flat_map(|c| c.to_le_bytes()).collect();
        set(name, REG_SZ.0, &wide)?;
    }
    let kb = std::fs::metadata(&exe).map_or(0, |m| m.len() / 1024) as u32;
    for (name, n) in [("EstimatedSize", kb), ("NoModify", 1), ("NoRepair", 1)] {
        set(name, REG_DWORD.0, &n.to_le_bytes())?;
    }
    Ok(())
}

// ---------------- uninstall ----------------

fn ask_uninstall(p: &Place) -> Res<i32> {
    const YES: i32 = 100;
    let text = "Claude Code, your chats and your accounts are not part of Grace. They stay as they are.";
    let (pick, settings) = show(p, "Remove Grace?", text, &[(YES, "Remove")], false, Some("Also delete Grace's settings and saved tabs"));
    if pick != YES {
        return Ok(CANCELLED);
    }
    while crate::ipc::running() {
        let text = "Chats can be running in it. Close Grace first, then try again.";
        if show(p, "Grace is still open", text, &[(YES, "Try again")], false, None).0 != YES {
            return Ok(IN_USE);
        }
    }
    uninstall(p, settings).map(|_| DONE)
}

/// Fine to run again, also when only a part is still there.
fn uninstall(p: &Place, settings: bool) -> Res<()> {
    let mut left = Vec::new();
    for f in p.files("grace") {
        if std::fs::remove_file(&f).is_err() && f.exists() {
            left.push(f);
        }
    }
    // This program runs from one of them, so Windows does not delete it. It can be moved.
    if !left.is_empty() {
        let away = move_away(&left, p).map_err(|e| format!("The files in {} could not be removed: {e}", p.dir.display()))?;
        if std::fs::remove_dir_all(&away).is_err() {
            delete_later(&away);
        }
    }
    // Only when it is empty: a file that somebody else put there stays.
    let _ = std::fs::remove_dir(&p.dir);
    let _ = std::fs::remove_file(&p.shortcut);
    let _ = std::fs::remove_dir_all(&p.speech);
    let _ = p.speech.parent().map(std::fs::remove_dir);
    if settings {
        delete_settings(&p.settings);
    }
    // Last: if something above failed, Grace is still in Windows' list and you can try again.
    let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&p.key)) };
    Ok(())
}

/// Grace writes only files here, no folders. A folder is somebody else's: it can even be a link to
/// your chats. So it stays.
fn delete_settings(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_type().is_ok_and(|t| t.is_file()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let _ = std::fs::remove_dir(dir);
}

/// Moves files to a new folder in Temp. If that is on another drive (a running program cannot
/// move there), to one next to Grace's own.
fn move_away(files: &[PathBuf], p: &Place) -> std::io::Result<PathBuf> {
    let mut last = std::io::Error::other("no folder to move it to");
    for base in [std::env::temp_dir(), p.dir.parent().unwrap_or(&p.dir).into()] {
        let to = base.join(format!("grace-removed-{}", std::process::id()));
        let moved = std::fs::create_dir_all(&to).and_then(|_| files.iter().try_for_each(|f| std::fs::rename(f, to.join(f.file_name().unwrap_or_default()))));
        match moved {
            Ok(()) => return Ok(to),
            Err(e) => last = e,
        }
        let _ = std::fs::remove_dir(&to);
    }
    Err(last)
}

/// Deletes the folder a moment after this program has ended. The path is not part of the command,
/// so nothing in it can be read as one.
fn delete_later(dir: &Path) {
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32");
    let try_it = |secs: u32| format!("ping -n {secs} 127.0.0.1 >nul & rmdir /s /q \"%GRACE_REMOVED%\"");
    let _ = Command::new(system.join("cmd.exe"))
        .raw_arg(format!("/d /c \"{} & if exist \"%GRACE_REMOVED%\" ({})\"", try_it(2), try_it(10)))
        .env("GRACE_REMOVED", dir)
        .current_dir(system)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .spawn();
}

// ---------------- the window ----------------

fn tell(head: &str, text: &str) {
    if let Ok(p) = Place::here() {
        show(&p, head, text, &[], false, None);
    }
}

/// Windows' own box with a question. Returns the number of the button (2 when it was closed), and
/// if the box at the bottom is ticked. `big`: each button is a line with a second line under it.
fn show(p: &Place, head: &str, text: &str, buttons: &[(i32, &str)], big: bool, tick: Option<&str>) -> (i32, bool) {
    /// The test copy opens behind the other windows, like its main window.
    unsafe extern "system" fn behind(h: HWND, what: TASKDIALOG_NOTIFICATIONS, _: WPARAM, _: LPARAM, _: isize) -> HRESULT {
        if what == TDN_CREATED && crate::dev() {
            let _ = SetWindowPos(h, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        HRESULT(0)
    }
    let words: Vec<(i32, HSTRING)> = buttons.iter().map(|(id, t)| (*id, HSTRING::from(*t))).collect();
    let list: Vec<TASKDIALOG_BUTTON> = words.iter().map(|(id, t)| TASKDIALOG_BUTTON { nButtonID: *id, pszButtonText: PCWSTR(t.as_ptr()) }).collect();
    let (title, head, text, tick) = (HSTRING::from(p.name), HSTRING::from(head), HSTRING::from(text), tick.map(HSTRING::from));
    let (mut pick, mut ticked) = (0, BOOL(0));
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut flags = TDF_ALLOW_DIALOG_CANCELLATION | TDF_USE_HICON_MAIN;
        if big {
            flags |= TDF_USE_COMMAND_LINKS;
        }
        if crate::dev() {
            flags |= TDF_NO_SET_FOREGROUND;
        }
        let mut c = TASKDIALOGCONFIG {
            cbSize: std::mem::size_of::<TASKDIALOGCONFIG>() as u32,
            dwFlags: flags,
            dwCommonButtons: if buttons.is_empty() { TDCBF_CLOSE_BUTTON } else { TDCBF_CANCEL_BUTTON },
            pszWindowTitle: PCWSTR(title.as_ptr()),
            pszMainInstruction: PCWSTR(head.as_ptr()),
            pszContent: PCWSTR(text.as_ptr()),
            cButtons: list.len() as u32,
            pButtons: list.as_ptr(),
            pszVerificationText: tick.as_ref().map_or(PCWSTR::null(), |t| PCWSTR(t.as_ptr())),
            pfCallback: Some(behind),
            ..Default::default()
        };
        c.Anonymous1.hMainIcon = crate::win::app_icon(32 * GetDpiForSystem() as i32 / 96);
        // Looked up here and not when Grace starts: only the comctl32 that grace.manifest asks for
        // has it, and a program that cannot find a function does not start at all.
        type TaskDialog = unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut BOOL) -> HRESULT;
        let found = LoadLibraryExW(w!("comctl32.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok().and_then(|l| GetProcAddress(l, PCSTR(c"TaskDialogIndirect".as_ptr() as _)));
        let shown = found.is_some_and(|f| std::mem::transmute::<_, TaskDialog>(f)(&c, &mut pick, std::ptr::null_mut(), &mut ticked).is_ok());
        if !shown {
            let ok = MessageBoxW(None, &HSTRING::from(format!("{head}\n\n{text}")), &title, MB_OKCANCEL) == IDOK;
            pick = buttons.first().filter(|_| ok).map_or(2, |b| b.0);
        }
    }
    (pick, ticked.as_bool())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> Place {
        let d = std::env::temp_dir().join(format!("grace-setup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Programs/Grace")).unwrap();
        std::fs::create_dir_all(d.join("settings")).unwrap();
        Place {
            name: "Grace test",
            dir: d.join("Programs/Grace"),
            shortcut: d.join("menu/Grace.lnk"),
            key: format!(r"Software\grace-setup-test-{}", std::process::id()),
            settings: d.join("settings"),
            speech: d.join("Grace/whisper"),
        }
    }

    fn clean(p: Place) {
        std::fs::remove_dir_all(p.settings.parent().unwrap()).unwrap();
    }

    #[test]
    fn asks_once_and_only_when_it_makes_sense() {
        let p = place("ask");
        let home = p.settings.parent().unwrap().to_path_buf();
        let down = home.join("Downloads");
        std::fs::create_dir_all(&down).unwrap();
        let exe = down.join("grace.exe");
        let new = [0, 2, 0, 0];
        assert_eq!(offer(&exe, new, &p), Offer::Install);
        // A build of your own, and the installed one itself.
        assert_eq!(offer(&home.join("target/release/grace.exe"), new, &p), Offer::Nothing);
        assert_eq!(offer(&p.exe(), new, &p), Offer::Nothing);
        // Something is installed. This file has no version, so it counts as older.
        std::fs::write(p.exe(), "x").unwrap();
        assert_eq!(offer(&exe, new, &p), Offer::Update([0; 4]));
        // kernel32.dll says version 6.2 or 10.0: newer than Grace.
        std::fs::copy(r"C:\Windows\System32\kernel32.dll", p.exe()).unwrap();
        assert!(version_of(&p.exe()).unwrap() > new);
        assert_eq!(offer(&exe, new, &p), Offer::Nothing);
        std::fs::remove_file(p.exe()).unwrap();
        // "Only run it": not again for this folder, but for another one.
        remember_run_only(&p, &down);
        assert_eq!(offer(&down.join("GRACE (1).exe"), new, &p), Offer::Nothing);
        assert_eq!(offer(&home.join("grace.exe"), new, &p), Offer::Install);
        clean(p);
    }

    #[test]
    fn a_failed_update_leaves_the_old_one() {
        let p = place("back");
        std::fs::write(p.exe(), "old").unwrap();
        assert!(put_in_place(&p.dir.join("not-there.exe"), &p.exe()).is_err());
        assert_eq!(std::fs::read_to_string(p.exe()).unwrap(), "old");
        assert_eq!(p.files(ASIDE), Vec::<PathBuf>::new());
        let new = p.dir.join("grace.new.exe");
        std::fs::write(&new, "new").unwrap();
        put_in_place(&new, &p.exe()).unwrap();
        assert_eq!(std::fs::read_to_string(p.exe()).unwrap(), "new");
        assert_eq!(p.files(ASIDE).len(), 1);
        tidy(&p);
        assert_eq!(p.files("grace"), [p.exe()]);
        clean(p);
    }

    /// Install and uninstall for real, in a folder of its own. What is not Grace's stays.
    #[test]
    fn removes_only_what_is_its_own() {
        let p = place("all");
        let home = p.settings.parent().unwrap().to_path_buf();
        let from = home.join("grace.exe");
        std::fs::write(&from, "MZ").unwrap();
        install(&from, &p).unwrap();
        assert!(p.exe().exists() && p.shortcut.exists());
        // The chats, linked into the settings folder: worst case, must survive.
        std::fs::create_dir_all(home.join("chats")).unwrap();
        std::fs::write(home.join("chats/one.jsonl"), "{}").unwrap();
        assert!(Command::new("cmd").args(["/c", "mklink", "/J"]).arg(p.settings.join("projects")).arg(home.join("chats")).output().unwrap().status.success());
        std::fs::create_dir_all(&p.speech).unwrap();
        for f in [p.settings.join("config.toml"), p.dir.join("notes.txt"), p.dir.join("grace.pdb"), p.speech.join("model.bin")] {
            std::fs::write(f, "x").unwrap();
        }
        uninstall(&p, false).unwrap();
        assert!(!p.exe().exists() && !p.shortcut.exists() && !p.speech.parent().unwrap().exists() && !p.dir.join("grace.pdb").exists());
        assert!(p.settings.join("config.toml").exists() && p.dir.join("notes.txt").exists());
        install(&from, &p).unwrap();
        std::fs::remove_file(p.dir.join("notes.txt")).unwrap();
        uninstall(&p, true).unwrap();
        uninstall(&p, true).unwrap();
        assert!(!p.dir.exists() && !p.settings.join("config.toml").exists());
        assert!(home.join("chats/one.jsonl").exists());
        clean(p);
    }
}
