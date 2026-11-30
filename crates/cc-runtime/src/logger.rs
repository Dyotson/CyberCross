//! The log file, `cybercross.log` in the data directory.
//!
//! Lines carry a UTC timestamp, a level and a target. The file is capped: when a line would
//! push it past the limit the file moves to `cybercross.log.1` (replacing an older one) and
//! a fresh file starts, so at most twice the cap stays on disk. Logging never fails the
//! caller; a file that cannot be opened is retried now and then.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Size at which the log file rotates.
pub const DEFAULT_MAX_BYTES: u64 = 256 * 1024;

const MAX_LINE: usize = 2000;
const REOPEN_AFTER: Duration = Duration::from_secs(5);

/// How much detail goes to the file. The numbers are the `level` argument of `cc_log`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// Something failed.
    Error = 0,
    /// Something unexpected that the core worked around.
    Warn = 1,
    /// Normal progress: sessions starting and ending, players joining.
    Info = 2,
    /// Details for diagnosis, including other players' network addresses.
    Debug = 3,
}

impl Level {
    /// The level for a `cc_log` number; anything above 3 means debug.
    pub fn from_number(n: u32) -> Level {
        match n {
            0 => Level::Error,
            1 => Level::Warn,
            2 => Level::Info,
            _ => Level::Debug,
        }
    }

    /// Parses `error`, `warn`, `info` or `debug`, ignoring case.
    pub fn parse(s: &str) -> Option<Level> {
        match s.trim().to_ascii_lowercase().as_str() {
            "error" => Some(Level::Error),
            "warn" | "warning" => Some(Level::Warn),
            "info" => Some(Level::Info),
            "debug" => Some(Level::Debug),
            _ => None,
        }
    }

    /// The name used in the config file and in log lines.
    pub fn name(self) -> &'static str {
        match self {
            Level::Error => "error",
            Level::Warn => "warn",
            Level::Info => "info",
            Level::Debug => "debug",
        }
    }

    fn from_u8(n: u8) -> Level {
        Level::from_number(u32::from(n))
    }

    fn filter(self) -> log::LevelFilter {
        match self {
            Level::Error => log::LevelFilter::Error,
            Level::Warn => log::LevelFilter::Warn,
            Level::Info => log::LevelFilter::Info,
            Level::Debug => log::LevelFilter::Debug,
        }
    }
}

struct Inner {
    path: PathBuf,
    rotated: PathBuf,
    file: Option<File>,
    size: u64,
    max: u64,
    failed_at: Option<Instant>,
}

impl Inner {
    fn open(&mut self) {
        match OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
        {
            Ok(f) => {
                self.size = f.metadata().map(|m| m.len()).unwrap_or(0);
                self.file = Some(f);
                self.failed_at = None;
            }
            Err(_) => {
                self.file = None;
                self.failed_at = Some(Instant::now());
            }
        }
    }

    fn rotate(&mut self) {
        self.file = None;
        // Windows refuses to rename over an existing file.
        let _ = fs::remove_file(&self.rotated);
        if fs::rename(&self.path, &self.rotated).is_err() {
            let _ = fs::remove_file(&self.path);
        }
        self.open();
        self.size = 0;
    }

    fn write_line(&mut self, line: &str) {
        if self.file.is_none() {
            if self.failed_at.is_some_and(|t| t.elapsed() < REOPEN_AFTER) {
                return;
            }
            self.open();
        }
        let len = line.len() as u64;
        if self.size > 0 && self.size + len > self.max {
            self.rotate();
        }
        let Some(file) = self.file.as_mut() else {
            return;
        };
        match file.write_all(line.as_bytes()) {
            Ok(()) => self.size += len,
            Err(_) => {
                self.file = None;
                self.failed_at = Some(Instant::now());
            }
        }
    }
}

/// A size-capped log file.
pub struct Logger {
    inner: Mutex<Inner>,
    level: AtomicU8,
}

impl Logger {
    /// Opens `path` for appending. A file that cannot be opened is not an error; lines are
    /// dropped until it can be.
    pub fn open(path: &Path, level: Level, max_bytes: u64) -> Logger {
        let mut rotated = path.as_os_str().to_owned();
        rotated.push(".1");
        let mut inner = Inner {
            path: path.to_owned(),
            rotated: PathBuf::from(rotated),
            file: None,
            size: 0,
            max: max_bytes.max(1024),
            failed_at: None,
        };
        inner.open();
        Logger {
            inner: Mutex::new(inner),
            level: AtomicU8::new(level as u8),
        }
    }

    /// The most detailed level that is written.
    pub fn level(&self) -> Level {
        Level::from_u8(self.level.load(Ordering::Relaxed))
    }

    /// Changes the level.
    pub fn set_level(&self, level: Level) {
        self.level.store(level as u8, Ordering::Relaxed);
    }

    /// Whether a line at `level` would be written.
    pub fn enabled(&self, level: Level) -> bool {
        level <= self.level()
    }

    /// Appends one line. Line breaks and control characters in `msg` become spaces, so one
    /// call is always one line.
    pub fn log(&self, level: Level, target: &str, msg: &str) {
        if !self.enabled(level) {
            return;
        }
        let mut line = String::with_capacity(msg.len().min(MAX_LINE) + 48);
        line.push_str(&timestamp(SystemTime::now()));
        line.push(' ');
        line.push_str(match level {
            Level::Error => "ERROR",
            Level::Warn => "WARN ",
            Level::Info => "INFO ",
            Level::Debug => "DEBUG",
        });
        line.push_str(" [");
        line.push_str(target);
        line.push_str("] ");
        for c in msg.chars().take(MAX_LINE) {
            line.push(if c.is_control() { ' ' } else { c });
        }
        line.push('\n');
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .write_line(&line);
    }
}

/// `YYYY-MM-DD HH:MM:SS.mmm` in UTC.
pub fn timestamp(t: SystemTime) -> String {
    let since = t.duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO);
    let secs = since.as_secs() as i64;
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    let rem = secs.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}.{:03}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60,
        since.subsec_millis()
    )
}

/// Days since 1970-01-01 to a proleptic Gregorian date.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

static SINK: RwLock<Option<Arc<Logger>>> = RwLock::new(None);

struct Facade;

static FACADE: Facade = Facade;

impl log::Log for Facade {
    fn enabled(&self, meta: &log::Metadata<'_>) -> bool {
        SINK.read()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|l| l.enabled(level_of(meta.level())))
    }

    fn log(&self, record: &log::Record<'_>) {
        let guard = SINK.read().unwrap_or_else(PoisonError::into_inner);
        if let Some(l) = guard.as_ref() {
            let level = level_of(record.level());
            if l.enabled(level) {
                l.log(level, record.target(), &record.args().to_string());
            }
        }
    }

    fn flush(&self) {}
}

fn level_of(l: log::Level) -> Level {
    match l {
        log::Level::Error => Level::Error,
        log::Level::Warn => Level::Warn,
        log::Level::Info => Level::Info,
        log::Level::Debug | log::Level::Trace => Level::Debug,
    }
}

/// Routes the `log` macros of this process, which the other CyberCross crates use, to
/// `logger`. A later call replaces the target. If another logger was installed first by the
/// host process, the call does nothing.
pub fn install(logger: &Arc<Logger>) {
    *SINK.write().unwrap_or_else(PoisonError::into_inner) = Some(logger.clone());
    // Fails when this facade is already installed, which is fine: only the sink changes.
    let _ = log::set_logger(&FACADE);
    log::set_max_level(logger.level().filter());
}

/// Stops routing the `log` macros to `logger` if it is the current target.
pub fn uninstall(logger: &Arc<Logger>) {
    let mut sink = SINK.write().unwrap_or_else(PoisonError::into_inner);
    if sink.as_ref().is_some_and(|l| Arc::ptr_eq(l, logger)) {
        *sink = None;
    }
}

/// Adjusts the verbosity of the `log` macros after the level of the current target changed.
pub fn refresh_max_level(logger: &Arc<Logger>) {
    log::set_max_level(logger.level().filter());
}
