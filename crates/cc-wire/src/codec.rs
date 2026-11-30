use crate::text::TextError;
use crate::{MAX_MESSAGE, MAX_PLAYERS, MAX_POSITION};
use std::fmt;

/// Why a buffer could not be decoded or a value could not be encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireError {
    /// The buffer ended before the field did.
    Truncated,
    /// Bytes were left over after the last field.
    Trailing,
    /// A message exceeds `MAX_MESSAGE`.
    TooLarge,
    /// A string is longer than its limit.
    TooLong,
    /// A string is not valid UTF-8.
    InvalidUtf8,
    /// A string breaks the text rules.
    Text(TextError),
    /// A float is NaN or infinite.
    NotFinite,
    /// A number is outside its allowed range; the name says which field.
    OutOfRange(&'static str),
    /// An enumeration or flag field holds an undefined value; the name says which.
    BadEnum(&'static str),
    /// A player id is outside `1..=MAX_PLAYERS`.
    BadId(u8),
    /// The handshake magic is wrong.
    BadMagic,
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => f.write_str("buffer too short"),
            Self::Trailing => f.write_str("trailing bytes"),
            Self::TooLarge => f.write_str("message too large"),
            Self::TooLong => f.write_str("string too long"),
            Self::InvalidUtf8 => f.write_str("invalid UTF-8"),
            Self::Text(e) => write!(f, "bad text: {e}"),
            Self::NotFinite => f.write_str("float is not finite"),
            Self::OutOfRange(what) => write!(f, "{what} out of range"),
            Self::BadEnum(what) => write!(f, "undefined {what}"),
            Self::BadId(id) => write!(f, "bad player id {id}"),
            Self::BadMagic => f.write_str("bad magic"),
        }
    }
}

impl std::error::Error for WireError {}

impl From<TextError> for WireError {
    fn from(e: TextError) -> Self {
        Self::Text(e)
    }
}

/// Rule shared by readers and writers: a player id names one of the eight slots.
pub(crate) fn check_id(id: u8) -> Result<u8, WireError> {
    if (1..=MAX_PLAYERS).contains(&id) {
        Ok(id)
    } else {
        Err(WireError::BadId(id))
    }
}

pub(crate) fn check_finite(v: f32) -> Result<f32, WireError> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(WireError::NotFinite)
    }
}

pub(crate) fn check_pos(p: [f32; 3]) -> Result<[f32; 3], WireError> {
    for c in p {
        check_finite(c)?;
        if c.abs() > MAX_POSITION {
            return Err(WireError::OutOfRange("position"));
        }
    }
    Ok(p)
}

/// Bounds-checked little-endian reader over a byte slice.
#[derive(Debug, Clone)]
pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    /// Starts reading at the beginning of `buf`.
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    /// Bytes not read yet.
    pub fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }

    /// Fails with `Trailing` unless every byte was consumed.
    pub fn finish(self) -> Result<(), WireError> {
        if self.remaining() == 0 {
            Ok(())
        } else {
            Err(WireError::Trailing)
        }
    }

    /// Takes the next `n` bytes.
    pub fn bytes(&mut self, n: usize) -> Result<&'a [u8], WireError> {
        let end = self.pos.checked_add(n).ok_or(WireError::Truncated)?;
        let out = self.buf.get(self.pos..end).ok_or(WireError::Truncated)?;
        self.pos = end;
        Ok(out)
    }

    /// Takes a fixed-size array.
    pub fn array<const N: usize>(&mut self) -> Result<[u8; N], WireError> {
        self.bytes(N)?.try_into().map_err(|_| WireError::Truncated)
    }

    /// Reads one byte.
    pub fn u8(&mut self) -> Result<u8, WireError> {
        Ok(self.array::<1>()?[0])
    }

    /// Reads a `u16`.
    pub fn u16(&mut self) -> Result<u16, WireError> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    /// Reads an `i16`.
    pub fn i16(&mut self) -> Result<i16, WireError> {
        Ok(i16::from_le_bytes(self.array()?))
    }

    /// Reads a `u32`.
    pub fn u32(&mut self) -> Result<u32, WireError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    /// Reads a `u64`.
    pub fn u64(&mut self) -> Result<u64, WireError> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    /// Reads an `f32` and rejects NaN and infinities.
    pub fn f32(&mut self) -> Result<f32, WireError> {
        check_finite(f32::from_le_bytes(self.array()?))
    }

    /// Reads three `f32` coordinates and checks them against `MAX_POSITION`.
    pub fn pos(&mut self) -> Result<[f32; 3], WireError> {
        let p = [
            f32::from_le_bytes(self.array()?),
            f32::from_le_bytes(self.array()?),
            f32::from_le_bytes(self.array()?),
        ];
        check_pos(p)
    }

    /// Reads three `i16` values.
    pub fn i16x3(&mut self) -> Result<[i16; 3], WireError> {
        Ok([self.i16()?, self.i16()?, self.i16()?])
    }

    /// Reads a player id and checks that it is in `1..=MAX_PLAYERS`.
    pub fn id(&mut self) -> Result<u8, WireError> {
        check_id(self.u8()?)
    }

    /// Reads a length-prefixed string of at most `max` bytes.
    pub fn str8(&mut self, max: usize) -> Result<&'a str, WireError> {
        let len = usize::from(self.u8()?);
        if len > max {
            return Err(WireError::TooLong);
        }
        std::str::from_utf8(self.bytes(len)?).map_err(|_| WireError::InvalidUtf8)
    }
}

/// Appends little-endian fields to a buffer and refuses to grow past a limit.
#[derive(Debug, Clone)]
pub struct Writer {
    buf: Vec<u8>,
    limit: usize,
}

impl Default for Writer {
    fn default() -> Self {
        Self::new()
    }
}

impl Writer {
    /// A writer limited to `MAX_MESSAGE` bytes.
    pub fn new() -> Self {
        Self::with_limit(MAX_MESSAGE)
    }

    /// A writer limited to `limit` bytes.
    pub fn with_limit(limit: usize) -> Self {
        Self {
            buf: Vec::new(),
            limit,
        }
    }

    /// Bytes written so far.
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    /// True when nothing was written.
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    /// Returns the written bytes.
    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    /// Appends raw bytes.
    pub fn bytes(&mut self, b: &[u8]) -> Result<(), WireError> {
        if self.buf.len().saturating_add(b.len()) > self.limit {
            return Err(WireError::TooLarge);
        }
        self.buf.extend_from_slice(b);
        Ok(())
    }

    /// Appends one byte.
    pub fn u8(&mut self, v: u8) -> Result<(), WireError> {
        self.bytes(&[v])
    }

    /// Appends a `u16`.
    pub fn u16(&mut self, v: u16) -> Result<(), WireError> {
        self.bytes(&v.to_le_bytes())
    }

    /// Appends an `i16`.
    pub fn i16(&mut self, v: i16) -> Result<(), WireError> {
        self.bytes(&v.to_le_bytes())
    }

    /// Appends a `u32`.
    pub fn u32(&mut self, v: u32) -> Result<(), WireError> {
        self.bytes(&v.to_le_bytes())
    }

    /// Appends a `u64`.
    pub fn u64(&mut self, v: u64) -> Result<(), WireError> {
        self.bytes(&v.to_le_bytes())
    }

    /// Appends a finite `f32`.
    pub fn f32(&mut self, v: f32) -> Result<(), WireError> {
        self.bytes(&check_finite(v)?.to_le_bytes())
    }

    /// Appends a position after the same checks the reader applies.
    pub fn pos(&mut self, p: [f32; 3]) -> Result<(), WireError> {
        for c in check_pos(p)? {
            self.bytes(&c.to_le_bytes())?;
        }
        Ok(())
    }

    /// Appends three `i16` values.
    pub fn i16x3(&mut self, v: [i16; 3]) -> Result<(), WireError> {
        v.into_iter().try_for_each(|x| self.i16(x))
    }

    /// Appends a player id after checking its range.
    pub fn id(&mut self, id: u8) -> Result<(), WireError> {
        self.u8(check_id(id)?)
    }

    /// Appends a length-prefixed string of at most `max` bytes.
    pub fn str8(&mut self, s: &str, max: usize) -> Result<(), WireError> {
        let len = u8::try_from(s.len()).map_err(|_| WireError::TooLong)?;
        if s.len() > max {
            return Err(WireError::TooLong);
        }
        self.u8(len)?;
        self.bytes(s.as_bytes())
    }
}

/// Conversions between game-side values and the quantised wire fields.
pub mod quant {
    const ANGLE_SCALE: f32 = 32768.0 / 180.0;
    const QUAT_SCALE: f32 = 32767.0;

    /// Degrees to the wire angle. The angle is wrapped into [-180, 180); NaN becomes 0.
    pub fn angle_to_wire(degrees: f32) -> i16 {
        if !degrees.is_finite() {
            return 0;
        }
        let mut d = degrees.rem_euclid(360.0);
        if d >= 180.0 {
            d -= 360.0;
        }
        (d * ANGLE_SCALE).round() as i16
    }

    /// Wire angle to degrees.
    pub fn angle_from_wire(v: i16) -> f32 {
        f32::from(v) / ANGLE_SCALE
    }

    /// Centimetres per second to the wire value, saturating; NaN becomes 0.
    pub fn velocity_to_wire(cm_per_s: f32) -> i16 {
        cm_per_s.round() as i16
    }

    /// Wire velocity to centimetres per second.
    pub fn velocity_from_wire(v: i16) -> f32 {
        f32::from(v)
    }

    /// Health percentage (0 to 100) to the 0 to 255 wire value, clamped.
    pub fn health_to_wire(percent: f32) -> u8 {
        (percent * 2.55).round().clamp(0.0, 255.0) as u8
    }

    /// Wire health to a percentage.
    pub fn health_from_wire(v: u8) -> f32 {
        f32::from(v) / 2.55
    }

    /// Quaternion (i, j, k, r) to the wire form. The input is normalised first; a
    /// non-finite or zero quaternion becomes the identity.
    pub fn quat_to_wire(q: [f32; 4]) -> [i16; 4] {
        let norm = q.iter().map(|c| c * c).sum::<f32>().sqrt();
        if !norm.is_finite() || norm <= f32::EPSILON {
            return [0, 0, 0, 32767];
        }
        q.map(|c| (c / norm * QUAT_SCALE).round() as i16)
    }

    /// Wire quaternion back to floats, normalised.
    pub fn quat_from_wire(q: [i16; 4]) -> [f32; 4] {
        let f = q.map(|c| f32::from(c) / QUAT_SCALE);
        let norm = f.iter().map(|c| c * c).sum::<f32>().sqrt();
        if norm <= f32::EPSILON {
            return [0.0, 0.0, 0.0, 1.0];
        }
        f.map(|c| c / norm)
    }
}
