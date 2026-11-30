//! The `cc-hub` server: a rendezvous and relay hub for CyberCross sessions.

use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use cc_hub::proto::DEFAULT_HUB_PORT;
use cc_hub::server::{Hub, HubConfig, HubStats};
use cc_hub::udp::{self, Runner};
use log::{Level, LevelFilter, Log, Metadata, Record};

const HELP: &str = "\
cc-hub: CyberCross rendezvous and relay hub

USAGE:
    cc-hub [OPTIONS]

OPTIONS:
    --listen ADDR:PORT   address to listen on [default: 0.0.0.0:27077]
                         (0.0.0.0 and [::] serve IPv4 and IPv6 where the system allows)
    --max-rooms N        rooms held at once [default: 4096]
    --relay-kbps N       relay budget per link in kbit/s, 0 turns the relay off [default: 512]
    --log-level LEVEL    error, warn, info or debug [default: info]
    -h, --help           print this help
    -V, --version        print the version

Every option can also be set with an environment variable: CC_HUB_LISTEN,
CC_HUB_MAX_ROOMS, CC_HUB_RELAY_KBPS and CC_HUB_LOG_LEVEL. A command line option wins.
The hub keeps no persistent state and does not log client addresses unless the log
level is debug.
";

#[derive(Debug, PartialEq)]
struct Options {
    listen: SocketAddr,
    max_rooms: usize,
    relay_kbps: u32,
    log_level: LevelFilter,
}

#[derive(Debug, PartialEq)]
enum Command {
    Run(Options),
    Help,
    Version,
}

fn parse_number<T: std::str::FromStr>(name: &str, value: &str) -> Result<T, String> {
    value
        .trim()
        .parse()
        .map_err(|_| format!("{name}: '{value}' is not a valid number"))
}

fn parse_args(
    args: impl IntoIterator<Item = String>,
    env: impl Fn(&str) -> Option<String>,
) -> Result<Command, String> {
    let mut listen = env("CC_HUB_LISTEN");
    let mut max_rooms = env("CC_HUB_MAX_ROOMS");
    let mut relay_kbps = env("CC_HUB_RELAY_KBPS");
    let mut log_level = env("CC_HUB_LOG_LEVEL");

    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let (name, inline) = match arg.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n.to_string(), Some(v.to_string())),
            _ => (arg.clone(), None),
        };
        let slot = match name.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "-V" | "--version" => return Ok(Command::Version),
            "--listen" => &mut listen,
            "--max-rooms" => &mut max_rooms,
            "--relay-kbps" => &mut relay_kbps,
            "--log-level" => &mut log_level,
            _ => return Err(format!("unknown argument '{arg}'")),
        };
        let value = match inline {
            Some(v) => v,
            None => args.next().ok_or_else(|| format!("{name} needs a value"))?,
        };
        *slot = Some(value);
    }

    let defaults = HubConfig::default();
    let listen = match listen {
        Some(v) => v.trim().parse().map_err(|_| {
            format!("listen: '{v}' is not an address like 0.0.0.0:{DEFAULT_HUB_PORT}")
        })?,
        None => SocketAddr::from(([0, 0, 0, 0], DEFAULT_HUB_PORT)),
    };
    let log_level = match log_level.as_deref().map(str::trim) {
        None => LevelFilter::Info,
        Some(v) => match v.to_ascii_lowercase().as_str() {
            "error" => LevelFilter::Error,
            "warn" => LevelFilter::Warn,
            "info" => LevelFilter::Info,
            "debug" => LevelFilter::Debug,
            _ => {
                return Err(format!(
                    "log level: '{v}' is not error, warn, info or debug"
                ))
            }
        },
    };
    Ok(Command::Run(Options {
        listen,
        max_rooms: match max_rooms {
            Some(v) => parse_number("max-rooms", &v)?,
            None => defaults.max_rooms,
        },
        relay_kbps: match relay_kbps {
            Some(v) => parse_number("relay-kbps", &v)?,
            None => defaults.relay_kbps,
        },
        log_level,
    }))
}

struct StderrLogger;

impl Log for StderrLogger {
    fn enabled(&self, m: &Metadata<'_>) -> bool {
        m.level() <= log::max_level()
    }

    fn log(&self, r: &Record<'_>) {
        if self.enabled(r.metadata()) {
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let level = match r.level() {
                Level::Error => "ERROR",
                Level::Warn => "WARN",
                Level::Info => "INFO",
                _ => "DEBUG",
            };
            eprintln!("{secs} {level} {}", r.args());
        }
    }

    fn flush(&self) {}
}

fn stats_line(s: &HubStats, prev: &HubStats) -> String {
    format!(
        "rooms={} links={} relayed_bytes={} relayed_packets={} relay_dropped={} rate_limited={} dropped={}",
        s.rooms,
        s.links,
        s.relayed_bytes,
        s.relayed_packets,
        s.relay_dropped - prev.relay_dropped,
        s.rate_limited - prev.rate_limited,
        s.dropped - prev.dropped,
    )
}

fn run(opts: Options) -> Result<(), String> {
    let cfg = HubConfig {
        max_rooms: opts.max_rooms,
        relay_kbps: opts.relay_kbps,
        ..HubConfig::default()
    };
    let hub = Hub::new(cfg, Duration::ZERO).map_err(|e| format!("cannot seed the hub: {e}"))?;
    let sockets =
        udp::bind(opts.listen).map_err(|e| format!("cannot listen on {}: {e}", opts.listen))?;
    let mut runner = Runner::new(hub, sockets).map_err(|e| format!("cannot start: {e}"))?;

    let addrs: Vec<String> = runner
        .local_addrs()
        .iter()
        .map(ToString::to_string)
        .collect();
    log::info!(
        "cc-hub {} listening on {} (max rooms {}, relay {} kbit/s per link)",
        env!("CARGO_PKG_VERSION"),
        addrs.join(" and "),
        opts.max_rooms,
        opts.relay_kbps
    );

    let interval = if opts.log_level >= LevelFilter::Debug {
        Duration::from_secs(10)
    } else {
        Duration::from_secs(60)
    };
    let mut last = Instant::now();
    let mut prev = HubStats::default();
    // There is no portable way to catch SIGINT or SIGTERM with the standard library alone;
    // the default action ends the process, and the hub has no state worth saving.
    let stop = AtomicBool::new(false);
    runner.run(&stop, |hub| {
        if last.elapsed() >= interval {
            last = Instant::now();
            let s = hub.stats();
            log::info!("{}", stats_line(&s, &prev));
            if s.hub_full > prev.hub_full {
                log::warn!(
                    "hub is full: {} registrations refused",
                    s.hub_full - prev.hub_full
                );
            }
            prev = s;
        }
    });
    Ok(())
}

fn main() -> ExitCode {
    let cmd = match parse_args(std::env::args().skip(1), |k| std::env::var(k).ok()) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("cc-hub: {e}\nTry 'cc-hub --help'.");
            return ExitCode::from(2);
        }
    };
    match cmd {
        Command::Help => print!("{HELP}"),
        Command::Version => println!("cc-hub {}", env!("CARGO_PKG_VERSION")),
        Command::Run(opts) => {
            if log::set_logger(&StderrLogger).is_ok() {
                log::set_max_level(opts.log_level);
            }
            if let Err(e) = run(opts) {
                log::error!("{e}");
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str], env: &[(&str, &str)]) -> Result<Command, String> {
        parse_args(args.iter().map(|s| s.to_string()), |k| {
            env.iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.to_string())
        })
    }

    fn opts(c: Command) -> Options {
        match c {
            Command::Run(o) => o,
            other => panic!("expected Run, got {other:?}"),
        }
    }

    #[test]
    fn defaults() {
        let o = opts(parse(&[], &[]).unwrap());
        assert_eq!(o.listen, "0.0.0.0:27077".parse().unwrap());
        assert_eq!(
            (o.max_rooms, o.relay_kbps, o.log_level),
            (4096, 512, LevelFilter::Info)
        );
    }

    #[test]
    fn flags_override_environment() {
        let o = opts(
            parse(
                &[
                    "--listen",
                    "[::]:9000",
                    "--max-rooms=10",
                    "--log-level",
                    "DEBUG",
                ],
                &[("CC_HUB_LISTEN", "0.0.0.0:1"), ("CC_HUB_RELAY_KBPS", "64")],
            )
            .unwrap(),
        );
        assert_eq!(o.listen, "[::]:9000".parse().unwrap());
        assert_eq!(
            (o.max_rooms, o.relay_kbps, o.log_level),
            (10, 64, LevelFilter::Debug)
        );
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse(&["--bogus"], &[]).is_err());
        assert!(parse(&["--listen"], &[]).is_err());
        assert!(parse(&["--max-rooms", "many"], &[]).is_err());
        assert!(parse(&[], &[("CC_HUB_LOG_LEVEL", "loud")]).is_err());
        assert_eq!(parse(&["--help"], &[]), Ok(Command::Help));
        assert_eq!(parse(&["-V"], &[]), Ok(Command::Version));
    }
}
