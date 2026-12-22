// A stand-in for claude.exe in the account tests. It talks to nothing. Like the real one it
// keeps `sessions/<pid>.json` in its Claude folder and a chat log in `projects`. It prints
// which folder and which login variables it was given: only whether they are SET, never a value.
// `runs.log` (next to this program) gets one line per start, and "TWICE" when the same chat
// already runs in another process.
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;

fn main() {
    let pid = std::process::id();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let resume = args.iter().position(|a| a == "--resume").and_then(|i| args.get(i + 1)).cloned();
    let sid = resume.clone().unwrap_or(format!("00000000-0000-0000-0000-{pid:012}"));
    let dir = std::path::PathBuf::from(std::env::var("CLAUDE_CONFIG_DIR").expect("tests always set it"));
    let here = std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
    let set = |k: &str| match std::env::var_os(k) {
        None => "absent",
        Some(v) if v.is_empty() => "EMPTY",
        Some(_) => "set",
    };
    // Held open as long as this chat runs: a second one cannot open it.
    let lock = std::fs::OpenOptions::new().write(true).create(true).share_mode(0).open(here.join(format!("{sid}.lock")));
    let state = format!(
        "pid={pid} chat={sid} resumed={} folder={} key={} token={} oauth={} noask={} base={} bedrock={}{}",
        resume.is_some(), dir.file_name().unwrap().to_string_lossy(),
        set("ANTHROPIC_API_KEY"), set("ANTHROPIC_AUTH_TOKEN"), set("CLAUDE_CODE_OAUTH_TOKEN"), set("CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG"), set("ANTHROPIC_BASE_URL"), set("CLAUDE_CODE_USE_BEDROCK"),
        if lock.is_err() { " TWICE" } else { "" }
    );
    let mut log = std::fs::OpenOptions::new().append(true).create(true).open(here.join("runs.log")).unwrap();
    writeln!(log, "{state}").unwrap();
    // A test can make it slow: the real one also needs a moment before it says its id.
    if here.join("slow").exists() {
        std::thread::sleep(std::time::Duration::from_millis(2500));
    }
    let logs = dir.join("projects").join("x");
    let _ = std::fs::create_dir_all(&logs);
    let chat = logs.join(format!("{sid}.jsonl"));
    let _ = std::fs::create_dir_all(dir.join("sessions"));
    let cwd = std::env::current_dir().unwrap().to_string_lossy().replace('\\', "\\\\");
    std::fs::write(dir.join("sessions").join(format!("{pid}.json")), format!(r#"{{"sessionId":"{sid}","status":"idle","waitingFor":"","cwd":"{cwd}"}}"#)).unwrap();
    println!("\n  Claude Code (stand-in)\n");
    for part in state.split(' ') {
        println!("    {part}");
    }
    println!();
    // The chat's name comes back after a restart, as in the real one.
    if let Some(t) = std::fs::read_to_string(&chat).ok().and_then(|t| Some(t.lines().rev().find(|l| l.contains("customTitle"))?.split('"').nth(7)?.to_string())) {
        print!("\x1b]0;{t}\x07");
        println!("  > {t}");
    }
    let mut s = String::new();
    while std::io::stdin().read_line(&mut s).unwrap_or(0) > 0 {
        let t = s.trim().replace('"', "");
        if t == "helper" {
            // Like a script or a hook that runs `claude -p`: it ends after 4 seconds.
            let mut c = std::process::Command::new(std::env::current_exe().unwrap()).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).spawn().unwrap();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(4));
                let _ = c.kill();
            });
            s.clear();
            continue;
        }
        print!("\x1b]0;{t}\x07");
        println!("  {}: {t}", dir.file_name().unwrap().to_string_lossy());
        let mut f = std::fs::OpenOptions::new().append(true).create(true).open(&chat).unwrap();
        writeln!(f, r#"{{"type":"custom-title","customTitle":"{t}"}}"#).unwrap();
        s.clear();
    }
}
