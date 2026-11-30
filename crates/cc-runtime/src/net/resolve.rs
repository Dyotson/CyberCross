//! Name lookups, done away from both the game thread and the network thread.

use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::mpsc::SyncSender;
use std::thread;

use cc_wire::split_host_port;

use super::Input;

/// Which address a lookup was for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum What {
    /// The hub.
    Hub,
    /// The host's direct address.
    Direct,
}

/// The outcome of looking at an address text: already numeric, or in need of a lookup.
pub(crate) enum Lookup {
    /// An IP literal; no lookup needed.
    Ready(SocketAddr),
    /// A name, with the port to use.
    Name(String, u16),
}

/// Splits `host[:port]` and recognises IP literals. `None` for text that is not an address.
pub(crate) fn classify(addr: &str, default_port: u16) -> Option<Lookup> {
    let (host, port) = split_host_port(addr, default_port).ok()?;
    Some(match host.parse::<IpAddr>() {
        Ok(ip) => Lookup::Ready(SocketAddr::new(ip, port)),
        Err(_) => Lookup::Name(host, port),
    })
}

/// Looks `host` up on a thread of its own and reports the result to the network thread.
/// IPv4 addresses come first, so a name with both families uses IPv4 when it can.
pub(crate) fn spawn(
    what: What,
    host: String,
    port: u16,
    tx: SyncSender<Input>,
) -> std::io::Result<()> {
    thread::Builder::new()
        .name("cybercross-resolve".to_owned())
        .spawn(move || {
            let result = (host.as_str(), port)
                .to_socket_addrs()
                .map(|it| {
                    let mut v: Vec<SocketAddr> = it.collect();
                    v.sort_by_key(|a| !a.is_ipv4());
                    v
                })
                .map_err(|e| e.to_string());
            let _ = tx.send(Input::Resolved { what, result });
        })
        .map(|_| ())
}
