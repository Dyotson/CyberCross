//! Noise handshake and packet protection.
//!
//! The handshake is `Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s`. In that pattern the first
//! message is `psk, e` followed by an encrypted payload, and the payload key depends only
//! on the PSK, the prologue and the ephemeral public key. Opening it therefore costs one
//! hash and one AEAD check, and no Diffie-Hellman, which is what lets a host throw away
//! a stranger's `HS_INIT` cheaply.
//!
//! Once the handshake is done the two transport keys are taken from the Noise split and
//! used with ChaCha20-Poly1305 directly. `snow`'s own transport mode cannot bind
//! associated data, and the DATA header has to be authenticated. The nonce is the Noise
//! ChaChaPoly one: four zero bytes followed by the packet counter, little-endian.

use chacha20poly1305::aead::AeadInPlace;
use chacha20poly1305::{ChaCha20Poly1305, KeyInit};
use snow::params::NoiseParams;
use snow::{Builder, HandshakeState};
use zeroize::Zeroizing;

use crate::wire::TAG_LEN;

const PATTERN: &str = "Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s";
const PROLOGUE_TAG: &[u8] = b"CyberCross";

/// A handshake step failed. Callers never learn why; the packet is simply dropped.
#[derive(Debug)]
pub(crate) struct CryptoError;

/// Transport keys of one connection: what to send with and what to receive with.
pub(crate) struct Keys {
    pub(crate) send: Zeroizing<[u8; 32]>,
    pub(crate) recv: Zeroizing<[u8; 32]>,
}

fn builder<'a>(psk: &'a [u8; 32], prologue: &'a [u8]) -> Result<Builder<'a>, CryptoError> {
    let params: NoiseParams = PATTERN.parse().map_err(|_| CryptoError)?;
    Builder::new(params)
        .psk(0, psk)
        .map_err(|_| CryptoError)?
        .prologue(prologue)
        .map_err(|_| CryptoError)
}

/// `"CyberCross" || wire_version:2 || room_id:8 || init_conn:4`, integers little-endian
/// like the packet headers. Binding `init_conn` makes the connection id in the cleartext
/// `HS_INIT` and `HS_RESP` headers authenticated: an altered copy fails the first check.
fn prologue(wire_version: u16, room_id: u64, init_conn: u32) -> [u8; 24] {
    let mut p = [0u8; 24];
    p[..10].copy_from_slice(PROLOGUE_TAG);
    p[10..12].copy_from_slice(&wire_version.to_le_bytes());
    p[12..20].copy_from_slice(&room_id.to_le_bytes());
    p[20..24].copy_from_slice(&init_conn.to_le_bytes());
    p
}

/// Starts a handshake as the guest and returns the state with the first Noise message.
pub(crate) fn initiate(
    psk: &[u8; 32],
    room_id: u64,
    wire_version: u16,
    init_conn: u32,
    hello: &[u8],
) -> Result<(HandshakeState, Vec<u8>), CryptoError> {
    let pro = prologue(wire_version, room_id, init_conn);
    let mut hs = builder(psk, &pro)?
        .build_initiator()
        .map_err(|_| CryptoError)?;
    let mut msg = vec![0u8; hello.len() + 32 + TAG_LEN + 16];
    let n = hs.write_message(hello, &mut msg).map_err(|_| CryptoError)?;
    msg.truncate(n);
    Ok((hs, msg))
}

/// Opens the first Noise message as the host. Fails, without any key agreement having
/// run, unless the sender knew the PSK.
pub(crate) fn open_first(
    psk: &[u8; 32],
    room_id: u64,
    wire_version: u16,
    init_conn: u32,
    message: &[u8],
) -> Result<(HandshakeState, Vec<u8>), CryptoError> {
    let pro = prologue(wire_version, room_id, init_conn);
    let mut hs = builder(psk, &pro)?
        .build_responder()
        .map_err(|_| CryptoError)?;
    let mut payload = vec![0u8; message.len()];
    let n = hs
        .read_message(message, &mut payload)
        .map_err(|_| CryptoError)?;
    payload.truncate(n);
    Ok((hs, payload))
}

/// Writes the second Noise message as the host and derives the transport keys.
pub(crate) fn respond(
    mut hs: HandshakeState,
    welcome: &[u8],
) -> Result<(Vec<u8>, Keys), CryptoError> {
    let mut msg = vec![0u8; welcome.len() + 32 + TAG_LEN + 16];
    let n = hs
        .write_message(welcome, &mut msg)
        .map_err(|_| CryptoError)?;
    msg.truncate(n);
    let keys = split(&mut hs, false)?;
    Ok((msg, keys))
}

/// Reads the second Noise message as the guest. On failure the handshake state is left
/// as it was, so a forged reply does not spoil the real one.
pub(crate) fn complete(
    hs: &mut HandshakeState,
    message: &[u8],
) -> Result<(Vec<u8>, Keys), CryptoError> {
    let mut payload = vec![0u8; message.len()];
    let n = hs
        .read_message(message, &mut payload)
        .map_err(|_| CryptoError)?;
    payload.truncate(n);
    let keys = split(hs, true)?;
    Ok((payload, keys))
}

fn split(hs: &mut HandshakeState, initiator: bool) -> Result<Keys, CryptoError> {
    if !hs.is_handshake_finished() {
        return Err(CryptoError);
    }
    let (i2r, r2i) = hs.dangerously_get_raw_split();
    let (i2r, r2i) = (Zeroizing::new(i2r), Zeroizing::new(r2i));
    Ok(if initiator {
        Keys {
            send: i2r,
            recv: r2i,
        }
    } else {
        Keys {
            send: r2i,
            recv: i2r,
        }
    })
}

/// One direction of a connection's packet protection.
pub(crate) struct PacketCipher(ChaCha20Poly1305);

fn nonce(counter: u64) -> chacha20poly1305::Nonce {
    let mut n = [0u8; 12];
    n[4..].copy_from_slice(&counter.to_le_bytes());
    n.into()
}

impl PacketCipher {
    pub(crate) fn new(key: &[u8; 32]) -> Self {
        PacketCipher(ChaCha20Poly1305::new(key.into()))
    }

    /// Encrypts `buf` in place and appends the tag. Each counter must be used once.
    pub(crate) fn seal(
        &self,
        counter: u64,
        aad: &[u8],
        buf: &mut Vec<u8>,
    ) -> Result<(), CryptoError> {
        let tag = self
            .0
            .encrypt_in_place_detached(&nonce(counter), aad, buf)
            .map_err(|_| CryptoError)?;
        buf.extend_from_slice(&tag);
        Ok(())
    }

    /// Verifies and decrypts `ciphertext || tag` into `out`.
    pub(crate) fn open(
        &self,
        counter: u64,
        aad: &[u8],
        sealed: &[u8],
        out: &mut Vec<u8>,
    ) -> Result<(), CryptoError> {
        let split_at = sealed.len().checked_sub(TAG_LEN).ok_or(CryptoError)?;
        let (ct, tag) = sealed.split_at_checked(split_at).ok_or(CryptoError)?;
        let tag: [u8; TAG_LEN] = tag.try_into().map_err(|_| CryptoError)?;
        out.clear();
        out.extend_from_slice(ct);
        self.0
            .decrypt_in_place_detached(&nonce(counter), aad, out, &tag.into())
            .map_err(|_| {
                out.clear();
                CryptoError
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PSK: [u8; 32] = [7; 32];

    fn handshake() -> (Keys, Keys, Vec<u8>, Vec<u8>) {
        let (mut ini, msg1) = initiate(&PSK, 42, 1, 77, b"hello").unwrap();
        let (resp, hello) = open_first(&PSK, 42, 1, 77, &msg1).unwrap();
        let (msg2, host_keys) = respond(resp, b"welcome").unwrap();
        let (welcome, guest_keys) = complete(&mut ini, &msg2).unwrap();
        (guest_keys, host_keys, hello, welcome)
    }

    #[test]
    fn handshake_carries_payloads_and_matching_keys() {
        let (g, h, hello, welcome) = handshake();
        assert_eq!(hello, b"hello");
        assert_eq!(welcome, b"welcome");
        assert_eq!(*g.send, *h.recv);
        assert_eq!(*g.recv, *h.send);
        assert_ne!(*g.send, *g.recv);
    }

    #[test]
    fn wrong_psk_room_or_version_fails_to_open() {
        let (_, msg1) = initiate(&PSK, 42, 1, 77, b"hello").unwrap();
        assert!(open_first(&[8; 32], 42, 1, 77, &msg1).is_err());
        assert!(open_first(&PSK, 43, 1, 77, &msg1).is_err());
        assert!(open_first(&PSK, 42, 2, 77, &msg1).is_err());
        assert!(open_first(&PSK, 42, 1, 78, &msg1).is_err(), "init_conn");
        assert!(open_first(&PSK, 42, 1, 77, &msg1).is_ok());
    }

    #[test]
    fn tampered_first_message_fails() {
        let (_, mut msg1) = initiate(&PSK, 42, 1, 77, b"hello").unwrap();
        for i in 0..msg1.len() {
            msg1[i] ^= 1;
            assert!(open_first(&PSK, 42, 1, 77, &msg1).is_err(), "byte {i}");
            msg1[i] ^= 1;
        }
    }

    #[test]
    fn forged_reply_does_not_spoil_the_handshake() {
        let (mut ini, msg1) = initiate(&PSK, 42, 1, 77, b"hello").unwrap();
        let (resp, _) = open_first(&PSK, 42, 1, 77, &msg1).unwrap();
        let (msg2, _) = respond(resp, b"welcome").unwrap();
        let mut bad = msg2.clone();
        bad[40] ^= 0x55;
        assert!(complete(&mut ini, &bad).is_err());
        assert!(complete(&mut ini, &[0u8; 20]).is_err());
        assert!(complete(&mut ini, &msg2).is_ok());
    }

    #[test]
    fn packets_round_trip_and_bind_the_header() {
        let (g, h, ..) = handshake();
        let tx = PacketCipher::new(&g.send);
        let rx = PacketCipher::new(&h.recv);
        let aad = [0x12u8; 13];
        let mut buf = b"plaintext".to_vec();
        tx.seal(9, &aad, &mut buf).unwrap();
        assert_eq!(buf.len(), 9 + TAG_LEN);
        let mut out = Vec::new();
        assert!(rx.open(9, &aad, &buf, &mut out).is_ok());
        assert_eq!(out, b"plaintext");
        assert!(rx.open(10, &aad, &buf, &mut out).is_err());
        let mut other = aad;
        other[0] ^= 1;
        assert!(rx.open(9, &other, &buf, &mut out).is_err());
        assert!(rx.open(9, &aad, &buf[..buf.len() - 1], &mut out).is_err());
        assert!(rx.open(9, &aad, &[1, 2, 3], &mut out).is_err());
    }

    #[test]
    fn matches_snow_transport_without_associated_data() {
        // With empty associated data the raw-key cipher must agree with snow's own
        // transport state: same key direction, same nonce layout.
        let (mut ini, msg1) = initiate(&PSK, 5, 1, 77, b"x").unwrap();
        let (resp, _) = open_first(&PSK, 5, 1, 77, &msg1).unwrap();
        let mut resp2 = resp;
        let mut msg2 = vec![0u8; 128];
        let n = resp2.write_message(b"y", &mut msg2).unwrap();
        let mut payload = vec![0u8; 128];
        ini.read_message(&msg2[..n], &mut payload).unwrap();
        let guest_keys = split(&mut ini, true).unwrap();
        let host_keys = split(&mut resp2, false).unwrap();
        let snow_guest = ini.into_stateless_transport_mode().unwrap();

        let mut sealed = vec![0u8; 64];
        let n = snow_guest
            .write_message(77, b"from guest", &mut sealed)
            .unwrap();
        let mut out = Vec::new();
        PacketCipher::new(&host_keys.recv)
            .open(77, &[], &sealed[..n], &mut out)
            .unwrap();
        assert_eq!(out, b"from guest");

        let mut buf = b"from host".to_vec();
        PacketCipher::new(&host_keys.send)
            .seal(3, &[], &mut buf)
            .unwrap();
        let mut plain = vec![0u8; 64];
        let n = snow_guest.read_message(3, &buf, &mut plain).unwrap();
        assert_eq!(&plain[..n], b"from host");
        assert_eq!(*guest_keys.recv, *host_keys.send);
    }
}
