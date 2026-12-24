//! Grace from the Microsoft Store: the same program, but Windows installs, updates and removes it.
//!
//! What is different there, and what Grace does about it:
//!
//! - Windows moves new files that a Store app makes in AppData to a folder of its own, and shows
//!   them only to that app. But Claude Code has to read Grace's settings file for it, and the
//!   speech engine has to find its model. So Grace uses that folder by its real name: then
//!   everybody sees the same files.
//! - The programs in the tabs are not in that box: a program that a Store app starts is a normal
//!   one. That is what Windows does when nobody asks for something else.
//! - The folder of grace.exe has the version in its name and cannot be listed. Other programs use
//!   the name that Windows makes for it in `%LOCALAPPDATA%\Microsoft\WindowsApps` (packaging/store).
//! - Windows starts it in System32, and not in a folder of yours.
//!
//! Grace knows it by the package that Windows started it from. Nothing here runs without one.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use windows::core::PWSTR;
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName;

/// The name of the package this runs from, like "Someone.Grace_8wekyb3d8bbwe". None: a normal
/// grace.exe.
fn family() -> Option<&'static str> {
    static NAME: OnceLock<Option<String>> = OnceLock::new();
    NAME.get_or_init(|| unsafe {
        let mut n = 0u32;
        if GetCurrentPackageFamilyName(&mut n, None) != ERROR_INSUFFICIENT_BUFFER {
            return None;
        }
        let mut buf = vec![0u16; n as usize];
        if GetCurrentPackageFamilyName(&mut n, Some(PWSTR(buf.as_mut_ptr()))) != ERROR_SUCCESS {
            return None;
        }
        String::from_utf16(&buf[..(n as usize).saturating_sub(1)]).ok()
    })
    .as_deref()
}

/// Does this Grace come from the Store?
pub fn inside() -> bool {
    family().is_some()
}

/// Where the files go that a normal Grace has in this folder ("APPDATA" or "LOCALAPPDATA").
/// None: not from the Store, so in that folder itself.
pub fn folder(var: &str) -> Option<PathBuf> {
    Some(own_folder(Path::new(&std::env::var_os("LOCALAPPDATA")?), family()?, var))
}

fn own_folder(local: &Path, family: &str, var: &str) -> PathBuf {
    let sub = if var == "APPDATA" { "Roaming" } else { "Local" };
    local.join("Packages").join(family).join("LocalCache").join(sub)
}

/// Another program has to read this file of the temp folder: from the Store, move it to where it
/// surely can. Windows 11 (build 26300) does not hide new files in the temp folder, only in the
/// rest of AppData. But Microsoft's pages do not promise that, so this does not count on it.
/// (Not written there at once: Windows' recorder takes no path over 127 letters.)
pub fn show(file: PathBuf) -> std::io::Result<PathBuf> {
    match folder("LOCALAPPDATA") {
        Some(own) => move_to(file, &own.join("Grace")),
        None => Ok(file),
    }
}

/// `dir` must not be the temp folder of the package: that is where the file is already.
fn move_to(file: PathBuf, dir: &Path) -> std::io::Result<PathBuf> {
    let to = dir.join(file.file_name().unwrap_or_default());
    let copied = std::fs::create_dir_all(dir).and_then(|_| std::fs::copy(&file, &to));
    let _ = std::fs::remove_file(&file);
    copied.map(|_| to)
}

/// The name for grace.exe that other programs can start. None: not from the Store, or you
/// switched that name off in Windows' settings (App execution aliases).
pub fn alias() -> Option<PathBuf> {
    family()?;
    let p = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\WindowsApps\grace.exe");
    // It is a link that only Windows can follow: ask for the link itself.
    std::fs::symlink_metadata(&p).is_ok().then_some(p)
}

/// The folder Grace was started in, when somebody chose it.
pub fn start_folder(here: Option<String>) -> Option<String> {
    if inside() { here.filter(|d| chosen(d)) } else { here }
}

/// Not Windows' own folder, and not the one of the package: nobody works there.
fn chosen(dir: &str) -> bool {
    let d = format!("{}\\", dir.trim_end_matches('\\').to_ascii_lowercase());
    !d.ends_with(r"\windows\system32\") && !d.contains(r"\windowsapps\")
}

/// The first start from the Store: take the settings and tabs of the normal Grace along. That one
/// keeps its own.
pub fn bring_settings() {
    if !inside() {
        return;
    }
    let to = crate::config::data_path();
    let Some(from) = std::env::var_os("APPDATA").and_then(|a| Some(Path::new(&a).join(to.file_name()?))) else { return };
    match bring(&from, &to) {
        None => {}
        Some(Ok(())) => crate::log(&format!("store: settings copied from {}", from.display())),
        Some(Err(e)) => crate::log(&format!("store: could not copy all settings from {}: {e}", from.display())),
    }
}

/// None: there is nothing to take along, or this Grace has settings already. The folder alone
/// does not count: the log can be in it before the settings are.
fn bring(from: &Path, to: &Path) -> Option<std::io::Result<()>> {
    let has = |d: &Path| d.join("config.toml").exists();
    (has(from) && !has(to)).then(|| crate::config::copy_dir(from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_normal_program_is_not_from_the_store() {
        assert!(!inside());
        assert_eq!(folder("APPDATA"), None);
        assert_eq!(alias(), None);
        assert_eq!(show(PathBuf::from("a.wav")).unwrap(), Path::new("a.wav"));
        // Then the folder it was started in always counts.
        assert_eq!(start_folder(Some(r"C:\Windows\System32".into())).as_deref(), Some(r"C:\Windows\System32"));
    }

    #[test]
    fn the_files_go_where_windows_puts_them_for_a_store_app() {
        let local = Path::new(r"C:\Users\me\AppData\Local");
        assert_eq!(own_folder(local, "A.Grace_1", "APPDATA"), local.join(r"Packages\A.Grace_1\LocalCache\Roaming"));
        assert_eq!(own_folder(local, "A.Grace_1", "LOCALAPPDATA"), local.join(r"Packages\A.Grace_1\LocalCache\Local"));
    }

    #[test]
    fn a_recording_moves_to_where_others_can_read_it() {
        let d = std::env::temp_dir().join(format!("grace-store-show-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let said = d.join("said.wav");
        std::fs::write(&said, "sound").unwrap();
        let to = move_to(said.clone(), &d.join("Grace")).unwrap();
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "sound");
        assert!(!said.exists(), "what you said is not left behind");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn settings_come_along_once() {
        let d = std::env::temp_dir().join(format!("grace-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (from, to) = (d.join("normal"), d.join("store"));
        std::fs::create_dir_all(from.join("sub")).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(to.join("grace.log"), "a first line").unwrap();
        assert!(bring(&from, &to).is_none(), "nothing to take along");
        std::fs::write(from.join("config.toml"), "old").unwrap();
        std::fs::write(from.join("sub").join("a.json"), "{}").unwrap();
        assert!(bring(&from, &to).unwrap().is_ok());
        assert_eq!(std::fs::read_to_string(to.join("sub").join("a.json")).unwrap(), "{}");
        assert!(from.join("config.toml").exists(), "the normal Grace keeps its own");
        std::fs::write(to.join("config.toml"), "new").unwrap();
        assert!(bring(&from, &to).is_none());
        assert_eq!(std::fs::read_to_string(to.join("config.toml")).unwrap(), "new");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn nobody_works_in_windows_own_folder() {
        for d in [r"C:\Windows\System32", r"c:\windows\system32\", r"C:\Program Files\WindowsApps\A.Grace_1.0.0.0_x64__1"] {
            assert!(!chosen(d), "{d}");
        }
        for d in [r"C:\Users\me", r"J:\work\system32-notes", r"C:\"] {
            assert!(chosen(d), "{d}");
        }
    }
}
