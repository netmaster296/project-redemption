//! The Aspyr build compiles the bit-packing path out (every helper tests a constant 1 and takes
//! the byte path), so a message is plain little-endian bytes; the helpers' bit-count arguments
//! are ignored. CreateWriteMessage starts the write offset at 3, and the sender
//! overwrites those three bytes with 'P'
//! the major and the minor type. GetWriteMessage hands out the buffer and the
//! offset (header included).

/// A server-to-player message's first byte.
pub const SERVER_TO_PLAYER: u8 = b'P';
/// The object id a writer sends for "no object".
pub const INVALID_OBJECT: u32 = 0x7f00_0000;
/// The bit a server object id gets on the wire (the client's id for the same object).
pub const CLIENT_ID_BIT: u32 = 0x8000_0000;

/// A message being written: the three header bytes, then the body.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    /// CreateWriteMessage: an empty body after the header's three bytes.
    pub fn new() -> Self {
        Writer { buf: vec![0; 3] }
    }

    pub fn byte(&mut self, v: u8) {
        self.buf.push(v);
    }

    pub fn word(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn dword(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    /// WriteBOOL: the argument's four bytes as given, not normalized to 0/1.
    pub fn boolean(&mut self, v: u32) {
        self.dword(v);
    }

    /// : two DWORDs (a 64-bit value, low half first).
    pub fn qword(&mut self, low: u32, high: u32) {
        self.dword(low);
        self.dword(high);
    }

    /// WriteFLOAT: the float's bits, stored by the helper with fld/fstp, so a
    /// signaling NaN goes out quiet (net-reference's primitives section, message.rs).
    pub fn float(&mut self, v: f32) {
        self.dword(x87_round_trip(v.to_bits()));
    }

    pub fn float_via_x87(&mut self, v: f32) {
        self.dword(x87_round_trip(v.to_bits()));
    }

    /// : a vector as three floats.
    pub fn vector(&mut self, v: [f32; 3]) {
        v.iter().for_each(|&c| self.float(c));
    }

    /// (CSWSMessage's WriteOBJECTIDServer): a server object id as the client
    /// knows it, `id | 0x80000000`, except OBJECT_INVALID (0x7f000000), sent as is.
    pub fn object_id(&mut self, id: u32) {
        self.dword(server_to_client(id));
    }

    /// An object id already in the wire form (a decoded struct's `ClientId`): its raw DWORD.
    /// `object_id` of the server form writes the same bytes.
    pub fn client_object(&mut self, id: crate::ids::ClientId) {
        self.dword(id.raw());
    }

    /// WriteCExoString: DWORD strlen, then that many bytes. `text` is the C string's
    /// bytes; the length stops at the first NUL like the game's strlen.
    pub fn exo_string(&mut self, text: &[u8]) {
        let text = c_str(text);
        self.dword(text.len() as u32);
        self.buf.extend_from_slice(text);
    }

    /// WriteCResRef: the resref's first `size` bytes (16 for a whole CResRef).
    pub fn resref(&mut self, resref: &[u8; 16], size: usize) {
        self.buf.extend_from_slice(&resref[..size.min(16)]);
    }

    /// WriteVOIDPtr: raw bytes.
    pub fn bytes(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    /// WriteCExoLocStringServer's output once the string is chosen: BOOL 0 and the
    /// text, or BOOL 1, the gender BYTE and the strref.
    pub fn loc(&mut self, loc: &crate::loc::LocWire) {
        match loc {
            crate::loc::LocWire::Text(text) => {
                self.boolean(0);
                self.exo_string(text);
            }
            crate::loc::LocWire::StrRef { gender, strref } => {
                self.boolean(1);
                self.byte(*gender);
                self.dword(*strref);
            }
        }
    }

    /// The body written so far (after the header).
    pub fn body(&self) -> &[u8] {
        &self.buf[3..]
    }

    /// SendServerToPlayerMessage's frame: 'P', major, minor, body.
    pub fn finish(mut self, major: u8, minor: u8) -> Vec<u8> {
        self.buf[0] = SERVER_TO_PLAYER;
        self.buf[1] = major;
        self.buf[2] = minor;
        self.buf
    }
}

/// A frame without a body (SendServerToPlayerMessage called with no buffer allocates the three
/// header bytes itself).
pub fn header_only(major: u8, minor: u8) -> Vec<u8> {
    vec![SERVER_TO_PLAYER, major, minor]
}

pub fn server_to_client(id: u32) -> u32 {
    if id == INVALID_OBJECT { id } else { id | CLIENT_ID_BIT }
}

/// The bytes before the first NUL.
pub fn c_str(text: &[u8]) -> &[u8] {
    match text.iter().position(|&b| b == 0) {
        Some(end) => &text[..end],
        None => text,
    }
}

/// A float's bits after fld/fstp: a signaling NaN gets its quiet bit.
pub fn x87_round_trip(bits: u32) -> u32 {
    let nan = bits & 0x7f80_0000 == 0x7f80_0000 && bits & 0x007f_ffff != 0;
    if nan { bits | 0x0040_0000 } else { bits }
}

/// Reads a frame back field by field (for tests and for tools that check a layout against
/// recorded frames). Every read is bounds-checked: a short frame gives None.
#[derive(Clone, Debug)]
pub struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    /// A reader over a whole frame, positioned after the header.
    pub fn frame(data: &'a [u8]) -> Option<(u8, u8, Self)> {
        (data.len() >= 3 && data[0] == SERVER_TO_PLAYER).then(|| (data[1], data[2], Reader { data, at: 3 }))
    }

    /// A reader over record bytes (no header).
    pub fn new(data: &'a [u8]) -> Self {
        Reader { data, at: 0 }
    }

    pub fn left(&self) -> usize {
        self.data.len() - self.at
    }

    pub fn done(&self) -> bool {
        self.at == self.data.len()
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let out = self.data.get(self.at..end)?;
        self.at = end;
        Some(out)
    }

    /// The next `n` raw bytes.
    pub fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        self.take(n)
    }

    pub fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    pub fn word(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }

    pub fn dword(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn float(&mut self) -> Option<f32> {
        self.dword().map(f32::from_bits)
    }

    /// An object id back to the server's (the client bit cleared; OBJECT_INVALID kept).
    pub fn object_id(&mut self) -> Option<u32> {
        self.dword().map(|v| if v == INVALID_OBJECT { v } else { v & !CLIENT_ID_BIT })
    }

    pub fn exo_string(&mut self) -> Option<Vec<u8>> {
        let n = self.dword()? as usize;
        self.take(n).map(<[u8]>::to_vec)
    }

    pub fn loc(&mut self) -> Option<crate::loc::LocWire> {
        Some(match self.dword()? {
            0 => crate::loc::LocWire::Text(self.exo_string()?),
            _ => crate::loc::LocWire::StrRef { gender: self.byte()?, strref: self.dword()? },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primitives_lay_out_like_the_game() {
        let mut w = Writer::new();
        w.byte(0xab);
        w.word(0x1234);
        w.dword(0xdead_beef);
        w.boolean(7);
        w.float(1.0);
        w.object_id(0x1d3);
        w.object_id(INVALID_OBJECT);
        w.exo_string(b"Parts\0junk");
        let f = w.finish(0x12, 0x0b);
        assert_eq!(
            f,
            [
                b"P\x12\x0b".as_slice(),
                &[0xab, 0x34, 0x12, 0xef, 0xbe, 0xad, 0xde, 7, 0, 0, 0, 0, 0, 0x80, 0x3f],
                &[0xd3, 0x01, 0, 0x80, 0, 0, 0, 0x7f],
                &[5, 0, 0, 0],
                b"Parts"
            ]
            .concat()
        );
    }

    #[test]
    fn x87_quiets_only_signaling_nans() {
        assert_eq!(x87_round_trip(0x7f80_0001), 0x7fc0_0001);
        assert_eq!(x87_round_trip(0x7fc0_0000), 0x7fc0_0000);
        assert_eq!(x87_round_trip(0x7f80_0000), 0x7f80_0000);
        assert_eq!(x87_round_trip(1.5f32.to_bits()), 1.5f32.to_bits());
    }
}
