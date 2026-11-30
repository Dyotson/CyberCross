//! The string conventions of the C interface, in one place.
//!
//! Inputs are NUL-terminated UTF-8 and are never trusted to be valid: bad sequences become
//! U+FFFD. Outputs go into a caller buffer; the return value is always the full length in
//! bytes without the NUL, and at most `cap - 1` bytes plus a NUL are written. A NULL buffer
//! or a capacity of zero only measures.

use std::borrow::Cow;
use std::ffi::{c_char, CStr};

/// Reads a NUL-terminated string. A NULL pointer reads as the empty string.
///
/// # Safety
///
/// `ptr` must be NULL or point to a NUL-terminated byte string that stays readable for the
/// duration of the call.
pub unsafe fn read(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    // SAFETY: the caller guarantees a readable, NUL-terminated string.
    let bytes = unsafe { CStr::from_ptr(ptr) }.to_bytes();
    String::from_utf8_lossy(bytes).into_owned()
}

/// Writes `text` into `buf` and returns its full length in bytes.
///
/// Text that would be cut inside a multi-byte character is cut before it, so the output is
/// always valid UTF-8. A NUL inside the text becomes a space, since the receiver would stop
/// reading there.
///
/// # Safety
///
/// If `buf` is not NULL and `cap` is not 0, `buf` must be valid for writes of `cap` bytes.
pub unsafe fn write(text: &str, buf: *mut c_char, cap: u32) -> u32 {
    let text: Cow<'_, str> = if text.contains('\0') {
        Cow::Owned(text.replace('\0', " "))
    } else {
        Cow::Borrowed(text)
    };
    let full = u32::try_from(text.len()).unwrap_or(u32::MAX);
    if buf.is_null() || cap == 0 {
        return full;
    }
    let room = usize::try_from(cap - 1).unwrap_or(usize::MAX);
    let mut n = text.len().min(room);
    while !text.is_char_boundary(n) {
        n -= 1;
    }
    let mut out = Vec::with_capacity(n + 1);
    out.extend_from_slice(text.as_bytes().get(..n).unwrap_or(&[]));
    out.push(0);
    // SAFETY: the caller guarantees `cap` writable bytes at `buf`, and `n + 1 <= cap`.
    unsafe { std::ptr::copy_nonoverlapping(out.as_ptr(), buf.cast::<u8>(), n + 1) };
    full
}
