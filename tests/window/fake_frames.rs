// A stand-in for Claude on a busy PC: each redraw comes in three pieces with a pause between them.
// First the cursor goes away and the typing line is empty, then half of it is there, then all.
// Like Claude, it marks a redraw as one frame when CLAUDE_CODE_FORCE_SYNC_OUTPUT says so.
use std::io::{Read, Write};
use std::time::Duration;

#[link(name = "kernel32")]
extern "system" {
    fn GetStdHandle(n: u32) -> isize;
    fn SetConsoleMode(h: isize, mode: u32) -> i32;
    fn SetConsoleOutputCP(cp: u32) -> i32;
}

fn say(s: &str) {
    let mut o = std::io::stdout();
    let _ = o.write_all(s.as_bytes());
    let _ = o.flush();
}

fn main() {
    unsafe {
        SetConsoleOutputCP(65001);
        SetConsoleMode(GetStdHandle(-10i32 as u32), 0x200); // raw, keys as bytes
        SetConsoleMode(GetStdHandle(-11i32 as u32), 0x1 | 0x4 | 0x8);
    }
    let (start, end) = if std::env::var("CLAUDE_CODE_FORCE_SYNC_OUTPUT").as_deref() == Ok("1") { ("\x1b[?2026h", "\x1b[?2026l") } else { ("", "") };
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut b = [0u8; 256];
        while let Ok(n) = std::io::stdin().read(&mut b) {
            if n == 0 || tx.send(String::from_utf8_lossy(&b[..n]).into_owned()).is_err() {
                return;
            }
        }
    });
    let rule = "─".repeat(60);
    say(&format!("\x1b[?1049h\x1b[2J\x1b[4;1H{rule}\x1b[6;1H{rule}"));
    let mut typed = String::from("hello");
    let pause = || std::thread::sleep(Duration::from_millis(15));
    for n in 0.. {
        say(&format!("{start}\x1b[?25l\x1b[5;1H\x1b[2K\x1b[2;1Hworking {n}"));
        pause();
        say("\x1b[5;1H❯ he\x1b[9;1H");
        pause();
        say(&format!("\x1b[5;1H❯ {typed}\x1b[5;{}H\x1b[?25h{end}", 3 + typed.chars().count()));
        match rx.recv_timeout(Duration::from_millis(30)) {
            Ok(s) => typed.extend(s.chars().filter(|c| !c.is_control())),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => return,
        }
    }
}
