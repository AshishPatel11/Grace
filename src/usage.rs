//! Asks Claude for the limits of each account on a timer, so the numbers are new without a chat.
//!
//! The numbers of `limits.rs` come with the answers in a chat. An account that nobody chats with
//! would show old ones. So every few minutes Grace starts Claude Code without a window, asks it
//! one question ("get_usage", the one its own `/usage` page is made from), reads the answer, and
//! Claude ends. No message goes to a model: it takes nothing from your plan. Claude uses its own
//! login for this. Grace does not see it.
//!
//! Anthropic does not describe this question, and can change it. Then the numbers come only with
//! a chat again, and Grace says how old they are.
//!
//! What this start must not do, and how that is made sure:
//! - Run your hooks, plugins or MCP servers: `--safe-mode`, `--strict-mcp-config`.
//! - Delete chats. Claude tidies up old ones when it has run for some seconds, and accounts share
//!   their chats: `KEEP_CHATS` wins over every other setting.
//! - Lose a login. Claude renews an old one by itself. Ended in the middle of that, the account
//!   would be signed out. So it gets much more time than it needs (`PATIENCE`).

use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

use crate::app::App;
use crate::config::Config;
use crate::limits::{now, Window};
use crate::pane::{wake, AppEvent};

const QUESTION: &str = "{\"type\":\"control_request\",\"request_id\":\"grace\",\"request\":{\"subtype\":\"get_usage\",\"skip_behaviors\":true}}\n";
const KEEP_CHATS: &str = r#"{"cleanupPeriodDays":36500}"#;
const PATIENCE: Duration = Duration::from_secs(120);
/// After the start of Grace, so that the window and the chats come first.
const FIRST: Duration = Duration::from_secs(4);
/// You just opened the list: then numbers older than this are asked for again.
const SOON: i64 = 60;
/// The longest wait after questions without an answer.
const LONGEST: i64 = 3600;
/// Nobody touched the PC for this long: nobody looks at the numbers.
const AWAY_MS: u32 = 15 * 60_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// The 5 hours and the week.
    Numbers(Option<Window>, Option<Window>),
    /// Claude has no plan limits for this account: nobody is signed in, or it uses a key.
    NoPlan,
    /// No internet, asked too often, or a Claude that does not know the question. And why.
    Nothing(&'static str),
}

pub struct UsageEvent {
    /// The account's id.
    account: String,
    answer: Answer,
    /// Nobody else is asked in this round.
    last: bool,
}

/// What the last question brought.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Asked {
    pub at: i64,
    /// How many questions in a row had no answer.
    pub fails: u32,
    pub no_plan: bool,
}

/// How long to wait after the last look. After the second question without an answer it doubles.
fn wait(a: &Asked, every: i64, soon: bool) -> i64 {
    match a.fails {
        n if soon && n < 3 => SOON.min(every),
        0 | 1 => every,
        n => (every << (n - 1).min(6)).min(LONGEST.max(every)),
    }
}

/// When to ask next. `seen`: the last sure numbers, also from a chat.
pub fn next(seen: i64, asked: Option<&Asked>, every: i64, soon: bool) -> i64 {
    match asked {
        Some(a) if a.at >= seen => a.at + wait(a, every, soon),
        // A chat had newer ones since then.
        _ if seen > 0 => seen + wait(&Asked::default(), every, soon),
        _ => 0,
    }
}

/// "2026-12-30T17:27:59.123456+00:00" as Unix seconds.
fn unix(t: &str) -> Option<i64> {
    let n = |from: usize, to: usize| t.get(from..to)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let secs = n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?;
    let zone = t.get(19..)?.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let off = match zone.as_bytes().first() {
        Some(sign @ (b'+' | b'-')) => {
            let o = zone.get(1..3)?.parse::<i64>().ok()? * 3600 + zone.get(zone.len().checked_sub(2)?..)?.parse::<i64>().ok()? * 60;
            if *sign == b'-' { -o } else { o }
        }
        _ => 0,
    };
    // Days since 1970, with the year starting in March: then the leap day is the last one.
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let days = y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (m * 153 + 2) / 5 + d - 1 - 719_468;
    Some(days * 86_400 + secs - off)
}

/// The answer in what Claude printed: one JSON on each line.
fn read(out: &str) -> Answer {
    let found = out.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).find(|j| j["type"] == "control_response" && j["response"]["request_id"] == "grace");
    let Some(j) = found else { return Answer::Nothing("Claude Code gave no answer (it must be 2.1.169 or newer)") };
    let r = &j["response"]["response"];
    if r["rate_limits_available"] == false {
        return Answer::NoPlan;
    }
    if !r["rate_limits"].is_object() {
        return Answer::Nothing("Claude Code had no numbers (no internet, or asked too often)");
    }
    let window = |name: &str| {
        let w = &r["rate_limits"][name];
        // Without an end the 5 hours have not started: nothing is used.
        Some(Window::new(w["utilization"].as_f64()? as f32, w["resets_at"].as_str().and_then(unix).unwrap_or(0)))
    };
    match (window("five_hour"), window("seven_day")) {
        (None, None) => Answer::NoPlan,
        (five, week) => Answer::Numbers(five, week),
    }
}

/// Starts Claude, asks, and waits for the answer.
fn ask(cmd: &str, account: &str) -> Answer {
    let name = Config::program(cmd);
    let Some(exe) = crate::win::find_program(name).or_else(|| crate::missing::claude_elsewhere(cmd).and_then(|_| crate::win::find_program(name))) else {
        return Answer::Nothing("Claude Code was not found");
    };
    let mut c = Command::new(exe);
    c.args(["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--no-session-persistence"]);
    c.args(["--safe-mode", "--strict-mcp-config", "--tools", "", "--settings", KEEP_CHATS]);
    c.current_dir(crate::config::data_dir()).env("DISABLE_AUTOUPDATER", "1").env("DISABLE_TELEMETRY", "1");
    crate::accounts::run_as(&mut c, account);
    // No window, and only when nothing else needs the processor.
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(0x0800_0000 | 0x4000);
    let Ok(mut child) = c.spawn() else { return Answer::Nothing("Claude Code did not start") };
    // The end of the input tells Claude to end after the answer.
    if let Some(mut p) = child.stdin.take() {
        let _ = p.write_all(QUESTION.as_bytes());
    }
    let Some(out) = child.stdout.take() else { return Answer::Nothing("Claude Code did not start") };
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut all = Vec::new();
        let _ = out.take(4 << 20).read_to_end(&mut all);
        let _ = tx.send(all);
    });
    let Ok(all) = rx.recv_timeout(PATIENCE) else {
        let _ = child.kill();
        let _ = child.wait();
        return Answer::Nothing("Claude Code did not answer in time");
    };
    let _ = child.wait();
    read(&String::from_utf8_lossy(&all))
}

fn away() -> bool {
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // The test copy is used by a program: nobody touches the PC then.
    !crate::dev() && unsafe { GetLastInputInfo(&mut i).as_bool() && GetTickCount().wrapping_sub(i.dwTime) > AWAY_MS }
}

impl App {
    /// Seconds between two questions for an account. 0: Grace does not ask.
    pub fn usage_every(&self) -> i64 {
        if self.cfg.status_in_grace { self.cfg.limits_every as i64 * 60 } else { 0 }
    }

    /// Once a second: is it time to ask for an account? Only while you can see the numbers.
    pub fn usage_tick(&mut self, hidden: bool) {
        let every = self.usage_every();
        if every == 0 || hidden || self.limits.asking || self.side_w() <= 0.0 || self.limits.since.elapsed() < FIRST || away() {
            return;
        }
        let (now, soon) = (now(), std::mem::take(&mut self.limits.soon));
        let due = |id: &String| {
            let asked = self.limits.asked.get(id);
            let at = next(self.limits.seen(id), asked, every, soon);
            // A clock that was set back must not stop this.
            now >= at || at - now > LONGEST.max(every)
        };
        // The folder of an account can be gone. Claude would make a new, empty one.
        let list: Vec<String> = self.accounts.iter().map(|a| a.dir.clone()).filter(|d| (d.is_empty() || Path::new(d).is_dir()) && due(d)).collect();
        if list.is_empty() {
            return;
        }
        let (tx, cmd) = (self.tx.clone(), self.cfg.claude_command.clone());
        // One after the other: each Claude needs about 170 MB while it runs.
        let made = std::thread::Builder::new().name("usage".into()).spawn(move || {
            let n = list.len();
            for (i, account) in list.into_iter().enumerate() {
                let answer = ask(&cmd, &account);
                let _ = tx.send(AppEvent::Usage(UsageEvent { account, answer, last: i + 1 == n }));
                wake();
            }
        });
        self.limits.asking = made.is_ok();
    }

    /// True: draw again.
    pub fn on_usage(&mut self, ev: UsageEvent) -> bool {
        self.limits.asking &= !ev.last;
        let Some(i) = self.account_ix(&ev.account) else { return false };
        let old = self.limits.asked.get(&ev.account).cloned().unwrap_or_default();
        let mut new = Asked { at: now(), ..Default::default() };
        match ev.answer {
            Answer::Numbers(five, week) => self.limits.sure(&ev.account, five, week),
            Answer::NoPlan => new.no_plan = true,
            Answer::Nothing(why) => {
                (new.fails, new.no_plan) = (old.fails + 1, old.no_plan);
                if old.fails == 0 {
                    crate::log(&format!("limits of account {}: {why}", i + 1));
                }
            }
        }
        self.limits.asked.insert(ev.account, new);
        self.save_limits();
        self.limits_changed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_time() {
        assert_eq!(unix("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix("2026-12-30T17:27:59.123456+00:00"), Some(1_798_651_679));
        assert_eq!(unix("2026-12-30T17:27:59+00:00"), Some(1_798_651_679));
        assert_eq!(unix("2026-12-30T22:57:59.5+05:30"), Some(1_798_651_679));
        assert_eq!(unix("2026-12-30T12:27:59-05:00"), Some(1_798_651_679));
        assert_eq!(unix("2028-02-29T00:00:00Z").zip(unix("2028-03-01T00:00:00Z")).map(|(a, b)| b - a), Some(86_400));
        assert_eq!([unix(""), unix("soon"), unix("2026-12-30"), unix("2026-12-30T17:27:59+")], [None; 4]);
    }

    fn answer(r: &str) -> Answer {
        read(&format!("{{\"type\":\"system\"}}\nnot json\n{{\"type\":\"control_response\",\"response\":{{\"subtype\":\"success\",\"request_id\":\"grace\",\"response\":{r}}}}}\n"))
    }

    #[test]
    fn reads_what_claude_answers() {
        let all = r#"{"subscription_type":"max","rate_limits_available":true,"rate_limits":{"five_hour":{"utilization":34,"resets_at":"2026-12-30T17:27:59.123456+00:00"},"seven_day":{"utilization":57.5,"resets_at":"2027-01-01T23:01:19+00:00"},"seven_day_opus":null},"behaviors":null}"#;
        assert_eq!(answer(all), Answer::Numbers(Some(Window::new(34.0, 1_798_651_679)), Some(Window::new(57.5, 1_798_844_479))));
        // The 5 hours start with the next message.
        let idle = r#"{"rate_limits_available":true,"rate_limits":{"five_hour":{"utilization":0,"resets_at":null},"seven_day":null}}"#;
        assert_eq!(answer(idle), Answer::Numbers(Some(Window::new(0.0, 0)), None));
        assert_eq!(answer(r#"{"subscription_type":null,"rate_limits_available":false,"rate_limits":null}"#), Answer::NoPlan);
        assert!(matches!(answer(r#"{"rate_limits_available":true,"rate_limits":null}"#), Answer::Nothing(_)));
        assert!(matches!(read("error: unknown option '--safe-mode'"), Answer::Nothing(_)));
        assert!(matches!(read(""), Answer::Nothing(_)));
    }

    #[test]
    fn asks_again_when_it_is_time() {
        let a = |at, fails| Asked { at, fails, no_plan: false };
        assert_eq!(next(0, None, 300, false), 0, "never seen: now");
        assert_eq!(next(1000, None, 300, false), 1300, "a chat said it");
        assert_eq!(next(1000, Some(&a(2000, 0)), 300, false), 2300);
        assert_eq!(next(2500, Some(&a(2000, 5)), 300, false), 2800, "a chat was newer");
        // Without an answer: longer and longer, an hour at most.
        assert_eq!((1..9).map(|n| next(0, Some(&a(0, n)), 300, false)).collect::<Vec<_>>(), [300, 600, 1200, 2400, 3600, 3600, 3600, 3600]);
        assert_eq!(next(0, Some(&a(0, 50)), 7200, false), 7200, "never more often than you set");
        // You opened the list.
        assert_eq!(next(1000, None, 300, true), 1060);
        assert_eq!((next(0, Some(&a(0, 2)), 300, true), next(0, Some(&a(0, 3)), 300, true)), (60, 1200));
    }
}
