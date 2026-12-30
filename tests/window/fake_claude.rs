// A stand-in for claude.exe in tests: each line typed becomes its title. It talks to nothing.
// Asked for the limits (usage.rs), it answers with the file `usage.json` of its account's folder,
// and `asked.log` there gets the question: when, with what, and is a key set (only whether).
fn usage(args: &[String]) {
    use std::io::Write;
    let mut q = String::new();
    std::io::stdin().read_line(&mut q).unwrap();
    let dir = std::path::PathBuf::from(std::env::var("CLAUDE_CONFIG_DIR").expect("tests always set it"));
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
    let key = std::env::var_os("ANTHROPIC_API_KEY").is_some();
    let mut log = std::fs::OpenOptions::new().append(true).create(true).open(dir.join("asked.log")).unwrap();
    writeln!(log, "{at}\t{key}\t{}\t{}", args.join(" "), q.trim()).unwrap();
    if let Ok(answer) = std::fs::read_to_string(dir.join("usage.json")) {
        println!(r#"{{"type":"system"}}"#);
        println!(r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"grace","response":{answer}}}}}"#);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "stream-json") {
        return usage(&args);
    }
    println!("stand-in chat, pid {}", std::process::id());
    let mut s = String::new();
    while std::io::stdin().read_line(&mut s).unwrap_or(0) > 0 {
        print!("\x1b]0;{}\x07", s.trim());
        println!();
        s.clear();
    }
}
