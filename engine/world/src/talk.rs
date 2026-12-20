//! A talk table from its files, answering `Talk` as CTlkTable::Fetch does (FetchInternal
//! without token parsing; legacy-hook's tlk.rs is the same lookup over the game's
//! open files).

use crate::loc::Talk;

/// CTlkTable's files: slots of [normal, alternate]; the alternate is the "F" (female) file,
/// else the normal one again. KOTOR II opens dialog.tlk in the first slot and has no "F" file.
pub struct TalkTable {
    slots: Vec<(Vec<u8>, Option<Vec<u8>>)>,
}

impl TalkTable {
    /// One slot: the normal file and its "F" file, if there is one.
    pub fn new(normal: Vec<u8>, alternate: Option<Vec<u8>>) -> TalkTable {
        TalkTable { slots: vec![(normal, alternate)] }
    }
}

fn word(bytes: &[u8], at: usize) -> u32 {
    bytes.get(at..at + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()))
}

/// One file's part of FetchInternal: None when it doesn't have the strref (masked to 24 bits),
/// so the search goes on; Some(text), "" for an entry without text or a failed read.
fn from_file(bytes: &[u8], strref: u32) -> Option<Vec<u8>> {
    let (count, strings) = (word(bytes, 12), word(bytes, 16));
    if bytes.len() < 20 || strref >= count {
        return None;
    }
    // "V3.0" files have 40-byte entries (with a sound length), others 36.
    let entry_size: u32 = if bytes[4..8] == *b"V3.0" { 0x28 } else { 0x24 };
    let size = bytes.len() as u32;
    let at = strref.wrapping_mul(entry_size).wrapping_add(0x14);
    if at > size || (at as i32) < 0 {
        return None;
    }
    let entry = bytes.get(at as usize..(at + entry_size) as usize)?;
    let flags = word(entry, 0);
    if flags & 0x8000 != 0 {
        return None;
    }
    if flags & 1 == 0 {
        return Some(Vec::new());
    }
    let offset = strings.wrapping_add(word(entry, 0x1c));
    // Past the file (the game fails and shows the strref, which GetString doesn't take).
    if offset > size || (offset as i32) < 0 {
        return Some(Vec::new());
    }
    let len = word(entry, 0x20);
    if (len as i32) < 1 {
        return Some(Vec::new());
    }
    // A text running past the end of the file the game reads anyway; here it is empty.
    let text = bytes.get(offset as usize..offset as usize + len as usize).unwrap_or(&[]);
    Some(text[..text.iter().position(|&b| b == 0).unwrap_or(text.len())].to_vec())
}

impl TalkTable {
    /// The sound length CTlkTable::FetchInternal reports for a strref (its entry's in a
    /// "V3.0" file, when flag 4 says it is there; else 0), from the first file that has it.
    pub fn sound_length(&self, strref: u32) -> f32 {
        if strref == u32::MAX {
            return 0.0;
        }
        let strref = strref & 0x00ff_ffff;
        for (normal, _) in &self.slots {
            let (count, size) = (word(normal, 12), normal.len() as u32);
            if normal.len() < 20 || strref >= count {
                continue;
            }
            let entry_size: u32 = if normal[4..8] == *b"V3.0" { 0x28 } else { 0x24 };
            let at = strref.wrapping_mul(entry_size).wrapping_add(0x14);
            let Some(entry) = normal.get(at as usize..at.saturating_add(entry_size).min(size) as usize) else { continue };
            if entry.len() < entry_size as usize {
                continue;
            }
            let flags = word(entry, 0);
            if flags & 0x8000 != 0 {
                continue;
            }
            return if flags & 4 != 0 && entry_size == 0x28 { f32::from_bits(word(entry, 0x24)) } else { 0.0 };
        }
        0.0
    }
}

impl TalkTable {
    /// The sound resref CTlkTable::Fetch leaves for a strref, searched as `fetch` searches: the
    /// first file that has it gives its entry's +4.. when flag 2 is set (lowercased up to
    /// its NUL, as copies it), else zeros; zeros for -1 or no file with it.
    pub fn sound(&self, strref: u32, alternate: u8) -> [u8; 16] {
        if strref == u32::MAX || alternate > 1 {
            return [0; 16];
        }
        let strref = strref & 0x00ff_ffff;
        for pass in [alternate, 0].into_iter().take(if alternate == 1 { 2 } else { 1 }) {
            for (normal, female) in &self.slots {
                let file = if pass == 1 { female.as_ref().unwrap_or(normal) } else { normal };
                if let Some(sound) = sound_in(file, strref) {
                    return sound;
                }
            }
        }
        [0; 16]
    }
}

/// One file's part of the sound lookup: None when it doesn't have the strref (as `from_file`).
fn sound_in(bytes: &[u8], strref: u32) -> Option<[u8; 16]> {
    if bytes.len() < 20 || strref >= word(bytes, 12) {
        return None;
    }
    let entry_size: u32 = if bytes[4..8] == *b"V3.0" { 0x28 } else { 0x24 };
    let at = strref.wrapping_mul(entry_size).wrapping_add(0x14);
    if at > bytes.len() as u32 || (at as i32) < 0 {
        return None;
    }
    let entry = bytes.get(at as usize..(at + entry_size) as usize)?;
    let flags = word(entry, 0);
    if flags & 0x8000 != 0 {
        return None;
    }
    let mut out = [0u8; 16];
    // A text past the file: FetchInternal fails there and the sound goes back to "".
    let offset = word(bytes, 16).wrapping_add(word(entry, 0x1c));
    if flags & 1 != 0 && (offset > bytes.len() as u32 || (offset as i32) < 0) {
        return Some(out);
    }
    if flags & 2 != 0 {
        for (o, &b) in out.iter_mut().zip(entry[4..20].iter().take_while(|&&b| b != 0)) {
            *o = b.to_ascii_lowercase();
        }
    }
    Some(out)
}

impl Talk for TalkTable {
    fn fetch(&self, strref: u32, alternate: u8) -> Vec<u8> {
        if strref == u32::MAX || alternate > 1 {
            return Vec::new();
        }
        let strref = strref & 0x00ff_ffff;
        // The alternate files first, then (FetchInternal falls back) the normal ones.
        for pass in [alternate, 0].into_iter().take(if alternate == 1 { 2 } else { 1 }) {
            for (normal, female) in &self.slots {
                let file = if pass == 1 { female.as_ref().unwrap_or(normal) } else { normal };
                if let Some(text) = from_file(file, strref) {
                    return text;
                }
            }
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A V3.0 file: strref 0 "Hello", 1 without text, 2 deleted (0x8000).
    fn file() -> Vec<u8> {
        let mut f = b"TLK V3.0".to_vec();
        f.extend(0u32.to_le_bytes()); // language
        f.extend(3u32.to_le_bytes()); // count
        f.extend((20 + 3 * 40u32).to_le_bytes()); // strings
        for (flags, offset, len) in [(1u32, 0u32, 5u32), (0, 0, 0), (0x8001, 0, 5)] {
            f.extend(flags.to_le_bytes());
            f.extend([0u8; 16]); // sound
            f.extend([0u8; 8]); // volume, pitch
            f.extend(offset.to_le_bytes());
            f.extend(len.to_le_bytes());
            f.extend(0f32.to_le_bytes());
        }
        f.extend(b"Hello");
        f
    }

    #[test]
    fn fetches_as_the_game() {
        let t = TalkTable::new(file(), None);
        assert_eq!(t.fetch(0, 0), b"Hello");
        assert_eq!(t.fetch(0x0100_0000, 1), b"Hello", "24 bits, the alternate falling back");
        assert_eq!(t.fetch(1, 0), b"");
        assert_eq!(t.fetch(2, 0), b"");
        assert_eq!(t.fetch(9, 0), b"");
        assert_eq!(t.fetch(u32::MAX, 0), b"");
        // No flag 4 in the test file: no sound length.
        assert_eq!(t.sound_length(0), 0.0);
    }

    /// FetchInternal's sound: the entry's +4 resref with flag 2 (
    /// lowercased up to its NUL), "" without it, for -1, for a strref no file has, and when the
    /// text lies past the file.
    #[test]
    fn the_sound_as_fetch_leaves_it() {
        let mut f = file();
        // Strref 0 gets flag 2 and "VO_Hello"; strref 1 (no text) flag 2 and "Snd".
        f[20..24].copy_from_slice(&3u32.to_le_bytes());
        f[24..32].copy_from_slice(b"VO_Hello");
        f[60..64].copy_from_slice(&2u32.to_le_bytes());
        f[64..67].copy_from_slice(b"Snd");
        let t = TalkTable::new(f.clone(), None);
        let res = |s: &[u8]| {
            let mut r = [0u8; 16];
            r[..s.len()].copy_from_slice(s);
            r
        };
        assert_eq!(t.sound(0, 0), res(b"vo_hello"));
        assert_eq!(t.sound(0x0100_0000, 1), res(b"vo_hello"));
        assert_eq!(t.sound(1, 0), res(b"snd"));
        assert_eq!(t.sound(2, 0), [0; 16]);
        assert_eq!(t.sound(9, 0), [0; 16]);
        assert_eq!(t.sound(u32::MAX, 0), [0; 16]);
        // Strref 0's text offset past the file.
        f[48..52].copy_from_slice(&0x10_0000u32.to_le_bytes());
        assert_eq!(TalkTable::new(f, None).sound(0, 0), [0; 16]);
    }
}
