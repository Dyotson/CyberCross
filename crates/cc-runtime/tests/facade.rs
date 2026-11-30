//! The `log` macros of the other crates end up in the log file. This has its own test
//! binary because the facade is process-wide and every client installs itself on it.

use std::fs;
use std::sync::Arc;

use cc_runtime::logger::{self, Level, Logger};

#[test]
fn the_log_facade_routes_the_log_macros_of_other_crates() {
    let dir = std::env::temp_dir().join(format!("cc-runtime-facade-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cybercross.log");
    let log = Arc::new(Logger::open(&path, Level::Info, logger::DEFAULT_MAX_BYTES));
    logger::install(&log);
    log::info!("through the facade {}", 42);
    log::debug!("below the level");
    logger::uninstall(&log);
    log::info!("after uninstall");
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("through the facade 42"), "{text}");
    assert!(!text.contains("below the level") && !text.contains("after uninstall"));
    let _ = fs::remove_dir_all(&dir);
}
