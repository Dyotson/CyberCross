//! The functions of `cybercross_core.h`, each a thin call into the one global [`Shell`].
//!
//! They are `unsafe` in Rust because they take raw pointers; C callers see plain functions.
//! The header says what each does. Panics never cross this boundary: the shell catches
//! them.

use std::ffi::c_char;

use crate::shell::Shell;

/// The core of this process. The game uses one.
static SHELL: Shell = Shell::new();

/// `cc_abi_version`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_abi_version() -> u32 {
    SHELL.abi_version()
}

/// `cc_version`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_version(buf: *mut c_char, cap: u32) -> u32 {
    unsafe { SHELL.version(buf, cap) }
}

/// `cc_init`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_init(
    data_dir: *const c_char,
    platform: u32,
    game_patch: u32,
    game_build: *const c_char,
) -> i32 {
    unsafe { SHELL.init(data_dir, platform, game_patch, game_build) }
}

/// `cc_shutdown`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_shutdown() {
    SHELL.shutdown();
}

/// `cc_config_get`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_config_get(key: *const c_char, buf: *mut c_char, cap: u32) -> u32 {
    unsafe { SHELL.config_get(key, buf, cap) }
}

/// `cc_config_set`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_config_set(key: *const c_char, value: *const c_char) -> i32 {
    unsafe { SHELL.config_set(key, value) }
}

/// `cc_host`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_host() -> i32 {
    SHELL.host()
}

/// `cc_join`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_join(invite: *const c_char) -> i32 {
    unsafe { SHELL.join(invite) }
}

/// `cc_leave`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_leave() {
    SHELL.leave();
}

/// `cc_state`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_state() -> i32 {
    SHELL.state()
}

/// `cc_last_error`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_last_error() -> i32 {
    SHELL.last_error()
}

/// `cc_invite`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_invite(buf: *mut c_char, cap: u32) -> u32 {
    unsafe { SHELL.invite(buf, cap) }
}

/// `cc_local_id`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_local_id() -> u32 {
    SHELL.local_id()
}

/// `cc_stat_u32`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_stat_u32(which: u32) -> u32 {
    SHELL.stat_u32(which)
}

/// `cc_frame`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_frame(dt: f32) -> u32 {
    SHELL.frame(dt)
}

/// `cc_local_f32`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_local_f32(field: u32, value: f32) {
    SHELL.local_f32(field, value);
}

/// `cc_local_u32`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_local_u32(field: u32, value: u32) {
    SHELL.local_u32(field, value);
}

/// `cc_local_u64`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_local_u64(field: u32, value: u64) {
    SHELL.local_u64(field, value);
}

/// `cc_local_commit`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_local_commit() {
    SHELL.local_commit();
}

/// `cc_remote_count`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_remote_count() -> u32 {
    SHELL.remote_count()
}

/// `cc_remote_id_at`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_remote_id_at(index: u32) -> u32 {
    SHELL.remote_id_at(index)
}

/// `cc_remote_select`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_remote_select(id: u32) -> i32 {
    SHELL.remote_select(id)
}

/// `cc_remote_f32`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_remote_f32(field: u32) -> f32 {
    SHELL.remote_f32(field)
}

/// `cc_remote_u32`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_remote_u32(field: u32) -> u32 {
    SHELL.remote_u32(field)
}

/// `cc_remote_u64`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_remote_u64(field: u32) -> u64 {
    SHELL.remote_u64(field)
}

/// `cc_remote_str`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_remote_str(field: u32, buf: *mut c_char, cap: u32) -> u32 {
    unsafe { SHELL.remote_str(field, buf, cap) }
}

/// `cc_event_next`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_event_next() -> i32 {
    SHELL.event_next()
}

/// `cc_event_u32`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_event_u32(slot: u32) -> u32 {
    SHELL.event_u32(slot)
}

/// `cc_event_u64`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_event_u64(slot: u32) -> u64 {
    SHELL.event_u64(slot)
}

/// `cc_event_f32`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_event_f32(slot: u32) -> f32 {
    SHELL.event_f32(slot)
}

/// `cc_event_str`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_event_str(buf: *mut c_char, cap: u32) -> u32 {
    unsafe { SHELL.event_str(buf, cap) }
}

/// `cc_send_begin`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_send_begin(kind: i32) {
    SHELL.send_begin(kind);
}

/// `cc_send_u32`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_send_u32(slot: u32, value: u32) {
    SHELL.send_u32(slot, value);
}

/// `cc_send_u64`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_send_u64(slot: u32, value: u64) {
    SHELL.send_u64(slot, value);
}

/// `cc_send_f32`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_send_f32(slot: u32, value: f32) {
    SHELL.send_f32(slot, value);
}

/// `cc_send_str`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_send_str(text: *const c_char) {
    unsafe { SHELL.send_str(text) };
}

/// `cc_send_commit`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_send_commit() -> i32 {
    SHELL.send_commit()
}

/// `cc_clipboard_get`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_clipboard_get(buf: *mut c_char, cap: u32) -> u32 {
    unsafe { SHELL.clipboard_get(buf, cap) }
}

/// `cc_clipboard_set`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_clipboard_set(text: *const c_char) -> i32 {
    unsafe { SHELL.clipboard_set(text) }
}

/// `cc_log`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_log(level: u32, text: *const c_char) {
    unsafe { SHELL.log(level, text) };
}

/// `cc_error_text`.
///
/// # Safety
///
/// Pointers must follow the rules in `cybercross_core.h`: strings are NUL terminated, and an
/// output buffer is writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn cc_error_text(code: i32, buf: *mut c_char, cap: u32) -> u32 {
    unsafe { SHELL.error_text(code, buf, cap) }
}
