//! System clipboard text, for "copy invite" and "join from clipboard".
//!
//! Only the Windows and macOS targets have a real implementation (the Windows one also
//! serves the game under Wine and Proton). Everywhere else the clipboard is reported as
//! unavailable, which keeps the Linux build and its tests free of GUI libraries.

/// Longest text returned from the clipboard, in bytes. An invite is far shorter; the limit
/// keeps a huge clipboard from being copied into a script string.
pub const MAX_BYTES: usize = 4096;

/// The clipboard text, empty when it holds none or no clipboard is available.
pub fn get() -> String {
    let mut text = platform::get().unwrap_or_default();
    if text.len() > MAX_BYTES {
        let mut end = MAX_BYTES;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

/// Replaces the clipboard text. Returns false when that is not possible.
pub fn set(text: &str) -> bool {
    platform::set(text)
}

/// Whether this build can reach a system clipboard.
pub const AVAILABLE: bool = platform::AVAILABLE;

#[cfg(any(windows, target_os = "macos"))]
mod platform {
    pub const AVAILABLE: bool = true;

    pub fn get() -> Option<String> {
        arboard::Clipboard::new().ok()?.get_text().ok()
    }

    pub fn set(text: &str) -> bool {
        arboard::Clipboard::new()
            .and_then(|mut c| c.set_text(text.to_owned()))
            .is_ok()
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    pub const AVAILABLE: bool = false;

    pub fn get() -> Option<String> {
        None
    }

    pub fn set(_text: &str) -> bool {
        false
    }
}
