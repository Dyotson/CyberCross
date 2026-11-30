//! Command line parsing, by hand.

use std::path::PathBuf;

use crate::motion::Pattern;

/// What the bot was asked to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Print the help text.
    Help,
    /// Print the version.
    Version,
    /// Run a session.
    Run(Options),
}

/// Host or join.
#[derive(Debug, Clone, PartialEq)]
pub enum Mode {
    /// Host a session.
    Host,
    /// Join the session of this invite.
    Join(String),
}

/// A session to run.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// Host or join.
    pub mode: Mode,
    /// Player name.
    pub name: String,
    /// Hub as `host[:port]`.
    pub hub: Option<String>,
    /// Port to listen on when hosting.
    pub port: Option<u16>,
    /// How to move.
    pub pattern: Pattern,
    /// Radius of the circle, half length of the line, distance when following.
    pub radius: Option<f32>,
    /// Speed in metres per second.
    pub speed: Option<f32>,
    /// Where to start, or the centre of the pattern.
    pub at: [f32; 3],
    /// Directory for the settings and the log; a temporary one when absent.
    pub data_dir: Option<PathBuf>,
    /// Log at debug level.
    pub debug: bool,
    /// Seconds between status lines.
    pub status_every: u32,
}

/// The help text.
pub const HELP: &str = "\
cc-bot: a headless CyberCross player for testing without the game

Usage:
  cc-bot host [options]
  cc-bot join INVITE [options]
  cc-bot --help | --version

Options:
  --name NAME         player name (default Bot)
  --hub HOST[:PORT]   hub to use: for host, the one the invite names; for join, the one
                      to use when the invite names none
  --port PORT         host only: UDP port to listen on (default: any free port)
  --pattern P         still, circle, line or follow (default: follow when joining,
                      still when hosting). follow circles around the position the
                      other player reports, which is the easy way to see a second
                      player in a real game without knowing coordinates
  --radius R          circle radius, half the line length, or the distance kept
                      when following, in metres (default 5, 5 and 3)
  --speed S           metres per second (default 3, 3 and 2.5)
  --at X,Y,Z          start position, or the centre of the pattern (default 0,0,0)
  --data-dir DIR      where cybercross.cfg and cybercross.log go (default: a
                      temporary directory that is removed on exit)
  --status SECONDS    seconds between status lines (default 5, 0 for none)
  --debug             write debug detail to the log
  -h, --help          show this text
  -V, --version       show the version

The invite is the code with its address suffix, as the game shows it:
  CODE                use the hub from --hub
  CODE@HOST[:PORT]    use this hub
  CODE#HOST[:PORT]    connect straight to the host
Quote it in a shell, because # starts a comment there.

While running, type q and Enter to leave the session cleanly. Any other line is sent
as chat. Ctrl-C ends the process at once and the others see the bot time out.

The bot reports platform headless and game patch 0, which every host accepts.
";

fn value<'a>(
    flag: &str,
    inline: Option<&'a str>,
    rest: &mut impl Iterator<Item = &'a str>,
) -> Result<&'a str, String> {
    match inline {
        Some(v) => Ok(v),
        None => rest.next().ok_or_else(|| format!("{flag} needs a value")),
    }
}

fn number(flag: &str, text: &str) -> Result<f32, String> {
    text.trim()
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("{flag}: '{text}' is not a number"))
}

/// Parses `X,Y,Z`.
pub fn parse_position(text: &str) -> Result<[f32; 3], String> {
    let parts: Vec<&str> = text.split(',').collect();
    match parts.as_slice() {
        [x, y, z] => Ok([number("--at", x)?, number("--at", y)?, number("--at", z)?]),
        _ => Err(format!("--at: '{text}' is not X,Y,Z")),
    }
}

/// Parses the arguments after the program name.
pub fn parse<I, S>(args: I) -> Result<Command, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let owned: Vec<String> = args.into_iter().map(|s| s.as_ref().to_owned()).collect();
    let mut it = owned.iter().map(String::as_str);
    let Some(first) = it.next() else {
        return Err("a command is needed: host or join".to_owned());
    };
    let mut mode = match first {
        "-h" | "--help" | "help" => return Ok(Command::Help),
        "-V" | "--version" => return Ok(Command::Version),
        "host" => Mode::Host,
        "join" => Mode::Join(String::new()),
        other => return Err(format!("unknown command '{other}'")),
    };
    let mut o = Options {
        mode: Mode::Host,
        name: "Bot".to_owned(),
        hub: None,
        port: None,
        pattern: Pattern::Follow,
        radius: None,
        speed: None,
        at: [0.0; 3],
        data_dir: None,
        debug: false,
        status_every: 5,
    };
    let mut pattern: Option<Pattern> = None;
    let mut invite: Option<String> = None;
    while let Some(arg) = it.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v)),
            _ => (arg, None),
        };
        match flag {
            "-h" | "--help" => return Ok(Command::Help),
            "-V" | "--version" => return Ok(Command::Version),
            "--name" => o.name = value(flag, inline, &mut it)?.to_owned(),
            "--hub" => o.hub = Some(value(flag, inline, &mut it)?.to_owned()),
            "--port" => {
                let v = value(flag, inline, &mut it)?;
                o.port = Some(
                    v.parse()
                        .map_err(|_| format!("--port: '{v}' is not a port"))?,
                );
            }
            "--pattern" => {
                let v = value(flag, inline, &mut it)?;
                pattern = Some(Pattern::parse(v).ok_or_else(|| {
                    format!("--pattern: '{v}' is not still, circle, line or follow")
                })?);
            }
            "--radius" => {
                let r = number(flag, value(flag, inline, &mut it)?)?;
                if !(0.5..=1000.0).contains(&r) {
                    return Err("--radius must be between 0.5 and 1000".to_owned());
                }
                o.radius = Some(r);
            }
            "--speed" => {
                let s = number(flag, value(flag, inline, &mut it)?)?;
                if !(0.0..=30.0).contains(&s) {
                    return Err("--speed must be between 0 and 30".to_owned());
                }
                o.speed = Some(s);
            }
            "--at" => o.at = parse_position(value(flag, inline, &mut it)?)?,
            "--data-dir" => o.data_dir = Some(PathBuf::from(value(flag, inline, &mut it)?)),
            "--status" => {
                let v = value(flag, inline, &mut it)?;
                o.status_every = v
                    .parse()
                    .map_err(|_| format!("--status: '{v}' is not a number of seconds"))?;
            }
            "--debug" => o.debug = true,
            f if f.starts_with('-') && f.len() > 1 => return Err(format!("unknown option '{f}'")),
            positional => {
                if matches!(mode, Mode::Join(_)) && invite.is_none() {
                    invite = Some(positional.to_owned());
                } else {
                    return Err(format!("unexpected argument '{positional}'"));
                }
            }
        }
    }
    if let Mode::Join(_) = mode {
        let invite = invite.ok_or_else(|| "join needs an invite".to_owned())?;
        mode = Mode::Join(invite);
    }
    o.pattern = pattern.unwrap_or(match mode {
        Mode::Host => Pattern::Still,
        Mode::Join(_) => Pattern::Follow,
    });
    if matches!(mode, Mode::Join(_)) && o.port.is_some() {
        return Err("--port only applies to host".to_owned());
    }
    o.mode = mode;
    Ok(Command::Run(o))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> Result<Command, String> {
        parse(args.iter().copied())
    }

    fn opts(args: &[&str]) -> Options {
        match run(args).unwrap() {
            Command::Run(o) => o,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn help_and_version() {
        assert_eq!(run(&["--help"]), Ok(Command::Help));
        assert_eq!(run(&["-h"]), Ok(Command::Help));
        assert_eq!(run(&["host", "--help"]), Ok(Command::Help));
        assert_eq!(run(&["--version"]), Ok(Command::Version));
        assert!(HELP.contains("cc-bot host") && HELP.contains("--pattern"));
    }

    #[test]
    fn host_defaults_and_flags() {
        let o = opts(&["host"]);
        assert_eq!(o.mode, Mode::Host);
        assert_eq!(o.pattern, Pattern::Still);
        assert_eq!(o.name, "Bot");
        assert_eq!(o.port, None);
        let o = opts(&[
            "host",
            "--name",
            "Ana",
            "--hub=hub.example.org:4000",
            "--port",
            "27078",
        ]);
        assert_eq!(o.name, "Ana");
        assert_eq!(o.hub.as_deref(), Some("hub.example.org:4000"));
        assert_eq!(o.port, Some(27078));
    }

    #[test]
    fn join_takes_an_invite_and_follows_by_default() {
        let o = opts(&[
            "join",
            "AAAAA-BBBBB-CCCCC-DDDDD#1.2.3.4",
            "--at",
            "1,2.5,-3",
        ]);
        assert_eq!(
            o.mode,
            Mode::Join("AAAAA-BBBBB-CCCCC-DDDDD#1.2.3.4".to_owned())
        );
        assert_eq!(o.pattern, Pattern::Follow);
        assert_eq!(o.at, [1.0, 2.5, -3.0]);
        let o = opts(&[
            "join",
            "--pattern",
            "circle",
            "X",
            "--radius",
            "7",
            "--speed=4",
        ]);
        assert_eq!(o.mode, Mode::Join("X".to_owned()));
        assert_eq!(
            (o.pattern, o.radius, o.speed),
            (Pattern::Circle, Some(7.0), Some(4.0))
        );
    }

    #[test]
    fn mistakes_are_explained() {
        assert!(run(&[]).unwrap_err().contains("host or join"));
        assert!(run(&["fly"]).unwrap_err().contains("unknown command"));
        assert!(run(&["join"]).unwrap_err().contains("invite"));
        assert!(run(&["join", "A", "B"]).unwrap_err().contains("unexpected"));
        assert!(run(&["host", "extra"]).unwrap_err().contains("unexpected"));
        assert!(run(&["host", "--name"])
            .unwrap_err()
            .contains("needs a value"));
        assert!(run(&["host", "--port", "99999"])
            .unwrap_err()
            .contains("not a port"));
        assert!(run(&["host", "--pattern", "spin"])
            .unwrap_err()
            .contains("--pattern"));
        assert!(run(&["host", "--radius", "0"])
            .unwrap_err()
            .contains("--radius"));
        assert!(run(&["host", "--radius", "NaN"])
            .unwrap_err()
            .contains("not a number"));
        assert!(run(&["host", "--speed", "-1"])
            .unwrap_err()
            .contains("--speed"));
        assert!(run(&["host", "--at", "1,2"]).unwrap_err().contains("X,Y,Z"));
        assert!(run(&["host", "--bogus"])
            .unwrap_err()
            .contains("unknown option"));
        assert!(run(&["join", "A", "--port", "1"])
            .unwrap_err()
            .contains("only applies to host"));
    }
}
