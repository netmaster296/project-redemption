//! The primitives are `toserver::read::MessageReader`'s: the same helpers
//! the same rules (a read past the end answers 0 and still moves the position). This adds what
//! only the client's side uses:
//!
//! - `loc` is the reading of `CSWCMessage::ReadCExoLocStringClient`: a BOOL (its first
//! byte tested), 0 for a CExoString, else a BYTE gender and a DWORD strref. `loc_string_client`
//! is the whole function: that reading, the talk table's entry for a reference, and the sound and
//! length it writes through its other two pointers.
//! - `overflowed` is (`size < position`) and `underflowed` is
//! (`position < size`); the dispatcher asks both after a handler and logs "Client message
//! OVERFLOW / UNDERFLOW in %s"., the loop test of the object update, is the
//! same comparison as `underflowed`.

use std::ops::{Deref, DerefMut};

use crate::loc::LocWire;
use crate::toserver::read::MessageReader;

/// A frame's body being read as the client reads it.
#[derive(Clone, Debug)]
pub struct ClientReader<'a>(MessageReader<'a>);

impl<'a> ClientReader<'a> {
    /// Over the bytes after the three header bytes.
    pub fn new(body: &'a [u8]) -> Self {
        ClientReader(MessageReader::new(body))
    }

    /// : an object id as sent (bit 31 kept); 0 past the end.
    pub fn client_object(&mut self) -> u32 {
        self.0.dword()
    }

    /// `ReadCExoLocStringClient`.
    pub fn loc(&mut self) -> LocWire {
        if self.0.boolean() == 0 {
            LocWire::Text(self.0.exo_string())
        } else {
            LocWire::StrRef { gender: self.0.byte(), strref: self.0.dword() }
        }
    }

    pub fn loc_string_client(&mut self, fetch: &mut dyn FnMut(u32, u8) -> Option<TlkEntry>) -> LocRead {
        let mut out = LocRead { text: Vec::new(), sound: [0; 16], length: 0 };
        match self.loc() {
            LocWire::Text(text) => out.text = crate::write::c_str(&text).to_vec(),
            LocWire::StrRef { gender, strref } => {
                if let Some(entry) = fetch(strref, gender) {
                    out.sound = entry.sound.map(|b| b.to_ascii_lowercase());
                    out.length = crate::write::x87_round_trip(entry.length);
                    out.text = crate::write::c_str(&entry.text).to_vec();
                }
            }
        }
        out
    }

    /// ReadBOOL's four wire bytes as one DWORD (what the writer's `boolean` put there). The game
    /// keeps only the first byte (`boolean`); a decoded struct keeps the wire value so it
    /// builds back byte for byte, and a caller that branches on it tests `& 0xff`.
    pub fn boolean_raw(&mut self) -> u32 {
        self.0.dword()
    }

    /// `ReadFLOAT`'s value as the bits the caller stores (a signaling NaN comes back quiet).
    pub fn float_bits(&mut self) -> u32 {
        self.0.float().to_bits()
    }

    pub fn underflowed(&self) -> bool {
        self.0.left()
    }

    /// Skips `n` bytes the way reading and dropping them would (a count of 3 floats is 12).
    pub fn skip(&mut self, n: u32) {
        for _ in 0..n / 4 {
            self.0.dword();
        }
        for _ in 0..n % 4 {
            self.0.byte();
        }
    }
}

/// A talk table entry as `CTlkTable::Fetch` fills one (STR_RES): the text, the sound resref and the length's bits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TlkEntry {
    pub text: Vec<u8>,
    pub sound: [u8; 16],
    pub length: u32,
}

/// What `ReadCExoLocStringClient` gives: the out string's text (up to its first NUL, as the CExoString's users read
/// it), and the CResRef and the float (its bits) it writes through its other two pointers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocRead {
    pub text: Vec<u8>,
    pub sound: [u8; 16],
    pub length: u32,
}

impl<'a> Deref for ClientReader<'a> {
    type Target = MessageReader<'a>;
    fn deref(&self) -> &MessageReader<'a> {
        &self.0
    }
}

impl<'a> DerefMut for ClientReader<'a> {
    fn deref_mut(&mut self) -> &mut MessageReader<'a> {
        &mut self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ReadCExoLocStringClient: a CExoString as read; a reference looked up with its gender, the entry's sound lower
    /// case on all 16 bytes and its length through the x87; a reference the table lacks gives "" with the sound ""
    /// and the length 0.
    #[test]
    fn the_loc_string_reads_then_fetches_the_reference() {
        let mut text = vec![0, 0, 0, 0];
        text.extend_from_slice(&3u32.to_le_bytes());
        text.extend_from_slice(b"Hey");
        let mut r = ClientReader::new(&text);
        let read = r.loc_string_client(&mut |_, _| panic!("no lookup for a CExoString"));
        assert_eq!((read.text.as_slice(), read.sound, read.length, r.position()), (&b"Hey"[..], [0; 16], 0, 11));
        let mut strref = vec![1, 0, 0, 0, 1];
        strref.extend_from_slice(&0x1234u32.to_le_bytes());
        let mut sound = [0u8; 16];
        sound[..6].copy_from_slice(b"VO_A\x00B");
        sound[15] = b'Z';
        let mut asked = Vec::new();
        let mut r = ClientReader::new(&strref);
        let read = r.loc_string_client(&mut |s, g| {
            asked.push((s, g));
            Some(TlkEntry { text: b"Bao-Dur".to_vec(), sound, length: 0x7f80_0001 })
        });
        let mut lower = [0u8; 16];
        lower[..6].copy_from_slice(b"vo_a\x00b");
        lower[15] = b'z';
        assert_eq!(asked, [(0x1234, 1)]);
        assert_eq!((read.text.as_slice(), read.sound, read.length), (&b"Bao-Dur"[..], lower, 0x7fc0_0001));
        let mut r = ClientReader::new(&strref);
        let read = r.loc_string_client(&mut |_, _| None);
        assert_eq!(read, LocRead::default());
    }

    #[test]
    fn the_object_read_keeps_bit_31_and_answers_0_when_short() {
        let body = [0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0x7f, 1, 2];
        let mut r = ClientReader::new(&body);
        assert_eq!(r.client_object(), 0xffff_ffff);
        assert_eq!(r.client_object(), 0x7f00_0000);
        assert_eq!(r.client_object(), 0);
        assert_eq!(r.position(), 12);
        assert!(r.overflowed());
    }

    #[test]
    fn loc_reads_a_text_or_a_strref() {
        // BOOL 0, "ab"
        let body = [0, 0, 0, 0, 2, 0, 0, 0, b'a', b'b', 1, 0, 0, 0, 1, 0x2a, 0, 0, 0];
        let mut r = ClientReader::new(&body);
        assert_eq!(r.loc(), LocWire::Text(b"ab".to_vec()));
        assert_eq!(r.loc(), LocWire::StrRef { gender: 1, strref: 42 });
        assert!(!r.overflowed() && !r.underflowed());
    }

    #[test]
    fn overflow_and_underflow() {
        let body = [1, 2, 3];
        let mut r = ClientReader::new(&body);
        r.byte();
        assert!(r.underflowed() && !r.overflowed());
        r.word();
        assert!(!r.underflowed() && !r.overflowed());
        r.byte();
        assert!(r.overflowed() && !r.underflowed());
    }
}
