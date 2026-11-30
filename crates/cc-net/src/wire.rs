//! Byte layouts of section 6: handshake messages, DATA headers and frames.

use crate::{CHANNELS, MAX_MESSAGE};

pub(crate) const KIND_HS_INIT: u8 = 0x10;
pub(crate) const KIND_HS_RESP: u8 = 0x11;
pub(crate) const KIND_DATA: u8 = 0x12;

/// `[kind][wire_version:2][init_conn:4]`.
pub(crate) const HS_INIT_HEADER: usize = 7;
/// `[kind][init_conn:4]`; `resp_conn` travels inside the encrypted payload.
pub(crate) const HS_RESP_HEADER: usize = 5;
/// `resp_conn` at the start of the decrypted `HS_RESP` payload.
pub(crate) const RESP_CONN_LEN: usize = 4;
/// Ephemeral public key that opens every Noise message.
pub(crate) const NOISE_EPHEMERAL: usize = 32;
/// Authentication tag of ChaCha20-Poly1305.
pub(crate) const TAG_LEN: usize = 16;
/// Shortest valid `HS_INIT`: header, ephemeral key and the tag over an empty payload.
pub(crate) const HS_INIT_MIN: usize = HS_INIT_HEADER + NOISE_EPHEMERAL + TAG_LEN;
/// Shortest valid `HS_RESP`: header, ephemeral key and the tag over a payload that holds
/// `resp_conn`.
pub(crate) const HS_RESP_MIN: usize = HS_RESP_HEADER + NOISE_EPHEMERAL + RESP_CONN_LEN + TAG_LEN;

/// `[kind][dst_conn:4][counter:8]`, also the associated data.
pub(crate) const DATA_HEADER: usize = 13;
/// `[flags:1][ack_base:4][ack_bits:4]` at the start of every plaintext.
pub(crate) const ACK_FIELDS: usize = 9;
/// Smallest datagram that can hold a DATA packet.
pub(crate) const DATA_MIN: usize = DATA_HEADER + ACK_FIELDS + TAG_LEN;

pub(crate) const FLAG_ACK: u8 = 0x01;

const FRAME_UNRELIABLE: u8 = 0x01;
const FRAME_RELIABLE: u8 = 0x02;
const FRAME_PING: u8 = 0x03;
const FRAME_PONG: u8 = 0x04;
const FRAME_CLOSE: u8 = 0x05;

/// Bytes a frame header takes before its payload.
pub(crate) const UNRELIABLE_OVERHEAD: usize = 3;
pub(crate) const RELIABLE_OVERHEAD: usize = 6;

/// A parsed frame borrowing from the decrypted packet.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Frame<'a> {
    Unreliable(&'a [u8]),
    Reliable {
        channel: u8,
        seq: u16,
        data: &'a [u8],
    },
    Ping(u32),
    Pong(u32),
    Close(u8),
}

/// Splits the front off a slice, or `None` when it is too short.
fn take<'a>(buf: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (head, tail) = buf.split_at_checked(n)?;
    *buf = tail;
    Some(head)
}

fn take_u8(buf: &mut &[u8]) -> Option<u8> {
    take(buf, 1)?.first().copied()
}

fn take_u16(buf: &mut &[u8]) -> Option<u16> {
    Some(u16::from_le_bytes(take(buf, 2)?.try_into().ok()?))
}

fn take_u32(buf: &mut &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(take(buf, 4)?.try_into().ok()?))
}

/// Reads a little-endian `u32` at a fixed offset.
pub(crate) fn read_u32(buf: &[u8], at: usize) -> Option<u32> {
    let mut rest = buf.get(at..)?;
    take_u32(&mut rest)
}

/// Reads a little-endian `u16` at a fixed offset.
pub(crate) fn read_u16(buf: &[u8], at: usize) -> Option<u16> {
    let mut rest = buf.get(at..)?;
    take_u16(&mut rest)
}

/// Reads a little-endian `u64` at a fixed offset.
pub(crate) fn read_u64(buf: &[u8], at: usize) -> Option<u64> {
    let mut rest = buf.get(at..)?;
    Some(u64::from_le_bytes(take(&mut rest, 8)?.try_into().ok()?))
}

/// Parses every frame of a decrypted packet body into `out`. Fails on a truncated frame,
/// an unknown frame type, a channel out of range or a message above `MAX_MESSAGE`: the
/// packet is authentic, so such input means the peer is broken or hostile.
pub(crate) fn parse_frames<'a>(mut body: &'a [u8], out: &mut Vec<Frame<'a>>) -> Result<(), ()> {
    while !body.is_empty() {
        let kind = take_u8(&mut body).ok_or(())?;
        let frame = match kind {
            FRAME_UNRELIABLE => {
                let len = usize::from(take_u16(&mut body).ok_or(())?);
                if len > MAX_MESSAGE {
                    return Err(());
                }
                Frame::Unreliable(take(&mut body, len).ok_or(())?)
            }
            FRAME_RELIABLE => {
                let channel = take_u8(&mut body).ok_or(())?;
                let seq = take_u16(&mut body).ok_or(())?;
                let len = usize::from(take_u16(&mut body).ok_or(())?);
                if usize::from(channel) >= CHANNELS || len > MAX_MESSAGE {
                    return Err(());
                }
                Frame::Reliable {
                    channel,
                    seq,
                    data: take(&mut body, len).ok_or(())?,
                }
            }
            FRAME_PING => Frame::Ping(take_u32(&mut body).ok_or(())?),
            FRAME_PONG => Frame::Pong(take_u32(&mut body).ok_or(())?),
            FRAME_CLOSE => Frame::Close(take_u8(&mut body).ok_or(())?),
            _ => return Err(()),
        };
        out.push(frame);
    }
    Ok(())
}

/// Appends an unreliable frame. The caller has checked `data.len() <= MAX_MESSAGE`.
pub(crate) fn put_unreliable(out: &mut Vec<u8>, data: &[u8]) {
    out.push(FRAME_UNRELIABLE);
    out.extend_from_slice(&(data.len() as u16).to_le_bytes());
    out.extend_from_slice(data);
}

/// Appends a reliable frame. The caller has checked `data.len() <= MAX_MESSAGE`.
pub(crate) fn put_reliable(out: &mut Vec<u8>, channel: u8, seq: u16, data: &[u8]) {
    out.push(FRAME_RELIABLE);
    out.push(channel);
    out.extend_from_slice(&seq.to_le_bytes());
    out.extend_from_slice(&(data.len() as u16).to_le_bytes());
    out.extend_from_slice(data);
}

pub(crate) fn put_ping(out: &mut Vec<u8>, id: u32) {
    out.push(FRAME_PING);
    out.extend_from_slice(&id.to_le_bytes());
}

pub(crate) fn put_pong(out: &mut Vec<u8>, id: u32) {
    out.push(FRAME_PONG);
    out.extend_from_slice(&id.to_le_bytes());
}

pub(crate) fn put_close(out: &mut Vec<u8>, reason: u8) {
    out.push(FRAME_CLOSE);
    out.push(reason);
}

/// The 13-byte DATA header, used both on the wire and as associated data.
pub(crate) fn data_header(dst_conn: u32, counter: u64) -> [u8; DATA_HEADER] {
    let mut h = [0u8; DATA_HEADER];
    h[0] = KIND_DATA;
    h[1..5].copy_from_slice(&dst_conn.to_le_bytes());
    h[5..13].copy_from_slice(&counter.to_le_bytes());
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let mut body = Vec::new();
        put_unreliable(&mut body, b"abc");
        put_reliable(&mut body, 2, 0xfffe, b"hello");
        put_ping(&mut body, 7);
        put_pong(&mut body, 9);
        put_close(&mut body, 3);
        let mut frames = Vec::new();
        parse_frames(&body, &mut frames).unwrap();
        assert_eq!(
            frames,
            vec![
                Frame::Unreliable(b"abc"),
                Frame::Reliable {
                    channel: 2,
                    seq: 0xfffe,
                    data: b"hello"
                },
                Frame::Ping(7),
                Frame::Pong(9),
                Frame::Close(3),
            ]
        );
    }

    #[test]
    fn truncated_and_unknown_frames_fail() {
        let mut body = Vec::new();
        put_reliable(&mut body, 1, 5, b"payload");
        for cut in 1..body.len() {
            let mut frames = Vec::new();
            assert!(
                parse_frames(&body[..cut], &mut frames).is_err(),
                "cut {cut}"
            );
        }
        assert!(parse_frames(&[0x7f], &mut Vec::new()).is_err());
        assert!(parse_frames(&[0x00], &mut Vec::new()).is_err());
    }

    #[test]
    fn oversize_and_bad_channel_fail() {
        let mut body = vec![FRAME_RELIABLE, 4, 0, 0, 0, 0];
        assert!(parse_frames(&body, &mut Vec::new()).is_err());
        body = vec![FRAME_UNRELIABLE];
        body.extend_from_slice(&((MAX_MESSAGE + 1) as u16).to_le_bytes());
        body.resize(body.len() + MAX_MESSAGE + 1, 0);
        assert!(parse_frames(&body, &mut Vec::new()).is_err());
    }
}
