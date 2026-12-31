//! Microsoft's newer console, carried inside grace.exe.
//!
//! Every program in a tab writes to a hidden Windows console, and that console passes the text on to
//! Grace. The one that is part of Windows (10 and 11, also build 26300) gives each small sign of Hindi,
//! Thai and other scripts a place of its own. Claude does not, so it writes over the letter behind
//! it, and that letter is lost before Grace sees it. The newer one passes the text on as it is.
//! VS Code and Windows Terminal bring it along for the same reasons.
//!
//! - It is two files, `conpty.dll` and `OpenConsole.exe`, signed by Microsoft, with the MIT licence.
//!   Where they come from: `vendor/conpty/README.md`.
//! - They are unpacked to `%LOCALAPPDATA%\Grace\console\<version>`. At each start they are compared
//!   with the ones in here, so a changed file is never loaded.
//! - The terminal library asks Windows for a "conpty.dll" by its name. When one is loaded already,
//!   it gets that one. Without it (`own_console = false`, or something failed), it uses Windows' own.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use windows::core::HSTRING;
use windows::Win32::System::LibraryLoader::{LoadLibraryExW, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32};

/// The version of both files (their file properties say it).
const VERSION: &str = "1.25.2612.18001";
const FILES: [(&str, &[u8]); 2] =
    [("OpenConsole.exe", include_bytes!("../vendor/conpty/OpenConsole.exe")), ("conpty.dll", include_bytes!("../vendor/conpty/conpty.dll"))];

static LOADED: AtomicBool = AtomicBool::new(false);

/// The newer console is in use. It passes on the marks "a frame starts" and "a frame ends" (mode
/// 2026) in the right order. The one of Windows does not know them, and mixes them up.
pub fn passes_frames() -> bool {
    LOADED.load(Ordering::Acquire)
}

/// `%LOCALAPPDATA%\Grace\console`.
fn home() -> Option<PathBuf> {
    let base = crate::store::folder("LOCALAPPDATA").or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))?;
    base.is_absolute().then(|| base.join(if crate::dev() { "Grace-dev" } else { "Grace" }).join("console"))
}

/// Call it before the first tab. It stays loaded until Grace ends.
pub fn load() {
    let Some(home) = home() else { return };
    let dir = home.join(VERSION);
    let done = unpack(&dir).map_err(|e| e.to_string()).and_then(|_| {
        let dll = HSTRING::from(dir.join("conpty.dll").as_path());
        // Only from its own folder and from Windows: nothing else can slip in.
        unsafe { LoadLibraryExW(&dll, None, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32) }.map_err(|e| e.message())
    });
    match done {
        Ok(_) => {
            LOADED.store(true, Ordering::Release);
            forget_others(&home)
        }
        Err(e) => crate::log(&format!("console: the newer one does not work here, using Windows' own: {e}")),
    }
}

/// Puts the files there, if they are not there exactly like this.
fn unpack(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for (name, bytes) in FILES {
        let to = dir.join(name);
        if std::fs::read(&to).is_ok_and(|now| now == bytes) {
            continue;
        }
        // First under another name: a second Grace never finds half a file.
        let part = dir.join(format!("{name}.{}", std::process::id()));
        std::fs::write(&part, bytes)?;
        if let Err(e) = std::fs::rename(&part, &to) {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
    }
    Ok(())
}

/// The files of older versions. One that still runs stays until the next start.
fn forget_others(home: &Path) {
    for e in std::fs::read_dir(home).into_iter().flatten().flatten() {
        if e.file_name() != VERSION && e.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_file_is_put_right_again() {
        let home = std::env::temp_dir().join(format!("grace-console-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let dir = home.join(VERSION);
        unpack(&dir).unwrap();
        let right = || FILES.iter().all(|(n, b)| std::fs::read(dir.join(n)).unwrap() == *b);
        assert!(right());
        std::fs::write(dir.join("conpty.dll"), "not Microsoft's").unwrap();
        unpack(&dir).unwrap();
        assert!(right());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "nothing half done is left");

        std::fs::create_dir_all(home.join("1.0")).unwrap();
        forget_others(&home);
        assert!(!home.join("1.0").exists() && right());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn the_files_are_the_version_that_is_written_here() {
        // Version numbers are in the files as text with two bytes for each letter.
        let text: Vec<u8> = VERSION.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
        for (name, bytes) in FILES {
            assert!(bytes.windows(text.len()).any(|w| w == text), "{name}");
        }
    }
}
