//! Socket loop that runs a [`Hub`] on one or two UDP sockets.
//!
//! One thread owns the hub. Each socket has a small reader thread that only moves
//! datagrams into a bounded channel, which lets the loop wait on several sockets with
//! plain `std::net` and no polling API. When the channel is full the reader drops the
//! datagram, as a congested network would.

use std::io;
use std::net::{IpAddr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use blake2::{Blake2s256, Digest};

use crate::server::{Hub, Outgoing};

const READ_TIMEOUT: Duration = Duration::from_millis(200);
const QUEUE_DEPTH: usize = 8192;
const RECV_BUFFER: usize = 2048;
const WARN_INTERVAL: Duration = Duration::from_secs(5);

struct Packet {
    src: SocketAddr,
    data: Vec<u8>,
}

/// Short stable label for an address, so logs can tell clients apart without recording
/// where they are. The salt changes on every start.
pub fn addr_tag(salt: &[u8; 16], addr: SocketAddr) -> String {
    let mut h = Blake2s256::new();
    h.update(salt);
    h.update(crate::server::canonical(addr).to_string().as_bytes());
    let d = h.finalize();
    format!("{:02x}{:02x}{:02x}", d[0], d[1], d[2])
}

/// Binds the sockets for a listen address.
///
/// An unspecified address (`0.0.0.0` or `::`) binds IPv6 first and then IPv4 on the same
/// port. When the IPv6 socket is already dual-stack the second bind fails with
/// "address in use", which is expected and leaves one socket serving both families.
/// A specific address binds exactly that one socket.
pub fn bind(listen: SocketAddr) -> io::Result<Vec<UdpSocket>> {
    if !listen.ip().is_unspecified() {
        return Ok(vec![UdpSocket::bind(listen)?]);
    }
    let v6 = UdpSocket::bind(SocketAddr::new(
        IpAddr::V6(Ipv6Addr::UNSPECIFIED),
        listen.port(),
    ));
    match v6 {
        Ok(v6) => {
            let port = v6.local_addr()?.port();
            match UdpSocket::bind(SocketAddr::new(IpAddr::V4([0, 0, 0, 0].into()), port)) {
                Ok(v4) => Ok(vec![v6, v4]),
                Err(_) => Ok(vec![v6]),
            }
        }
        Err(v6_err) => UdpSocket::bind(SocketAddr::new(
            IpAddr::V4([0, 0, 0, 0].into()),
            listen.port(),
        ))
        .map(|s| vec![s])
        .map_err(|v4_err| io::Error::new(v4_err.kind(), format!("IPv6: {v6_err}; IPv4: {v4_err}"))),
    }
}

fn spawn_reader(
    socket: Arc<UdpSocket>,
    tx: SyncSender<Packet>,
    stop: Arc<AtomicBool>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut buf = [0u8; RECV_BUFFER];
        let mut failures = 0u32;
        while !stop.load(Ordering::Relaxed) {
            let received = socket.recv_from(&mut buf);
            if received.is_ok() {
                failures = 0;
            }
            match received {
                Ok((n, src)) => {
                    let _ = tx.try_send(Packet {
                        src,
                        data: buf[..n].to_vec(),
                    });
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) => {}
                // Windows reports ICMP port unreachable from an earlier send this way.
                Err(e) if e.kind() == io::ErrorKind::ConnectionReset => {}
                // Windows fails a receive with WSAEMSGSIZE for a datagram larger than the
                // buffer. The datagram is gone and the socket is fine.
                Err(e) if e.raw_os_error() == Some(10040) => {}
                Err(e) => {
                    // A stray error costs nothing; only a run of them is logged and slowed
                    // down, so a sender cannot make the reader sleep or fill the log.
                    failures = failures.saturating_add(1);
                    if failures > 8 {
                        if failures == 9 {
                            log::warn!("receive failed: {e}");
                        }
                        thread::sleep(Duration::from_millis(50));
                    }
                }
            }
        }
    })
}

/// Owns a hub and the sockets it serves.
pub struct Runner {
    hub: Hub,
    sockets: Vec<Arc<UdpSocket>>,
    origin: Instant,
    salt: [u8; 16],
}

impl Runner {
    /// Wraps `hub` and `sockets`; the hub's clock starts at zero now.
    pub fn new(hub: Hub, sockets: Vec<UdpSocket>) -> io::Result<Runner> {
        if sockets.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "no sockets"));
        }
        let mut salt = [0u8; 16];
        if getrandom::getrandom(&mut salt).is_err() {
            let t = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            salt = t.to_le_bytes();
        }
        for s in &sockets {
            s.set_read_timeout(Some(READ_TIMEOUT))?;
        }
        Ok(Runner {
            hub,
            sockets: sockets.into_iter().map(Arc::new).collect(),
            origin: Instant::now(),
            salt,
        })
    }

    /// Addresses the sockets are bound to.
    pub fn local_addrs(&self) -> Vec<SocketAddr> {
        self.sockets
            .iter()
            .filter_map(|s| s.local_addr().ok())
            .collect()
    }

    /// The hub being served, for statistics.
    pub fn hub(&self) -> &Hub {
        &self.hub
    }

    /// Salt used by [`addr_tag`] for this run.
    pub fn salt(&self) -> [u8; 16] {
        self.salt
    }

    /// Serves datagrams until `stop` is set. `on_tick` runs about once a second with the
    /// hub, for periodic logging.
    pub fn run(&mut self, stop: &AtomicBool, mut on_tick: impl FnMut(&Hub)) {
        let reader_stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::sync_channel::<Packet>(QUEUE_DEPTH);
        let readers: Vec<_> = self
            .sockets
            .iter()
            .map(|s| spawn_reader(s.clone(), tx.clone(), reader_stop.clone()))
            .collect();
        drop(tx);

        let mut out = Vec::new();
        let mut last_tick = Duration::ZERO;
        let mut last_warn: Option<Instant> = None;
        while !stop.load(Ordering::Relaxed) {
            let now = self.origin.elapsed();
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(p) => {
                    out.clear();
                    self.hub
                        .handle(self.origin.elapsed(), p.src, &p.data, &mut out);
                    for o in out.drain(..) {
                        if let Err(e) = self.send(&o) {
                            self.warn_send(&mut last_warn, &o, &e);
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => self.hub.tick(now),
                Err(RecvTimeoutError::Disconnected) => break,
            }
            let now = self.origin.elapsed();
            if now.saturating_sub(last_tick) >= Duration::from_secs(1) {
                last_tick = now;
                self.hub.tick(now);
                on_tick(&self.hub);
            }
        }

        reader_stop.store(true, Ordering::Relaxed);
        drop(rx);
        for r in readers {
            let _ = r.join();
        }
    }

    fn warn_send(&self, last_warn: &mut Option<Instant>, o: &Outgoing, e: &io::Error) {
        if last_warn.is_some_and(|t| t.elapsed() < WARN_INTERVAL) {
            return;
        }
        *last_warn = Some(Instant::now());
        log::warn!("send to {} failed: {e}", addr_tag(&self.salt, o.dest));
        log::debug!("send to {} failed: {e}", o.dest);
    }

    /// Picks the socket whose family matches the destination, falling back to a
    /// dual-stack IPv6 socket with the address written as IPv4-mapped.
    fn send(&self, o: &Outgoing) -> io::Result<()> {
        let want_v4 = o.dest.is_ipv4();
        let exact = self
            .sockets
            .iter()
            .find(|s| s.local_addr().is_ok_and(|a| a.is_ipv4() == want_v4));
        if let Some(s) = exact {
            return s.send_to(&o.data, o.dest).map(|_| ());
        }
        let any = &self.sockets[0];
        let dest = match o.dest {
            SocketAddr::V4(a) => SocketAddr::new(IpAddr::V6(a.ip().to_ipv6_mapped()), a.port()),
            v6 => v6,
        };
        any.send_to(&o.data, dest).map(|_| ())
    }
}
