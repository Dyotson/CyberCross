//! Before `cc_init` succeeds every function is a harmless no-op, and the shell itself
//! behaves.

#![allow(unsafe_code)]

use std::ffi::c_char;

use cc_runtime::abi;
use cybercross_core::Shell;

fn cstr(s: &str) -> std::ffi::CString {
    std::ffi::CString::new(s).unwrap()
}

#[test]
fn every_function_is_inert_before_init() {
    let s = Shell::new();
    let key = cstr("name");
    let mut buf = [0x7Fu8; 16];
    let b = buf.as_mut_ptr().cast::<c_char>();
    unsafe {
        assert_eq!(s.config_get(key.as_ptr(), b, 16), 0);
        assert_eq!(buf[0], 0, "an empty string is written");
        assert_eq!(s.config_set(key.as_ptr(), key.as_ptr()), 0);
        assert_eq!(s.join(key.as_ptr()), 0);
        assert_eq!(s.invite(b, 16), 0);
        assert_eq!(s.remote_str(abi::F_NAME, b, 16), 0);
        assert_eq!(s.event_str(b, 16), 0);
        assert_eq!(s.clipboard_get(b, 16), 0);
        assert_eq!(s.clipboard_set(key.as_ptr()), 0);
        s.send_str(key.as_ptr());
        s.log(2, key.as_ptr());
        // No client, no buffer, no problem.
        assert_eq!(s.invite(std::ptr::null_mut(), 0), 0);
        assert_eq!(s.config_get(std::ptr::null(), std::ptr::null_mut(), 0), 0);
    }
    assert_eq!(s.host(), 0);
    assert_eq!(s.state(), abi::STATE_OFFLINE);
    assert_eq!(s.last_error(), 0);
    assert_eq!(s.local_id(), 0);
    assert_eq!(s.stat_u32(abi::STAT_PLAYERS), 0);
    assert_eq!(s.frame(0.016), 0);
    s.local_f32(abi::F_POS_X, 1.0);
    s.local_u32(abi::F_HEALTH, 1);
    s.local_u64(abi::F_VEH_RECORD, 1);
    s.local_commit();
    assert_eq!(s.remote_count(), 0);
    assert_eq!(s.remote_id_at(0), 0);
    assert_eq!(s.remote_select(1), 0);
    assert_eq!(s.remote_f32(abi::F_POS_X), 0.0);
    assert_eq!(s.remote_u32(abi::F_HEALTH), 0);
    assert_eq!(s.remote_u64(abi::F_WEAPON), 0);
    assert_eq!(s.event_next(), abi::EV_NONE);
    assert_eq!(s.event_u32(0), 0);
    assert_eq!(s.event_u64(0), 0);
    assert_eq!(s.event_f32(0), 0.0);
    s.send_begin(abi::OUT_CHAT);
    s.send_u32(0, 1);
    s.send_u64(0, 1);
    s.send_f32(0, 1.0);
    assert_eq!(s.send_commit(), 0);
    s.leave();
    s.shutdown();
    s.shutdown();
}

#[test]
fn the_calls_that_need_no_state_always_work() {
    let s = Shell::new();
    assert_eq!(s.abi_version(), 1);
    let mut buf = [0u8; 32];
    let n = unsafe { s.version(buf.as_mut_ptr().cast(), 32) } as usize;
    assert!(n > 0 && buf[n] == 0);
    assert_eq!(&buf[..n], env!("CARGO_PKG_VERSION").as_bytes());
    let n = unsafe { s.error_text(abi::ERR_NOT_INIT, buf.as_mut_ptr().cast(), 32) };
    assert!(n > 0);
}

#[test]
fn init_checks_its_arguments_and_can_be_repeated_and_undone() {
    let dir = std::env::temp_dir().join(format!("cc-ffi-noop-{}", std::process::id()));
    let d = cstr(dir.to_str().unwrap());
    let build = cstr("b");
    let s = Shell::new();
    unsafe {
        assert_eq!(
            s.init(std::ptr::null(), 4, 0, build.as_ptr()),
            abi::ERR_BAD_ARGUMENT
        );
        assert_eq!(
            s.init(cstr("").as_ptr(), 4, 0, build.as_ptr()),
            abi::ERR_BAD_ARGUMENT
        );
        assert_eq!(
            s.init(d.as_ptr(), 9, 0, build.as_ptr()),
            abi::ERR_BAD_ARGUMENT
        );
        assert_eq!(
            s.init(d.as_ptr(), 4, 100_000, build.as_ptr()),
            abi::ERR_BAD_ARGUMENT
        );
        // A NULL build string is an empty one.
        assert_eq!(s.init(d.as_ptr(), 4, 0, std::ptr::null()), abi::OK);
        // Starting again changes nothing.
        assert_eq!(s.init(d.as_ptr(), 4, 0, build.as_ptr()), abi::OK);
    }
    assert_eq!(s.state(), abi::STATE_OFFLINE);
    assert_eq!(s.send_commit(), abi::ERR_BAD_ARGUMENT);
    s.shutdown();
    // Back to inert, and it can start again.
    assert_eq!(s.send_commit(), 0);
    unsafe {
        assert_eq!(s.init(d.as_ptr(), 2, 2500, build.as_ptr()), abi::OK);
    }
    s.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_panic_becomes_the_failure_value_and_records_an_internal_error() {
    let dir = std::env::temp_dir().join(format!("cc-ffi-panic-{}", std::process::id()));
    let d = cstr(dir.to_str().unwrap());
    let s = Shell::new();
    unsafe {
        assert_eq!(s.init(d.as_ptr(), 4, 0, std::ptr::null()), abi::OK);
    }
    assert_eq!(s.last_error(), 0);
    // `with` is what every method goes through; a panic inside it must not escape.
    assert_eq!(s.test_run(7, |_| -> i32 { panic!("boom") }), 7);
    assert_eq!(s.last_error(), abi::ERR_INTERNAL);
    // A status function must not turn a panic into CC_OK.
    assert_eq!(
        s.test_run_status(|_| -> i32 { panic!("boom") }),
        abi::ERR_INTERNAL
    );
    // The shell still works afterwards, even though the mutex was poisoned.
    assert_eq!(s.state(), abi::STATE_OFFLINE);
    assert_eq!(s.test_run(3, |c| c.state() + 9), 9);
    s.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}
