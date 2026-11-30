use crate::{CHAT_MAX, NAME_MAX};
use std::fmt;

/// Why a display string was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextError {
    /// Empty, or only whitespace.
    Empty,
    /// Longer than the byte limit.
    TooLong,
    /// Contains a control character.
    ControlChar,
    /// Contains a bidirectional override or isolate.
    BidiOverride,
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "empty after trimming",
            Self::TooLong => "too long",
            Self::ControlChar => "control character",
            Self::BidiOverride => "bidirectional override",
        })
    }
}

impl std::error::Error for TextError {}

/// Checks the rules every displayed string must meet: at most `max_bytes` bytes, no control
/// characters (below U+0020, U+007F), no bidirectional overrides (U+202A to U+202E, U+2066
/// to U+2069) and not empty after trimming. UTF-8 validity is guaranteed by `&str`.
pub fn validate_text(s: &str, max_bytes: usize) -> Result<(), TextError> {
    if s.len() > max_bytes {
        return Err(TextError::TooLong);
    }
    for c in s.chars() {
        if c < '\u{20}' || c == '\u{7F}' {
            return Err(TextError::ControlChar);
        }
        if matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}') {
            return Err(TextError::BidiOverride);
        }
    }
    if s.trim().is_empty() {
        return Err(TextError::Empty);
    }
    Ok(())
}

/// Validates a player name (1 to `NAME_MAX` bytes).
pub fn validate_name(s: &str) -> Result<(), TextError> {
    validate_text(s, NAME_MAX)
}

/// Validates chat text (1 to `CHAT_MAX` bytes).
pub fn validate_chat(s: &str) -> Result<(), TextError> {
    validate_text(s, CHAT_MAX)
}

/// Looser rule for informational strings such as the game build: may be empty, but still
/// free of control characters and overrides.
pub(crate) fn validate_info(s: &str, max_bytes: usize) -> Result<(), TextError> {
    match validate_text(s, max_bytes) {
        Err(TextError::Empty) if s.is_empty() => Ok(()),
        other => other,
    }
}
