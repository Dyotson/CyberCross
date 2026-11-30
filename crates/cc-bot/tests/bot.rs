//! The bot as a real process, against the runtime in this process.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use cc_runtime::{abi, Client, ClientParams};

struct Bot {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    seen: Vec<String>,
}

impl Bot {
    fn spawn(args: &[&str]) -> Bot {
        static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("cc-bot-test-{}-{n}", std::process::id()));
        let mut child = Command::new(env!("CARGO_BIN_EXE_cc-bot"))
            .args(args)
            .arg("--data-dir")
            .arg(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("the bot starts");
        let out = child.stdout.take().unwrap();
        let (tx, lines) = mpsc::channel();
        thread::spawn(move || {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(l).is_err() {
                    break;
                }
            }
        });
        let stdin = child.stdin.take();
        Bot {
            child,
            stdin,
            lines,
            seen: Vec::new(),
        }
    }

    /// Waits for an output line containing `text`.
    fn expect(&mut self, text: &str, limit: Duration) -> String {
        let start = Instant::now();
        if let Some(l) = self.seen.iter().find(|l| l.contains(text)) {
            return l.clone();
        }
        while start.elapsed() < limit {
            if let Ok(l) = self.lines.recv_timeout(Duration::from_millis(50)) {
                self.seen.push(l.clone());
                if l.contains(text) {
                    return l;
                }
            }
        }
        panic!("no line with {text:?}; saw {:#?}", self.seen);
    }

    fn type_line(&mut self, text: &str) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{text}").unwrap();
        stdin.flush().unwrap();
    }

    fn wait_exit(&mut self, limit: Duration) -> std::process::ExitStatus {
        let start = Instant::now();
        while start.elapsed() < limit {
            if let Some(s) = self.child.try_wait().unwrap() {
                return s;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        panic!("the bot did not exit; saw {:#?}", self.seen);
    }
}

impl Drop for Bot {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn client(name: &str) -> (Client, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("cc-bot-peer-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut c = Client::new(ClientParams {
        data_dir: dir.clone(),
        platform: abi::PLATFORM_HEADLESS,
        game_patch: 0,
        game_build: String::new(),
    })
    .unwrap();
    assert_eq!(c.config_set("name", name), abi::OK);
    assert_eq!(c.config_set("port", "0"), abi::OK);
    (c, dir)
}

fn drain(c: &mut Client) -> Vec<(i32, u32, String)> {
    c.frame(0.016);
    let mut out = Vec::new();
    loop {
        let code = c.event_next();
        if code == abi::EV_NONE {
            return out;
        }
        out.push((code, c.event_u32(0), c.event_str().to_owned()));
    }
}

fn pump(
    c: &mut Client,
    limit: Duration,
    mut done: impl FnMut(&mut Client, &[(i32, u32, String)]) -> bool,
) -> bool {
    let start = Instant::now();
    while start.elapsed() < limit {
        let ev = drain(c);
        if done(c, &ev) {
            return true;
        }
        thread::sleep(Duration::from_millis(16));
    }
    false
}

#[test]
fn a_hosting_bot_prints_its_invite_and_its_players_and_leaves_on_q() {
    let mut bot = Bot::spawn(&["host", "--name", "Hosty", "--port", "0", "--status", "1"]);
    let invite = bot.expect("invite: ", Duration::from_secs(10));
    let invite = invite.trim_start_matches("invite: ").trim().to_owned();
    assert!(invite.contains('#'), "{invite}");

    let (mut me, dir) = client("Tester");
    assert_eq!(me.join(&invite), abi::OK);
    assert!(pump(&mut me, Duration::from_secs(12), |c, _| c.state()
        == abi::STATE_JOINED));
    bot.expect(
        "player #2 joined: Tester (headless)",
        Duration::from_secs(5),
    );

    me.send_begin(abi::OUT_CHAT);
    me.send_str("hello bot");
    assert_eq!(me.send_commit(), abi::OK);
    bot.expect("chat from Tester (#2): hello bot", Duration::from_secs(5));
    bot.expect("status: HOSTING", Duration::from_secs(5));
    bot.expect("players 2", Duration::from_secs(5));

    // Chat typed into the bot reaches the player.
    bot.type_line("hi from the keyboard");
    assert!(pump(&mut me, Duration::from_secs(5), |_, ev| ev
        .iter()
        .any(|e| e.0 == abi::EV_CHAT && e.2 == "hi from the keyboard")));

    bot.type_line("q");
    assert!(bot.wait_exit(Duration::from_secs(5)).success());
    let mut why = None;
    assert!(pump(&mut me, Duration::from_secs(8), |_, ev| {
        for e in ev {
            if e.0 == abi::EV_STATE && e.1 == abi::STATE_OFFLINE as u32 {
                why = Some(e.2.clone());
            }
        }
        why.is_some()
    }));
    assert_eq!(me.last_error(), abi::ERR_HOST_LEFT);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_joining_bot_walks_the_pattern_it_was_given() {
    let (mut host, dir) = client("Hostess");
    assert_eq!(host.host(), abi::OK);
    let invite = host.invite();
    let mut bot = Bot::spawn(&[
        "join",
        &invite,
        "--name",
        "Walker",
        "--pattern",
        "circle",
        "--at",
        "100,200,5",
        "--radius",
        "4",
        "--speed",
        "3",
        "--status",
        "0",
    ]);
    bot.expect("joining", Duration::from_secs(5));

    let mut samples: Vec<[f32; 3]> = Vec::new();
    let ok = pump(&mut host, Duration::from_secs(15), |c, _| {
        if let Some(v) = c.remote_views().first() {
            if v.has_state && v.name == "Walker" {
                samples.push(v.pos);
            }
        }
        samples.len() > 120
    });
    assert!(ok, "the bot never showed up with a state");
    for p in &samples {
        let d = (p[0] - 100.0).hypot(p[1] - 200.0);
        assert!((d - 4.0).abs() < 0.35, "{p:?} is {d} m from the centre");
        assert!((p[2] - 5.0).abs() < 0.01);
    }
    let spread = samples.iter().map(|p| p[0]).fold(f32::MIN, f32::max)
        - samples.iter().map(|p| p[0]).fold(f32::MAX, f32::min);
    assert!(spread > 1.0, "the bot did not move: {spread}");
    bot.type_line("q");
    assert!(bot.wait_exit(Duration::from_secs(5)).success());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_following_bot_circles_the_position_the_host_reports() {
    let (mut host, dir) = client("Leader");
    assert_eq!(host.host(), abi::OK);
    let invite = host.invite();
    let mut bot = Bot::spawn(&[
        "join", &invite, "--name", "Shadow", "--radius", "3", "--status", "0",
    ]);
    let start = Instant::now();
    let mut close = 0;
    let ok = pump(&mut host, Duration::from_secs(20), |c, _| {
        c.local_f32(abi::F_POS_X, 50.0);
        c.local_f32(abi::F_POS_Y, 60.0);
        c.local_f32(abi::F_POS_Z, 2.0);
        c.local_commit();
        if let Some(v) = c.remote_views().first() {
            if v.has_state && v.name == "Shadow" {
                let d = (v.pos[0] - 50.0).hypot(v.pos[1] - 60.0);
                close = if (d - 3.0).abs() < 0.4 && (v.pos[2] - 2.0).abs() < 0.1 {
                    close + 1
                } else {
                    0
                };
            }
        }
        close > 60
    });
    assert!(
        ok,
        "the bot never settled on the host after {:?}",
        start.elapsed()
    );
    bot.type_line("q");
    assert!(bot.wait_exit(Duration::from_secs(5)).success());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn help_version_and_mistakes_have_sensible_exit_codes() {
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_cc-bot"))
            .args(args)
            .output()
            .unwrap()
    };
    let out = run(&["--help"]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("cc-bot host"));
    let out = run(&["--version"]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("cc-bot 0."));
    let out = run(&["join"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("needs an invite"));
    let out = run(&["join", "not an invite"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("not a valid invite"));
}
