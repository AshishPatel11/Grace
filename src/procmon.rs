//! Background thread: once a second, read RAM per tab and Claude's status.
//!
//! Cost: one Windows call that lists all processes (~1-2 ms), plus reading a
//! few tiny JSON files Claude Code already writes. No processes are started.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Deserialize;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

use crate::pane::{wake, AppEvent};

#[derive(Clone, Debug, Default)]
pub struct ClaudeInfo {
    pub pid: u32,
    /// The Claude folder (account) it runs with.
    pub dir: PathBuf,
    pub session_id: String,
    pub name: String,
    /// "busy", "idle", "asking" or "shell".
    pub status: String,
    pub waiting_for: String,
    pub cwd: String,
}

#[derive(Clone, Debug, Default)]
pub struct PaneStats {
    /// The program these numbers are about (the one the pane started). Numbers of the program
    /// that ran there before can still arrive after a restart.
    pub root: u32,
    /// Private memory of the whole process tree, in bytes.
    pub mem: u64,
    /// Biggest processes in the tree: (name, bytes).
    pub top: Vec<(String, u64)>,
    pub claude: Option<ClaudeInfo>,
    /// TCP ports the tab's programs listen on (a dev server), sorted.
    pub ports: Vec<u16>,
}

#[derive(Clone, Debug, Default)]
pub struct SysMem {
    pub total: u64,
    pub avail: u64,
    pub commit_limit: u64,
    pub commit_used: u64,
    pub self_mem: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub panes: Vec<(u64, PaneStats)>,
    pub sys: SysMem,
    /// Bytes a second, down and up (only while limits.rs shows them).
    pub net: Option<(u64, u64)>,
}

struct Proc {
    ppid: u32,
    name: String,
    private: u64,
    created: i64,
}

#[link(name = "ntdll")]
extern "system" {
    fn NtQuerySystemInformation(class: u32, buf: *mut core::ffi::c_void, len: u32, ret: *mut u32) -> i32;
}

fn processes(buf: &mut Vec<u8>) -> HashMap<u32, Proc> {
    let mut out = HashMap::new();
    unsafe {
        loop {
            let mut ret = 0u32;
            let st = NtQuerySystemInformation(5, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut ret);
            if st == 0xC0000004u32 as i32 {
                let n = (ret as usize + 65536).max(buf.len() * 2);
                buf.resize(n, 0);
                continue;
            }
            if st != 0 {
                return out;
            }
            break;
        }
        let mut off = 0usize;
        loop {
            let p = buf.as_ptr().add(off);
            let next = *(p as *const u32) as usize;
            let created = *(p.add(0x20) as *const i64);
            let name_len = *(p.add(0x38) as *const u16) as usize / 2;
            let name_ptr = *(p.add(0x40) as *const *const u16);
            let name = if name_ptr.is_null() {
                String::new()
            } else {
                String::from_utf16_lossy(std::slice::from_raw_parts(name_ptr, name_len))
            };
            let pid = *(p.add(0x50) as *const usize) as u32;
            let ppid = *(p.add(0x58) as *const usize) as u32;
            // PagefileUsage = private bytes, the "Commit size" column in Task Manager.
            let private = *(p.add(0xB8) as *const usize) as u64;
            out.insert(pid, Proc { ppid, name, private, created });
            if next == 0 {
                break;
            }
            off += next;
        }
    }
    out
}

/// The TCP ports each process listens on (IPv4 and IPv6): process id -> ports.
/// One Windows call per kind; no process is started.
fn listening(buf: &mut Vec<u32>) -> HashMap<u32, Vec<u16>> {
    use windows::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
    };
    let mut out: HashMap<u32, Vec<u16>> = HashMap::new();
    // The port is in network byte order in the low 16 bits.
    let port = |v: u32| (((v & 0xFF) << 8) | ((v >> 8) & 0xFF)) as u16;
    for af in [2u32, 23u32] {
        // AF_INET, AF_INET6
        loop {
            let mut size = (buf.len() * 4) as u32;
            let r = unsafe { GetExtendedTcpTable(Some(buf.as_mut_ptr() as *mut _), &mut size, false, af, TCP_TABLE_OWNER_PID_LISTENER, 0) };
            if r == 122 {
                // ERROR_INSUFFICIENT_BUFFER
                buf.resize(size as usize / 4 + 1024, 0);
                continue;
            }
            if r != 0 {
                break;
            }
            // The table: a count, then the rows (u32 fields only, so a u32 buffer lines up).
            let n = buf[0] as usize;
            let base = unsafe { buf.as_ptr().add(1) } as *const u8;
            for i in 0..n {
                let (pid, p) = unsafe {
                    if af == 2 {
                        let row = &*(base as *const MIB_TCPROW_OWNER_PID).add(i);
                        (row.dwOwningPid, port(row.dwLocalPort))
                    } else {
                        let row = &*(base as *const MIB_TCP6ROW_OWNER_PID).add(i);
                        (row.dwOwningPid, port(row.dwLocalPort))
                    }
                };
                out.entry(pid).or_default().push(p);
            }
            break;
        }
    }
    out
}

/// Bytes that came in and went out since Windows started, on the real network cards (a VPN's
/// or a virtual PC's traffic also goes through one of those, so it is not counted twice).
fn net_bytes() -> Option<(u64, u64)> {
    use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    unsafe {
        if GetIfTable2(&mut table).0 != 0 || table.is_null() {
            return None;
        }
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        // Bit 0: a real card. Bit 1: a filter on top of one, with the same bytes again.
        let sum = rows.iter().filter(|r| r.InterfaceAndOperStatusFlags._bitfield & 3 == 1).fold((0, 0), |s, r| (s.0 + r.InOctets, s.1 + r.OutOctets));
        FreeMibTable(table as *const _);
        Some(sum)
    }
}

/// The network speed, measured over a few seconds while somebody looks at it.
#[derive(Default)]
struct NetSpeed {
    last: Option<(std::time::Instant, (u64, u64))>,
    speed: Option<(u64, u64)>,
}

impl NetSpeed {
    fn tick(&mut self) -> Option<(u64, u64)> {
        if !crate::limits::NET_ON.load(std::sync::atomic::Ordering::Relaxed) {
            *self = Self::default();
            return None;
        }
        // The first number comes after a second, then one every 3 seconds.
        if self.speed.is_some() && self.last.is_some_and(|l| l.0.elapsed() < Duration::from_millis(2900)) {
            return self.speed;
        }
        let new = net_bytes()?;
        if let Some((t, old)) = self.last {
            let secs = t.elapsed().as_secs_f64().max(0.1);
            let rate = |a: u64, b: u64| (b.saturating_sub(a) as f64 / secs) as u64;
            self.speed = Some((rate(old.0, new.0), rate(old.1, new.1)));
        }
        self.last = Some((std::time::Instant::now(), new));
        self.speed
    }
}

fn sys_mem(self_mem: u64) -> SysMem {
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe {
        let _ = GlobalMemoryStatusEx(&mut m);
    }
    SysMem {
        total: m.ullTotalPhys,
        avail: m.ullAvailPhys,
        commit_limit: m.ullTotalPageFile,
        commit_used: m.ullTotalPageFile.saturating_sub(m.ullAvailPageFile),
        self_mem,
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct SessionFile {
    session_id: String,
    name: Option<String>,
    status: Option<String>,
    waiting_for: Option<String>,
    cwd: Option<String>,
}

pub fn claude_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("CLAUDE_CONFIG_DIR") {
        return d.into();
    }
    PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(".claude")
}

pub fn read_session(dir: &std::path::Path, pid: u32) -> Option<ClaudeInfo> {
    let path = dir.join("sessions").join(format!("{pid}.json"));
    let text = std::fs::read_to_string(path).ok()?;
    let f: SessionFile = serde_json::from_str(&text).ok()?;
    let waiting = f.waiting_for.unwrap_or_default();
    let status = if !waiting.is_empty() { "asking".to_string() } else { f.status.unwrap_or_else(|| "idle".into()) };
    Some(ClaudeInfo {
        pid,
        dir: dir.to_path_buf(),
        session_id: f.session_id,
        name: f.name.unwrap_or_default(),
        status,
        waiting_for: waiting,
        cwd: f.cwd.unwrap_or_default(),
    })
}

/// The newest status of a Claude seen before. Its file can be half written when we read it:
/// then the old status counts for one more second.
fn follow(c: ClaudeInfo) -> Option<ClaudeInfo> {
    read_session(&c.dir, c.pid).or_else(|| Some(c).filter(|c| c.dir.join("sessions").join(format!("{}.json", c.pid)).exists() && alive(c.pid)))
}

/// (pane id, process id of the program the pane started, the Claude folder it uses).
pub type Target = (u64, u32, PathBuf);

pub fn start(targets: Arc<Mutex<Vec<Target>>>, tx: Sender<AppEvent>) {
    std::thread::Builder::new()
        .name("procmon".into())
        .spawn(move || {
            let mut buf = vec![0u8; 1 << 20];
            let mut tcp_buf = vec![0u32; 4096];
            let me = std::process::id();
            // The full process list is the costly part, so it runs every 4th second.
            // Claude's status files are tiny, so they are read every second (fast alerts).
            let mut last: Snapshot = Snapshot::default();
            let mut last_list: Vec<Target> = Vec::new();
            let mut tick: u64 = 0;
            let mut net = NetSpeed::default();
            loop {
                let list = targets.lock().unwrap().clone();
                let full = tick % 4 == 0 || list != last_list;
                tick += 1;
                last.net = net.tick();
                if !full {
                    for (_, st) in last.panes.iter_mut() {
                        if let Some(c) = st.claude.take() {
                            st.claude = follow(c);
                        }
                    }
                    if tx.send(AppEvent::Stats(last.clone())).is_err() {
                        return;
                    }
                    wake();
                    std::thread::sleep(Duration::from_millis(1000));
                    continue;
                }
                last_list = list.clone();
                let procs = processes(&mut buf);
                let ports = listening(&mut tcp_buf);
                let mut kids: HashMap<u32, Vec<u32>> = HashMap::new();
                for (pid, p) in &procs {
                    kids.entry(p.ppid).or_default().push(*pid);
                }
                let mut snap = Snapshot { net: last.net, ..Default::default() };
                for (pane, root, dir) in list {
                    let mut st = PaneStats { root, ..Default::default() };
                    let Some(rp) = procs.get(&root) else {
                        snap.panes.push((pane, st));
                        continue;
                    };
                    let mut stack = vec![(root, rp.created)];
                    let mut claudes: Vec<(u32, i64)> = Vec::new();
                    let mut by_name: HashMap<String, u64> = HashMap::new();
                    while let Some((pid, parent_created)) = stack.pop() {
                        let Some(p) = procs.get(&pid) else { continue };
                        // A process id can be reused. A real child is never older than its parent.
                        if pid != root && p.created < parent_created {
                            continue;
                        }
                        st.mem += p.private;
                        // Claude's own ports are not dev servers.
                        if !p.name.eq_ignore_ascii_case("claude.exe") {
                            if let Some(ps) = ports.get(&pid) {
                                st.ports.extend(ps);
                            }
                        }
                        *by_name.entry(p.name.clone()).or_default() += p.private;
                        if p.name.eq_ignore_ascii_case("claude.exe") {
                            claudes.push((pid, p.created));
                        }
                        if let Some(ch) = kids.get(&pid) {
                            for c in ch {
                                stack.push((*c, p.created));
                            }
                        }
                    }
                    let mut top: Vec<(String, u64)> = by_name.into_iter().collect();
                    top.sort_by(|a, b| b.1.cmp(&a.1));
                    top.truncate(4);
                    st.top = top;
                    st.ports.sort_unstable();
                    st.ports.dedup();
                    // The Claude seen here before, as long as it runs: a `claude -p` started by
                    // a script in the tab is not your chat. Else the newest one.
                    let before = last.panes.iter().find(|(id, s)| *id == pane && s.root == root).and_then(|(_, s)| s.claude.clone());
                    claudes.sort_by(|a, b| b.1.cmp(&a.1));
                    st.claude = before
                        .filter(|c| claudes.iter().any(|(pid, _)| *pid == c.pid))
                        .and_then(follow)
                        .or_else(|| claudes.iter().find_map(|(pid, _)| read_session(&dir, *pid)));
                    snap.panes.push((pane, st));
                }
                let self_mem = procs.get(&me).map(|p| p.private).unwrap_or(0);
                snap.sys = sys_mem(self_mem);
                last = snap.clone();
                if tx.send(AppEvent::Stats(snap)).is_err() {
                    return;
                }
                wake();
                std::thread::sleep(Duration::from_millis(1000));
            }
        })
        .ok();
}

/// The chat's title: your own rename if you made one, else Claude's AI title.
/// Reads only the last 512 KB of the chat file, so it is fast even for huge chats.
pub fn chat_title(session: &str) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let path = crate::images::transcript_path(session)?;
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(512 * 1024))).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    let mut ai = None;
    for line in text.lines().rev() {
        if !line.contains("-title\"") {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        match v.get("type").and_then(|t| t.as_str()) {
            Some("custom-title") => {
                if let Some(t) = v.get("customTitle").and_then(|t| t.as_str()) {
                    return Some(t.to_string());
                }
            }
            Some("ai-title") if ai.is_none() => {
                ai = v.get("aiTitle").or_else(|| v.get("title")).and_then(|t| t.as_str()).map(String::from);
            }
            _ => {}
        }
    }
    ai
}

/// Claude chats running in other windows (Warp, Windows Terminal...). Reads only Claude's
/// tiny status files; `chat_title` has the name.
pub fn other_chats(ours: &[u32]) -> Vec<ClaudeInfo> {
    let mut out = Vec::new();
    let sessions = crate::accounts::dirs().into_iter().filter_map(|dir| Some((std::fs::read_dir(dir.join("sessions")).ok()?, dir)));
    for (e, dir) in sessions.flat_map(|(entries, dir)| entries.flatten().map(move |e| (e, dir.clone()))) {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(pid) = name.strip_suffix(".json").and_then(|p| p.parse::<u32>().ok()) else { continue };
        if ours.contains(&pid) || !wrote(pid, &e.path()) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(e.path()) else { continue };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        if v.get("kind").and_then(|k| k.as_str()).is_some_and(|k| k != "interactive") {
            continue;
        }
        out.extend(read_session(&dir, pid));
    }
    out
}

/// Does the process that wrote this status file still run? A Claude that was stopped leaves
/// its file behind, and Windows gives the ids of ended processes to new ones: a process
/// that started after the file was written is another one.
fn wrote(pid: u32, file: &std::path::Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    const SECOND: u64 = 10_000_000;
    if !alive(pid) {
        return false;
    }
    let Ok(written) = std::fs::metadata(file).map(|m| m.last_write_time()) else { return false };
    let mut t = [FILETIME::default(); 4];
    let [made, a, b, c] = &mut t;
    let known = unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let ok = GetProcessTimes(h, made, a, b, c).is_ok();
        let _ = CloseHandle(h);
        ok
    };
    !known || ((t[0].dwHighDateTime as u64) << 32 | t[0].dwLowDateTime as u64) <= written + SECOND
}

pub fn alive(pid: u32) -> bool {
    use windows::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32;
        let _ = CloseHandle(h);
        ok
    }
}

/// True when Claude saved this chat to disk (an empty new chat has no file and cannot be resumed).
pub fn transcript_exists(session: &str) -> bool {
    crate::images::transcript_path(session).is_some()
}

pub fn fmt_bytes(b: u64) -> String {
    let mb = b as f64 / 1_048_576.0;
    if mb >= 1000.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{:.0} MB", mb)
    }
}
