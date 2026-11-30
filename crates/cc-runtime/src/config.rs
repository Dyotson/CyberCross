//! `cybercross.cfg`: plain `key = value` lines.
//!
//! The file is read by hand and written back line by line, so comments, blank lines and keys
//! this build does not know survive a rewrite untouched. Values are checked when they are
//! set; a bad value in a hand-edited file is reported and replaced by the default for this
//! run, but its line stays as it was until the key is set again.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use cc_session::abi;
use cc_wire::{split_host_port, validate_name, SettingsFlags, DEFAULT_GAME_PORT, DEFAULT_HUB_PORT};

use crate::logger::Level;

/// Player name.
pub const KEY_NAME: &str = "name";
/// Default hub, `host[:port]`, or empty for none.
pub const KEY_HUB: &str = "hub";
/// UDP port a host listens on, 0 for any.
pub const KEY_PORT: &str = "port";
/// Body type: 0 unknown, 1 masculine, 2 feminine.
pub const KEY_BODY: &str = "body";
/// Requested character record, a decimal TweakDB id.
pub const KEY_RECORD: &str = "record";
/// Session settings flags a hosted session starts with.
pub const KEY_SETTINGS: &str = "settings";
/// Log verbosity: `error`, `warn`, `info` or `debug`.
pub const KEY_LOG_LEVEL: &str = "log_level";
/// Random per-installation id; created on first run and not reachable through the C
/// interface.
pub const KEY_INSTALL_ID: &str = "install_id";

/// File name inside the data directory.
pub const FILE_NAME: &str = "cybercross.cfg";

const KNOWN: [&str; 7] = [
    KEY_NAME,
    KEY_HUB,
    KEY_PORT,
    KEY_BODY,
    KEY_RECORD,
    KEY_SETTINGS,
    KEY_LOG_LEVEL,
];

const HEADER: &str = "\
# CyberCross settings. One \"key = value\" per line; lines starting with # are ignored.
#
# name       player name shown to the others, 1 to 24 characters
# hub        hub used when an invite names none, as host or host:port; empty for none
# port       UDP port a hosted session listens on; 0 picks a free one
# body       0 unknown, 1 masculine, 2 feminine
# record     TweakDB id of the character to be shown as, decimal; 0 for the default
# settings   flags a hosted session starts with: 1 friendly fire, 2 host clock
# log_level  error, warn, info or debug
# install_id identifies this installation to hosts you join; do not share it";

/// The settings, parsed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Values {
    /// Player name.
    pub name: String,
    /// Default hub, empty for none.
    pub hub: String,
    /// UDP port to listen on, 0 for any.
    pub port: u16,
    /// Body type, 0 to 2.
    pub body: u8,
    /// Requested character record, 0 for the default.
    pub record: u64,
    /// Session settings flags.
    pub settings: u32,
    /// Log verbosity.
    pub log_level: Level,
    /// Installation id.
    pub install_id: [u8; 16],
}

impl Default for Values {
    fn default() -> Self {
        Values {
            name: "V".to_owned(),
            hub: String::new(),
            port: DEFAULT_GAME_PORT,
            body: 0,
            record: 0,
            settings: SettingsFlags::HOST_CLOCK.bits(),
            log_level: Level::Info,
            install_id: [0; 16],
        }
    }
}

#[derive(Clone, Debug)]
enum Line {
    /// A comment, a blank line or anything that is not `key = value`.
    Text(String),
    Entry {
        key: String,
        value: String,
        /// The original text, kept while the entry is unchanged.
        raw: Option<String>,
    },
}

/// The configuration file in memory.
#[derive(Clone, Debug)]
pub struct Config {
    path: Option<PathBuf>,
    lines: Vec<Line>,
    values: Values,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<[u8; 16]> {
    if s.len() != 32 || !s.is_ascii() {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

/// Checks `value` for `key` and returns the text to store.
fn normalise(key: &str, value: &str) -> Result<String, i32> {
    let value = value.trim();
    let bad = abi::ERR_BAD_ARGUMENT;
    match key {
        KEY_NAME => {
            validate_name(value).map_err(|_| abi::ERR_BAD_NAME)?;
            Ok(value.to_owned())
        }
        KEY_HUB => {
            if !value.is_empty() {
                split_host_port(value, DEFAULT_HUB_PORT).map_err(|_| bad)?;
            }
            Ok(value.to_owned())
        }
        KEY_PORT => value.parse::<u16>().map(|v| v.to_string()).map_err(|_| bad),
        KEY_BODY => match value.parse::<u8>() {
            Ok(v) if v <= 2 => Ok(v.to_string()),
            _ => Err(bad),
        },
        KEY_RECORD => value.parse::<u64>().map(|v| v.to_string()).map_err(|_| bad),
        KEY_SETTINGS => match value.parse::<u32>() {
            Ok(v) if SettingsFlags::from_bits(v).is_some() => Ok(v.to_string()),
            _ => Err(bad),
        },
        KEY_LOG_LEVEL => Level::parse(value).map(|l| l.name().to_owned()).ok_or(bad),
        _ => Err(bad),
    }
}

fn apply(v: &mut Values, key: &str, normal: &str) {
    match key {
        KEY_NAME => v.name = normal.to_owned(),
        KEY_HUB => v.hub = normal.to_owned(),
        KEY_PORT => v.port = normal.parse().unwrap_or(v.port),
        KEY_BODY => v.body = normal.parse().unwrap_or(v.body),
        KEY_RECORD => v.record = normal.parse().unwrap_or(v.record),
        KEY_SETTINGS => v.settings = normal.parse().unwrap_or(v.settings),
        KEY_LOG_LEVEL => v.log_level = Level::parse(normal).unwrap_or(v.log_level),
        _ => {}
    }
}

impl Config {
    /// Parses file contents without a backing file. Problems with known keys are returned
    /// as messages; the keys involved keep their defaults.
    pub fn parse(text: &str) -> (Config, Vec<String>) {
        let mut lines = Vec::new();
        for raw in text.lines() {
            let t = raw.trim();
            let entry = if t.is_empty() || t.starts_with('#') || t.starts_with(';') {
                None
            } else {
                t.split_once('=')
            };
            lines.push(match entry {
                Some((k, v)) if !k.trim().is_empty() => Line::Entry {
                    key: k.trim().to_ascii_lowercase(),
                    value: v.trim().to_owned(),
                    raw: Some(raw.to_owned()),
                },
                _ => Line::Text(raw.to_owned()),
            });
        }
        let mut cfg = Config {
            path: None,
            lines,
            values: Values::default(),
        };
        let warnings = cfg.reload_values();
        (cfg, warnings)
    }

    fn reload_values(&mut self) -> Vec<String> {
        let mut warnings = Vec::new();
        let mut v = Values::default();
        for line in &self.lines {
            let Line::Entry { key, value, .. } = line else {
                continue;
            };
            if key == KEY_INSTALL_ID {
                match unhex(value) {
                    Some(id) => v.install_id = id,
                    None => warnings.push("install_id is not 32 hex digits".to_owned()),
                }
            } else if KNOWN.contains(&key.as_str()) {
                match normalise(key, value) {
                    Ok(n) => apply(&mut v, key, &n),
                    Err(_) => warnings.push(format!("ignored the value of {key} in {FILE_NAME}")),
                }
            }
        }
        self.values = v;
        warnings
    }

    /// Loads `dir/cybercross.cfg`, creating the file with the defaults and a new install
    /// id when it does not exist or has no valid id. Returns the configuration and
    /// messages for the log; a directory that cannot be written is one of them, and the
    /// settings then live in memory only.
    pub fn load(dir: &Path) -> (Config, Vec<String>) {
        let path = dir.join(FILE_NAME);
        let mut messages = Vec::new();
        // A file in another encoding is still read, so it is neither lost nor replaced.
        let mut readable = true;
        let text = match fs::read(&path) {
            Ok(b) => String::from_utf8_lossy(&b).into_owned(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => {
                messages.push(format!("cannot read {FILE_NAME}: {e}"));
                readable = false;
                String::new()
            }
        };
        let fresh = text.trim().is_empty();
        let (mut cfg, warnings) = Config::parse(&text);
        messages.extend(warnings);
        cfg.path = Some(path);
        let mut dirty = false;
        if fresh {
            let mut lines = vec![Line::Text(HEADER.to_owned()), Line::Text(String::new())];
            let d = Values::default();
            for (k, v) in [
                (KEY_NAME, d.name.clone()),
                (KEY_HUB, d.hub.clone()),
                (KEY_PORT, d.port.to_string()),
                (KEY_BODY, d.body.to_string()),
                (KEY_RECORD, d.record.to_string()),
                (KEY_SETTINGS, d.settings.to_string()),
            ] {
                lines.push(Line::Entry {
                    key: k.to_owned(),
                    value: v,
                    raw: None,
                });
            }
            cfg.lines = lines;
            dirty = true;
        }
        if cfg.values.install_id == [0; 16] {
            let mut id = [0u8; 16];
            if getrandom::getrandom(&mut id).is_err() {
                // Without a random source the id only has to differ between installations.
                let t = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos());
                id = t.to_le_bytes();
            }
            cfg.values.install_id = id;
            cfg.put(KEY_INSTALL_ID, hex(&id));
            dirty = true;
        }
        // A file that exists but cannot be read is never written over.
        if dirty && readable {
            if let Err(e) = fs::create_dir_all(dir).and_then(|()| cfg.save()) {
                messages.push(format!("cannot write {FILE_NAME}: {e}"));
            }
        }
        (cfg, messages)
    }

    /// The parsed settings.
    pub fn values(&self) -> &Values {
        &self.values
    }

    /// The value of a key as `cc_config_get` shows it, or `None` for keys that are not
    /// available through the C interface (the install id and unknown keys).
    pub fn get(&self, key: &str) -> Option<String> {
        let v = &self.values;
        Some(match key.trim().to_ascii_lowercase().as_str() {
            KEY_NAME => v.name.clone(),
            KEY_HUB => v.hub.clone(),
            KEY_PORT => v.port.to_string(),
            KEY_BODY => v.body.to_string(),
            KEY_RECORD => v.record.to_string(),
            KEY_SETTINGS => v.settings.to_string(),
            KEY_LOG_LEVEL => v.log_level.name().to_owned(),
            _ => return None,
        })
    }

    /// Validates and stores a value, then writes the file. Returns `Ok(true)` when the
    /// file was written and `Ok(false)` when only the in-memory value changed because the
    /// file could not be written. The error is the `CC_ERR_*` code: `BAD_NAME` for a
    /// name that breaks the rules, `BAD_ARGUMENT` for the rest, including unknown keys.
    pub fn set(&mut self, key: &str, value: &str) -> Result<bool, i32> {
        let key = key.trim().to_ascii_lowercase();
        if !KNOWN.contains(&key.as_str()) {
            return Err(abi::ERR_BAD_ARGUMENT);
        }
        let normal = normalise(&key, value)?;
        apply(&mut self.values, &key, &normal);
        self.put(&key, normal);
        Ok(self.save().is_ok())
    }

    /// Replaces the first entry for `key`, drops later duplicates, or appends the key.
    fn put(&mut self, key: &str, value: String) {
        let mut found = false;
        self.lines.retain_mut(|line| match line {
            Line::Entry {
                key: k,
                value: v,
                raw,
            } if k == key => {
                if found {
                    return false;
                }
                found = true;
                if *v != value {
                    v.clone_from(&value);
                    *raw = None;
                }
                true
            }
            _ => true,
        });
        if !found {
            self.lines.push(Line::Entry {
                key: key.to_owned(),
                value,
                raw: None,
            });
        }
    }

    /// The file contents.
    pub fn render(&self) -> String {
        let mut out = String::new();
        for line in &self.lines {
            match line {
                Line::Text(t) => out.push_str(t),
                Line::Entry { raw: Some(r), .. } => out.push_str(r),
                Line::Entry { key, value, .. } => {
                    out.push_str(key);
                    out.push_str(" = ");
                    out.push_str(value);
                }
            }
            out.push('\n');
        }
        out
    }

    fn save(&self) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        fs::write(&tmp, self.render())?;
        fs::rename(&tmp, path).inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })
    }
}
