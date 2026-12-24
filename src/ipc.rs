//! A local pipe other apps (claude-snap, tests) use to talk to Grace.
//!
//! Protocol: the client writes one JSON line, Grace answers one JSON line.
//!   {"cmd":"list"}                                  -> tabs with title, status, RAM
//!   {"cmd":"paste","tab":2,"text":"why?","image":true,"submit":false}
//!   {"cmd":"send","tab":2,"text":"ls\r"}            -> raw keys into the tab
//!   {"cmd":"dump","tab":2}                          -> the visible screen as text
//!   {"cmd":"focus","tab":2}   {"cmd":"new_tab","profile":"PowerShell","cwd":"C:\\"}
//! `tab` is 1-based, like the Ctrl+1..9 shortcuts. Leave it out for the active tab.
//!
//! Who can write here can type into your chats, so the pipe is only for you (`only_me`): not for
//! another user of this PC, not for another PC, and not for a program with fewer rights than
//! Grace (a web page's process, an app from the Store). The other way round, Grace only talks to
//! a pipe that you own (`is_mine`): any program can make one with this name first.
//! Your own normal programs can use it. Windows has no wall between those.

use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Duration;

use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1, SE_KERNEL_OBJECT,
};
use windows::Win32::Security::{
    GetAce, GetTokenInformation, TokenIntegrityLevel, TokenUser, ACL, LABEL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, SID_AND_ATTRIBUTES, SYSTEM_MANDATORY_LABEL_ACE, TOKEN_INFORMATION_CLASS, TOKEN_QUERY,
};
use windows::Win32::Storage::FileSystem::{
    FlushFileBuffers, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use crate::pane::{wake, AppEvent};

pub struct Request {
    pub json: serde_json::Value,
    pub reply: Sender<String>,
}

fn pipe_for(app: &str) -> String {
    let user = std::env::var("USERNAME").unwrap_or_else(|_| "user".into());
    let dev = if crate::dev() { "dev-" } else { "" };
    format!(r"\\.\pipe\{app}-{dev}{}", user.to_ascii_lowercase())
}

/// `\\.\pipe\grace-<user>` (`grace-dev-<user>` for the test copy).
pub fn pipe_name() -> String {
    pipe_for("grace")
}

/// The name from before the app was renamed (it was PulseTerm). Still answered, so
/// tools made for the old name, like ClaudeSnap, keep working without a change.
fn old_pipe_name() -> String {
    pipe_for("pulseterm")
}

pub fn start_server(tx: Sender<AppEvent>) {
    for name in [pipe_name(), old_pipe_name()] {
        let tx = tx.clone();
        std::thread::Builder::new().name("ipc".into()).spawn(move || serve(&name, tx)).ok();
    }
}

fn sid_text(sid: PSID) -> Option<String> {
    unsafe {
        let mut p = PWSTR::null();
        ConvertSidToStringSidW(sid, &mut p).ok()?;
        let s = p.to_string().ok();
        LocalFree(Some(HLOCAL(p.0 as *mut _)));
        s
    }
}

/// The user this process runs as, and its level of rights ("S-1-16-8192" is a normal program,
/// a higher last number one that runs as administrator).
fn me() -> Option<(String, String)> {
    let ask = |what: TOKEN_INFORMATION_CLASS| unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        // Both answers start with where the id is, which is behind it. u64: that needs 8 bytes.
        let (mut buf, mut n) = ([0u64; 32], 0);
        let got = GetTokenInformation(token, what, Some(buf.as_mut_ptr() as *mut _), std::mem::size_of_val(&buf) as u32, &mut n);
        let _ = CloseHandle(token);
        got.ok()?;
        sid_text((*(buf.as_ptr() as *const SID_AND_ATTRIBUTES)).Sid)
    };
    Some((ask(TokenUser)?, ask(TokenIntegrityLevel)?))
}

/// Who can open the pipe: this user (D:P(A;;GA;;;user), and nobody else), but not from a program
/// with fewer rights than this one (S:, no reading and no writing "up").
fn only_me() -> Option<PSECURITY_DESCRIPTOR> {
    let (user, level) = me()?;
    let text = HSTRING::from(format!("O:{user}D:P(A;;GA;;;{user})S:(ML;;NWNR;;;{level})"));
    let mut sd = PSECURITY_DESCRIPTOR::default();
    unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(&text, SDDL_REVISION_1, &mut sd, None) }.ok()?;
    Some(sd)
}

/// Does this user own the pipe, and did a program with at least normal rights make it?
/// Nobody can give a pipe away to you, so another user or a web page's process fails here.
fn is_mine(pipe: HANDLE) -> bool {
    let Some((user, _)) = me() else { return false };
    unsafe {
        let (mut owner, mut label, mut sd) = (PSID::default(), std::ptr::null_mut::<ACL>(), PSECURITY_DESCRIPTOR::default());
        let what = OWNER_SECURITY_INFORMATION | LABEL_SECURITY_INFORMATION;
        if GetSecurityInfo(pipe, SE_KERNEL_OBJECT, what, Some(&mut owner), None, None, Some(&mut label), Some(&mut sd)).is_err() {
            return false;
        }
        let mut level = "S-1-16-8192".to_string(); // no label means normal rights
        let mut ace = std::ptr::null_mut();
        if !label.is_null() && GetAce(label, 0, &mut ace).is_ok() {
            let sid = &raw mut (*(ace as *mut SYSTEM_MANDATORY_LABEL_ACE)).SidStart;
            level = sid_text(PSID(sid as *mut _)).unwrap_or_default();
        }
        let mine = sid_text(owner).is_some_and(|o| o == user);
        LocalFree(Some(HLOCAL(sd.0)));
        mine && level.rsplit('-').next().and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| n >= 0x2000)
    }
}

/// One more end of the pipe for a client. `first`: only when nobody has a pipe with this name.
/// Without that, a program that made one before Grace would decide who can connect to ours.
fn try_pipe(name: &HSTRING, first: bool) -> windows::core::Result<HANDLE> {
    let sd = only_me().ok_or_else(windows::core::Error::from_thread)?;
    let sa = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
    let h = unsafe {
        CreateNamedPipeW(
            name,
            PIPE_ACCESS_DUPLEX | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { FILE_FLAGS_AND_ATTRIBUTES(0) },
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            255,
            65536,
            65536,
            0,
            Some(&sa),
        )
    };
    let made = if h.is_invalid() { Err(windows::core::Error::from_thread()) } else { Ok(h) };
    unsafe { LocalFree(Some(HLOCAL(sd.0))) };
    made
}

fn new_pipe(name: &HSTRING, first: bool) -> HANDLE {
    let mut told = false;
    loop {
        match try_pipe(name, first) {
            Ok(h) => return h,
            Err(e) if !told => {
                told = true;
                crate::log(&format!("the pipe {name} could not be made, trying again: {e}"));
            }
            Err(_) => {}
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

/// Answer requests on one pipe name, one client at a time, forever.
fn serve(name: &str, tx: Sender<AppEvent>) {
    let name = HSTRING::from(name);
    let mut next = new_pipe(&name, true);
    loop {
        let h = next;
        unsafe {
            let _ = ConnectNamedPipe(h, None);
        }
        // The next one waits already, so a client never finds no pipe while Grace runs.
        next = new_pipe(&name, false);
        unsafe {
            let mut data = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                let mut n = 0u32;
                if ReadFile(h, Some(&mut buf), Some(&mut n), None).is_err() || n == 0 {
                    break;
                }
                data.extend_from_slice(&buf[..n as usize]);
                if data.contains(&b'\n') || data.len() > 8 << 20 {
                    break;
                }
            }
            let line = String::from_utf8_lossy(&data).trim().to_string();
            let answer = match serde_json::from_str::<serde_json::Value>(&line) {
                Ok(json) => {
                    let (rtx, rrx) = channel();
                    if tx.send(AppEvent::Ipc(Request { json, reply: rtx })).is_err() {
                        return;
                    }
                    wake();
                    match rrx.recv_timeout(Duration::from_secs(5)) {
                        Ok(answer) => answer,
                        Err(RecvTimeoutError::Timeout) => r#"{"ok":false,"error":"timeout"}"#.into(),
                        // Grace is closing. No answer: a new one that asks then starts by itself.
                        Err(RecvTimeoutError::Disconnected) => {
                            let _ = CloseHandle(h);
                            continue;
                        }
                    }
                }
                Err(e) => format!(r#"{{"ok":false,"error":"bad json: {}"}}"#, e.to_string().replace('"', "'")),
            };
            let out = format!("{answer}\n");
            let mut written = 0u32;
            let _ = WriteFile(h, Some(out.as_bytes()), Some(&mut written), None);
            let _ = FlushFileBuffers(h);
            let _ = DisconnectNamedPipe(h);
            let _ = CloseHandle(h);
        }
    }
}

/// What came of a request to another Grace.
#[derive(Debug, PartialEq)]
pub enum Sent {
    Answer(String),
    /// No Grace runs.
    Nobody,
    /// It ended before it answered, or its pipe is busy: ask again in a moment.
    NoAnswer,
}

pub fn ask(json: &str) -> Sent {
    ask_at(&pipe_name(), json)
}

/// Does a Grace run (this copy's kind: the real one, or the test copy)?
pub fn running() -> bool {
    ask(r#"{"cmd":"list"}"#) != Sent::Nobody
}

fn ask_at(pipe: &str, json: &str) -> Sent {
    // SECURITY_IDENTIFICATION: who owns the pipe can see who asks, but not act as this user.
    let mut f = match std::fs::OpenOptions::new().read(true).write(true).security_qos_flags(SECURITY_IDENTIFICATION.0).open(pipe) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Sent::Nobody,
        Err(_) => return Sent::NoAnswer,
    };
    if !is_mine(HANDLE(f.as_raw_handle())) {
        crate::log(&format!("{pipe} belongs to somebody else: not used"));
        return Sent::Nobody;
    }
    if f.write_all(format!("{}\n", json.trim()).as_bytes()).is_err() {
        return Sent::NoAnswer;
    }
    let mut out = Vec::new();
    let mut buf = [0u8; 65536];
    while !out.ends_with(b"\n") {
        match f.read(&mut buf) {
            Ok(n) if n > 0 => out.extend_from_slice(&buf[..n]),
            _ => break,
        }
    }
    match String::from_utf8_lossy(&out).trim() {
        "" => Sent::NoAnswer,
        s => Sent::Answer(s.to_string()),
    }
}

/// Send one request to a running Grace. None if it is not running.
pub fn send(json: &str) -> Option<String> {
    match ask(json) {
        Sent::Answer(s) => Some(s),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grace_that_ends_is_no_answer() {
        let name = format!(r"\\.\pipe\grace-test-{}", std::process::id());
        assert_eq!(ask_at(&name, "{}"), Sent::Nobody);
        let h = new_pipe(&HSTRING::from(&name), true).0 as usize;
        let t = std::thread::spawn(move || unsafe {
            // It takes the request and goes away.
            let h = HANDLE(h as *mut _);
            let _ = ConnectNamedPipe(h, None);
            let _ = ReadFile(h, Some(&mut [0u8; 64]), Some(&mut 0), None);
            let _ = CloseHandle(h);
        });
        assert_eq!(ask_at(&name, "{}"), Sent::NoAnswer);
        t.join().unwrap();
        assert_eq!(ask_at(&name, "{}"), Sent::Nobody);
    }

    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, GENERIC_READ, GENERIC_WRITE};
    use windows::Win32::Security::{
        CreateRestrictedToken, DuplicateTokenEx, ImpersonateLoggedOnUser, RevertToSelf, SecurityImpersonation, SetTokenInformation,
        TokenImpersonation, CREATE_RESTRICTED_TOKEN_FLAGS, TOKEN_ALL_ACCESS, TOKEN_MANDATORY_LABEL,
    };
    use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_NONE, OPEN_EXISTING};

    /// Runs `f` with this process's rights, less some: as a program with level `level`
    /// ("S-1-16-4096" is what a web page's process has), or as one that is not this user
    /// (Windows then only counts the groups: Everyone, Users, Administrators...).
    fn with_less<R>(level: Option<&str>, stranger: bool, f: impl FnOnce() -> R) -> R {
        unsafe {
            let (mut own, mut less, mut used) = (HANDLE::default(), HANDLE::default(), HANDLE::default());
            OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &mut own).unwrap();
            let mut buf = [0u64; 32];
            GetTokenInformation(own, TokenUser, Some(buf.as_mut_ptr() as *mut _), 256, &mut 0).unwrap();
            let user = *(buf.as_ptr() as *const SID_AND_ATTRIBUTES);
            CreateRestrictedToken(own, CREATE_RESTRICTED_TOKEN_FLAGS(0), stranger.then_some(&[user][..]), None, None, &mut less).unwrap();
            DuplicateTokenEx(less, TOKEN_ALL_ACCESS, None, SecurityImpersonation, TokenImpersonation, &mut used).unwrap();
            if let Some(level) = level {
                let mut sid = PSID::default();
                windows::Win32::Security::Authorization::ConvertStringSidToSidW(&HSTRING::from(level), &mut sid).unwrap();
                let l = TOKEN_MANDATORY_LABEL { Label: SID_AND_ATTRIBUTES { Sid: sid, Attributes: 0x20 } };
                SetTokenInformation(used, TokenIntegrityLevel, &l as *const _ as *const _, std::mem::size_of_val(&l) as u32 + 12).unwrap();
            }
            ImpersonateLoggedOnUser(used).unwrap();
            let r = f();
            RevertToSelf().unwrap();
            for h in [own, less, used] {
                let _ = CloseHandle(h);
            }
            r
        }
    }

    /// Can the pipe be opened with these rights? It closes again at once.
    fn opens(name: &str, rights: u32) -> Result<(), windows::core::HRESULT> {
        let h = unsafe { CreateFileW(&HSTRING::from(name), rights, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) };
        h.map(|h| unsafe { drop(CloseHandle(h)) }).map_err(|e| e.code())
    }

    #[test]
    fn only_this_user_can_connect() {
        let name = format!(r"\\.\pipe\grace-test-who-{}", std::process::id());
        let mut pipe = new_pipe(&HSTRING::from(&name), true);
        let no = Err(ERROR_ACCESS_DENIED.to_hresult());
        for rights in [GENERIC_READ.0, GENERIC_WRITE.0, GENERIC_READ.0 | GENERIC_WRITE.0] {
            assert_eq!(with_less(None, true, || opens(&name, rights)), no, "another user");
            assert_eq!(with_less(Some("S-1-16-4096"), false, || opens(&name, rights)), no, "low rights");
            assert_eq!(with_less(Some("S-1-16-0"), false, || opens(&name, rights)), no, "no rights");
            // The same test with nothing taken away gets in: the ones above failed for the reason
            // they should.
            assert_eq!(with_less(None, false, || opens(&name, rights)), Ok(()), "me");
            unsafe { drop(CloseHandle(pipe)) };
            pipe = new_pipe(&HSTRING::from(&name), true);
        }
        unsafe { drop(CloseHandle(pipe)) };
    }

    /// A pipe that a program with low rights made is not used, and Grace does not join it.
    #[test]
    fn a_pipe_of_somebody_else_is_not_used() {
        let name = format!(r"\\.\pipe\grace-test-fake-{}", std::process::id());
        let wide = HSTRING::from(&name);
        let text = HSTRING::from("D:(A;;GA;;;WD)S:(ML;;NW;;;LW)");
        let mut sd = PSECURITY_DESCRIPTOR::default();
        let fake = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(&text, SDDL_REVISION_1, &mut sd, None).unwrap();
            let sa = SECURITY_ATTRIBUTES { nLength: 24, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
            CreateNamedPipeW(&wide, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 255, 64, 64, 0, Some(&sa))
        };
        assert!(!fake.is_invalid());
        assert!(try_pipe(&wide, true).is_err());
        assert_eq!(ask_at(&name, "{}"), Sent::Nobody);
        unsafe { drop(CloseHandle(fake)) };
        // Gone: now the name is free, and ours is one that Grace talks to.
        let mine = try_pipe(&wide, true).unwrap();
        assert!(try_pipe(&wide, true).is_err());
        let f = std::fs::OpenOptions::new().read(true).write(true).open(&name).unwrap();
        assert!(is_mine(HANDLE(f.as_raw_handle())));
        unsafe { drop(CloseHandle(mine)) };
    }
}
