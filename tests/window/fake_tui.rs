// A stand-in for Claude with its full screen: a chat of 200 lines that scrolls with the wheel and
// the page keys, and a typing line at the bottom. It talks to nothing. Every other byte that comes
// is written to <its own folder>/got-<pid>.txt, so a test sees what reached it.
use std::io::{Read, Write};

#[link(name = "kernel32")]
extern "system" {
    fn GetStdHandle(n: u32) -> isize;
    fn SetConsoleMode(h: isize, mode: u32) -> i32;
    fn SetConsoleOutputCP(cp: u32) -> i32;
    fn GetConsoleScreenBufferInfo(h: isize, info: *mut [i16; 11]) -> i32;
}

const ALL: i32 = 200;

fn draw(top: i32, rows: i32, cols: usize, typed: &str) {
    let mut o = String::from("\x1b[?25l\x1b[H");
    for i in 0..rows - 4 {
        let n = top + i;
        let text = match n {
            _ if n % 10 == 9 => String::new(),
            _ if n % 10 == 3 => format!("  let total_{n} = add(first_{n}, \"some words\");"),
            _ => format!("line {n} of the chat, about apples and pears"),
        };
        o += &format!("\x1b[2K{text}\r\n");
    }
    let rule = "─".repeat(cols);
    o += &format!("\x1b[2K{rule}\r\n\x1b[2K❯ {typed}\r\n\x1b[2K{rule}\r\n\x1b[2K  ? for shortcuts\x1b[{};{}H\x1b[?25h", rows - 2, 3 + typed.chars().count());
    print!("{o}");
    let _ = std::io::stdout().flush();
}

fn main() {
    let mut info = [0i16; 11];
    let out = unsafe {
        SetConsoleOutputCP(65001);
        SetConsoleMode(GetStdHandle(-10i32 as u32), 0x200); // raw, keys as bytes
        let h = GetStdHandle(-11i32 as u32);
        SetConsoleMode(h, 0x1 | 0x4 | 0x8);
        h
    };
    let pid = std::process::id();
    let log = std::env::current_exe().unwrap().with_file_name(format!("got-{pid}.txt"));
    print!("\x1b[?1049h\x1b[?1000h\x1b[?1006h\x1b]0;pid {pid}\x07");
    let (mut typed, mut got, mut top) = (String::new(), Vec::new(), i32::MAX);
    let mut buf = [0u8; 4096];
    let mut stdin = std::io::stdin();
    loop {
        unsafe { GetConsoleScreenBufferInfo(out, &mut info) };
        // srWindow: left, top, right, bottom
        let (cols, rows) = ((info[7] - info[5] + 1) as usize, (info[8] - info[6] + 1) as i32);
        let page = rows - 4;
        top = top.clamp(0, ALL - page);
        draw(top, rows, cols, &typed);
        let n = stdin.read(&mut buf).unwrap_or(0);
        if n == 0 {
            return;
        }
        let s = String::from_utf8_lossy(&buf[..n]).into_owned();
        let mut rest = &s[..];
        while !rest.is_empty() {
            let known: [(&str, i32); 4] = [("\x1b[5~", -page / 2), ("\x1b[6~", page / 2), ("\x1b[1;5H", -9999), ("\x1b[1;5F", 9999)];
            if let Some((k, by)) = known.iter().find(|k| rest.starts_with(k.0)) {
                top = (top + by).clamp(0, ALL - page);
                rest = &rest[k.len()..];
            } else if rest.starts_with("\x1b[<") {
                let end = rest.find(['M', 'm']).map_or(rest.len(), |i| i + 1);
                match rest[3..].split(';').next() {
                    Some("64") => top -= 3,
                    Some("65") => top += 3,
                    _ => {}
                }
                top = top.clamp(0, ALL - page);
                rest = &rest[end..];
            } else {
                let c = rest.chars().next().unwrap();
                got.extend(c.to_string().bytes());
                if !c.is_control() {
                    typed.push(c);
                } else if c == '\r' {
                    typed.clear();
                }
                rest = &rest[c.len_utf8()..];
                let _ = std::fs::write(&log, &got);
            }
        }
    }
}
