//! What every kind's codec shares: the error a decoder answers, and the little-endian cursor and
//! writer the small kinds are written with.
//!
//! A codec is a pure `encode` that builds the whole frame (tag included) and a total `decode` that
//! takes the whole frame: it never panics, bounds every length by what remains in the frame and
//! every allocation by a cap (never by a number the wire supplies), and refuses trailing bytes.

use super::BnxKind;

/// Why a frame is not a well-formed frame of the kind asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// The frame does not start with this kind's tag.
    NotOurs,
    /// The frame ends before its body does.
    Short,
    /// Bytes are left after the body.
    Trailing,
    /// The byte after the tag (a sub-kind) is none the kind has.
    Kind(u8),
    /// A hello from another protocol number (its layout is not known here).
    Protocol(u8),
    /// A count, length or value out of its range, or a layout the kind does not allow.
    Invalid(&'static str),
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecodeError::NotOurs => f.write_str("not this kind's frame"),
            DecodeError::Short => f.write_str("the frame ends inside its body"),
            DecodeError::Trailing => f.write_str("bytes follow the body"),
            DecodeError::Kind(k) => write!(f, "unknown sub-kind {k:#x}"),
            DecodeError::Protocol(p) => write!(f, "protocol {p}"),
            DecodeError::Invalid(what) => f.write_str(what),
        }
    }
}

impl std::error::Error for DecodeError {}

/// The frame after `kind`'s four-byte tag.
pub fn body(frame: &[u8], kind: BnxKind) -> Result<&[u8], DecodeError> {
    let tag = kind.tag();
    frame.strip_prefix(&tag[..]).ok_or(DecodeError::NotOurs)
}

/// A checked cursor over a body.
pub struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        if self.0.len() < n {
            return Err(DecodeError::Short);
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }

    pub fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.take(1)?[0])
    }

    pub fn u16(&mut self) -> Result<u16, DecodeError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    pub fn u32(&mut self) -> Result<u32, DecodeError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn f32(&mut self) -> Result<f32, DecodeError> {
        Ok(f32::from_bits(self.u32()?))
    }

    pub fn vec3(&mut self) -> Result<[f32; 3], DecodeError> {
        Ok([self.f32()?, self.f32()?, self.f32()?])
    }

    /// Everything left.
    pub fn rest(&mut self) -> &'a [u8] {
        std::mem::take(&mut self.0)
    }

    /// Ok when the body has been read to its end.
    pub fn finish(&self) -> Result<(), DecodeError> {
        if self.0.is_empty() { Ok(()) } else { Err(DecodeError::Trailing) }
    }
}

/// A frame being built: the tag first.
pub struct Writer(pub Vec<u8>);

impl Writer {
    pub fn new(kind: BnxKind) -> Writer {
        Writer(kind.tag().to_vec())
    }

    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }

    pub fn u16(&mut self, v: u16) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }

    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }

    pub fn f32(&mut self, v: f32) -> &mut Self {
        self.u32(v.to_bits())
    }

    pub fn bytes(&mut self, v: &[u8]) -> &mut Self {
        self.0.extend_from_slice(v);
        self
    }

    pub fn finish(self) -> Vec<u8> {
        self.0
    }
}
