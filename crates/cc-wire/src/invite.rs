use blake2::{Blake2s256, Digest};
use std::fmt;
use std::net::Ipv6Addr;

const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const CODE_CHARS: usize = 20;
const SECRET_BYTES: usize = 13;

/// Why an invite string was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InviteError {
    /// The code holds a character outside the alphabet.
    BadCharacter(char),
    /// The code does not have exactly 20 characters; carries the count found.
    BadLength(usize),
    /// An `@` or `#` suffix has nothing after it.
    EmptyAddress,
    /// The address suffixes are in the wrong order or repeated.
    BadSuffix,
    /// A host name or IP literal is malformed.
    BadHost,
    /// A port is not a number from 1 to 65535.
    BadPort,
    /// A bracketed IPv6 literal is malformed.
    BadIpv6,
}

impl fmt::Display for InviteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadCharacter(c) => write!(f, "character {c:?} is not allowed in an invite code"),
            Self::BadLength(n) => write!(f, "invite code has {n} characters, expected 20"),
            Self::EmptyAddress => f.write_str("empty address after @ or #"),
            Self::BadSuffix => f.write_str("address suffixes must be @hub, #host or @hub#host"),
            Self::BadHost => f.write_str("malformed host"),
            Self::BadPort => f.write_str("malformed port"),
            Self::BadIpv6 => f.write_str("malformed IPv6 address"),
        }
    }
}

impl std::error::Error for InviteError {}

/// The secret every participant of a session shares, plus where to find the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invite {
    /// 100 bits of secret in 13 bytes; the last four bits are zero.
    pub secret: [u8; SECRET_BYTES],
    /// Hub address (`host` or `host:port`), if the invite names one.
    pub hub: Option<String>,
    /// Direct address of the host (`host` or `host:port`), if the invite names one.
    pub direct: Option<String>,
}

impl Invite {
    /// Builds an invite from caller-supplied random bytes; the four unused bits are cleared.
    pub fn generate(random: [u8; SECRET_BYTES]) -> Self {
        let mut secret = random;
        secret[SECRET_BYTES - 1] &= 0xF0;
        Self {
            secret,
            hub: None,
            direct: None,
        }
    }

    /// Sets the hub address after validating it.
    pub fn set_hub(&mut self, addr: &str) -> Result<(), InviteError> {
        self.hub = Some(normalise_addr(addr)?);
        Ok(())
    }

    /// Sets the direct address after validating it.
    pub fn set_direct(&mut self, addr: &str) -> Result<(), InviteError> {
        self.direct = Some(normalise_addr(addr)?);
        Ok(())
    }

    /// The code alone, in groups of five: `K7Q4M-X2PD9-HTRVA-3NWB8`.
    pub fn code(&self) -> String {
        let mut n: u128 = 0;
        for b in self.secret {
            n = (n << 8) | u128::from(b);
        }
        n >>= 4;
        let mut out = String::with_capacity(CODE_CHARS + 3);
        for i in 0..CODE_CHARS {
            if i > 0 && i % 5 == 0 {
                out.push('-');
            }
            let shift = 5 * (CODE_CHARS - 1 - i);
            let idx = ((n >> shift) & 31) as usize;
            out.push(char::from(ALPHABET[idx]));
        }
        out
    }

    /// Parses any form of section 3 of the protocol. Case, dashes and whitespace inside the
    /// code are ignored; everything else must match exactly.
    pub fn parse(input: &str) -> Result<Self, InviteError> {
        let input = input.trim();
        let split = input.find(['@', '#']).unwrap_or(input.len());
        let (code, rest) = input.split_at(split);

        let mut n: u128 = 0;
        let mut count = 0usize;
        for c in code.chars() {
            if c == '-' || c.is_whitespace() {
                continue;
            }
            let up = c.to_ascii_uppercase();
            let idx = u8::try_from(up)
                .ok()
                .and_then(|b| ALPHABET.iter().position(|&a| a == b))
                .ok_or(InviteError::BadCharacter(c))?;
            count += 1;
            if count <= CODE_CHARS {
                n = (n << 5) | idx as u128;
            }
        }
        if count != CODE_CHARS {
            return Err(InviteError::BadLength(count));
        }
        n <<= 4;
        let bytes = n.to_be_bytes();
        let mut secret = [0u8; SECRET_BYTES];
        secret.copy_from_slice(&bytes[16 - SECRET_BYTES..]);

        let mut invite = Self {
            secret,
            hub: None,
            direct: None,
        };
        let mut rest = rest;
        if let Some(after) = rest.strip_prefix('@') {
            let end = after.find('#').unwrap_or(after.len());
            invite.hub = Some(normalise_addr(&after[..end])?);
            rest = &after[end..];
        }
        if let Some(after) = rest.strip_prefix('#') {
            invite.direct = Some(normalise_addr(after)?);
            rest = "";
        }
        if !rest.is_empty() {
            return Err(InviteError::BadSuffix);
        }
        Ok(invite)
    }

    /// The identifier the hub sees: the first eight bytes of
    /// `BLAKE2s("CyberCross room v1" || secret)` as a little-endian `u64`.
    pub fn room_id(&self) -> u64 {
        let digest = derive(b"CyberCross room v1", &self.secret);
        let mut first = [0u8; 8];
        first.copy_from_slice(&digest[..8]);
        u64::from_le_bytes(first)
    }

    /// The Noise pre-shared key: `BLAKE2s("CyberCross psk v1" || secret)`.
    pub fn psk(&self) -> [u8; 32] {
        derive(b"CyberCross psk v1", &self.secret)
    }
}

impl fmt::Display for Invite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.code())?;
        if let Some(h) = &self.hub {
            write!(f, "@{h}")?;
        }
        if let Some(d) = &self.direct {
            write!(f, "#{d}")?;
        }
        Ok(())
    }
}

fn derive(label: &[u8], secret: &[u8]) -> [u8; 32] {
    let mut h = Blake2s256::new();
    h.update(label);
    h.update(secret);
    h.finalize().into()
}

/// Splits `host[:port]` (IPv6 in brackets) into a host and a port, filling in
/// `default_port` when none is given. The host is returned without brackets.
pub fn split_host_port(addr: &str, default_port: u16) -> Result<(String, u16), InviteError> {
    let (host, port) = parse_host_port(addr)?;
    Ok((host, port.unwrap_or(default_port)))
}

fn parse_host_port(addr: &str) -> Result<(String, Option<u16>), InviteError> {
    if addr.is_empty() {
        return Err(InviteError::EmptyAddress);
    }
    let (host, port_str) = if let Some(inner) = addr.strip_prefix('[') {
        let close = inner.find(']').ok_or(InviteError::BadIpv6)?;
        let ip = &inner[..close];
        ip.parse::<Ipv6Addr>().map_err(|_| InviteError::BadIpv6)?;
        let tail = &inner[close + 1..];
        let port = match tail.strip_prefix(':') {
            Some(p) => Some(p),
            None if tail.is_empty() => None,
            None => return Err(InviteError::BadHost),
        };
        (ip, port)
    } else {
        match addr.split_once(':') {
            Some((h, p)) => {
                if p.contains(':') {
                    return Err(InviteError::BadIpv6);
                }
                (h, Some(p))
            }
            None => (addr, None),
        }
    };
    if !addr.starts_with('[') {
        check_hostname(host)?;
    }
    let port = match port_str {
        None => None,
        Some(p) => {
            if p.is_empty() || p.len() > 5 || !p.bytes().all(|b| b.is_ascii_digit()) {
                return Err(InviteError::BadPort);
            }
            match p.parse::<u16>() {
                Ok(v) if v != 0 => Some(v),
                _ => return Err(InviteError::BadPort),
            }
        }
    };
    Ok((host.to_owned(), port))
}

fn check_hostname(host: &str) -> Result<(), InviteError> {
    if host.is_empty() || host.len() > 253 {
        return Err(InviteError::BadHost);
    }
    for label in host.split('.') {
        let ok = !label.is_empty()
            && label.len() <= 63
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            && !label.starts_with('-')
            && !label.ends_with('-');
        if !ok {
            return Err(InviteError::BadHost);
        }
    }
    Ok(())
}

/// Validates an address and returns it in the form the invite stores.
fn normalise_addr(addr: &str) -> Result<String, InviteError> {
    let addr = addr.trim();
    parse_host_port(addr)?;
    Ok(addr.to_owned())
}
