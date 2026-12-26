//! The Aspyr build compiles the bit-unpacking path out (every helper tests a constant 1 and
//! takes the byte path), so a body is plain little-endian bytes. The read state is three fields
//! of the message: the data, its size and the position.
//! `HandlePlayerToServerMessage` sets them with `SetReadMessage(frame + 3, len - 3, -1, 1)`.
//!
//! A read past the end doesn't fail: it returns 0 (an empty string, an empty resref) and moves
//! the position on all the same. Handlers then ask ("overflowed": size <
//! position) and ("bytes left": position < size) and give up on either.

use crate::write::x87_round_trip;

/// Which read helper a [`Read`] stands for (the widths the game's helpers take).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReadKind {
    /// ReadBOOL: four bytes, the first returned.
    Bool,
    Byte,
    Word,
    Dword,
    /// ReadFLOAT: the value's bits as the caller stores them.
    Float,
    /// CSWSMessage::ReadOBJECTIDServer.
    Object,
    /// ReadCExoString: the length read, and the text.
    String,
    /// ReadCResRef: the byte count asked, and the 16 bytes.
    ResRef,
    /// : the rest of the message skipped (the position set to the size).
    Skip,
    /// : `n` raw bytes taken as a pointer into the frame (the count asked is the
    /// value).
    Blob,
}

/// One read as a handler made it: the helper, where the position was, and what it returned.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Read {
    pub kind: ReadKind,
    /// The read position before the read.
    pub at: u32,
    /// The value returned (zero-extended; a float's bits; a string's length read; a resref's
    /// byte count; for a skip, the new position).
    pub value: u32,
    /// A string's or a resref's bytes.
    pub text: Vec<u8>,
}

impl std::fmt::Display for Read {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match self.kind {
            ReadKind::Bool => "BOOL",
            ReadKind::Byte => "BYTE",
            ReadKind::Word => "WORD",
            ReadKind::Dword => "DWORD",
            ReadKind::Float => "FLOAT",
            ReadKind::Object => "OBJECT",
            ReadKind::String => "STRING",
            ReadKind::ResRef => "RESREF",
            ReadKind::Skip => "SKIP",
            ReadKind::Blob => "BLOB",
        };
        write!(f, "{kind}@{}={:#x}", self.at, self.value)?;
        if matches!(self.kind, ReadKind::String | ReadKind::ResRef) {
            write!(f, "{:?}", String::from_utf8_lossy(&self.text))?;
        }
        Ok(())
    }
}

/// A message body being read the way CSWMessage reads it.
#[derive(Clone, Debug)]
pub struct MessageReader<'a> {
    data: &'a [u8],
    /// : the size SetReadMessage was given (`len - 3`, wrapped like the game's int).
    size: u32,
    /// : the read position.
    pos: u32,
    /// A read the game would have taken from outside the frame (a length that wraps the
    /// position around): what it reads then is garbage, or a crash.
    wild: bool,
    /// Every read, in order.
    reads: Vec<Read>,
}

impl<'a> MessageReader<'a> {
    /// SetReadMessage over a frame's body (the bytes after 'p', the major and the minor).
    pub fn new(body: &'a [u8]) -> Self {
        MessageReader { data: body, size: body.len() as u32, pos: 0, wild: false, reads: Vec::new() }
    }

    /// The read position.
    pub fn position(&self) -> u32 {
        self.pos
    }

    /// The size.
    pub fn size(&self) -> u32 {
        self.size
    }

    /// Moves the position, as a game handler that read the message itself left it.
    pub fn set_position(&mut self, pos: u32) {
        self.pos = pos;
    }

    /// : the rest skipped (the position set to the size).
    pub fn skip_rest(&mut self) {
        self.reads.push(Read { kind: ReadKind::Skip, at: self.pos, value: self.size, text: Vec::new() });
        self.pos = self.size;
    }

    /// The reads made so far, in order.
    pub fn reads(&self) -> &[Read] {
        &self.reads
    }

    /// The reads, taken out.
    pub fn take_reads(&mut self) -> Vec<Read> {
        std::mem::take(&mut self.reads)
    }

    fn log(&mut self, kind: ReadKind, at: u32, value: u32) -> u32 {
        self.reads.push(Read { kind, at, value, text: Vec::new() });
        value
    }

    /// : more was read than there is (`size < position`), or a read wrapped past the end (`wild`).
    pub fn overflowed(&self) -> bool {
        self.wild || self.size < self.pos
    }

    pub fn left(&self) -> bool {
        self.pos < self.size
    }

    /// Whether a read went where the game's would have read outside the frame.
    pub fn wild(&self) -> bool {
        self.wild
    }

    /// The `n` bytes at the position, if `position + n <= size` (the helpers' test, in the
    /// game's unsigned 32-bit arithmetic); the position moves by `n` either way.
    fn take(&mut self, n: u32) -> Option<&'a [u8]> {
        let end = self.pos.wrapping_add(n);
        let at = self.pos as usize;
        self.pos = end;
        if end > self.size {
            return None;
        }
        if end < at as u32 {
            // The game's test passes on the wrapped sum and it reads `n` bytes from there.
            self.wild = true;
            return None;
        }
        self.data.get(at..at + n as usize)
    }

    /// (ReadVOIDPtr): a raw chunk of `n` bytes (the position moves by `n`); its
    /// start (a position in the body; the game returns `data + position`) when the chunk lies
    /// inside, None where the game returns null.
    pub fn blob(&mut self, n: u32) -> Option<u32> {
        let at = self.pos;
        let taken = self.take(n).is_some();
        self.reads.push(Read { kind: ReadKind::Blob, at, value: n, text: Vec::new() });
        taken.then_some(at)
    }

    pub fn byte(&mut self) -> u8 {
        let at = self.pos;
        let v = self.take(1).map_or(0, |b| b[0]);
        self.log(ReadKind::Byte, at, v as u32) as u8
    }

    pub fn word(&mut self) -> u16 {
        let at = self.pos;
        let v = self.take(2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
        self.log(ReadKind::Word, at, v as u32) as u16
    }

    pub fn dword(&mut self) -> u32 {
        let at = self.pos;
        let v = self.raw_dword();
        self.log(ReadKind::Dword, at, v)
    }

    fn raw_dword(&mut self) -> u32 {
        self.take(4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// ReadBOOL: four bytes consumed, the first one returned (zero-extended).
    pub fn boolean(&mut self) -> u32 {
        let at = self.pos;
        let v = self.take(4).map_or(0, |b| u32::from(b[0]));
        self.log(ReadKind::Bool, at, v)
    }

    pub fn float(&mut self) -> f32 {
        let at = self.pos;
        let v = self.take(4).map_or(0, |b| x87_round_trip(u32::from_le_bytes([b[0], b[1], b[2], b[3]])));
        f32::from_bits(self.log(ReadKind::Float, at, v))
    }

    /// CSWSMessage::ReadOBJECTIDServer: a client id back to the server's
    /// 0 past the end.
    pub fn object(&mut self) -> u32 {
        let at = self.pos;
        let v = self.take(4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) & 0x7fff_ffff);
        self.log(ReadKind::Object, at, v)
    }

    /// ReadCExoString: an INT length, then that many bytes (CExoString(ptr, len)
    /// copies them); "" past the end.
    pub fn exo_string(&mut self) -> Vec<u8> {
        let at = self.pos;
        let len = self.raw_dword();
        let text = self.take(len).map_or_else(Vec::new, <[u8]>::to_vec);
        self.reads.push(Read { kind: ReadKind::String, at, value: len, text: text.clone() });
        text
    }

    /// The bytes CSWCMessage::ReadCExoLocStringClient takes: a BOOL, then a CExoString (0) or a BYTE and a
    /// DWORD (client/read.rs `loc` decodes them).
    pub fn loc_skip(&mut self) {
        if self.boolean() == 0 {
            self.exo_string();
        } else {
            self.byte();
            self.dword();
        }
    }

    /// ReadCResRef of `n` bytes (at most 16): the bytes, zero-padded to 16; all
    /// zero past the end.
    pub fn resref(&mut self, n: u32) -> [u8; 16] {
        let at = self.pos;
        let n = n.min(16);
        let mut out = [0; 16];
        if let Some(b) = self.take(n) {
            out[..b.len()].copy_from_slice(b);
        }
        self.reads.push(Read { kind: ReadKind::ResRef, at, value: n, text: out.to_vec() });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_like_the_game() {
        let body = [7, 0x34, 0x12, 1, 0xff, 0xff, 0xff, 0x05, 0, 0, 0x80, 0x3f, 0x01, 0, 0, 0x80];
        let mut m = MessageReader::new(&body);
        assert_eq!(m.byte(), 7);
        assert_eq!(m.word(), 0x1234);
        assert_eq!(m.boolean(), 1);
        assert_eq!(m.byte(), 5);
        assert_eq!(m.float(), 1.0);
        assert_eq!(m.object(), 1);
        assert!(!m.overflowed() && !m.left());
        // Past the end: 0, and the position moves on.
        assert_eq!(m.dword(), 0);
        assert_eq!(m.position(), 20);
        assert!(m.overflowed());
    }

    #[test]
    fn object_ids_lose_the_client_bit_and_keep_invalid() {
        let body = [0x34, 0x12, 0, 0x80, 0, 0, 0, 0x7f];
        let mut m = MessageReader::new(&body);
        assert_eq!(m.object(), 0x1234);
        assert_eq!(m.object(), 0x7f00_0000);
    }

    #[test]
    fn a_signaling_nan_comes_back_quiet() {
        let body = 0x7f80_0001u32.to_le_bytes();
        assert_eq!(MessageReader::new(&body).float().to_bits(), 0x7fc0_0001);
    }

    #[test]
    fn a_string_longer_than_the_body_is_empty_and_overflows() {
        let body = [9, 0, 0, 0, b'a', b'b'];
        let mut m = MessageReader::new(&body);
        assert_eq!(m.exo_string(), b"");
        assert!(m.overflowed());
        let body = [2, 0, 0, 0, b'a', b'b'];
        let mut m = MessageReader::new(&body);
        assert_eq!(m.exo_string(), b"ab");
        assert!(!m.overflowed() && !m.left());
        // A length that wraps the position passes the game's test: it reads outside the frame.
        let body = [0xff, 0xff, 0xff, 0xff, b'a'];
        let mut m = MessageReader::new(&body);
        assert_eq!(m.exo_string(), b"");
        assert!(m.wild());
    }
}
