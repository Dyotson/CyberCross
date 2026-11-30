//! A core driven only through the C-shaped methods, with real pointers.

#![allow(dead_code)]

use std::ffi::{c_char, CString};
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use cc_runtime::{abi, NetOptions};
use cybercross_core::Shell;

static COUNTER: AtomicU32 = AtomicU32::new(0);

pub struct Core {
    pub shell: Shell,
    dir: PathBuf,
}

pub fn c(s: &str) -> CString {
    CString::new(s).unwrap()
}

#[derive(Debug, Clone)]
pub struct Event {
    pub code: i32,
    pub u32s: [u32; 4],
    pub u64s: [u64; 2],
    pub f32s: [f32; 3],
    pub text: String,
}

impl Core {
    /// An initialised core on the loopback interface.
    pub fn new(name: &str, patch: u32) -> Core {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("cc-ffi-{name}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let shell = Shell::new();
        shell.set_net_options(NetOptions {
            bind_v4: Ipv4Addr::LOCALHOST,
            ipv6: false,
            candidates: Some(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]),
            ..NetOptions::default()
        });
        let core = Core { shell, dir };
        let d = c(core.dir.to_str().unwrap());
        let b = c("ffi-test");
        assert_eq!(
            unsafe {
                core.shell
                    .init(d.as_ptr(), abi::PLATFORM_HEADLESS, patch, b.as_ptr())
            },
            abi::OK
        );
        assert_eq!(core.set("name", name), abi::OK);
        assert_eq!(core.set("port", "0"), abi::OK);
        core
    }

    pub fn set(&self, key: &str, value: &str) -> i32 {
        let (k, v) = (c(key), c(value));
        unsafe { self.shell.config_set(k.as_ptr(), v.as_ptr()) }
    }

    pub fn get(&self, key: &str) -> String {
        let k = c(key);
        read_text(|buf, cap| unsafe { self.shell.config_get(k.as_ptr(), buf, cap) })
    }

    pub fn invite(&self) -> String {
        read_text(|buf, cap| unsafe { self.shell.invite(buf, cap) })
    }

    pub fn join(&self, invite: &str) -> i32 {
        let i = c(invite);
        unsafe { self.shell.join(i.as_ptr()) }
    }

    pub fn error_text(&self, code: i32) -> String {
        read_text(|buf, cap| unsafe { self.shell.error_text(code, buf, cap) })
    }

    pub fn remote_name(&self) -> String {
        read_text(|buf, cap| unsafe { self.shell.remote_str(abi::F_NAME, buf, cap) })
    }

    /// Takes every waiting event the way the scripts do.
    pub fn events(&self) -> Vec<Event> {
        let mut out = Vec::new();
        loop {
            let code = self.shell.event_next();
            if code == abi::EV_NONE {
                return out;
            }
            out.push(Event {
                code,
                u32s: std::array::from_fn(|i| self.shell.event_u32(i as u32)),
                u64s: std::array::from_fn(|i| self.shell.event_u64(i as u32)),
                f32s: std::array::from_fn(|i| self.shell.event_f32(i as u32)),
                text: read_text(|buf, cap| unsafe { self.shell.event_str(buf, cap) }),
            });
        }
    }

    pub fn send_chat(&self, text: &str) -> i32 {
        self.shell.send_begin(abi::OUT_CHAT);
        let t = c(text);
        unsafe { self.shell.send_str(t.as_ptr()) };
        self.shell.send_commit()
    }

    /// The position of the first remote player, as read through the getters.
    pub fn remote_x(&self, id: u32) -> Option<f32> {
        (self.shell.remote_select(id) == 1).then(|| self.shell.remote_f32(abi::F_POS_X))
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        self.shell.shutdown();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The two-call pattern the plugin uses: measure, then read.
pub fn read_text(f: impl Fn(*mut c_char, u32) -> u32) -> String {
    let len = f(std::ptr::null_mut(), 0) as usize;
    let mut buf = vec![0u8; len + 1];
    let again = f(buf.as_mut_ptr().cast(), buf.len() as u32) as usize;
    assert_eq!(len, again);
    assert_eq!(buf[len], 0, "not NUL terminated");
    String::from_utf8(buf[..len].to_vec()).expect("valid UTF-8")
}

pub fn wait_until(limit: Duration, mut f: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < limit {
        if f() {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    false
}
