//! Keeps the open tabs on disk (`session.json`) while Grace runs, so they come back however it
//! ended: closed, crashed, ended by force, or Windows shutting down.
//!
//! - Once a second Grace compares its tabs with what it saved last. Only a change is written, on
//!   another thread. A comparison costs far less than a frame, and at rest nothing is written.
//! - Two files with the same content are written one after the other. When one is damaged (a
//!   power cut), the other one is whole.
//! - Only one Grace writes (`only_one`). A second one, should it ever run, must not put its tabs
//!   over those of the first.
//! - When Windows shuts down, it can end the chats before Grace. So nothing is saved from that
//!   moment on, and a chat that ended a moment ago still counts as open.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::core::HSTRING;
use windows::Win32::Foundation::{HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};

use crate::app::App;
use crate::config::{self, SavedSession};
use crate::pane::Pane;

/// A chat that ended less than this long ago is still saved as open (but not when you close
/// Grace yourself).
const JUST_ENDED: Duration = Duration::from_secs(30);

/// The number of the newest text on disk: a slow thread must not put an older one over it.
static WRITTEN: Mutex<u64> = Mutex::new(0);

/// Is this the Grace that saves? The first one is, until it ends (also after a crash: Windows
/// then gives the lock to the next one that asks). For the window's own thread.
pub fn only_one() -> bool {
    static MINE: AtomicBool = AtomicBool::new(false);
    static LOCK: OnceLock<usize> = OnceLock::new();
    if !MINE.load(Ordering::Relaxed) {
        let name = HSTRING::from(crate::ipc::pipe_name().replace(r"\\.\pipe\", r"Local\saves-"));
        let lock = *LOCK.get_or_init(|| unsafe { CreateMutexW(None, false, &name) }.map_or(0, |h| h.0 as usize));
        // No lock at all: better saved than safe.
        let got = lock == 0 || matches!(unsafe { WaitForSingleObject(HANDLE(lock as *mut _), 0) }, WAIT_OBJECT_0 | WAIT_ABANDONED);
        MINE.store(got, Ordering::Relaxed);
    }
    MINE.load(Ordering::Relaxed)
}

#[derive(Default)]
pub struct Saver {
    /// What was saved last.
    last: String,
    number: u64,
    /// Windows is shutting down: what is on disk stays.
    pub stopped: bool,
}

/// The chat that ran in a pane until it ended.
pub struct Ended {
    pub chat: String,
    pub name: String,
    pub at: Instant,
}

impl Ended {
    pub fn of(p: &Pane) -> Option<Ended> {
        Some(Ended { chat: p.chat_id()?.to_string(), name: p.display_title(), at: Instant::now() })
    }

    pub fn just_now(&self) -> bool {
        self.at.elapsed() < JUST_ENDED
    }
}

/// Writes the file whole or not at all: first next to it, then it takes its place.
fn put(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

fn write(dir: &Path, number: u64, text: &str) {
    let mut newest = WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
    if number <= *newest {
        return;
    }
    *newest = number;
    for name in config::SESSION_FILES {
        if let Err(e) = put(&dir.join(name), text) {
            crate::log(&format!("the tabs were not saved in {name}: {e}"));
        }
    }
}

/// The first of the two files that can be read.
pub fn read(dir: &Path) -> Option<SavedSession> {
    config::SESSION_FILES.iter().find_map(|name| {
        let text = std::fs::read_to_string(dir.join(name)).ok()?;
        serde_json::from_str(&text).map_err(|e| crate::log(&format!("{name} cannot be read: {e}"))).ok()
    })
}

impl App {
    /// Once a second.
    pub fn save_tick(&mut self) {
        if self.saver.stopped || self.quit_ok || unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) } != 0 || !only_one() {
            return;
        }
        let Ok(text) = serde_json::to_string_pretty(&self.session(true)) else { return };
        if text == self.saver.last {
            return;
        }
        self.saver.last = text.clone();
        self.saver.number += 1;
        let (dir, number) = (config::data_dir(), self.saver.number);
        let _ = std::thread::Builder::new().name("save".into()).stack_size(128 * 1024).spawn(move || write(&dir, number, &text));
    }

    /// You close Grace: saved before anything else happens.
    pub fn save_now(&mut self) {
        if self.saver.stopped || !only_one() {
            return;
        }
        if let Ok(text) = serde_json::to_string_pretty(&self.session(false)) {
            self.saver.number += 1;
            write(&config::data_dir(), self.saver.number, &text);
        }
    }

    /// Windows shuts down or signs you out (`yes`), or does not after all. Tabs can already be
    /// ending now, so what the last look saw stays; only make sure that it is on disk.
    pub fn save_for_shutdown(&mut self, yes: bool) {
        if yes && !self.saver.stopped && !self.saver.last.is_empty() && only_one() {
            self.saver.number += 1;
            write(&config::data_dir(), self.saver.number, &self.saver.last);
        }
        self.saver.stopped = yes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_file_does_not_lose_the_tabs() {
        let dir = std::env::temp_dir().join(format!("grace-saver-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(read(&dir).is_none());
        let text = serde_json::to_string(&SavedSession { active: 3, ..Default::default() }).unwrap();
        for name in config::SESSION_FILES {
            put(&dir.join(name), &text).unwrap();
        }
        assert_eq!(read(&dir).unwrap().active, 3);
        for broken in [&b""[..], &[0; 900], &text.as_bytes()[..text.len() / 2]] {
            std::fs::write(dir.join(config::SESSION_FILES[0]), broken).unwrap();
            assert_eq!(read(&dir).unwrap().active, 3);
        }
        std::fs::remove_file(dir.join(config::SESSION_FILES[0])).unwrap();
        assert_eq!(read(&dir).unwrap().active, 3);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
