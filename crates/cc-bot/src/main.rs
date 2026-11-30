//! `cc-bot`: a headless CyberCross player. It runs the same runtime the game loads, so a
//! session with it exercises hosting, joining, the hub, movement and playback without a
//! copy of the game.

mod args;
mod motion;
mod report;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use cc_runtime::{abi, error_text, Client, ClientParams};

use args::{Command, Mode, Options, HELP};
use motion::Motion;

const FRAME: Duration = Duration::from_millis(16);

fn main() -> ExitCode {
    match args::parse(std::env::args().skip(1)) {
        Ok(Command::Help) => {
            print!("{HELP}");
            ExitCode::SUCCESS
        }
        Ok(Command::Version) => {
            println!("cc-bot {}", cc_runtime::version());
            ExitCode::SUCCESS
        }
        Ok(Command::Run(options)) => run(&options),
        Err(message) => {
            eprintln!("cc-bot: {message}\nTry 'cc-bot --help'.");
            ExitCode::from(2)
        }
    }
}

/// Lines typed on standard input, delivered without blocking the loop.
fn stdin_lines() -> Receiver<String> {
    let (tx, rx) = mpsc::channel();
    let _ = thread::Builder::new()
        .name("cc-bot-stdin".to_owned())
        .spawn(move || {
            let mut line = String::new();
            loop {
                line.clear();
                match std::io::stdin().read_line(&mut line) {
                    // Standard input closed (a script, or nothing attached): stop listening
                    // but keep running; only an explicit q ends the session.
                    Ok(0) | Err(_) => return,
                    Ok(_) => {
                        if tx.send(line.trim().to_owned()).is_err() {
                            return;
                        }
                    }
                }
            }
        });
    rx
}

fn say(start: Instant, text: &str) {
    println!("[{:7.1}s] {text}", start.elapsed().as_secs_f32());
}

fn run(o: &Options) -> ExitCode {
    let temporary = o.data_dir.is_none();
    let dir: PathBuf = o
        .data_dir
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join(format!("cc-bot-{}", std::process::id())));
    let code = session(o, &dir);
    if temporary {
        let _ = std::fs::remove_dir_all(&dir);
    }
    code
}

fn session(o: &Options, dir: &std::path::Path) -> ExitCode {
    let start = Instant::now();
    let mut client = match Client::new(ClientParams {
        data_dir: dir.to_owned(),
        platform: abi::PLATFORM_HEADLESS,
        game_patch: 0,
        game_build: "cc-bot".to_owned(),
    }) {
        Ok(c) => c,
        Err(code) => {
            eprintln!("cc-bot: could not start: {}", error_text(code));
            return ExitCode::FAILURE;
        }
    };
    let mut settings = vec![("name", o.name.clone())];
    if let Some(hub) = &o.hub {
        settings.push(("hub", hub.clone()));
    }
    if let Some(port) = o.port {
        settings.push(("port", port.to_string()));
    }
    if o.debug {
        settings.push(("log_level", "debug".to_owned()));
    }
    for (key, value) in settings {
        let code = client.config_set(key, &value);
        if code != abi::OK {
            eprintln!("cc-bot: --{key}: {}", error_text(code));
            return ExitCode::from(2);
        }
    }
    let code = match &o.mode {
        Mode::Host => client.host(),
        Mode::Join(invite) => client.join(invite),
    };
    if code != abi::OK {
        eprintln!("cc-bot: {}", error_text(code));
        return ExitCode::FAILURE;
    }
    match &o.mode {
        Mode::Host => {
            say(start, "hosting");
            println!("invite: {}", client.invite());
        }
        Mode::Join(_) => say(start, "joining"),
    }
    if o.debug {
        say(
            start,
            &format!("log: {}", dir.join(cc_runtime::LOG_FILE).display()),
        );
    }
    println!("(type q and Enter to leave; any other line is sent as chat)");

    let mut motion = Motion::new(o.pattern, o.at, o.radius, o.speed);
    let lines = stdin_lines();
    let mut names: BTreeMap<u32, String> = BTreeMap::new();
    let mut last = Instant::now();
    let mut next_status = Instant::now() + Duration::from_secs(u64::from(o.status_every));
    let mut exit = ExitCode::SUCCESS;

    loop {
        let now = Instant::now();
        let dt = now.duration_since(last).as_secs_f32();
        last = now;

        let target = target_position(&client, &o.mode);
        let pose = motion.step(dt, target);
        for (field, v) in [
            (abi::F_POS_X, pose.pos[0]),
            (abi::F_POS_Y, pose.pos[1]),
            (abi::F_POS_Z, pose.pos[2]),
            (abi::F_VEL_X, pose.vel[0]),
            (abi::F_VEL_Y, pose.vel[1]),
            (abi::F_VEL_Z, pose.vel[2]),
            (abi::F_YAW, pose.yaw),
        ] {
            client.local_f32(field, v);
        }
        let flags = if pose.teleported {
            abi::PF_TELEPORTED
        } else {
            0
        };
        client.local_u32(abi::F_FLAGS, flags);
        client.local_u32(abi::F_MOVE, pose.move_state);
        client.local_commit();

        client.frame(dt);
        loop {
            let code = client.event_next();
            if code == abi::EV_NONE {
                break;
            }
            let e = report::read_event(&client, code);
            if code == abi::EV_PEER_JOINED {
                names.insert(e.u32s[0], e.text.clone());
            } else if code == abi::EV_PEER_LEFT {
                names.remove(&e.u32s[0]);
            }
            say(start, &report::describe(&e, &names));
        }

        if o.status_every > 0 && now >= next_status {
            next_status = now + Duration::from_secs(u64::from(o.status_every));
            say(start, &report::status(&client));
        }

        loop {
            match lines.try_recv() {
                Ok(line) if line == "q" || line == "quit" => {
                    say(start, "leaving");
                    client.leave();
                    return ExitCode::SUCCESS;
                }
                Ok(line) if !line.is_empty() => {
                    client.send_begin(abi::OUT_CHAT);
                    client.send_str(&line);
                    let code = client.send_commit();
                    if code != abi::OK {
                        say(start, &format!("chat not sent: {}", error_text(code)));
                    }
                }
                Ok(_) => {}
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }

        if client.state() == abi::STATE_OFFLINE {
            let code = client.last_error();
            if code != abi::OK && code != abi::ERR_HOST_LEFT {
                exit = ExitCode::FAILURE;
            }
            say(start, &format!("session over: {}", error_text(code)));
            break;
        }
        thread::sleep(FRAME.saturating_sub(now.elapsed()));
    }
    client.leave();
    exit
}

/// Where the player to follow is: the host when joining, the first player that joined
/// when hosting.
fn target_position(client: &Client, mode: &Mode) -> Option<[f32; 3]> {
    let views = client.remote_views();
    let v = match mode {
        Mode::Join(_) => views.iter().find(|v| v.id == 1),
        Mode::Host => views.first(),
    }?;
    v.has_state.then_some(v.pos)
}
