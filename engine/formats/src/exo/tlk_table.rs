//! CTlkTable and CTlkFile: the talk table's files, as the class opens and
//! keeps them, over [`crate::tlk`]'s format knowledge.
//!
//! The files are what [`TlkOpen`] answers for a name (CExoFile(name, restype 0x7e2 "tlk", "rb"))
//! a CTlkFile here holds the whole file (the engine seeks and reads per string; the bytes it reads
//! are the same).
//!
//! What is not here: the token table OpenFile builds from StringTokens.2da is tsl-dialogue's
//! `tokens::Tokens::load` (OpenFile is AddFile(name, 0) then that), ParseStr and the custom
//! tokens are tsl-dialogue's too, and FetchInternal is also the runtime tlk.rs (`from_file`, the
//! same lookup over game memory).

use super::printf::Arg;
use super::resref::ExoResRef;
use super::string::ExoString;

/// CExoFile(name, 0x7e2, "rb") on a talk table name ("HD0:dialog", then "HD0:dialogF"): the
/// file's bytes, None when it doesn't open.
pub trait TlkOpen {
    fn open(&mut self, name: &[u8]) -> Option<Vec<u8>>;
}

/// A CTlkFile: whether its CExoFile opened, the file, and the header (+4..: zeros from
/// the constructor, then what ReadHeader read).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TlkFile {
    pub opened: bool,
    pub bytes: Vec<u8>,
    pub header: [u8; 20],
}

impl TlkFile {
    /// CTlkFile::CTlkFile(CExoString const &name): CExoFile(name, 0x7e2, "rb"), the
    /// header zeroed.
    pub fn new(name: &[u8], files: &mut dyn TlkOpen) -> TlkFile {
        match files.open(name) {
            Some(bytes) => TlkFile { opened: true, bytes, header: [0; 20] },
            None => TlkFile { opened: false, bytes: Vec::new(), header: [0; 20] },
        }
    }

    /// CTlkFile::ReadHeader: SeekBeginning, Read(header, 1, 20) (a short file fills
    /// what it has); true when all 20 bytes came and the first four are "TLK ".
    pub fn read_header(&mut self) -> bool {
        if !self.opened {
            return false;
        }
        let n = self.bytes.len().min(20);
        self.header[..n].copy_from_slice(&self.bytes[..n]);
        n == 20 && &self.header[..4] == b"TLK "
    }

    fn header_u32(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.header[at..at + 4].try_into().unwrap())
    }
}

/// An alternate (female) file pointer.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Alternate {
    #[default]
    None,
    /// The same CTlkFile as the slot's normal one (no "F" file).
    SameAsNormal,
    Own(TlkFile),
    /// A pointer AddFile freed and didn't clear (it returns before setting it again when the
    /// normal file doesn't open or has a bad header).
    Freed,
}

/// One of the seven {normal, alternate} pairs.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct TlkSlot {
    pub normal: Option<TlkFile>,
    pub alternate: Alternate,
}

/// The CTlkTable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TlkTable {
    pub slots: [TlkSlot; 7],
    pub alternate: u8,
    /// : Fetch puts "[strref]" before every text.
    pub show_strrefs: u32,
}

/// FetchInternal's out entry: a CExoString, the CResRef of the sound, the sound's length.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TlkEntryOut {
    pub text: ExoString,
    pub sound: ExoResRef,
    /// The f32's bits.
    pub length: u32,
}

/// The version FetchInternal compares the header's with: 40-byte entries
/// with a sound length; any other version has 36.
const V30: &[u8; 4] = b"V3.0";

impl Default for TlkTable {
    fn default() -> Self {
        TlkTable::new()
    }
}

impl TlkTable {
    pub fn new() -> TlkTable {
        TlkTable { slots: Default::default(), alternate: 0, show_strrefs: 0 }
    }

    /// CTlkTable::AddFile(CExoString const &name, int slot). Refused for a slot
    /// outside 0..=7 or a null or empty name (slot 7 would write /, the alternate byte
    /// and the token table: not modelled, refused here). Then: an alternate equal to the normal
    /// file is forgotten; an own alternate is freed (the pointer kept: [`Alternate::Freed`])
    /// the normal file is freed and replaced by CTlkFile(name). Not opened: false, the unopened
    /// file kept. Bad header: freed, cleared, false. Then CTlkFile(name + "F"): not opened, the
    /// alternate is the normal file; bad header: both freed and cleared, false. True otherwise.
    pub fn add_file(&mut self, name: &ExoString, slot: i32, files: &mut dyn TlkOpen) -> bool {
        if !(0..=6).contains(&slot) || name.eq_cstr(Some(b"")) {
            return false;
        }
        let s = &mut self.slots[slot as usize];
        if s.alternate == Alternate::SameAsNormal {
            s.alternate = Alternate::None;
        }
        if matches!(s.alternate, Alternate::Own(_)) {
            s.alternate = Alternate::Freed;
        }
        let mut normal = TlkFile::new(name.text(), files);
        if !normal.opened {
            s.normal = Some(normal);
            return false;
        }
        if !normal.read_header() {
            s.normal = None;
            return false;
        }
        s.normal = Some(normal);
        let female = name.concat(&ExoString::from_cstr(Some(b"F")));
        let mut alt = TlkFile::new(female.text(), files);
        if !alt.opened {
            s.alternate = Alternate::SameAsNormal;
        } else if !alt.read_header() {
            s.normal = None;
            s.alternate = Alternate::None;
            return false;
        } else {
            s.alternate = Alternate::Own(alt);
        }
        true
    }

    /// CTlkTable::OpenFile(CExoString const &), the files' half: AddFile(name, 0).
    /// When it succeeds the engine goes on to build the token table from StringTokens.2da
    /// (tsl-dialogue `tokens::Tokens::load`).
    pub fn open_file(&mut self, name: &ExoString, files: &mut dyn TlkOpen) -> bool {
        self.add_file(name, 0, files)
    }

    /// CTlkTable::GetLanguageVersion: the first normal file's header +8 (its
    /// language), 0 without one.
    pub fn language_version(&self) -> u32 {
        self.slots[0].normal.as_ref().map_or(0, |f| f.header_u32(8))
    }

    fn file(&self, slot: usize, alternate: u8) -> Option<&TlkFile> {
        let s = &self.slots[slot];
        if alternate == 0 {
            s.normal.as_ref()
        } else {
            match &s.alternate {
                Alternate::Own(f) => Some(f),
                Alternate::SameAsNormal => s.normal.as_ref(),
                _ => None,
            }
        }
    }

    /// CTlkTable::FetchInternal without token parsing, into `out`: the slots in
    /// order, from the files names (the alternate ones fall back to the normal ones
    /// clearing ); the strref masked to 24 bits must be below a file's count; an entry
    /// flagged 0x8000 is skipped. Then the sound (flag 2; lowered up to its NUL), the length (flag
    /// 4) and the text (flag 1; up to its NUL) are written; a text offset past the file's end
    /// writes the strref as text and fails. True when found.
    pub fn fetch_internal(&mut self, strref: u32, out: &mut TlkEntryOut) -> bool {
        if strref == u32::MAX || self.alternate > 1 {
            out.text.assign_cstr(Some(b""));
            out.sound = ExoResRef::new();
            return true;
        }
        let masked = strref & 0x00ff_ffff;
        loop {
            for slot in 0..7 {
                let Some(file) = self.file(slot, self.alternate) else { continue };
                if masked >= file.header_u32(12) {
                    continue;
                }
                let v30 = &file.header[4..8] == V30;
                let entry_size: u32 = if v30 { 0x28 } else { 0x24 };
                let bytes = &file.bytes;
                let size = bytes.len() as u32;
                let at = masked.wrapping_mul(entry_size).wrapping_add(0x14);
                if at > size || (at as i32) < 0 {
                    continue;
                }
                let Some(entry) = bytes.get(at as usize..(at + entry_size) as usize) else { continue };
                let u = |o: usize| u32::from_le_bytes(entry[o..o + 4].try_into().unwrap());
                let flags = u(0);
                if flags & 0x8000 != 0 {
                    continue;
                }
                let mut length = if v30 { u(0x24) } else { 0 };
                // fld / fstp: a signalling NaN comes out quiet.
                if f32::from_bits(length).is_nan() {
                    length |= 0x0040_0000;
                }
                out.length = if flags & 4 != 0 { length } else { 0 };
                out.sound = if flags & 2 != 0 { ExoResRef::from_array(entry[4..20].try_into().unwrap()) } else { ExoResRef::new() };
                if flags & 1 == 0 {
                    return true;
                }
                let offset = file.header_u32(16).wrapping_add(u(0x1c));
                if offset > size {
                    out.sound = ExoResRef::new();
                    out.text.assign_cstr(Some((masked as i32).to_string().as_bytes()));
                    return false;
                }
                if (offset as i32) < 0 {
                    out.sound = ExoResRef::new();
                    out.text.assign_cstr(Some(b""));
                    return false;
                }
                let len = u(0x20);
                if (len as i32) < 1 {
                    out.text.assign_cstr(Some(b""));
                    return true;
                }
                let end = (offset as usize + len as usize).min(bytes.len());
                let text = &bytes[offset as usize..end];
                let text = &text[..text.iter().position(|&b| b == 0).unwrap_or(text.len())];
                out.text.assign_cstr(Some(text));
                return true;
            }
            if self.alternate != 1 {
                out.text.assign_cstr(Some(b""));
                out.sound = ExoResRef::new();
                return false;
            }
            self.alternate = 0;
        }
    }

    pub fn fetch(&mut self, strref: u32, out: &mut TlkEntryOut, alternate: u8) -> bool {
        self.alternate = if alternate > 1 { 0 } else { alternate };
        let found = self.fetch_internal(strref, out);
        if self.show_strrefs != 0 {
            let text = out.text.cstr().to_vec();
            out.text.format(b"[%d]%s", &[Arg::Int(strref as i32), Arg::Str(Some(&text))]);
        }
        found
    }
}

pub fn is_lead_or_high(c: u8, is_dbcs_lead_byte: impl Fn(u8) -> bool) -> bool {
    is_dbcs_lead_byte(c) || c >= 0x80
}

/// The talk table as CExoLocString asks it (the global CTlkTable's Fetch into a fresh entry).
pub struct TableTalk<'a>(pub std::cell::RefCell<&'a mut TlkTable>);

impl super::locstring::TalkFetch for TableTalk<'_> {
    fn fetch(&self, strref: u32, out: &mut ExoString, gender: u8) -> bool {
        let mut entry = TlkEntryOut { text: std::mem::take(out), ..TlkEntryOut::default() };
        let found = self.0.borrow_mut().fetch(strref, &mut entry, gender);
        *out = entry.text;
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A V3.0 file with `strings` (flags 1, or 7 with a sound).
    pub(crate) fn tlk(strings: &[(&[u8], Option<&[u8]>)]) -> Vec<u8> {
        let n = strings.len() as u32;
        let start = 20 + 40 * n;
        let mut out = b"TLK V3.0".to_vec();
        out.extend(0u32.to_le_bytes());
        out.extend(n.to_le_bytes());
        out.extend(start.to_le_bytes());
        let mut text = Vec::new();
        for (t, sound) in strings {
            let mut e = vec![0u8; 40];
            let flags: u32 = if sound.is_some() { 7 } else { 1 };
            e[0..4].copy_from_slice(&flags.to_le_bytes());
            if let Some(s) = sound {
                e[4..4 + s.len()].copy_from_slice(s);
            }
            e[0x1c..0x20].copy_from_slice(&(text.len() as u32).to_le_bytes());
            e[0x20..0x24].copy_from_slice(&(t.len() as u32).to_le_bytes());
            e[0x24..0x28].copy_from_slice(&1.5f32.to_le_bytes());
            out.extend(e);
            text.extend_from_slice(t);
        }
        out.extend(text);
        out
    }

    struct Files(Vec<(&'static [u8], Vec<u8>)>);
    impl TlkOpen for Files {
        fn open(&mut self, name: &[u8]) -> Option<Vec<u8>> {
            self.0.iter().find(|(n, _)| *n == name).map(|(_, b)| b.clone())
        }
    }

    #[test]
    fn add_file_pairs_the_female_file() {
        let mut files = Files(vec![(b"HD0:dialog", tlk(&[(b"Hello", None), (b"There", Some(b"VO_X"))]))]);
        let mut t = TlkTable::new();
        assert!(t.open_file(&ExoString::from_cstr(Some(b"HD0:dialog")), &mut files));
        assert_eq!(t.slots[0].alternate, Alternate::SameAsNormal);
        assert_eq!(t.language_version(), 0);
        let mut out = TlkEntryOut::default();
        assert!(t.fetch(1, &mut out, 1));
        assert_eq!(out.text.text(), b"There");
        assert_eq!(out.sound, ExoResRef::from_array(b"vo_x\0\0\0\0\0\0\0\0\0\0\0\0"));
        assert_eq!(out.length, 1.5f32.to_bits());
        assert!(!t.fetch(9, &mut out, 0));
        t.show_strrefs = 1;
        assert!(t.fetch(0, &mut out, 0));
        assert_eq!(out.text.text(), b"[0]Hello");
        // A missing file stays in its slot, unopened; a female file with a bad header drops both.
        let mut t = TlkTable::new();
        assert!(!t.add_file(&ExoString::from_cstr(Some(b"nothing")), 2, &mut files));
        assert_eq!(t.slots[2].normal.as_ref().map(|f| f.opened), Some(false));
        let mut files = Files(vec![(b"a", tlk(&[])), (b"aF", b"TLK".to_vec())]);
        assert!(!t.add_file(&ExoString::from_cstr(Some(b"a")), 0, &mut files));
        assert_eq!(t.slots[0], TlkSlot::default());
        assert!(!t.add_file(&ExoString::new(), 0, &mut files));
        assert!(!t.add_file(&ExoString::from_cstr(Some(b"a")), 7, &mut files));
    }
}
