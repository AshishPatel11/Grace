// A stand-in for claude.exe in tests: each line typed becomes its title. It talks to nothing.
fn main() {
    println!("stand-in chat, pid {}", std::process::id());
    let mut s = String::new();
    while std::io::stdin().read_line(&mut s).unwrap_or(0) > 0 {
        print!("\x1b]0;{}\x07", s.trim());
        println!();
        s.clear();
    }
}
