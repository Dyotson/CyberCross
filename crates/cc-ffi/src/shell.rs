//! The C functions as methods of a [`Shell`], which holds at most one
//! [`cc_runtime::Client`].
//!
//! The exported functions in `exports.rs` call the methods on one global shell. Keeping the
//! logic here, per instance, lets tests run several shells in one process and drive
//! sessions through the same code the game uses.
//!
//! Every method catches panics: a panic becomes the failure value of the function and
//! records `CC_ERR_INTERNAL`. Before `init` succeeds every method does nothing and returns
//! 0, apart from the three that need no state (`abi_version`, `version`, `error_text`).

use std::ffi::c_char;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use cc_runtime::{abi, Client, ClientParams, NetOptions};

use crate::strings;

/// One core, or none before `init`.
pub struct Shell {
    client: Mutex<Option<Client>>,
    options: Mutex<Option<NetOptions>>,
    /// An internal failure recorded while there was no client to hold it.
    error: AtomicI32,
}

impl Default for Shell {
    fn default() -> Self {
        Shell::new()
    }
}

impl Shell {
    /// A shell that has not been initialised.
    pub const fn new() -> Shell {
        Shell {
            client: Mutex::new(None),
            options: Mutex::new(None),
            error: AtomicI32::new(0),
        }
    }

    /// Replaces the socket options used by the next `init`. The game never calls this; tests
    /// use it to keep sessions on the loopback interface.
    pub fn set_net_options(&self, options: NetOptions) {
        *self.options.lock().unwrap_or_else(PoisonError::into_inner) = Some(options);
    }

    fn lock(&self) -> MutexGuard<'_, Option<Client>> {
        self.client.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn record_panic(&self) {
        self.error.store(abi::ERR_INTERNAL, Ordering::Relaxed);
        if let Some(c) = self.lock().as_mut() {
            c.set_error(abi::ERR_INTERNAL);
        }
    }

    /// Runs `f` on the client. Returns `fail` when there is no client or `f` panics.
    fn with<R: Clone>(&self, fail: R, f: impl FnOnce(&mut Client) -> R) -> R {
        let run = catch_unwind(AssertUnwindSafe(|| match self.lock().as_mut() {
            Some(c) => f(c),
            None => fail.clone(),
        }));
        run.unwrap_or_else(|_| {
            self.record_panic();
            fail
        })
    }

    /// Like `with` for the functions that return a status code: no client is the documented
    /// no-op (0), but a panic must not read as success, so it returns `CC_ERR_INTERNAL`.
    fn with_status(&self, f: impl FnOnce(&mut Client) -> i32) -> i32 {
        let run = catch_unwind(AssertUnwindSafe(|| match self.lock().as_mut() {
            Some(c) => f(c),
            None => 0,
        }));
        run.unwrap_or_else(|_| {
            self.record_panic();
            abi::ERR_INTERNAL
        })
    }

    /// Runs `f` the way every status function does, panics included. For tests of that path.
    #[doc(hidden)]
    pub fn test_run_status(&self, f: impl FnOnce(&mut Client) -> i32) -> i32 {
        self.with_status(f)
    }

    /// Runs `f` the way every function does, panics included. For tests of that path.
    #[doc(hidden)]
    pub fn test_run<R: Clone>(&self, fail: R, f: impl FnOnce(&mut Client) -> R) -> R {
        self.with(fail, f)
    }

    /// Like [`with`](Self::with) for functions that write a string. Without a client the
    /// buffer receives an empty string.
    ///
    /// # Safety
    ///
    /// `buf` and `cap` must satisfy the contract of `strings::write`.
    unsafe fn with_text(
        &self,
        buf: *mut c_char,
        cap: u32,
        f: impl FnOnce(&mut Client) -> String,
    ) -> u32 {
        let text = self.with(None, |c| Some(f(c))).unwrap_or_default();
        // SAFETY: forwarded from the caller.
        catch_unwind(AssertUnwindSafe(|| unsafe {
            strings::write(&text, buf, cap)
        }))
        .unwrap_or(0)
    }

    // ---- lifecycle ----------------------------------------------------------------

    /// `cc_abi_version`.
    pub fn abi_version(&self) -> u32 {
        cc_runtime::ABI_VERSION
    }

    /// `cc_version`.
    ///
    /// # Safety
    ///
    /// `buf` and `cap` must satisfy the contract of `strings::write`.
    pub unsafe fn version(&self, buf: *mut c_char, cap: u32) -> u32 {
        // SAFETY: forwarded from the caller.
        unsafe { strings::write(cc_runtime::version(), buf, cap) }
    }

    /// `cc_init`.
    ///
    /// # Safety
    ///
    /// `data_dir` and `game_build` must be NULL or NUL-terminated strings.
    pub unsafe fn init(
        &self,
        data_dir: *const c_char,
        platform: u32,
        game_patch: u32,
        game_build: *const c_char,
    ) -> i32 {
        // SAFETY: forwarded from the caller.
        let (dir, build) = unsafe { (strings::read(data_dir), strings::read(game_build)) };
        let run = catch_unwind(AssertUnwindSafe(|| {
            let mut slot = self.lock();
            if slot.is_some() {
                return abi::OK;
            }
            if dir.is_empty() {
                return abi::ERR_BAD_ARGUMENT;
            }
            let options = self
                .options
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
                .unwrap_or_default();
            let params = ClientParams {
                data_dir: PathBuf::from(dir),
                platform,
                game_patch,
                game_build: build,
            };
            match Client::with_options(params, options) {
                Ok(c) => {
                    self.error.store(0, Ordering::Relaxed);
                    *slot = Some(c);
                    abi::OK
                }
                Err(code) => code,
            }
        }));
        run.unwrap_or_else(|_| {
            self.error.store(abi::ERR_INTERNAL, Ordering::Relaxed);
            abi::ERR_INTERNAL
        })
    }

    /// `cc_shutdown`.
    pub fn shutdown(&self) {
        let taken = catch_unwind(AssertUnwindSafe(|| self.lock().take()));
        if let Ok(Some(mut c)) = taken {
            let _ = catch_unwind(AssertUnwindSafe(|| {
                c.shutdown();
                drop(c);
            }));
        }
    }

    // ---- configuration ------------------------------------------------------------

    /// `cc_config_get`.
    ///
    /// # Safety
    ///
    /// `key` must be NULL or a NUL-terminated string; `buf` and `cap` must satisfy the
    /// contract of `strings::write`.
    pub unsafe fn config_get(&self, key: *const c_char, buf: *mut c_char, cap: u32) -> u32 {
        // SAFETY: forwarded from the caller.
        let key = unsafe { strings::read(key) };
        // SAFETY: forwarded from the caller.
        unsafe { self.with_text(buf, cap, |c| c.config_get(&key)) }
    }

    /// `cc_config_set`.
    ///
    /// # Safety
    ///
    /// `key` and `value` must be NULL or NUL-terminated strings.
    pub unsafe fn config_set(&self, key: *const c_char, value: *const c_char) -> i32 {
        // SAFETY: forwarded from the caller.
        let (key, value) = unsafe { (strings::read(key), strings::read(value)) };
        self.with_status(|c| c.config_set(&key, &value))
    }

    // ---- session ------------------------------------------------------------------

    /// `cc_host`.
    pub fn host(&self) -> i32 {
        self.with_status(Client::host)
    }

    /// `cc_join`.
    ///
    /// # Safety
    ///
    /// `invite` must be NULL or a NUL-terminated string.
    pub unsafe fn join(&self, invite: *const c_char) -> i32 {
        // SAFETY: forwarded from the caller.
        let invite = unsafe { strings::read(invite) };
        self.with_status(|c| c.join(&invite))
    }

    /// `cc_leave`.
    pub fn leave(&self) {
        self.with((), Client::leave);
    }

    /// `cc_state`.
    pub fn state(&self) -> i32 {
        self.with(0, |c| c.state())
    }

    /// `cc_last_error`. Before `init` this reports an internal failure recorded earlier, if
    /// any, and 0 otherwise.
    pub fn last_error(&self) -> i32 {
        let fallback = self.error.load(Ordering::Relaxed);
        self.with(fallback, |c| c.last_error())
    }

    /// `cc_invite`.
    ///
    /// # Safety
    ///
    /// `buf` and `cap` must satisfy the contract of `strings::write`.
    pub unsafe fn invite(&self, buf: *mut c_char, cap: u32) -> u32 {
        // SAFETY: forwarded from the caller.
        unsafe { self.with_text(buf, cap, |c| c.invite()) }
    }

    /// `cc_local_id`.
    pub fn local_id(&self) -> u32 {
        self.with(0, |c| c.local_id())
    }

    /// `cc_stat_u32`.
    pub fn stat_u32(&self, which: u32) -> u32 {
        self.with(0, |c| c.stat_u32(which))
    }

    // ---- per frame ----------------------------------------------------------------

    /// `cc_frame`.
    pub fn frame(&self, dt: f32) -> u32 {
        self.with(0, |c| c.frame(dt))
    }

    /// `cc_local_f32`.
    pub fn local_f32(&self, field: u32, value: f32) {
        self.with((), |c| c.local_f32(field, value));
    }

    /// `cc_local_u32`.
    pub fn local_u32(&self, field: u32, value: u32) {
        self.with((), |c| c.local_u32(field, value));
    }

    /// `cc_local_u64`.
    pub fn local_u64(&self, field: u32, value: u64) {
        self.with((), |c| c.local_u64(field, value));
    }

    /// `cc_local_commit`.
    pub fn local_commit(&self) {
        self.with((), Client::local_commit);
    }

    // ---- remote players -----------------------------------------------------------

    /// `cc_remote_count`.
    pub fn remote_count(&self) -> u32 {
        self.with(0, |c| c.remote_count())
    }

    /// `cc_remote_id_at`.
    pub fn remote_id_at(&self, index: u32) -> u32 {
        self.with(0, |c| c.remote_id_at(index))
    }

    /// `cc_remote_select`.
    pub fn remote_select(&self, id: u32) -> i32 {
        self.with(0, |c| c.remote_select(id))
    }

    /// `cc_remote_f32`.
    pub fn remote_f32(&self, field: u32) -> f32 {
        self.with(0.0, |c| c.remote_f32(field))
    }

    /// `cc_remote_u32`.
    pub fn remote_u32(&self, field: u32) -> u32 {
        self.with(0, |c| c.remote_u32(field))
    }

    /// `cc_remote_u64`.
    pub fn remote_u64(&self, field: u32) -> u64 {
        self.with(0, |c| c.remote_u64(field))
    }

    /// `cc_remote_str`.
    ///
    /// # Safety
    ///
    /// `buf` and `cap` must satisfy the contract of `strings::write`.
    pub unsafe fn remote_str(&self, field: u32, buf: *mut c_char, cap: u32) -> u32 {
        // SAFETY: forwarded from the caller.
        unsafe { self.with_text(buf, cap, |c| c.remote_str(field)) }
    }

    // ---- events -------------------------------------------------------------------

    /// `cc_event_next`.
    pub fn event_next(&self) -> i32 {
        self.with(0, Client::event_next)
    }

    /// `cc_event_u32`.
    pub fn event_u32(&self, slot: u32) -> u32 {
        self.with(0, |c| c.event_u32(slot))
    }

    /// `cc_event_u64`.
    pub fn event_u64(&self, slot: u32) -> u64 {
        self.with(0, |c| c.event_u64(slot))
    }

    /// `cc_event_f32`.
    pub fn event_f32(&self, slot: u32) -> f32 {
        self.with(0.0, |c| c.event_f32(slot))
    }

    /// `cc_event_str`.
    ///
    /// # Safety
    ///
    /// `buf` and `cap` must satisfy the contract of `strings::write`.
    pub unsafe fn event_str(&self, buf: *mut c_char, cap: u32) -> u32 {
        // SAFETY: forwarded from the caller.
        unsafe { self.with_text(buf, cap, |c| c.event_str().to_owned()) }
    }

    // ---- sending ------------------------------------------------------------------

    /// `cc_send_begin`.
    pub fn send_begin(&self, code: i32) {
        self.with((), |c| c.send_begin(code));
    }

    /// `cc_send_u32`.
    pub fn send_u32(&self, slot: u32, value: u32) {
        self.with((), |c| c.send_u32(slot, value));
    }

    /// `cc_send_u64`.
    pub fn send_u64(&self, slot: u32, value: u64) {
        self.with((), |c| c.send_u64(slot, value));
    }

    /// `cc_send_f32`.
    pub fn send_f32(&self, slot: u32, value: f32) {
        self.with((), |c| c.send_f32(slot, value));
    }

    /// `cc_send_str`.
    ///
    /// # Safety
    ///
    /// `text` must be NULL or a NUL-terminated string.
    pub unsafe fn send_str(&self, text: *const c_char) {
        // SAFETY: forwarded from the caller.
        let text = unsafe { strings::read(text) };
        self.with((), |c| c.send_str(&text));
    }

    /// `cc_send_commit`.
    pub fn send_commit(&self) -> i32 {
        self.with_status(Client::send_commit)
    }

    // ---- utilities ----------------------------------------------------------------

    /// `cc_clipboard_get`.
    ///
    /// # Safety
    ///
    /// `buf` and `cap` must satisfy the contract of `strings::write`.
    pub unsafe fn clipboard_get(&self, buf: *mut c_char, cap: u32) -> u32 {
        // SAFETY: forwarded from the caller.
        unsafe { self.with_text(buf, cap, |c| c.clipboard_get()) }
    }

    /// `cc_clipboard_set`.
    ///
    /// # Safety
    ///
    /// `text` must be NULL or a NUL-terminated string.
    pub unsafe fn clipboard_set(&self, text: *const c_char) -> i32 {
        // SAFETY: forwarded from the caller.
        let text = unsafe { strings::read(text) };
        self.with_status(|c| c.clipboard_set(&text))
    }

    /// `cc_log`.
    ///
    /// # Safety
    ///
    /// `text` must be NULL or a NUL-terminated string.
    pub unsafe fn log(&self, level: u32, text: *const c_char) {
        // SAFETY: forwarded from the caller.
        let text = unsafe { strings::read(text) };
        self.with((), |c| c.log_line(level, &text));
    }

    /// `cc_error_text`.
    ///
    /// # Safety
    ///
    /// `buf` and `cap` must satisfy the contract of `strings::write`.
    pub unsafe fn error_text(&self, code: i32, buf: *mut c_char, cap: u32) -> u32 {
        // SAFETY: forwarded from the caller.
        catch_unwind(AssertUnwindSafe(|| unsafe {
            strings::write(cc_runtime::error_text(code), buf, cap)
        }))
        .unwrap_or(0)
    }
}
