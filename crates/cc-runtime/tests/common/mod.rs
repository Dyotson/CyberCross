//! Helpers for the end-to-end tests: real UDP on 127.0.0.1, a real hub in a thread and
//! several clients in one process.

#![allow(dead_code)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cc_hub::server::{Hub, HubConfig};
use cc_hub::udp::Runner;
use cc_runtime::{abi, Client, ClientParams, NetOptions};

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// A directory that is removed when it goes out of scope.
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> TempDir {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("cc-runtime-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A hub on a loopback port, stopped when dropped.
pub struct TestHub {
    pub addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl TestHub {
    pub fn start() -> TestHub {
        Self::start_with(HubConfig::default())
    }

    pub fn start_with(cfg: HubConfig) -> TestHub {
        let hub = Hub::new(cfg, Duration::ZERO).unwrap();
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = socket.local_addr().unwrap();
        let mut runner = Runner::new(hub, vec![socket]).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = thread::spawn(move || runner.run(&flag, |_| {}));
        TestHub {
            addr,
            stop,
            thread: Some(thread),
        }
    }

    /// The hub as the `hub` configuration value.
    pub fn name(&self) -> String {
        self.addr.to_string()
    }
}

impl Drop for TestHub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

pub fn loopback_options() -> NetOptions {
    NetOptions {
        bind_v4: Ipv4Addr::LOCALHOST,
        ipv6: false,
        candidates: Some(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]),
        ..NetOptions::default()
    }
}

/// A client with its own data directory.
pub struct Peer {
    pub client: Client,
    pub name: String,
    pub events: Vec<Seen>,
    _dir: TempDir,
}

/// An event after it was taken from a client.
#[derive(Clone, Debug)]
pub struct Seen {
    pub code: i32,
    pub u32s: [u32; 4],
    pub u64s: [u64; 2],
    pub f32s: [f32; 3],
    pub text: String,
}

impl Peer {
    pub fn new(name: &str) -> Peer {
        Self::with(name, loopback_options(), 0)
    }

    pub fn with(name: &str, options: NetOptions, game_patch: u32) -> Peer {
        let dir = TempDir::new(name);
        let mut client = Client::with_options(
            ClientParams {
                data_dir: dir.0.clone(),
                platform: abi::PLATFORM_HEADLESS,
                game_patch,
                game_build: "test".to_owned(),
            },
            options,
        )
        .unwrap();
        assert_eq!(client.config_set("name", name), abi::OK);
        assert_eq!(client.config_set("port", "0"), abi::OK);
        Peer {
            client,
            name: name.to_owned(),
            events: Vec::new(),
            _dir: dir,
        }
    }

    pub fn use_hub(&mut self, hub: &TestHub) {
        assert_eq!(self.client.config_set("hub", &hub.name()), abi::OK);
    }

    /// Runs `frame` and moves every event into `events`.
    pub fn frame(&mut self) {
        self.client.frame(0.016);
        loop {
            let code = self.client.event_next();
            if code == abi::EV_NONE {
                break;
            }
            self.events.push(Seen {
                code,
                u32s: std::array::from_fn(|i| self.client.event_u32(i as u32)),
                u64s: std::array::from_fn(|i| self.client.event_u64(i as u32)),
                f32s: std::array::from_fn(|i| self.client.event_f32(i as u32)),
                text: self.client.event_str().to_owned(),
            });
        }
    }

    pub fn saw(&self, code: i32) -> Option<&Seen> {
        self.events.iter().find(|e| e.code == code)
    }

    pub fn saw_state(&self, state: i32) -> Option<&Seen> {
        self.events
            .iter()
            .find(|e| e.code == abi::EV_STATE && e.u32s[0] == state as u32)
    }

    pub fn saw_chat(&self, text: &str) -> bool {
        self.events
            .iter()
            .any(|e| e.code == abi::EV_CHAT && e.text == text)
    }

    /// Places the local player and commits.
    pub fn place(&mut self, pos: [f32; 3], vel: [f32; 3]) {
        let c = &mut self.client;
        c.local_f32(abi::F_POS_X, pos[0]);
        c.local_f32(abi::F_POS_Y, pos[1]);
        c.local_f32(abi::F_POS_Z, pos[2]);
        c.local_f32(abi::F_VEL_X, vel[0]);
        c.local_f32(abi::F_VEL_Y, vel[1]);
        c.local_f32(abi::F_VEL_Z, vel[2]);
        c.local_u32(abi::F_MOVE, abi::MOVE_JOG);
        c.local_commit();
    }

    /// The log file so far, for failure messages.
    pub fn log_text(&self) -> String {
        std::fs::read_to_string(self._dir.0.join(cc_runtime::LOG_FILE)).unwrap_or_default()
    }

    pub fn chat(&mut self, text: &str) -> i32 {
        self.client.send_begin(abi::OUT_CHAT);
        self.client.send_str(text);
        self.client.send_commit()
    }

    /// The position of the remote player called `name`, as of the last frame.
    pub fn remote_pos(&mut self, name: &str) -> Option<[f32; 3]> {
        self.remote(name, |c| {
            [
                c.remote_f32(abi::F_POS_X),
                c.remote_f32(abi::F_POS_Y),
                c.remote_f32(abi::F_POS_Z),
            ]
        })
    }

    pub fn remote<T>(&mut self, name: &str, f: impl FnOnce(&Client) -> T) -> Option<T> {
        let n = self.client.remote_count();
        for i in 0..n {
            let id = self.client.remote_id_at(i);
            self.client.remote_select(id);
            if self.client.remote_str(abi::F_NAME) == name {
                return Some(f(&self.client));
            }
        }
        None
    }
}

/// Several peers that move in straight lines and are stepped together at about 60 Hz.
pub struct World {
    pub peers: Vec<Peer>,
    start: Instant,
}

impl World {
    pub fn new(peers: Vec<Peer>) -> World {
        World {
            peers,
            start: Instant::now(),
        }
    }

    pub fn t(&self) -> f32 {
        self.start.elapsed().as_secs_f32()
    }

    /// The position peer `i` reports at time `t`: its own lane, moving along x at 2 m/s.
    pub fn position(&self, i: usize, t: f32) -> [f32; 3] {
        [100.0 * i as f32 + 2.0 * t, 5.0 * i as f32, 0.0]
    }

    pub fn step(&mut self) {
        let t = self.t();
        for i in 0..self.peers.len() {
            let p = self.position(i, t);
            let peer = &mut self.peers[i];
            if peer.client.state() != abi::STATE_OFFLINE {
                peer.place(p, [2.0, 0.0, 0.0]);
            }
            peer.frame();
        }
        thread::sleep(Duration::from_millis(16));
    }

    /// Steps until `done` holds or `limit` passes; returns whether it held.
    pub fn run_until(&mut self, limit: Duration, mut done: impl FnMut(&mut World) -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < limit {
            self.step();
            if done(self) {
                return true;
            }
        }
        false
    }

    pub fn run_for(&mut self, d: Duration) {
        self.run_until(d, |_| false);
    }
}
