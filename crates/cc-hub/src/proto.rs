//! Encoding and decoding of the hub protocol (PROTOCOL.md sections 4 and 5).
//!
//! Every decoder here reads untrusted bytes: it checks lengths before reading, never
//! panics and reports problems as a [`DecodeError`].

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

/// Wire version this crate speaks.
pub const WIRE_VERSION: u16 = 1;
/// Default UDP port of a hub.
pub const DEFAULT_HUB_PORT: u16 = 27077;
/// Largest UDP payload CyberCross sends, outermost.
pub const MAX_DATAGRAM: usize = 1200;
/// Bytes a `RELAY` envelope adds to the datagram it carries.
pub const RELAY_OVERHEAD: usize = 11;
/// Largest datagram that fits in a `RELAY` envelope.
pub const MAX_INNER_DATAGRAM: usize = MAX_DATAGRAM - RELAY_OVERHEAD;
/// Most local candidate addresses a request carries.
pub const MAX_CANDIDATES: usize = 4;
/// Requests shorter than this are dropped by hubs; encoders pad up to it.
pub const MIN_REQUEST_LEN: usize = 32;
/// Most players in one session.
pub const MAX_PLAYERS: u8 = 8;

/// First byte of a hub request.
pub const KIND_HUB_REQ: u8 = 0x01;
/// First byte of a hub response.
pub const KIND_HUB_RSP: u8 = 0x02;
/// First byte of a relayed datagram.
pub const KIND_RELAY: u8 = 0x03;
/// First byte of a NAT punch datagram.
pub const KIND_PUNCH: u8 = 0x13;

/// Operation byte of a hub request or response.
pub mod op {
    /// Ask for a cookie.
    pub const HELLO: u8 = 0x01;
    /// Create or refresh a room (response: `Registered`, also used as the response tag).
    pub const REGISTER: u8 = 0x02;
    /// Join a room.
    pub const JOIN: u8 = 0x03;
    /// Hub-to-host notice of a joining guest.
    pub const PEER: u8 = 0x04;
    /// Error response.
    pub const ERROR: u8 = 0x05;
    /// Close a room or release a link.
    pub const LEAVE: u8 = 0x06;
}

/// Length of a cookie in bytes.
pub const COOKIE_LEN: usize = 8;
/// Proof that a source address received an earlier hub response.
pub type Cookie = [u8; COOKIE_LEN];

/// Error code carried in an `ERROR` response.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ErrorCode(pub u8);

impl ErrorCode {
    /// The request could not be parsed or holds an invalid value.
    pub const BAD_REQUEST: ErrorCode = ErrorCode(1);
    /// No live room has that id.
    pub const ROOM_NOT_FOUND: ErrorCode = ErrorCode(2);
    /// The room is live under another host token.
    pub const ROOM_TAKEN: ErrorCode = ErrorCode(3);
    /// The room has no free link.
    pub const ROOM_FULL: ErrorCode = ErrorCode(4);
    /// The wire version is not supported by this hub.
    pub const VERSION_NOT_SUPPORTED: ErrorCode = ErrorCode(5);
    /// The source address sent too many requests.
    pub const RATE_LIMITED: ErrorCode = ErrorCode(6);
    /// The hub holds as many rooms as it allows.
    pub const HUB_FULL: ErrorCode = ErrorCode(7);
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match *self {
            ErrorCode::BAD_REQUEST => "bad request",
            ErrorCode::ROOM_NOT_FOUND => "room not found",
            ErrorCode::ROOM_TAKEN => "room taken",
            ErrorCode::ROOM_FULL => "room full",
            ErrorCode::VERSION_NOT_SUPPORTED => "version not supported",
            ErrorCode::RATE_LIMITED => "rate limited",
            ErrorCode::HUB_FULL => "hub full",
            ErrorCode(n) => return write!(f, "hub error {n}"),
        };
        f.write_str(name)
    }
}

/// Why a datagram could not be decoded or encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// The datagram ends before a field does.
    Truncated,
    /// The first byte is not the kind this decoder reads.
    WrongKind(u8),
    /// The operation byte is not defined for this direction.
    UnknownOp(u8),
    /// An address has a family other than 4 or 6.
    BadAddrFamily(u8),
    /// A candidate list is longer than [`MAX_CANDIDATES`].
    TooManyCandidates(u8),
    /// The datagram or its payload exceeds the size limits.
    Oversized,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::Truncated => f.write_str("datagram is truncated"),
            DecodeError::WrongKind(k) => write!(f, "unexpected datagram kind {k:#04x}"),
            DecodeError::UnknownOp(o) => write!(f, "unknown hub operation {o:#04x}"),
            DecodeError::BadAddrFamily(a) => write!(f, "unknown address family {a}"),
            DecodeError::TooManyCandidates(n) => write!(f, "{n} candidate addresses"),
            DecodeError::Oversized => f.write_str("datagram is too large"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// Cursor over untrusted input.
struct Reader<'a> {
    buf: &'a [u8],
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Reader { buf }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        if self.buf.len() < n {
            return Err(DecodeError::Truncated);
        }
        let (head, tail) = self.buf.split_at(n);
        self.buf = tail;
        Ok(head)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        let mut a = [0u8; N];
        a.copy_from_slice(self.take(N)?);
        Ok(a)
    }

    fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, DecodeError> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    fn u64(&mut self) -> Result<u64, DecodeError> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    fn addr(&mut self) -> Result<SocketAddr, DecodeError> {
        let ip = match self.u8()? {
            4 => IpAddr::V4(Ipv4Addr::from(self.array::<4>()?)),
            6 => IpAddr::V6(Ipv6Addr::from(self.array::<16>()?)),
            f => return Err(DecodeError::BadAddrFamily(f)),
        };
        Ok(SocketAddr::new(ip, self.u16()?))
    }

    fn candidates(&mut self) -> Result<Vec<SocketAddr>, DecodeError> {
        let n = self.u8()?;
        if usize::from(n) > MAX_CANDIDATES {
            return Err(DecodeError::TooManyCandidates(n));
        }
        (0..n).map(|_| self.addr()).collect()
    }
}

/// Appends the `addr` encoding of `addr` to `out`.
pub fn write_addr(out: &mut Vec<u8>, addr: SocketAddr) {
    match addr.ip() {
        IpAddr::V4(ip) => {
            out.push(4);
            out.extend_from_slice(&ip.octets());
        }
        IpAddr::V6(ip) => {
            out.push(6);
            out.extend_from_slice(&ip.octets());
        }
    }
    out.extend_from_slice(&addr.port().to_le_bytes());
}

/// Reads one `addr` from the start of `buf`.
pub fn read_addr(buf: &[u8]) -> Result<SocketAddr, DecodeError> {
    Reader::new(buf).addr()
}

fn write_candidates(out: &mut Vec<u8>, list: &[SocketAddr]) {
    let list = &list[..list.len().min(MAX_CANDIDATES)];
    out.push(list.len() as u8);
    for a in list {
        write_addr(out, *a);
    }
}

/// Body of a hub request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RequestBody {
    /// Ask for a cookie; the body is padding.
    Hello,
    /// Create or refresh a room.
    Register {
        /// Id derived from the invite.
        room_id: u64,
        /// Random value that proves ownership of the room.
        host_token: u64,
        /// Wire version the host speaks.
        wire_version: u16,
        /// Players the host accepts, 1 to 8.
        max_players: u8,
        /// The host's local addresses, at most four.
        candidates: Vec<SocketAddr>,
    },
    /// Join a room as a guest.
    Join {
        /// Id derived from the invite.
        room_id: u64,
        /// Wire version the guest speaks.
        wire_version: u16,
        /// The guest's local addresses, at most four.
        candidates: Vec<SocketAddr>,
    },
    /// Close a room (`link == 0`, needs the token) or release a link.
    Leave {
        /// Room to leave.
        room_id: u64,
        /// Link to release, or 0 to close the whole room.
        link: u16,
        /// Host token, checked when `link` is 0.
        host_token: u64,
    },
}

impl RequestBody {
    /// Operation byte of this request.
    pub fn op(&self) -> u8 {
        match self {
            RequestBody::Hello => op::HELLO,
            RequestBody::Register { .. } => op::REGISTER,
            RequestBody::Join { .. } => op::JOIN,
            RequestBody::Leave { .. } => op::LEAVE,
        }
    }

    /// Decodes the body that follows the 10 byte request header.
    ///
    /// Bytes after the last field are ignored: encoders pad requests to
    /// [`MIN_REQUEST_LEN`].
    pub fn decode(op: u8, body: &[u8]) -> Result<RequestBody, DecodeError> {
        let mut r = Reader::new(body);
        match op {
            op::HELLO => Ok(RequestBody::Hello),
            op::REGISTER => Ok(RequestBody::Register {
                room_id: r.u64()?,
                host_token: r.u64()?,
                wire_version: r.u16()?,
                max_players: r.u8()?,
                candidates: r.candidates()?,
            }),
            op::JOIN => Ok(RequestBody::Join {
                room_id: r.u64()?,
                wire_version: r.u16()?,
                candidates: r.candidates()?,
            }),
            op::LEAVE => Ok(RequestBody::Leave {
                room_id: r.u64()?,
                link: r.u16()?,
                host_token: r.u64()?,
            }),
            other => Err(DecodeError::UnknownOp(other)),
        }
    }

    fn encode(&self, out: &mut Vec<u8>) {
        match self {
            RequestBody::Hello => {}
            RequestBody::Register {
                room_id,
                host_token,
                wire_version,
                max_players,
                candidates,
            } => {
                out.extend_from_slice(&room_id.to_le_bytes());
                out.extend_from_slice(&host_token.to_le_bytes());
                out.extend_from_slice(&wire_version.to_le_bytes());
                out.push(*max_players);
                write_candidates(out, candidates);
            }
            RequestBody::Join {
                room_id,
                wire_version,
                candidates,
            } => {
                out.extend_from_slice(&room_id.to_le_bytes());
                out.extend_from_slice(&wire_version.to_le_bytes());
                write_candidates(out, candidates);
            }
            RequestBody::Leave {
                room_id,
                link,
                host_token,
            } => {
                out.extend_from_slice(&room_id.to_le_bytes());
                out.extend_from_slice(&link.to_le_bytes());
                out.extend_from_slice(&host_token.to_le_bytes());
            }
        }
    }
}

/// Fixed part of a hub request, with the body left undecoded.
///
/// A hub reads the header first so it can check the cookie before it spends time on
/// the body.
#[derive(Clone, Copy, Debug)]
pub struct RequestHeader<'a> {
    /// Operation byte.
    pub op: u8,
    /// Cookie the client presented.
    pub cookie: Cookie,
    /// Everything after the header, padding included.
    pub body: &'a [u8],
}

impl<'a> RequestHeader<'a> {
    /// Splits a `HUB_REQ` datagram into header and body.
    pub fn decode(data: &'a [u8]) -> Result<RequestHeader<'a>, DecodeError> {
        if data.len() > MAX_DATAGRAM {
            return Err(DecodeError::Oversized);
        }
        let mut r = Reader::new(data);
        let kind = r.u8()?;
        if kind != KIND_HUB_REQ {
            return Err(DecodeError::WrongKind(kind));
        }
        Ok(RequestHeader {
            op: r.u8()?,
            cookie: r.array()?,
            body: r.buf,
        })
    }
}

/// A complete hub request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// Cookie from an earlier `COOKIE` response; zeros for `HELLO`.
    pub cookie: Cookie,
    /// What is being asked.
    pub body: RequestBody,
}

impl Request {
    /// Appends the datagram to `out`, zero padded to [`MIN_REQUEST_LEN`].
    pub fn encode(&self, out: &mut Vec<u8>) {
        let start = out.len();
        out.push(KIND_HUB_REQ);
        out.push(self.body.op());
        out.extend_from_slice(&self.cookie);
        self.body.encode(out);
        if out.len() - start < MIN_REQUEST_LEN {
            out.resize(start + MIN_REQUEST_LEN, 0);
        }
    }

    /// Decodes a whole `HUB_REQ` datagram.
    pub fn decode(data: &[u8]) -> Result<Request, DecodeError> {
        let h = RequestHeader::decode(data)?;
        Ok(Request {
            cookie: h.cookie,
            body: RequestBody::decode(h.op, h.body)?,
        })
    }
}

/// A hub response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Response {
    /// Answer to `HELLO`, or to a request whose cookie was missing or stale.
    Cookie {
        /// Cookie to put in later requests from this address.
        cookie: Cookie,
        /// Public address the hub saw the request come from.
        observed: SocketAddr,
    },
    /// Answer to `REGISTER`.
    Registered {
        /// Room that was registered.
        room_id: u64,
        /// Seconds the room lives without a refresh.
        ttl_s: u16,
        /// Public address the hub saw the request come from.
        observed: SocketAddr,
    },
    /// Answer to `JOIN`.
    Joined {
        /// Room that was joined.
        room_id: u64,
        /// Link to put in `RELAY` envelopes.
        link: u16,
        /// The host's public address.
        host_observed: SocketAddr,
        /// The host's local addresses.
        candidates: Vec<SocketAddr>,
    },
    /// Notice to the host that a guest joined.
    Peer {
        /// Room the guest joined.
        room_id: u64,
        /// Link that belongs to this guest.
        link: u16,
        /// The guest's public address.
        guest_observed: SocketAddr,
        /// The guest's local addresses.
        candidates: Vec<SocketAddr>,
    },
    /// The request failed.
    Error {
        /// Operation of the request that failed.
        req_op: u8,
        /// Why.
        code: ErrorCode,
    },
}

impl Response {
    /// Appends the datagram to `out`.
    pub fn encode(&self, out: &mut Vec<u8>) {
        out.push(KIND_HUB_RSP);
        match self {
            Response::Cookie { cookie, observed } => {
                out.push(op::HELLO);
                out.extend_from_slice(cookie);
                write_addr(out, *observed);
            }
            Response::Registered {
                room_id,
                ttl_s,
                observed,
            } => {
                out.push(op::REGISTER);
                out.extend_from_slice(&room_id.to_le_bytes());
                out.extend_from_slice(&ttl_s.to_le_bytes());
                write_addr(out, *observed);
            }
            Response::Joined {
                room_id,
                link,
                host_observed,
                candidates,
            } => {
                out.push(op::JOIN);
                out.extend_from_slice(&room_id.to_le_bytes());
                out.extend_from_slice(&link.to_le_bytes());
                write_addr(out, *host_observed);
                write_candidates(out, candidates);
            }
            Response::Peer {
                room_id,
                link,
                guest_observed,
                candidates,
            } => {
                out.push(op::PEER);
                out.extend_from_slice(&room_id.to_le_bytes());
                out.extend_from_slice(&link.to_le_bytes());
                write_addr(out, *guest_observed);
                write_candidates(out, candidates);
            }
            Response::Error { req_op, code } => {
                out.push(op::ERROR);
                out.push(*req_op);
                out.push(code.0);
            }
        }
    }

    /// Decodes a `HUB_RSP` datagram. Bytes after the last field are ignored so later
    /// versions can append fields.
    pub fn decode(data: &[u8]) -> Result<Response, DecodeError> {
        if data.len() > MAX_DATAGRAM {
            return Err(DecodeError::Oversized);
        }
        let mut r = Reader::new(data);
        let kind = r.u8()?;
        if kind != KIND_HUB_RSP {
            return Err(DecodeError::WrongKind(kind));
        }
        match r.u8()? {
            op::HELLO => Ok(Response::Cookie {
                cookie: r.array()?,
                observed: r.addr()?,
            }),
            op::REGISTER => Ok(Response::Registered {
                room_id: r.u64()?,
                ttl_s: r.u16()?,
                observed: r.addr()?,
            }),
            op::JOIN => Ok(Response::Joined {
                room_id: r.u64()?,
                link: r.u16()?,
                host_observed: r.addr()?,
                candidates: r.candidates()?,
            }),
            op::PEER => Ok(Response::Peer {
                room_id: r.u64()?,
                link: r.u16()?,
                guest_observed: r.addr()?,
                candidates: r.candidates()?,
            }),
            op::ERROR => Ok(Response::Error {
                req_op: r.u8()?,
                code: ErrorCode(r.u8()?),
            }),
            other => Err(DecodeError::UnknownOp(other)),
        }
    }
}

/// A parsed `RELAY` envelope that borrows the datagram it came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Relay<'a> {
    /// Room the envelope belongs to.
    pub room_id: u64,
    /// Guest link inside that room.
    pub link: u16,
    /// The datagram being relayed.
    pub inner: &'a [u8],
}

/// Appends a `RELAY` envelope around `inner` to `out`.
///
/// Fails with [`DecodeError::Oversized`] when `inner` is empty or longer than
/// [`MAX_INNER_DATAGRAM`].
pub fn encode_relay(
    room_id: u64,
    link: u16,
    inner: &[u8],
    out: &mut Vec<u8>,
) -> Result<(), DecodeError> {
    if inner.is_empty() || inner.len() > MAX_INNER_DATAGRAM {
        return Err(DecodeError::Oversized);
    }
    out.reserve(RELAY_OVERHEAD + inner.len());
    out.push(KIND_RELAY);
    out.extend_from_slice(&room_id.to_le_bytes());
    out.extend_from_slice(&link.to_le_bytes());
    out.extend_from_slice(inner);
    Ok(())
}

/// Parses a `RELAY` datagram without copying its payload.
pub fn parse_relay(data: &[u8]) -> Result<Relay<'_>, DecodeError> {
    if data.len() > MAX_DATAGRAM {
        return Err(DecodeError::Oversized);
    }
    let mut r = Reader::new(data);
    let kind = r.u8()?;
    if kind != KIND_RELAY {
        return Err(DecodeError::WrongKind(kind));
    }
    let room_id = r.u64()?;
    let link = r.u16()?;
    if r.buf.is_empty() {
        return Err(DecodeError::Truncated);
    }
    Ok(Relay {
        room_id,
        link,
        inner: r.buf,
    })
}

/// Length of a `PUNCH` datagram.
pub const PUNCH_LEN: usize = 9;

/// Builds a `PUNCH` datagram for `room_id`.
pub fn encode_punch(room_id: u64) -> [u8; PUNCH_LEN] {
    let mut d = [0u8; PUNCH_LEN];
    d[0] = KIND_PUNCH;
    d[1..].copy_from_slice(&room_id.to_le_bytes());
    d
}

/// Returns the room id of a `PUNCH` datagram.
pub fn parse_punch(data: &[u8]) -> Result<u64, DecodeError> {
    if data.len() > MAX_DATAGRAM {
        return Err(DecodeError::Oversized);
    }
    let mut r = Reader::new(data);
    let kind = r.u8()?;
    if kind != KIND_PUNCH {
        return Err(DecodeError::WrongKind(kind));
    }
    r.u64()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v4(a: u8, port: u16) -> SocketAddr {
        SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 0, 0, a)), port)
    }

    fn v6(port: u16) -> SocketAddr {
        SocketAddr::new(
            IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 7)),
            port,
        )
    }

    fn requests() -> Vec<Request> {
        let cookie = [9, 8, 7, 6, 5, 4, 3, 2];
        vec![
            Request {
                cookie: [0; 8],
                body: RequestBody::Hello,
            },
            Request {
                cookie,
                body: RequestBody::Register {
                    room_id: 0x0123_4567_89ab_cdef,
                    host_token: 77,
                    wire_version: 1,
                    max_players: 8,
                    candidates: vec![v4(1, 27078), v6(5), v4(2, 1), v4(3, 2)],
                },
            },
            Request {
                cookie,
                body: RequestBody::Join {
                    room_id: 5,
                    wire_version: 1,
                    candidates: vec![],
                },
            },
            Request {
                cookie,
                body: RequestBody::Leave {
                    room_id: 5,
                    link: 3,
                    host_token: 99,
                },
            },
        ]
    }

    #[test]
    fn request_round_trip_and_padding() {
        for req in requests() {
            let mut buf = Vec::new();
            req.encode(&mut buf);
            assert!(buf.len() >= MIN_REQUEST_LEN);
            assert_eq!(Request::decode(&buf).unwrap(), req);
        }
    }

    #[test]
    fn request_truncation_is_rejected() {
        for req in requests() {
            let mut buf = Vec::new();
            req.encode(&mut buf);
            // The meaningful length is what the encoder wrote before padding.
            let mut raw = vec![KIND_HUB_REQ, req.body.op()];
            raw.extend_from_slice(&req.cookie);
            req.body.encode(&mut raw);
            for cut in 0..raw.len() {
                assert!(Request::decode(&raw[..cut]).is_err());
            }
        }
    }

    #[test]
    fn response_round_trip() {
        let list = vec![
            Response::Cookie {
                cookie: [1; 8],
                observed: v4(1, 2),
            },
            Response::Cookie {
                cookie: [1; 8],
                observed: v6(2),
            },
            Response::Registered {
                room_id: 1,
                ttl_s: 30,
                observed: v4(1, 2),
            },
            Response::Joined {
                room_id: 1,
                link: 4,
                host_observed: v6(9),
                candidates: vec![v4(1, 1), v4(2, 2)],
            },
            Response::Peer {
                room_id: 1,
                link: 4,
                guest_observed: v4(8, 8),
                candidates: vec![v6(1)],
            },
            Response::Error {
                req_op: op::JOIN,
                code: ErrorCode::ROOM_FULL,
            },
        ];
        for rsp in list {
            let mut buf = Vec::new();
            rsp.encode(&mut buf);
            assert_eq!(Response::decode(&buf).unwrap(), rsp);
            for cut in 0..buf.len() {
                assert!(Response::decode(&buf[..cut]).is_err());
            }
        }
    }

    #[test]
    fn candidate_limit_and_family() {
        let mut raw = vec![KIND_HUB_REQ, op::JOIN, 0, 0, 0, 0, 0, 0, 0, 0];
        raw.extend_from_slice(&1u64.to_le_bytes());
        raw.extend_from_slice(&1u16.to_le_bytes());
        raw.push(5);
        assert_eq!(
            Request::decode(&raw),
            Err(DecodeError::TooManyCandidates(5))
        );

        let mut raw = vec![KIND_HUB_REQ, op::JOIN, 0, 0, 0, 0, 0, 0, 0, 0];
        raw.extend_from_slice(&1u64.to_le_bytes());
        raw.extend_from_slice(&1u16.to_le_bytes());
        raw.extend_from_slice(&[1, 5, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(Request::decode(&raw), Err(DecodeError::BadAddrFamily(5)));
    }

    #[test]
    fn encoder_caps_candidates() {
        let req = Request {
            cookie: [0; 8],
            body: RequestBody::Join {
                room_id: 1,
                wire_version: 1,
                candidates: (0..9).map(|i| v4(i, 1)).collect(),
            },
        };
        let mut buf = Vec::new();
        req.encode(&mut buf);
        match Request::decode(&buf).unwrap().body {
            RequestBody::Join { candidates, .. } => assert_eq!(candidates.len(), MAX_CANDIDATES),
            _ => panic!("wrong body"),
        }
    }

    #[test]
    fn oversized_and_wrong_kind() {
        let big = vec![KIND_HUB_REQ; MAX_DATAGRAM + 1];
        assert_eq!(Request::decode(&big), Err(DecodeError::Oversized));
        assert_eq!(parse_relay(&big), Err(DecodeError::Oversized));
        assert_eq!(
            Response::decode(&[KIND_HUB_REQ, 1]),
            Err(DecodeError::WrongKind(KIND_HUB_REQ))
        );
        assert_eq!(Request::decode(&[]), Err(DecodeError::Truncated));
    }

    #[test]
    fn relay_wrap_and_unwrap() {
        let inner = [0x12u8, 1, 2, 3];
        let mut buf = Vec::new();
        encode_relay(0xdead_beef, 7, &inner, &mut buf).unwrap();
        assert_eq!(buf.len(), RELAY_OVERHEAD + inner.len());
        let r = parse_relay(&buf).unwrap();
        assert_eq!((r.room_id, r.link, r.inner), (0xdead_beef, 7, &inner[..]));
        // The payload is borrowed from the input, not copied.
        assert_eq!(r.inner.as_ptr(), buf[RELAY_OVERHEAD..].as_ptr());
    }

    #[test]
    fn relay_limits() {
        let mut buf = Vec::new();
        let full = vec![1u8; MAX_INNER_DATAGRAM];
        encode_relay(1, 1, &full, &mut buf).unwrap();
        assert_eq!(buf.len(), MAX_DATAGRAM);
        assert!(parse_relay(&buf).is_ok());
        let mut buf = Vec::new();
        assert_eq!(
            encode_relay(1, 1, &vec![1u8; MAX_INNER_DATAGRAM + 1], &mut buf),
            Err(DecodeError::Oversized)
        );
        assert_eq!(
            encode_relay(1, 1, &[], &mut buf),
            Err(DecodeError::Oversized)
        );
        assert!(buf.is_empty());
        for cut in 0..=RELAY_OVERHEAD {
            let mut b = vec![KIND_RELAY];
            b.resize(cut.max(1), 0);
            assert!(parse_relay(&b).is_err());
        }
    }

    #[test]
    fn punch_round_trip() {
        let d = encode_punch(0x1122_3344_5566_7788);
        assert_eq!(parse_punch(&d), Ok(0x1122_3344_5566_7788));
        assert_eq!(parse_punch(&d[..8]), Err(DecodeError::Truncated));
        assert_eq!(parse_punch(&[0x12; 9]), Err(DecodeError::WrongKind(0x12)));
    }

    #[test]
    fn addr_round_trip() {
        for a in [v4(1, 65535), v6(0)] {
            let mut b = Vec::new();
            write_addr(&mut b, a);
            assert_eq!(b.len(), if a.is_ipv4() { 7 } else { 19 });
            assert_eq!(read_addr(&b), Ok(a));
        }
    }
}
