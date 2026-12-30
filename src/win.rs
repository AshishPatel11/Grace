//! Small Win32 helpers: clipboard, tray popups, taskbar flash, icons, dialogs.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use windows::core::{w, HSTRING, PCSTR, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, RECT};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Gdi::{CreateBitmap, GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONULL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::Shell::{
    DragQueryFileW, ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_RESPECT_QUIET_TIME,
    NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, HDROP, NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, FlashWindowEx, FLASHWINFO, FLASHW_TIMERNOFG, FLASHW_TRAY, HICON, ICONINFO,
    SW_SHOWNORMAL,
};

pub const CF_UNICODETEXT: u32 = 13;
pub const CF_BITMAP: u32 = 2;
pub const CF_DIB: u32 = 8;
pub const CF_DIBV5: u32 = 17;
pub const CF_HDROP: u32 = 15;
pub const WM_APP_TRAY: u32 = 0x8000 + 2;

/// Windows' "animation effects" (Settings > Accessibility > Visual effects) are on.
pub fn animations() -> bool {
    if crate::dev() && std::env::var_os("GRACE_STILL").is_some() {
        return false; // for the window tests
    }
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
    let mut on = windows::core::BOOL(1);
    let _ = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    on.as_bool()
}

/// UTF-16 with a trailing NUL, for Win32 calls.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// UTF-16 without NUL, for DirectWrite.
pub fn wstr(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

pub fn clipboard_text(hwnd: HWND) -> Option<String> {
    unsafe {
        IsClipboardFormatAvailable(CF_UNICODETEXT).ok()?;
        OpenClipboard(Some(hwnd)).ok()?;
        let out = (|| {
            let h = GetClipboardData(CF_UNICODETEXT).ok()?;
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() {
                return None;
            }
            let mut len = 0;
            while *p.add(len) != 0 {
                len += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
            let _ = GlobalUnlock(g);
            Some(s)
        })();
        let _ = CloseClipboard();
        out
    }
}

/// Files copied in Explorer (their full paths). Empty: there are none on the clipboard.
pub fn clipboard_files(hwnd: HWND) -> Vec<String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP).is_err() || OpenClipboard(Some(hwnd)).is_err() {
            return Vec::new();
        }
        let files = GetClipboardData(CF_HDROP).map(|h| file_list(HDROP(h.0))).unwrap_or_default();
        let _ = CloseClipboard();
        files
    }
}

/// The paths in Windows' list of files: dropped on a window, or copied.
pub fn file_list(list: HDROP) -> Vec<String> {
    unsafe {
        (0..DragQueryFileW(list, 0xFFFF_FFFF, None))
            .map(|i| {
                let mut buf = vec![0u16; DragQueryFileW(list, i, None) as usize + 1];
                let len = DragQueryFileW(list, i, Some(&mut buf)) as usize;
                String::from_utf16_lossy(&buf[..len])
            })
            .filter(|f| !f.is_empty())
            .collect()
    }
}

pub fn clipboard_has_image() -> bool {
    unsafe {
        IsClipboardFormatAvailable(CF_DIB).is_ok()
            || IsClipboardFormatAvailable(CF_DIBV5).is_ok()
            || IsClipboardFormatAvailable(CF_BITMAP).is_ok()
    }
}

/// Moves a file or folder to the recycle bin, without a question. False: it is still there.
pub fn to_recycle_bin(p: &std::path::Path) -> bool {
    use windows::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW};
    // A list of names: it ends with two zeros. Windows wants "\\" here.
    let from: Vec<u16> = p.to_string_lossy().trim_end_matches(['/', '\\']).replace('/', "\\").encode_utf16().chain([0, 0]).collect();
    let mut op = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: PCWSTR(from.as_ptr()), fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT).0 as u16, ..Default::default() };
    unsafe { SHFileOperationW(&mut op) == 0 && !p.exists() }
}

/// Goes up each time something new is on the clipboard.
pub fn clipboard_number() -> u32 {
    unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}

pub fn set_clipboard_text(hwnd: HWND, text: &str) {
    let data = wide(text);
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2) {
            let p = GlobalLock(g) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
                let _ = GlobalUnlock(g);
                let _ = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(g.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

/// Open a link, file or folder with its usual app.
///
/// Runs on its own short thread: Windows can take a second to start the browser, and
/// while it waits it can run its own message loop. On the window's thread that blocked
/// the screen and could swallow Grace's "new output" message (see `drain_or_retry`).
pub fn shell_open(target: &str) {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
    // The test copy starts no other programs: the app for a .rs or .json file can be VS Code.
    if crate::dev() {
        return;
    }
    let target = target.to_string();
    let _ = std::thread::Builder::new().name("shell-open".into()).spawn(move || unsafe {
        // Microsoft's advice for ShellExecute: COM set up on the calling thread.
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
        ShellExecuteW(None, w!("open"), &HSTRING::from(target), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
        if com {
            CoUninitialize();
        }
    });
}

pub fn flash(hwnd: HWND) {
    let info = FLASHWINFO {
        cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
        hwnd,
        dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG,
        uCount: 0,
        dwTimeout: 0,
    };
    unsafe {
        let _ = FlashWindowEx(&info);
    }
}

/// Windows' "choose a folder" dialog. Returns the folder, or None if cancelled.
pub fn pick_folder(hwnd: HWND, start: Option<&str>) -> Option<String> {
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{
        FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
        SIGDN_FILESYSPATH,
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dlg.GetOptions().ok()?;
        dlg.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST).ok()?;
        let _ = dlg.SetTitle(w!("Open Claude in this folder"));
        let _ = dlg.SetOkButtonLabel(w!("Open Claude here"));
        if let Some(s) = start {
            if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(s), None) {
                let _ = dlg.SetFolder(&item);
            }
        }
        // Cancel comes back as an error.
        dlg.Show(Some(hwnd)).ok()?;
        let item = dlg.GetResult().ok()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

fn copy_into(dst: &mut [u16], s: &str) {
    let src: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
    dst[..src.len()].copy_from_slice(&src);
    dst[src.len()] = 0;
}

pub fn tray_add(hwnd: HWND, icon: HICON) {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_APP_TRAY,
        hIcon: icon,
        ..Default::default()
    };
    copy_into(&mut nid.szTip, "Grace");
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
        nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);
    }
}

pub fn tray_popup(hwnd: HWND, title: &str, body: &str, warn: bool) {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_INFO,
        dwInfoFlags: (if warn { NIIF_WARNING } else { NIIF_INFO }) | NIIF_RESPECT_QUIET_TIME,
        ..Default::default()
    };
    copy_into(&mut nid.szInfoTitle, title);
    copy_into(&mut nid.szInfo, body);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

pub fn tray_remove(hwnd: HWND) {
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    };
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

/// True if a window at this spot can be seen and grabbed: it touches a connected
/// screen, and enough of its title bar is on that screen to drag it. A saved spot
/// on a second monitor that is now unplugged fails this, so the window does not
/// open somewhere nobody can see it.
pub fn on_screen(x: i32, y: i32, w: i32, h: i32) -> bool {
    let r = RECT { left: x, top: y, right: x + w, bottom: y + h };
    unsafe {
        let mon = MonitorFromRect(&r, MONITOR_DEFAULTTONULL);
        if mon.is_invalid() {
            return false;
        }
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return false;
        }
        let work = mi.rcWork;
        let title_w = r.right.min(work.right) - r.left.max(work.left);
        title_w >= 100 && r.top >= work.top - 8 && r.top <= work.bottom - 40
    }
}

/// Dark title bar whose colour matches the tab strip.
pub fn style_title_bar(hwnd: HWND, caption_bgr: u32, text_bgr: u32) {
    unsafe {
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(20), &dark as *const _ as _, 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(35), &caption_bgr as *const _ as _, 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(36), &text_bgr as *const _ as _, 4);
        // DWMWA_BORDER_COLOR: Windows 11's 1 px window edge, in the tab strip's edge colour.
        let border = crate::theme::TAB_EDGE.bgr();
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(34), &border as *const _ as _, 4);
    }
}

/// Make right-click menus dark. Uses uxtheme's unnamed exports 135/136, the same
/// trick Explorer and Notepad use. If they are missing, menus just stay light.
pub fn dark_menus() {
    unsafe {
        let Ok(lib) = LoadLibraryW(w!("uxtheme.dll")) else { return };
        if let Some(f) = GetProcAddress(lib, PCSTR(135 as *const u8)) {
            let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set_mode(2);
        }
        if let Some(f) = GetProcAddress(lib, PCSTR(136 as *const u8)) {
            let flush: unsafe extern "system" fn() = std::mem::transmute(f);
            flush();
        }
    }
}

/// The app icon at `size` pixels: the one inside the exe (assets/logo/grace.ico, put there
/// by build.rs), so it is sharp at every size. Falls back to drawing it in code.
pub fn app_icon(size: i32) -> HICON {
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{LoadImageW, IMAGE_ICON, LR_DEFAULTCOLOR};
    unsafe {
        let module = GetModuleHandleW(None).unwrap_or_default();
        // Resource id 1 (see assets/grace.rc). MAKEINTRESOURCE(1) is the number as a pointer.
        if let Ok(h) = LoadImageW(Some(module.into()), PCWSTR(1 as *const u16), IMAGE_ICON, size, size, LR_DEFAULTCOLOR) {
            if !h.is_invalid() {
                return HICON(h.0);
            }
        }
    }
    make_icon(size)
}

/// The logo as a PNG: the biggest picture of the icon inside grace.exe.
pub fn logo_png() -> Option<Vec<u8>> {
    use windows::Win32::System::LibraryLoader::{FindResourceW, GetModuleHandleW, LoadResource, LockResource, SizeofResource};
    unsafe {
        let module = GetModuleHandleW(None).ok()?;
        // Its pictures have the numbers 1, 2, … and the type 3 (RT_ICON).
        let all = (1..=32usize).map(|n| FindResourceW(Some(module), PCWSTR(n as *const u16), PCWSTR(3 as *const u16)));
        let (size, at) = all.filter(|r| !r.is_invalid()).map(|r| (SizeofResource(Some(module), r), r)).max_by_key(|r| r.0)?;
        let data = LockResource(LoadResource(Some(module), at).ok()?) as *const u8;
        let png = (!data.is_null()).then(|| std::slice::from_raw_parts(data, size as usize).to_vec())?;
        png.starts_with(b"\x89PNG").then_some(png)
    }
}

/// The app icon, drawn in code: a graphite rounded square with a white ">" and a copper "_".
/// (The prompt of the logo without its ring; used only if the exe has no icon inside.)
pub fn make_icon(size: i32) -> HICON {
    let n = size as usize;
    let s = size as f32;
    let mut px = vec![0u32; n * n];
    let seg = |x: f32, y: f32, ax: f32, ay: f32, bx: f32, by: f32| -> f32 {
        let (dx, dy) = (bx - ax, by - ay);
        let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        ((x - ax - t * dx).powi(2) + (y - ay - t * dy).powi(2)).sqrt()
    };
    for yi in 0..n {
        for xi in 0..n {
            let (x, y) = (xi as f32 + 0.5, yi as f32 + 0.5);
            let r = s * 0.22;
            let cx = x.clamp(r, s - r);
            let cy = y.clamp(r, s - r);
            let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r;
            let a_bg = (0.5 - d).clamp(0.0, 1.0);
            if a_bg <= 0.0 {
                continue;
            }
            let w = s * 0.085;
            let d1 = seg(x, y, s * 0.27, s * 0.30, s * 0.47, s * 0.50).min(seg(x, y, s * 0.47, s * 0.50, s * 0.27, s * 0.70));
            let d2 = seg(x, y, s * 0.53, s * 0.70, s * 0.76, s * 0.70);
            let a_fg = (w - d1.min(d2) + 0.5).clamp(0.0, 1.0);
            // Graphite, a white prompt, a copper cursor.
            let fg = if d1 < d2 { (238.0, 241.0, 245.0) } else { (237.0, 187.0, 144.0) };
            let on = |back: f32, front: f32| back + (front - back) * a_fg;
            let (r, g, b) = (on(28.0, fg.0), on(33.0, fg.1), on(42.0, fg.2));
            let a = a_bg * 255.0;
            // Premultiplied BGRA.
            let pm = |c: f32| (c * a_bg) as u32;
            px[yi * n + xi] = ((a as u32) << 24) | (pm(r) << 16) | (pm(g) << 8) | pm(b);
        }
    }
    unsafe {
        let color = CreateBitmap(size, size, 1, 32, Some(px.as_ptr() as *const _));
        let mask_bits = vec![0u8; n * n / 8 + 4];
        let mask = CreateBitmap(size, size, 1, 1, Some(mask_bits.as_ptr() as *const _));
        let info = ICONINFO { fIcon: true.into(), xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        CreateIconIndirect(&info).unwrap_or_default()
    }
}

/// The name of the app Windows opens `assoc` with: an extension (".pdf" -> "Microsoft Edge")
/// or a link type ("http" -> the browser). None when no app is set for it.
pub fn default_app(assoc: &str) -> Option<String> {
    use windows::core::PWSTR;
    use windows::Win32::UI::Shell::{AssocQueryStringW, ASSOCF_INIT_IGNOREUNKNOWN, ASSOCF_NOTRUNCATE, ASSOCSTR_FRIENDLYAPPNAME};
    let mut buf = [0u16; 260];
    let mut n = buf.len() as u32;
    let ok = unsafe {
        AssocQueryStringW(
            ASSOCF_INIT_IGNOREUNKNOWN | ASSOCF_NOTRUNCATE,
            ASSOCSTR_FRIENDLYAPPNAME,
            &HSTRING::from(assoc),
            PCWSTR::null(),
            Some(PWSTR(buf.as_mut_ptr())),
            &mut n,
        )
    }
    .is_ok();
    let name = String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1).min(buf.len())]);
    (ok && !name.trim().is_empty()).then(|| name.trim().to_string())
}

/// Does Windows itself count this kind of file (".exe") as one to be careful with?
pub fn is_dangerous(ext: &str) -> bool {
    unsafe { windows::Win32::UI::Shell::AssocIsDangerous(&HSTRING::from(ext)).as_bool() }
}

/// Open File Explorer at the folder of `path`, with `path` selected.
pub fn show_in_explorer(path: &str) {
    use std::os::windows::process::CommandExt;
    // No file has a quote in its name. In a path from a link it could end the path early, and
    // Explorer would start what comes after it.
    if path.contains('"') {
        return;
    }
    // Explorer wants the quotes around the path only, after "/select,".
    let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", path.trim_end_matches('\\'))).spawn();
}

/// Open a file in the editor at a line. `editor` = "code" uses VS Code's `-g`.
pub fn open_in_editor(editor: &str, path: &str, line: Option<u32>, col: Option<u32>) {
    let editor = editor.trim();
    if editor.is_empty() || Path::new(path).is_dir() {
        shell_open(path);
        return;
    }
    // The test copy only starts a stand-in that is given by its whole path.
    if crate::dev() && !Path::new(editor.trim_start_matches('"')).is_absolute() {
        return;
    }
    let found = find_editor(editor, &std::env::var_os("PATH").unwrap_or_default());
    let started = found.is_some_and(|(exe, args)| editor_command(&exe, &args, path, line, col).spawn().is_ok());
    if !started {
        // Not `shell_open`: that would run a .bat or .js file instead of showing it.
        let _ = std::process::Command::new("notepad.exe").arg(path).spawn();
    }
}

/// The program of an `editor` setting, and what else is in it ("code -n"). Like the command
/// line it looks in the folders of PATH, then where programs tell Windows they are.
fn find_editor(editor: &str, path: &OsStr) -> Option<(PathBuf, Vec<String>)> {
    let file = |base: PathBuf| {
        let runs = |p: &PathBuf| p.extension().is_some_and(|e| ["exe", "com", "cmd", "bat"].iter().any(|x| e.eq_ignore_ascii_case(x))) && p.is_file();
        ["", ".exe", ".com", ".cmd", ".bat"].iter().map(|end| PathBuf::from(format!("{}{end}", base.display()))).find(runs)
    };
    let find = |name: &str| {
        if name.contains(['\\', '/']) {
            return file(name.into());
        }
        std::env::split_paths(path).filter(|d| d.is_absolute()).find_map(|d| file(d.join(name))).or_else(|| app_path(name))
    };
    let split = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
    let (exe, args) = if let Some((name, rest)) = editor.strip_prefix('"').and_then(|e| e.split_once('"')) {
        (find(name)?, split(rest))
    } else {
        // A path with spaces and no quotes: the longest part that is a program.
        let ends = std::iter::once(editor.len()).chain(editor.rmatch_indices(' ').map(|m| m.0));
        ends.filter_map(|e| Some((find(editor[..e].trim())?, split(&editor[e..])))).next()?
    };
    Some((behind_cmd(&exe).unwrap_or(exe), args))
}

/// A program by its name or path, as the command line finds it. The test copy only starts one that
/// is given by its whole path: a stand-in.
pub fn find_program(name: &str) -> Option<PathBuf> {
    if crate::dev() && !Path::new(name).is_absolute() {
        return None;
    }
    find_editor(&format!("\"{name}\""), &std::env::var_os("PATH").unwrap_or_default()).map(|f| f.0)
}

/// VS Code and its relatives put a small "code.cmd" in PATH that starts Code.exe: this is
/// that Code.exe.
fn behind_cmd(cmd: &Path) -> Option<PathBuf> {
    if cmd.extension()?.eq_ignore_ascii_case("exe") {
        return None;
    }
    let text = std::fs::read_to_string(cmd).ok()?;
    if !text.contains("ELECTRON_RUN_AS_NODE") {
        return None;
    }
    let exe = text.split("%~dp0").nth(1)?.split('"').next().filter(|e| e.to_ascii_lowercase().ends_with(".exe"))?;
    std::path::absolute(cmd.parent()?.join(exe.trim_start_matches(['\\', '/']))).ok().filter(|p| p.is_file())
}

/// Where a program told Windows it is ("App Paths" in the registry).
fn app_path(name: &str) -> Option<PathBuf> {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let key = HSTRING::from(format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{}.exe", name.strip_suffix(".exe").unwrap_or(name)));
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| {
        let mut buf = [0u16; 1024];
        let mut size = std::mem::size_of_val(&buf) as u32;
        let r = unsafe { RegGetValueW(root, &key, None, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size)) };
        let len = buf.iter().position(|c| *c == 0)?;
        let p = PathBuf::from(String::from_utf16_lossy(&buf[..len]).trim_matches('"'));
        (r.is_ok() && p.is_file()).then_some(p)
    })
}

/// The editor is started itself, not with a `cmd /C` line: there "&", "^" and "%" in a file
/// name are commands. (An editor that is a .cmd file still needs cmd; then Rust makes every
/// letter safe, or refuses to start it.)
fn editor_command(exe: &Path, args: &[String], path: &str, line: Option<u32>, col: Option<u32>) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut target = path.to_string();
    if let Some(l) = line {
        target.push_str(&format!(":{l}"));
        if let Some(c) = col {
            target.push_str(&format!(":{c}"));
        }
    }
    let mut c = std::process::Command::new(exe);
    c.args(args).arg("-g").arg(target);
    // Set when Grace was started from VS Code's terminal: Code.exe would run as Node.
    c.env_remove("ELECTRON_RUN_AS_NODE").creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All legal in a file name, and all special for cmd.
    const NAMES: &[&str] = &["a&hostname&.md", "100%PATH%.txt", "x^y^.rs", "tom & jerry (1).md", "!PATH!;a,b=c.txt", "it's `$(x)`.md", "%~1%%.txt", "-g.txt"];

    /// A folder like VS Code's: bin\code (for bash), bin\code.cmd, Code.exe.
    fn fake(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("grace editor {name} {}", std::process::id()));
        std::fs::create_dir_all(d.join("bin")).unwrap();
        for f in ["Code.exe", "bin/code", "other.exe"] {
            std::fs::write(d.join(f), "").unwrap();
        }
        std::fs::write(d.join("bin/code.cmd"), "@echo off\r\nset ELECTRON_RUN_AS_NODE=1\r\n\"%~dp0..\\Code.exe\" \"%~dp0..\\5333c1\\cli.js\" %*\r\n").unwrap();
        // Another kind of .cmd: writes down what it was given.
        std::fs::write(d.join("bin/ed.cmd"), "@>\"%~dp0got.txt\" echo(%*\r\n").unwrap();
        d
    }

    #[test]
    fn finds_the_editor() {
        let d = fake("find");
        let path = d.join("bin").into_os_string();
        let find = |e: &str| find_editor(e, &path);
        let code = d.join("Code.exe");
        assert_eq!(find("code"), Some((code.clone(), vec![])));
        assert_eq!(find("code.cmd"), Some((code.clone(), vec![])));
        assert_eq!(find("code -n --wait"), Some((code.clone(), vec!["-n".into(), "--wait".into()])));
        // Not one that starts Code.exe, so it is used itself.
        assert_eq!(find("ed"), Some((d.join("bin/ed.cmd"), vec![])));
        // A whole path with spaces, with and without quotes and words after it.
        let other = d.join("other.exe");
        let o = other.to_string_lossy();
        assert_eq!(find(&o), Some((other.clone(), vec![])));
        assert_eq!(find(o.trim_end_matches(".exe")), Some((other.clone(), vec![])));
        assert_eq!(find(&format!("{o} -x")), Some((other.clone(), vec!["-x".into()])));
        assert_eq!(find(&format!("\"{o}\" -x")), Some((other.clone(), vec!["-x".into()])));
        for none in ["no-such-editor-1", "\"", "\"\"", " ", "C:\\no such\\ed.exe -x"] {
            assert_eq!(find(none), None, "{none:?}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_command_has_the_file_name_as_it_is() {
        for n in NAMES {
            let path = format!("C:\\w\\{n}");
            let c = editor_command(Path::new("C:\\x\\Code.exe"), &["-n".into()], &path, Some(12), Some(3));
            assert_eq!(c.get_program(), "C:\\x\\Code.exe");
            assert_eq!(c.get_args().collect::<Vec<_>>(), ["-n", "-g", &format!("{path}:12:3")]);
            let c = editor_command(Path::new("Code.exe"), &[], &path, None, Some(3));
            assert_eq!(c.get_args().collect::<Vec<_>>(), ["-g", &path]);
        }
    }

    /// Really starts a .cmd file: what comes after "&" must reach it as text.
    #[test]
    fn a_cmd_editor_gets_the_file_name_as_it_is() {
        let d = fake("run");
        for n in NAMES {
            let path = format!("C:\\w\\{n}");
            let ok = editor_command(&d.join("bin/ed.cmd"), &[], &path, Some(7), None).status().unwrap();
            let got = std::fs::read_to_string(d.join("bin/got.txt")).unwrap();
            assert_eq!((ok.success(), got.trim().replace('"', "")), (true, format!("-g {path}:7")), "{got}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
