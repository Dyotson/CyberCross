//! The UDP sockets of one session.
//!
//! One IPv4 socket and, where binding one works, one IPv6 socket, each used only for its own
//! family. Everything a session sends, including the traffic to the hub and the hole
//! punching, leaves from these two so the hub and the peers see a single source address
//! per family.

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::Arc;

use super::NetOptions;

/// The sockets of a session.
#[derive(Clone)]
pub struct Sockets {
    /// IPv4 socket.
    pub v4: Option<Arc<UdpSocket>>,
    /// IPv6 socket.
    pub v6: Option<Arc<UdpSocket>>,
}

/// An IPv4-mapped IPv6 address becomes the IPv4 address it stands for.
pub fn canonical(addr: SocketAddr) -> SocketAddr {
    match addr {
        SocketAddr::V6(a) => match a.ip().to_ipv4_mapped() {
            Some(v4) => SocketAddr::new(IpAddr::V4(v4), a.port()),
            None => addr,
        },
        v4 => v4,
    }
}

/// Whether the address is worth sending to: not a wildcard, not multicast, and with a port.
pub fn usable_target(addr: &SocketAddr) -> bool {
    let ip = addr.ip();
    addr.port() != 0 && !ip.is_unspecified() && !ip.is_multicast() && ip != Ipv4Addr::BROADCAST
}

impl Sockets {
    /// Binds the sockets. `port` is tried first for IPv4 and IPv6 alike; when it is taken
    /// the sockets get free ports instead, and the second tuple field says so.
    ///
    /// Rust's standard library cannot switch a socket to IPv6-only, so on systems where an
    /// IPv6 socket is dual-stack by default the IPv6 socket usually cannot share the IPv4
    /// socket's port and gets its own. The session never sends IPv4 traffic through it.
    pub fn bind(opts: &NetOptions, port: u16) -> io::Result<(Sockets, bool)> {
        let mut moved = false;
        let v4_try = UdpSocket::bind(SocketAddr::new(IpAddr::V4(opts.bind_v4), port));
        let v4 = match v4_try {
            Err(e) if port != 0 && e.kind() == io::ErrorKind::AddrInUse => {
                moved = true;
                UdpSocket::bind(SocketAddr::new(IpAddr::V4(opts.bind_v4), 0))
            }
            other => other,
        };
        let v4 = v4.ok();
        let v6_port = v4
            .as_ref()
            .and_then(|s| s.local_addr().ok())
            .map_or(port, |a| a.port());
        let mut v6 = None;
        if opts.ipv6 {
            let any = IpAddr::V6(Ipv6Addr::UNSPECIFIED);
            v6 = UdpSocket::bind(SocketAddr::new(any, v6_port))
                .or_else(|_| UdpSocket::bind(SocketAddr::new(any, 0)))
                .ok();
        }
        if v4.is_none() && v6.is_none() {
            return Err(
                UdpSocket::bind(SocketAddr::new(IpAddr::V4(opts.bind_v4), 0))
                    .err()
                    .unwrap_or_else(|| {
                        io::Error::new(io::ErrorKind::AddrNotAvailable, "no socket")
                    }),
            );
        }
        Ok((
            Sockets {
                v4: v4.map(Arc::new),
                v6: v6.map(Arc::new),
            },
            moved,
        ))
    }

    /// The socket for the family of `dest`.
    pub fn for_dest(&self, dest: &SocketAddr) -> Option<&Arc<UdpSocket>> {
        if dest.is_ipv4() {
            self.v4.as_ref()
        } else {
            self.v6.as_ref()
        }
    }

    /// Whether a socket of the family of `addr` exists.
    pub fn supports(&self, addr: &SocketAddr) -> bool {
        self.for_dest(addr).is_some()
    }

    /// Sends from the socket of the right family; an address of a family without a socket
    /// is an error.
    pub fn send(&self, dest: SocketAddr, data: &[u8]) -> io::Result<()> {
        match self.for_dest(&dest) {
            Some(s) => s.send_to(data, dest).map(|_| ()),
            None => Err(io::Error::new(
                io::ErrorKind::AddrNotAvailable,
                "no socket for this address family",
            )),
        }
    }

    /// The port of the IPv4 socket, or of the IPv6 one when there is no IPv4 socket.
    pub fn primary_port(&self) -> u16 {
        self.v4
            .as_ref()
            .or(self.v6.as_ref())
            .and_then(|s| s.local_addr().ok())
            .map_or(0, |a| a.port())
    }

    /// Addresses other machines can try, at most four: the LAN address of this machine with
    /// the bound port, and a global IPv6 address if there is one. `opts.candidates`
    /// replaces the detection.
    pub fn candidates(&self, opts: &NetOptions) -> Vec<SocketAddr> {
        let mut out = Vec::new();
        let port_of = |s: &Option<Arc<UdpSocket>>| {
            s.as_ref()
                .and_then(|s| s.local_addr().ok())
                .map(|a| a.port())
        };
        if let Some(list) = &opts.candidates {
            for ip in list {
                let port = match ip {
                    IpAddr::V4(_) => port_of(&self.v4),
                    IpAddr::V6(_) => port_of(&self.v6),
                };
                if let Some(p) = port {
                    out.push(SocketAddr::new(*ip, p));
                }
            }
            out.truncate(cc_hub::proto::MAX_CANDIDATES);
            return out;
        }
        if let Some(port) = port_of(&self.v4) {
            if let Some(ip) = lan_ipv4(opts.bind_v4) {
                out.push(SocketAddr::new(IpAddr::V4(ip), port));
            }
        }
        if let Some(port) = port_of(&self.v6) {
            if let Some(ip) = global_ipv6() {
                out.push(SocketAddr::new(IpAddr::V6(ip), port));
            }
        }
        out
    }
}

/// The address this machine would use towards the internet. Connecting a UDP socket sends
/// nothing; it only asks the routing table.
fn route_source(bind: IpAddr, target: SocketAddr) -> Option<IpAddr> {
    let s = UdpSocket::bind(SocketAddr::new(bind, 0)).ok()?;
    s.connect(target).ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

fn lan_ipv4(bind: Ipv4Addr) -> Option<Ipv4Addr> {
    if !bind.is_unspecified() {
        return Some(bind);
    }
    let target = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)), 9);
    match route_source(IpAddr::V4(Ipv4Addr::UNSPECIFIED), target)? {
        IpAddr::V4(ip) => Some(ip),
        IpAddr::V6(_) => None,
    }
}

fn global_ipv6() -> Option<Ipv6Addr> {
    let target = SocketAddr::new(
        IpAddr::V6(Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1111)),
        9,
    );
    match route_source(IpAddr::V6(Ipv6Addr::UNSPECIFIED), target)? {
        IpAddr::V6(ip) => {
            let first = ip.segments()[0];
            let link_local = first & 0xFFC0 == 0xFE80;
            (!link_local).then_some(ip)
        }
        IpAddr::V4(_) => None,
    }
}
