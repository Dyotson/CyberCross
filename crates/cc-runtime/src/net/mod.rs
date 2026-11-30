//! The network thread and what feeds it.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cc_wire::MAX_DATAGRAM;

pub(crate) mod driver;
pub(crate) mod resolve;
pub(crate) mod sockets;

/// Knobs for the sockets and for how paths are used. The defaults are what the game uses;
/// the other values exist so tests and tools can run on one machine.
#[derive(Clone, Debug)]
pub struct NetOptions {
    /// IPv4 address to bind; all interfaces by default.
    pub bind_v4: Ipv4Addr,
    /// Whether to try an IPv6 socket as well.
    pub ipv6: bool,
    /// Addresses to advertise to the hub and in direct invites instead of the detected LAN
    /// address; the bound port is added to each.
    pub candidates: Option<Vec<IpAddr>>,
    /// When false, a joining player ignores every direct address and uses the hub relay
    /// only.
    pub use_direct: bool,
    /// How long a joining player holds back the direct addresses it learned from the hub,
    /// so the relay carries the session first.
    pub direct_delay: Duration,
}

impl Default for NetOptions {
    fn default() -> Self {
        NetOptions {
            bind_v4: Ipv4Addr::UNSPECIFIED,
            ipv6: true,
            candidates: None,
            use_direct: true,
            direct_delay: Duration::ZERO,
        }
    }
}

/// What the network thread waits for.
pub(crate) enum Input {
    /// A datagram, stamped when it was received.
    Datagram {
        src: SocketAddr,
        at: Instant,
        data: Vec<u8>,
    },
    /// A name lookup finished.
    Resolved {
        what: resolve::What,
        result: Result<Vec<SocketAddr>, String>,
    },
    /// The game thread changed the mailbox.
    Kick,
}

/// The plumbing between the reader threads and the network thread.
pub(crate) struct Wires {
    /// Where the network thread waits.
    pub rx: std::sync::mpsc::Receiver<Input>,
    /// A sender into the same queue, for name lookups.
    pub tx: SyncSender<Input>,
    /// Tells the reader threads to end.
    pub stop: Arc<AtomicBool>,
    /// The reader threads, joined when the network thread ends.
    pub readers: Vec<JoinHandle<()>>,
}

/// Datagrams waiting for the network thread; a flood beyond this is dropped, as a
/// congested network would.
pub(crate) const QUEUE_DEPTH: usize = 4096;

const READ_TIMEOUT: Duration = Duration::from_millis(50);

/// Starts the thread that moves datagrams from `socket` into the queue. It ends when
/// `stop` is set or the queue has no receiver left.
pub(crate) fn spawn_reader(
    socket: Arc<UdpSocket>,
    tx: SyncSender<Input>,
    stop: Arc<AtomicBool>,
) -> io::Result<JoinHandle<()>> {
    socket.set_read_timeout(Some(READ_TIMEOUT))?;
    thread::Builder::new()
        .name("cybercross-recv".to_owned())
        .spawn(move || {
            let mut buf = [0u8; MAX_DATAGRAM + 64];
            while !stop.load(Ordering::Relaxed) {
                match socket.recv_from(&mut buf) {
                    Ok((n, src)) => {
                        let at = Instant::now();
                        if n == 0 || n > MAX_DATAGRAM {
                            continue;
                        }
                        let Some(data) = buf.get(..n) else {
                            continue;
                        };
                        match tx.try_send(Input::Datagram {
                            src: sockets::canonical(src),
                            at,
                            data: data.to_vec(),
                        }) {
                            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => break,
                            Ok(()) | Err(std::sync::mpsc::TrySendError::Full(_)) => {}
                        }
                    }
                    // Windows reports the ICMP port-unreachable of an earlier send as an
                    // error from the next receive; there is no datagram in that case.
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::WouldBlock
                                | io::ErrorKind::TimedOut
                                | io::ErrorKind::ConnectionReset
                                | io::ErrorKind::ConnectionRefused
                                | io::ErrorKind::Interrupted
                        ) => {}
                    Err(_) => thread::sleep(Duration::from_millis(20)),
                }
            }
        })
}
