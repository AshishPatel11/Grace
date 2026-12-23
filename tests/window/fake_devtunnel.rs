// A stand-in for Microsoft's devtunnel.exe in tests. It prints what the real one prints and
// talks to nothing. The folder in FAKE_TUNNEL holds:
//   mode       what `host` does: ok, slow, silent, fail, lost (loses its connection once a file
//              "drop" is there), old (the older form with two addresses)
//   login      what `user login` does: ok, wait (until "login" changes), fail
//   signed_in  is there once somebody signed in
//   log        one line for each start: process id, what it is, the arguments
use std::io::Write;
use std::{env, fs, path::PathBuf, process::Command, thread::sleep, time::Duration};

fn dir() -> PathBuf {
    env::var_os("FAKE_TUNNEL").expect("FAKE_TUNNEL is not set").into()
}

fn read(name: &str) -> String {
    fs::read_to_string(dir().join(name)).unwrap_or_default().trim().to_string()
}

fn log(what: &str) {
    let mut f = fs::OpenOptions::new().create(true).append(true).open(dir().join("log")).unwrap();
    writeln!(f, "{} {what}", std::process::id()).unwrap();
}

fn child(name: &str) {
    Command::new(env::current_exe().unwrap()).arg(name).spawn().unwrap();
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let a: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    log(&a.join(" "));
    match a[..] {
        // Programs that the tool starts: a helper, and the browser of the sign-in.
        ["helper"] | ["browser"] => sleep(Duration::from_secs(40)),
        ["user", "show"] if dir().join("signed_in").exists() => println!("Logged in as someone using GitHub."),
        ["user", "show"] => println!("Not logged in."),
        ["user", "login", "-g" | "-e"] => {
            println!("Browser opened for sign in.");
            child("browser");
            while read("login") == "wait" {
                sleep(Duration::from_millis(50));
            }
            if read("login") == "fail" {
                eprintln!("Login failed.");
                std::process::exit(1);
            }
            fs::write(dir().join("signed_in"), "").unwrap();
            println!("Logged in as someone using GitHub.");
        }
        ["host", "-p", port, "--protocol", "http"] => host(port),
        ["host", "-p", port, "--protocol", "http", "--allow-anonymous"] => host(port),
        _ => {
            log("UNKNOWN ARGUMENTS");
            std::process::exit(2);
        }
    }
}

fn host(port: &str) {
    println!("Welcome to dev tunnels!\nCLI version: 1.0.0 (stand-in)\n");
    let fail = |why: &str| {
        eprintln!("Tunnel service error: {why}\nRequest ID: 00000000-0000-0000-0000-000000000000");
        std::process::exit(1);
    };
    if !dir().join("signed_in").exists() {
        fail("Request not permitted. Unauthorized tunnel creation access: Anonymous does not have 'create' access scope for The default tunnel domain.");
    }
    child("helper");
    let mode = read("mode");
    match mode.as_str() {
        "slow" => sleep(Duration::from_millis(2500)),
        "silent" => sleep(Duration::from_secs(600)),
        "fail" => fail("The limit of 10 tunnels is reached. Delete one and try again."),
        _ => {}
    }
    // Eight letters and digits, others each time, as the real one does.
    let mut n = std::process::id() as u64 * 7_919 + 104_729;
    let id: String = (0..8).map(|_| { n = n * 48_271 % 2_147_483_647; b"0123456789bcdfghjklmnpqrstvwxz"[n as usize % 30] as char }).collect();
    println!("Hosting port: {port}");
    if mode == "old" {
        println!("Connect via browser: https://{id}.inc1.devtunnels.ms:{port}, https://{id}-{port}.inc1.devtunnels.ms");
    } else {
        println!("Connect via browser: https://{id}-{port}.inc1.devtunnels.ms");
    }
    println!("Inspect network activity: https://{id}-{port}-inspect.inc1.devtunnels.ms\n");
    println!("Ready to accept connections for tunnel: stand-in-hill-abc1234.inc1");
    let _ = std::io::stdout().flush();
    loop {
        sleep(Duration::from_millis(100));
        if mode == "lost" && dir().join("drop").exists() {
            println!("Connection to host tunnel relay closed. Connection lost.. Reconnecting.");
            println!("devtunnel: Error connecting host tunnel session: Not authorized0. Refreshed tunnel access token is not valid.");
            sleep(Duration::from_secs(600));
        }
    }
}
