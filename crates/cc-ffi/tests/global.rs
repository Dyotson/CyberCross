//! The exported functions themselves, on the process-wide core: one test, because the
//! state is global. The other side of the session is a client of the runtime.

#![allow(unsafe_code)]

use std::ffi::{c_char, CString};
use std::time::{Duration, Instant};

use cc_runtime::{abi, Client, ClientParams};
use cybercross_core::*;

fn read(f: impl Fn(*mut c_char, u32) -> u32) -> String {
    let len = f(std::ptr::null_mut(), 0) as usize;
    let mut buf = vec![0u8; len + 1];
    f(buf.as_mut_ptr().cast(), buf.len() as u32);
    String::from_utf8(buf[..len].to_vec()).unwrap()
}

#[test]
fn the_exported_functions_drive_a_session() {
    // Before cc_init everything is inert.
    unsafe {
        assert_eq!(cc_abi_version(), 1);
        assert_eq!(cc_host(), 0);
        assert_eq!(cc_state(), 0);
        assert_eq!(cc_frame(0.016), 0);
        assert_eq!(cc_event_next(), 0);
        assert_eq!(cc_send_commit(), 0);
        cc_leave();
        cc_shutdown();
        assert_eq!(
            cc_init(std::ptr::null(), 4, 0, std::ptr::null()),
            abi::ERR_BAD_ARGUMENT
        );
    }

    let dir = std::env::temp_dir().join(format!("cc-ffi-global-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let d = CString::new(dir.to_str().unwrap()).unwrap();
    let build = CString::new("global-test").unwrap();
    unsafe {
        assert_eq!(
            cc_init(d.as_ptr(), abi::PLATFORM_LINUX, 0, build.as_ptr()),
            abi::OK
        );
        let (k, v) = (
            CString::new("name").unwrap(),
            CString::new("Globe").unwrap(),
        );
        assert_eq!(cc_config_set(k.as_ptr(), v.as_ptr()), abi::OK);
        let (k, v) = (CString::new("port").unwrap(), CString::new("0").unwrap());
        assert_eq!(cc_config_set(k.as_ptr(), v.as_ptr()), abi::OK);
        assert_eq!(read(|b, c| cc_version(b, c)), env!("CARGO_PKG_VERSION"));
        assert_eq!(cc_host(), abi::OK);
        assert_eq!(cc_state(), abi::STATE_CONNECTING);
    }
    let invite = read(|b, c| unsafe { cc_invite(b, c) });
    assert!(invite.contains('#'), "{invite}");

    let other = tempdir("other");
    let mut guest = Client::new(ClientParams {
        data_dir: other.clone(),
        platform: abi::PLATFORM_HEADLESS,
        game_patch: 0,
        game_build: String::new(),
    })
    .unwrap();
    assert_eq!(guest.config_set("name", "Other"), abi::OK);
    assert_eq!(guest.join(&invite), abi::OK);

    let start = Instant::now();
    let mut chat_seen = false;
    let mut sent = false;
    while start.elapsed() < Duration::from_secs(12) && !chat_seen {
        unsafe {
            cc_local_f32(abi::F_POS_X, 3.0);
            cc_local_commit();
            cc_frame(0.016);
            loop {
                let code = cc_event_next();
                if code == abi::EV_NONE {
                    break;
                }
                if code == abi::EV_CHAT && read(|b, c| cc_event_str(b, c)) == "via the exports" {
                    chat_seen = true;
                }
            }
        }
        guest.frame(0.016);
        while guest.event_next() != abi::EV_NONE {}
        if !sent && guest.state() == abi::STATE_JOINED {
            guest.send_begin(abi::OUT_CHAT);
            guest.send_str("via the exports");
            assert_eq!(guest.send_commit(), abi::OK);
            sent = true;
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    assert!(chat_seen, "the chat never reached the exported functions");
    unsafe {
        assert_eq!(cc_state(), abi::STATE_HOSTING);
        assert_eq!(cc_local_id(), 1);
        assert_eq!(cc_stat_u32(abi::STAT_PLAYERS), 2);
        assert_eq!(cc_remote_count(), 1);
        assert_eq!(cc_remote_select(cc_remote_id_at(0)), 1);
        assert_eq!(read(|b, c| cc_remote_str(abi::F_NAME, b, c)), "Other");
        cc_leave();
        assert_eq!(cc_state(), abi::STATE_OFFLINE);
        cc_shutdown();
        assert_eq!(cc_state(), 0);
    }
    drop(guest);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&other);
}

fn tempdir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("cc-ffi-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}
