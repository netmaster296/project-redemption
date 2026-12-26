//! CExoKeyTable rebuilt: the hash table of resources the game builds for every source it
//! registers (chitin.key, a folder, an ERF/MOD/SAV, a RIM), reproduced slot for slot, so a
//! table built here can stand in for the game's own (see legacy-hook's keytable.rs).
//!
//! **Resource id**: bits 30-31 the loader (0 BIF, 1 RIM, 2 ERF, 3 folder), 20-29 the BIF index
//! for chitin.key and the table number for the others, 14-19 the table number (AddKey
//! overwrites them: `id & 0xfff03fff | (table_id & 0x0fffffff) << 14`), 0-13 the index in the
//! BIF/ERF/RIM (the low 20 bits of the archive's own id, of which 14-19 are lost).
//!
//! **Hash**: CRC-32 (0xEDB88320, initial 0, no final xor) over `tolower(c) + type`
//! for each character up to the first NUL, modulo the capacity. **AddKey**: linear
//! probing from the hash; stops at an empty slot or one with the same resref (all 16 bytes) and
//! type; a match is a duplicate ("Ignoring Duplicate", only formatted, never printed) and the
//! first insertion wins. There is no growth: the capacity is fixed before the first insert
//! (key file `trunc(keys / 0.85) + 0x3ff`, ERF and RIM `trunc(entries * 1.2)` in x87 arithmetic
//! folder `2 * files + 1`), and always exceeds the number of keys. **FindKey** probes
//! the same way and stops at the first empty slot.
//!
//! **RebuildTable** is not growth: it re-runs BuildNewTable on the same table, then
//! moves every demanded CRes over to the new slots: exo_keytable.rs's `rebuild_table`.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::Kind;

/// Bytes per CKeyTableEntry.
pub const ENTRY_SIZE: usize = 0x24;
/// Resource id of an empty slot.
pub const EMPTY_ID: u32 = u32::MAX;
/// Type of an empty slot.
pub const EMPTY_TYPE: u16 = 0xffff;

/// A CResRef as the game stores it.
pub type ResRefBytes = [u8; 16];

/// One CKeyTableEntry.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Entry {
    pub resref: ResRefBytes,
    /// : the CRes once demanded; 0 in a new table.
    pub res: u32,
    pub id: u32,
    /// : 0 in a new table.
    pub refs: u16,
    pub restype: u16,
    /// : the CExoString's text without its NUL; empty means a null string.
    pub folder: Vec<u8>,
}

impl Entry {
    /// A slot as initialises it.
    pub fn empty() -> Entry {
        Entry { resref: [0; 16], res: 0, id: EMPTY_ID, refs: 0, restype: EMPTY_TYPE, folder: Vec::new() }
    }

    /// CResRef::operator==(""): only the first byte counts.
    pub fn is_empty(&self) -> bool {
        self.resref[0] == 0
    }
}

/// The game's CRC-32 table.
pub static CRC_TABLE: [u32; 256] = crc_table();

const fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut bit = 0;
        while bit < 8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xedb8_8320 } else { c >> 1 };
            bit += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}

/// The C runtime's tolower in the "C" locale.
fn lower(c: u8) -> u8 {
    c.to_ascii_lowercase()
}

/// CExoKeyTable::Hash before the modulo.
pub fn hash_value(resref: &ResRefBytes, restype: u16) -> u32 {
    let mut h = 0u32;
    for &c in resref.iter().take_while(|&&c| c != 0) {
        let i = ((lower(c) as u32).wrapping_add(restype as u32) ^ h) & 0xff;
        h = (h >> 8) ^ CRC_TABLE[i as usize];
    }
    h
}

/// CExoKeyTable::Hash: the first slot probed. `capacity` must not be 0 (the game divides by it).
pub fn hash(resref: &ResRefBytes, restype: u16, capacity: u32) -> u32 {
    hash_value(resref, restype) % capacity
}

/// CExoKeyTable::FindKey over any slot storage: `slot(i)` gives slot i's resref and
/// type. The slot index, or None.
pub fn find_slot(capacity: u32, resref: &ResRefBytes, restype: u16, slot: impl Fn(u32) -> (ResRefBytes, u16)) -> Option<u32> {
    if resref[0] == 0 || capacity == 0 {
        return None;
    }
    let start = hash(resref, restype, capacity);
    let mut i = start;
    loop {
        let (name, kind) = slot(i);
        if name == *resref && kind == restype {
            return Some(i);
        }
        if name[0] == 0 {
            return None;
        }
        i += 1;
        if i >= capacity {
            i = 0;
        }
        if i == start {
            return None;
        }
    }
}

/// CExoKeyTable::GetTableIndex: the first slot, in slot order, holding the key.
pub fn table_index(capacity: u32, resref: &ResRefBytes, restype: u16, slot: impl Fn(u32) -> (ResRefBytes, u16)) -> Option<u32> {
    (0..capacity).find(|&i| {
        let (name, kind) = slot(i);
        kind == restype && name == *resref
    })
}

/// What AddKey did with a key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Added {
    Inserted(u32),
    /// Already in the table at this slot; the new key is ignored.
    Duplicate(u32),
    /// An empty resref, which AddKey refuses.
    EmptyName,
}

/// The slots of one table, as AddKey fills them.
#[derive(Clone, Debug)]
pub struct KeyTable {
    pub table_id: u32,
    /// `capacity` slots.
    pub entries: Vec<Entry>,
    /// What this build adds to the counter.
    pub probes: u32,
}

impl KeyTable {
    pub fn new(table_id: u32, capacity: u32) -> KeyTable {
        KeyTable { table_id, entries: vec![Entry::empty(); capacity as usize], probes: 0 }
    }

    pub fn capacity(&self) -> u32 {
        self.entries.len() as u32
    }

    /// Slots holding a key.
    pub fn len(&self) -> usize {
        self.entries.iter().filter(|e| !e.is_empty()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// CExoKeyTable::AddKey. Fails only when every slot is taken by other keys
    /// where the game would probe forever (its capacities rule that out).
    pub fn add_key(&mut self, resref: &ResRefBytes, restype: u16, id: u32, folder: &[u8]) -> Result<Added, String> {
        if resref[0] == 0 {
            return Ok(Added::EmptyName);
        }
        let capacity = self.capacity();
        if capacity == 0 {
            return Err("AddKey on a table with no slots".into());
        }
        let start = hash(resref, restype, capacity);
        let mut i = start;
        loop {
            let entry = &mut self.entries[i as usize];
            if entry.is_empty() || (entry.resref == *resref && entry.restype == restype) {
                if entry.id != EMPTY_ID && !entry.is_empty() {
                    return Ok(Added::Duplicate(i));
                }
                entry.id = (id & 0xfff0_3fff) | (self.table_id & 0x0fff_ffff).wrapping_shl(14);
                entry.resref = resref.map(lower);
                entry.restype = restype;
                entry.folder = folder.to_vec();
                self.probes = self.probes.wrapping_add(1);
                return Ok(Added::Inserted(i));
            }
            self.probes = self.probes.wrapping_add(1);
            i += 1;
            if i >= capacity {
                i = 0;
            }
            if i == start {
                return Err(format!("{} does not fit: all {capacity} slots are taken", display_resref(resref)));
            }
        }
    }

    /// FindKey on this table.
    pub fn find(&self, resref: &ResRefBytes, restype: u16) -> Option<u32> {
        find_slot(self.capacity(), resref, restype, |i| {
            let e = &self.entries[i as usize];
            (e.resref, e.restype)
        })
    }
}

/// A resref for messages.
pub fn display_resref(resref: &ResRefBytes) -> String {
    let end = resref.iter().position(|&b| b == 0).unwrap_or(16);
    tsl_formats::text::decode(&resref[..end])
}

/// CResRef from a 16-byte field: lowercase up to the first NUL, zeros after it.
pub fn resref_from_field(raw: &[u8]) -> ResRefBytes {
    let mut out = [0u8; 16];
    for (o, &c) in out.iter_mut().zip(raw) {
        if c == 0 {
            break;
        }
        *o = lower(c);
    }
    out
}

/// CResRef from a name (operator=(char*), operator=(CExoString)): lowercase, at most 16 bytes.
pub fn resref_from_name(name: &[u8]) -> ResRefBytes {
    resref_from_field(&name[..name.len().min(16)])
}

// --- Capacities ------------------------------------------------------------------------

/// The x87 precision control the game's thread runs with: the key file and archive capacities
/// are computed in x87 registers (`fild`, `fmul`/`fdiv` by a double constant, `fistp` with
/// rounding set to truncate), so the product is rounded to this many bits first.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Precision {
    /// 24 bits (precision control 00).
    Single,
    /// 53 bits, as a double (10; the Windows default for 32-bit programs).
    Double,
    /// 64 bits (11).
    Extended,
}

impl Precision {
    /// From an x87 control word.
    pub fn from_control_word(cw: u16) -> Precision {
        match (cw >> 8) & 3 {
            0 => Precision::Single,
            3 => Precision::Extended,
            _ => Precision::Double,
        }
    }

    fn bits(self) -> u32 {
        match self {
            Precision::Single => 24,
            Precision::Double => 53,
            Precision::Extended => 64,
        }
    }
}

/// `trunc(count * factor)` or `trunc(count / factor)`, rounded to `precision` first (to
/// nearest, ties to even) as the x87 does, then truncated by `fistp`. The low 32 bits.
pub fn x87_scale(count: u32, factor: f64, divide: bool, precision: Precision) -> u32 {
    let bits = factor.to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i32;
    let mantissa = (bits & ((1 << 52) - 1)) | (1 << 52);
    // factor = mantissa * 2^scale exactly (normal, positive constants only).
    let scale = exponent - 1075;
    if count == 0 || exponent == 0 {
        return 0;
    }
    let (value, sticky, mut shift) = if divide {
        // count / factor = (count << s) / mantissa * 2^(-scale - s), with enough quotient bits.
        let s = 120 - (32 - count.leading_zeros()) as i32;
        let numerator = (count as u128) << s;
        (numerator / mantissa as u128, !numerator.is_multiple_of(mantissa as u128), -scale - s)
    } else {
        ((count as u128) * mantissa as u128, false, scale)
    };
    let (rounded, dropped) = round_to_bits(value, sticky, precision.bits());
    shift += dropped as i32;
    let integer = if shift >= 0 { rounded << shift } else { rounded >> -shift };
    integer as u32
}

/// Rounds `value` (plus a sticky fraction below it) to `bits` significant bits, nearest-even:
/// the kept bits and how many low bits were dropped.
fn round_to_bits(value: u128, sticky: bool, bits: u32) -> (u128, u32) {
    let length = 128 - value.leading_zeros();
    if length <= bits {
        return (value, 0);
    }
    let dropped = length - bits;
    let kept = value >> dropped;
    let rest = value & ((1u128 << dropped) - 1);
    let half = 1u128 << (dropped - 1);
    let up = rest > half || (rest == half && (sticky || kept & 1 == 1));
    (kept + up as u128, dropped)
}

/// AddKeyTableContents: `trunc(keys / 0.85) + 0x3ff`.
pub fn key_file_capacity(keys: u32, precision: Precision) -> u32 {
    x87_scale(keys, 0.85, true, precision).wrapping_add(0x3ff)
}

/// AddEncapsulatedContents and the RIM builder: `trunc(entries * 1.2)`.
pub fn archive_capacity(entries: u32, precision: Precision) -> u32 {
    x87_scale(entries, 1.2, false, precision)
}

/// AddDirectoryContents: `2 * files + 1`.
pub fn directory_capacity(files: u32) -> u32 {
    files.wrapping_mul(2).wrapping_add(1)
}

// --- Loose file names --------------------------------------------------------------------

/// CExoBaseInternal::CreateResourceExtensionTable, in its order. Its slot 86 is
/// never set (an extension of "" would match it and read an uninitialised type) and slot 87
/// returned when nothing matches, is 0xffff. Unlike tsl-formats' table it lacks ndb, ptm, ptt.
pub const GAME_EXTENSIONS: [(&str, u16); 86] = [
    ("res", 0), ("bmp", 1), ("mve", 2), ("tga", 3), ("wav", 4), ("ini", 7), ("txt", 10), ("txi", 2022),
    ("key", 9999), ("bif", 9998), ("erf", 9997), ("plh", 2000), ("tex", 2001), ("mdl", 2002), ("lua", 2007),
    ("thg", 2003), ("slt", 2008), ("nss", 2009), ("ncs", 2010), ("mod", 2011), ("are", 2012), ("set", 2013),
    ("ifo", 2014), ("bic", 2015), ("wok", 2016), ("plt", 6), ("fnt", 2005), ("2da", 2017), ("tlk", 2018),
    ("mp3", 8), ("mpg", 9), ("bti", 2024), ("uti", 2025), ("btc", 2026), ("utc", 2027), ("btt", 2031),
    ("utt", 2032), ("git", 2023), ("dlg", 2029), ("itp", 2030), ("dds", 2033), ("bts", 2034), ("uts", 2035),
    ("ltr", 2036), ("gff", 2037), ("fac", 2038), ("bte", 2039), ("ute", 2040), ("btd", 2041), ("utd", 2042),
    ("btp", 2043), ("utp", 2044), ("dft", 2045), ("gic", 2046), ("gui", 2047), ("css", 2048), ("ccs", 2049),
    ("btm", 2050), ("utm", 2051), ("dwk", 2052), ("pwk", 2053), ("btg", 2054), ("utg", 2055), ("jrl", 2056),
    ("sav", 2057), ("utw", 2058), ("4pc", 2059), ("ssf", 2060), ("hak", 2061), ("lyt", 3000), ("vis", 3001),
    ("rim", 3002), ("wma", 11), ("pth", 3003), ("bwm", 3005), ("wmv", 12), ("lip", 3004), ("nwm", 2062),
    ("bik", 2063), ("txb", 3006), ("tpc", 3007), ("mdx", 3008), ("rsv", 3009), ("sig", 3010), ("xmv", 13),
    ("xbx", 3011),
];

/// CExoResMan::GetResTypeFromFile: up to three characters after the FIRST dot
/// matched case-insensitively against the game's table. None for 0xffff (skipped).
pub fn restype_from_file(name: &[u8]) -> Option<u16> {
    let dot = name.iter().position(|&c| c == b'.')?;
    let ext = &name[dot + 1..name.len().min(dot + 4)];
    GAME_EXTENSIONS.iter().find(|(e, _)| e.as_bytes().eq_ignore_ascii_case(ext)).map(|&(_, t)| t)
}

/// CExoResMan::GetResRefFromFile: the name before the first dot, cut to 16
/// characters, lowercase; empty when the name has no dot or starts with one.
pub fn resref_from_file(name: &[u8]) -> ResRefBytes {
    match name.iter().position(|&c| c == b'.') {
        Some(dot) if dot > 0 => resref_from_name(&name[..dot.min(16)]),
        _ => [0; 16],
    }
}

/// CExoBaseInternal::GetDirectoryList with type 0xffff and no sorting: the names
/// in `path` in the folder's own order (FindFirstFile's, which read_dir shares), lowercased
/// (ASCII), each once. Folders other than "." and ".." when `folders`, else everything else.
/// A missing folder lists nothing. Names go through Windows-1252, the ANSI code page of the
/// English game.
pub fn list_directory(path: &Path, folders: bool) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    let Ok(listing) = fs::read_dir(path) else { return out };
    for entry in listing.flatten() {
        let name = tsl_formats::text::encode(&entry.file_name().to_string_lossy()).to_ascii_lowercase();
        if out.contains(&name) {
            continue;
        }
        let is_folder = entry.metadata().map(|m| is_directory(&m)).unwrap_or(false);
        if folders && is_folder && name != b"." && name != b".." || !folders && !is_folder {
            out.push(name);
        }
    }
    out
}

/// FILE_ATTRIBUTE_DIRECTORY, which junctions and folder symlinks have too.
#[cfg(windows)]
fn is_directory(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & 0x10 != 0
}

#[cfg(not(windows))]
fn is_directory(metadata: &fs::Metadata) -> bool {
    metadata.is_dir()
}

// --- Building a table from its source ----------------------------------------------------

/// Where a build reads from.
pub trait Env {
    /// The path a game name ("ALIAS:rest") stands for, before any extension.
    fn resolve(&self, name: &str) -> PathBuf;

    /// The game thread's x87 precision.
    fn precision(&self) -> Precision {
        Precision::Double
    }
}

impl Env for crate::ResMan {
    fn resolve(&self, name: &str) -> PathBuf {
        crate::ResMan::resolve(self, name)
    }
}

/// One BIF of chitin.key, as AddKeyTableContents sets up its CExoResFile.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct BifFile {
    /// "<prefix>:<path without extension>" (+4), with prefix the table name's alias, or "CD0"
    /// when the drives field isn't 1 and LocateBifFile can't open it there.
    pub name: Vec<u8>,
    /// (WORD): the key file's drives field.
    pub drives: u16,
    /// : the BIF's size as the key file records it.
    pub size: u32,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Files {
    /// A folder: none.
    None,
    /// A key file: one CExoResFile per BIF, each given LoadHeader(0).
    Bifs(Vec<BifFile>),
    /// An ERF/MOD/SAV/HAK/NWM: one CExoEncapsulatedFile named like the table, given
    /// LoadHeader(`ext_index`).
    Encapsulated { path: PathBuf, ext_index: u8 },
    /// A RIM: one CExoResourceImageFile named like the table, which loads the whole file.
    Image { path: PathBuf },
}

/// A table as BuildNewTable would leave it.
#[derive(Clone, Debug)]
pub struct Built {
    pub kind: Kind,
    pub table: KeyTable,
    pub files: Files,
    /// AddKey calls that found the key already there.
    pub duplicates: u32,
    /// Names AddKey never saw: loose files with no known type or no name before the dot.
    pub skipped: u32,
}

/// BuildNewTable returns 0: the game builds no table (for AddKeyTable: registers nothing).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Failure(pub String);

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn fail<T>(why: impl Into<String>) -> Result<T, Failure> {
    Err(Failure(why.into()))
}

/// Extensions AddEncapsulatedContents tries, in order: (LoadHeader argument, extension, the
/// file type its header must carry).
const ENCAPSULATED: [(u8, &str, &[u8; 4]); 5] =
    [(4, "nwm", b"MOD "), (0, "mod", b"MOD "), (1, "sav", b"MOD "), (2, "erf", b"ERF "), (3, "hak", b"HAK ")];

/// CExoKeyTable::BuildNewTable for a table of `kind` named `name` with id `table_id`.
pub fn build(kind: Kind, name: &[u8], table_id: u32, env: &dyn Env) -> Result<Built, Failure> {
    if name.is_empty() {
        return fail("no name");
    }
    let text = tsl_formats::text::decode(name);
    match kind {
        Kind::KeyFile => build_key_file(name, &env.resolve(&text), table_id, env),
        Kind::Directory => Ok(build_directory(name, table_id, env)),
        Kind::Encapsulated => build_encapsulated(&env.resolve(&text), table_id, env.precision()),
        Kind::Image => {
            let path = tsl_formats::install::resolve_existing_ci(&with_extension(&env.resolve(&text), "rim"));
            let image = fs::read(&path).map_err(|e| Failure(format!("{}: {e}", path.display())))?;
            build_image(&image, path, table_id, env.precision())
        }
    }
}

/// `base` + "." + `ext` (the alias resolver appends the type's extension).
pub fn with_extension(base: &Path, ext: &str) -> PathBuf {
    let mut name = base.as_os_str().to_owned();
    name.push(".");
    name.push(ext);
    PathBuf::from(name)
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn le16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn read_at(file: &mut File, path: &Path, offset: u64, len: usize) -> Result<Vec<u8>, Failure> {
    let file_len = file
        .metadata()
        .map_err(|e| Failure(format!("{}: {e}", path.display())))?
        .len();
    if offset.checked_add(len as u64).is_none_or(|end| end > file_len) {
        return fail(format!("{}: {len} bytes at {offset:#x} runs past the end ({file_len:#x})", path.display()));
    }
    let mut out = vec![0; len];
    file.seek(SeekFrom::Start(offset))
        .and_then(|_| file.read_exact(&mut out))
        .map_err(|e| Failure(format!("{}: {len} bytes at {offset:#x}: {e}", path.display())))?;
    Ok(out)
}

/// The resource id the archive builders hand AddKey: the archive's own id with the table id
/// in bits 20-29 and the loader in bits 30-31.
fn archive_id(raw: u32, table_id: u32, loader: u32) -> u32 {
    (((raw & 0xc00f_ffff) | table_id.wrapping_shl(20)) & 0x3fff_ffff) | loader << 30
}

fn add(built: &mut Built, resref: &ResRefBytes, restype: u16, id: u32, folder: &[u8]) -> Result<(), Failure> {
    match built.table.add_key(resref, restype, id, folder).map_err(Failure)? {
        Added::Duplicate(_) => built.duplicates += 1,
        Added::EmptyName => built.skipped += 1,
        Added::Inserted(_) => {}
    }
    Ok(())
}

/// AddKeyTableContents: chitin.key and its BIFs.
fn build_key_file(name: &[u8], base: &Path, table_id: u32, env: &dyn Env) -> Result<Built, Failure> {
    let path = tsl_formats::install::resolve_existing_ci(&with_extension(base, "key"));
    let mut file = File::open(&path).map_err(|e| Failure(format!("{}: {e}", path.display())))?;
    let header = read_at(&mut file, &path, 0, 0x18)?;
    if &header[..4] != b"KEY " || &header[4..8] != b"V1  " {
        return fail(format!("{}: not a KEY V1 file", path.display()));
    }
    let (bif_count, key_count, file_table, key_table) = (le32(&header, 8), le32(&header, 12), le32(&header, 16), le32(&header, 20));
    if bif_count == 0 && key_count == 0 {
        return fail(format!("{}: empty", path.display()));
    }
    let capacity = key_file_capacity(key_count, env.precision());
    let blob_len = key_table.checked_sub(file_table).ok_or_else(|| Failure(format!("{}: file table after key table", path.display())))?;
    let blob = read_at(&mut file, &path, file_table as u64, blob_len as usize)?;
    let colon = name.iter().position(|&c| c == b':').filter(|&c| c > 0).ok_or_else(|| Failure("name has no alias".into()))?;
    let prefix = &name[..colon];

    let mut bifs = Vec::with_capacity((bif_count as usize).min(blob.len() / 12));
    for i in 0..bif_count as usize {
        let record = blob.get(i * 12..i * 12 + 12).ok_or_else(|| Failure(format!("BIF {i} is outside the file table")))?;
        let (size, name_offset, drives) = (le32(record, 0), le32(record, 4), le16(record, 10));
        let at = name_offset.wrapping_sub(file_table) as usize;
        let bif_name = blob.get(at..).ok_or_else(|| Failure(format!("BIF {i}'s name is outside the file table")))?;
        let bif_name = &bif_name[..bif_name.iter().position(|&c| c == 0).unwrap_or(bif_name.len())];
        let dot = bif_name.iter().position(|&c| c == b'.').ok_or_else(|| Failure(format!("BIF {i} has no extension")))?;
        let stem = &bif_name[..dot];
        let mut full = [prefix, b":", stem].concat();
        if drives != 1 && !locate_bif_file(&full, env) {
            full = [b"CD0:", stem].concat();
        }
        bifs.push(BifFile { name: full, drives, size });
    }

    let keys_len = (key_count as usize)
        .checked_mul(22)
        .ok_or_else(|| Failure(format!("{}: key count {key_count} overflows", path.display())))?;
    let keys = read_at(&mut file, &path, key_table as u64, keys_len)?;
    let mut built = Built { kind: Kind::KeyFile, table: KeyTable::new(table_id, capacity), files: Files::Bifs(bifs), duplicates: 0, skipped: 0 };
    for key in keys.as_chunks::<22>().0 {
        let resref = resref_from_field(&key[..16]);
        add(&mut built, &resref, le16(key, 16), le32(key, 18) & 0x3fff_ffff, &[])?;
    }
    Ok(built)
}

/// CExoKeyTable::LocateBifFile: whether `name`.bif opens.
pub fn locate_bif_file(name: &[u8], env: &dyn Env) -> bool {
    let base = env.resolve(&tsl_formats::text::decode(name));
    let path = tsl_formats::install::resolve_existing_ci(&with_extension(&base, "bif"));
    File::open(path).is_ok()
}

/// AddDirectoryContents: a folder's loose files, then (for override) its
/// subfolders' files. Never fails: a missing folder gives one empty slot.
fn build_directory(name: &[u8], table_id: u32, env: &dyn Env) -> Built {
    let resolve = |name: &[u8]| tsl_formats::install::resolve_existing_ci(&env.resolve(&tsl_formats::text::decode(name)));
    let files = list_directory(&resolve(name), false);
    let mut subfolders = Vec::new();
    if name.len() >= 8 && name[..8].eq_ignore_ascii_case(b"OVERRIDE") {
        for folder in list_directory(&resolve(name), true) {
            let folder = [&b"OVERRIDE:"[..], &folder].concat();
            let listing = list_directory(&resolve(&folder), false);
            subfolders.push((folder, listing));
        }
    }
    let total = files.len() as u32 + subfolders.iter().map(|(_, l)| l.len() as u32).sum::<u32>();
    let id = archive_id(0, table_id, 3);
    let mut built = Built {
        kind: Kind::Directory,
        table: KeyTable::new(table_id, directory_capacity(total)),
        files: Files::None,
        duplicates: 0,
        skipped: 0,
    };
    let lists = std::iter::once((&[][..], &files)).chain(subfolders.iter().map(|(f, l)| (&f[..], l)));
    for (folder, listing) in lists {
        for file in listing {
            let (Some(restype), resref) = (restype_from_file(file), resref_from_file(file)) else {
                built.skipped += 1;
                continue;
            };
            if resref[0] == 0 {
                built.skipped += 1;
                continue;
            }
            // The capacity covers every name, so AddKey always finds room.
            let _ = add(&mut built, &resref, restype, id, folder);
        }
    }
    built
}

/// AddEncapsulatedContents: the first of base.nwm/.mod/.sav/.erf/.hak that opens.
fn build_encapsulated(base: &Path, table_id: u32, precision: Precision) -> Result<Built, Failure> {
    let Some((ext_index, path, mut file, tag)) = ENCAPSULATED.iter().find_map(|&(index, ext, tag)| {
        let path = tsl_formats::install::resolve_existing_ci(&with_extension(base, ext));
        File::open(&path).ok().map(|f| (index, path, f, tag))
    }) else {
        return fail(format!("no {}.nwm/mod/sav/erf/hak", base.display()));
    };
    let header = read_at(&mut file, &path, 0, 0xa0)?;
    if &header[..4] != tag || &header[4..8] != b"V1.0" {
        return fail(format!("{}: not a {} V1.0 file", path.display(), String::from_utf8_lossy(tag)));
    }
    let (count, keys_offset) = (le32(&header, 0x10), le32(&header, 0x18));
    if count == 0 {
        return fail(format!("{}: no resources", path.display()));
    }
    let keys_len = (count as usize)
        .checked_mul(24)
        .ok_or_else(|| Failure(format!("{}: entry count {count} overflows", path.display())))?;
    let keys = read_at(&mut file, &path, keys_offset as u64, keys_len)?;
    let mut built = Built {
        kind: Kind::Encapsulated,
        table: KeyTable::new(table_id, archive_capacity(count, precision)),
        files: Files::Encapsulated { path, ext_index },
        duplicates: 0,
        skipped: 0,
    };
    for key in keys.as_chunks::<24>().0 {
        let id = archive_id(le32(key, 16), table_id, 2);
        add(&mut built, &resref_from_field(&key[..16]), le16(key, 20), id, &[])?;
    }
    Ok(built)
}

/// The RIM builder over the image CExoResourceImageFile loads: the whole file.
/// The header is read as the game reads it.
pub fn build_image(image: &[u8], path: PathBuf, table_id: u32, precision: Precision) -> Result<Built, Failure> {
    if image.len() < 0x14 {
        return fail(format!("{}: too short for a RIM header", path.display()));
    }
    let (count, keys_offset) = (le32(image, 0x0c), le32(image, 0x10) as usize);
    if count == 0 {
        return fail(format!("{}: no resources", path.display()));
    }
    let keys_len = (count as usize)
        .checked_mul(32)
        .ok_or_else(|| Failure(format!("{}: entry count {count} overflows", path.display())))?;
    let keys_end = keys_offset
        .checked_add(keys_len)
        .ok_or_else(|| Failure(format!("{}: key table offset overflows", path.display())))?;
    let keys = image
        .get(keys_offset..keys_end)
        .ok_or_else(|| Failure(format!("{}: key table runs past the end", path.display())))?;
    let mut built = Built {
        kind: Kind::Image,
        table: KeyTable::new(table_id, archive_capacity(count, precision)),
        files: Files::Image { path },
        duplicates: 0,
        skipped: 0,
    };
    for key in keys.as_chunks::<32>().0 {
        let id = archive_id(le32(key, 0x14), table_id, 1);
        add(&mut built, &resref_from_field(&key[..16]), le16(key, 0x10), id, &[])?;
    }
    Ok(built)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ResMan;

    const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

    fn rr(name: &str) -> ResRefBytes {
        resref_from_name(name.as_bytes())
    }

    #[test]
    fn crc_table_is_the_games() {
        // after CExoKeyTable's constructor: the standard reflected CRC-32 table.
        assert_eq!(CRC_TABLE[0], 0);
        assert_eq!(CRC_TABLE[1], 0x7707_3096);
        assert_eq!(CRC_TABLE[255], 0x2d02_ef8d);
    }

    #[test]
    fn hash_is_crc32_of_lowercase_plus_type() {
        // zlib.crc32(bytes((ord(c) + t) & 0xff for c in name), 0xffffffff) ^ 0xffffffff
        assert_eq!(hash_value(&rr("nwscript"), 2009), 0x0a1b_f220);
        assert_eq!(hash_value(&rr("NWScript"), 2009), 0x0a1b_f220);
        assert_eq!(hash_value(&rr("appearance"), 2017), 0x3d63_1b20);
        assert_eq!(hash_value(&rr("a"), 0), 0x3ab5_51ce);
        assert_eq!(hash_value(&[0; 16], 3), 0);
        // Characters after a NUL don't count; all 16 do without one.
        let mut padded = rr("abc");
        padded[5] = b'x';
        assert_eq!(hash_value(&padded, 7), hash_value(&rr("abc"), 7));
        assert_ne!(hash_value(&rr("abcdefghijklmnop"), 7), hash_value(&rr("abcdefghijklmno"), 7));
    }

    #[test]
    fn linear_probing_duplicates_and_wraparound() {
        let mut t = KeyTable::new(0x8000_0005, 5);
        let names = ["a", "b", "c", "d", "e"];
        let first = hash(&rr("a"), 1, 5);
        for n in names {
            assert!(matches!(t.add_key(&rr(n), 1, 0xc000_0000, &[]).unwrap(), Added::Inserted(_)));
        }
        // Every key is findable, at the slot the probe sequence put it.
        for n in names {
            let at = t.find(&rr(n), 1).unwrap();
            assert_eq!(t.entries[at as usize].resref, rr(n));
            assert_eq!(t.entries[at as usize].id, 0xc000_0000 | 5 << 14);
        }
        assert_eq!(t.entries[first as usize].resref, rr("a"));
        // A duplicate keeps the first; the table is full now, so a new key cannot fit.
        assert_eq!(t.add_key(&rr("A"), 1, 0x1234, &[]).unwrap(), Added::Duplicate(first));
        assert!(t.add_key(&rr("f"), 1, 0, &[]).is_err());
        assert_eq!(t.add_key(&[0; 16], 1, 0, &[]).unwrap(), Added::EmptyName);
        assert_eq!(t.find(&rr("a"), 2), None);
        // Five inserts, plus one step per slot each insert skipped over.
        assert!(t.probes >= 5);
    }

    #[test]
    fn find_stops_at_an_empty_slot() {
        let mut t = KeyTable::new(1, 7);
        t.add_key(&rr("x"), 4, 0, &[]).unwrap();
        assert_eq!(t.find(&rr("y"), 4), None);
        assert_eq!(table_index(7, &rr("x"), 4, |i| (t.entries[i as usize].resref, t.entries[i as usize].restype)), t.find(&rr("x"), 4));
    }

    #[test]
    fn x87_double_matches_f64() {
        let mut counts: Vec<u32> = (0..100_000).collect();
        counts.extend([4_294_967_295, 3_000_000_000, 123_456_789, 18_439, 1 << 31]);
        for c in counts {
            assert_eq!(x87_scale(c, 1.2, false, Precision::Double), ((c as f64) * 1.2) as u64 as u32, "{c} * 1.2");
            assert_eq!(x87_scale(c, 0.85, true, Precision::Double), ((c as f64) / 0.85) as u64 as u32, "{c} / 0.85");
        }
        assert_eq!(key_file_capacity(18_439, Precision::Double), 22_715);
    }

    #[test]
    fn x87_extended_differs_on_exact_products() {
        // 5 * 1.2 is just under 6 in 64-bit precision (1.2 isn't exact) but rounds to 6 in 53.
        assert_eq!(archive_capacity(5, Precision::Double), 6);
        assert_eq!(archive_capacity(5, Precision::Extended), 5);
        assert_eq!(archive_capacity(7, Precision::Extended), 8);
        assert_eq!(archive_capacity(5, Precision::Single), 6);
        assert_eq!(Precision::from_control_word(0x027f), Precision::Double);
        assert_eq!(Precision::from_control_word(0x037f), Precision::Extended);
        assert_eq!(Precision::from_control_word(0x007f), Precision::Single);
    }

    #[test]
    fn loose_file_names_as_the_game_reads_them() {
        assert_eq!(restype_from_file(b"foo.tga"), Some(3));
        assert_eq!(restype_from_file(b"foo.TGA"), Some(3));
        assert_eq!(restype_from_file(b"foo.tga.bak"), Some(3)); // the first dot counts
        assert_eq!(restype_from_file(b"foo.2dax"), Some(2017)); // three characters at most
        assert_eq!(restype_from_file(b"foo.tg"), None);
        assert_eq!(restype_from_file(b"foo.ptt"), None); // not in the game's table
        assert_eq!(restype_from_file(b"foo"), None);
        assert_eq!(resref_from_file(b"Foo.tga"), rr("foo"));
        assert_eq!(resref_from_file(b"abcdefghijklmnopqrst.tga"), rr("abcdefghijklmnop"));
        assert_eq!(resref_from_file(b".tga"), [0; 16]);
        assert_eq!(resref_from_file(b"noext"), [0; 16]);
        assert_eq!(resref_from_field(b"AbC\0zz\0\0\0\0\0\0\0\0\0\0"), rr("abc"));
    }

    #[test]
    fn archive_ids() {
        // ERF resource 7 in table 3: loader 2, table number in 20-29 and (via AddKey) 14-19.
        let mut t = KeyTable::new(0x4000_0003, 11);
        let at = t.add_key(&rr("x"), 1, archive_id(7, 0x4000_0003, 2), &[]).unwrap();
        let Added::Inserted(at) = at else { panic!() };
        assert_eq!(t.entries[at as usize].id, 0x8000_0000 | 3 << 20 | 3 << 14 | 7);
    }

    /// A folder tree for the directory builder.
    fn temp_install(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("tsl-keytable-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("override").join("Sub")).unwrap();
        for f in ["b.tga", "A.2DA", "x.unknown", "nodot", "c.tga.bak", "verylongname_over16.utc"] {
            fs::write(root.join("override").join(f), b"x").unwrap();
        }
        fs::write(root.join("override").join("Sub").join("b.tga"), b"x").unwrap();
        fs::write(root.join("override").join("Sub").join("d.wav"), b"x").unwrap();
        root
    }

    #[test]
    fn directory_with_subfolders() {
        let root = temp_install("dir");
        let env = ResMan::new(&root);
        let built = build(Kind::Directory, b"OVERRIDE:", 0x8000_0002, &env).unwrap();
        // 6 + 2 names listed, so 17 slots; x.unknown and nodot are skipped.
        assert_eq!(built.table.capacity(), 17);
        assert_eq!(built.skipped, 2);
        let t = &built.table;
        let tga = t.find(&rr("b"), 3).unwrap() as usize;
        assert_eq!(t.entries[tga].folder, b""); // the top folder's b.tga wins over Sub's
        assert_eq!(built.duplicates, 1);
        assert_eq!(t.entries[tga].id, 0xc000_0000 | 2 << 20 | 2 << 14);
        let wav = t.find(&rr("d"), 4).unwrap() as usize;
        assert_eq!(t.entries[wav].folder, b"OVERRIDE:sub");
        assert!(t.find(&rr("c"), 3).is_some());
        assert!(t.find(&rr("verylongname_ove"), 2027).is_some());
        assert!(t.find(&rr("a"), 2017).is_some());
        // Only names starting with OVERRIDE get subfolders; a missing folder gives one slot.
        let other = build(Kind::Directory, b"HD0:override", 0x8000_0001, &env).unwrap();
        assert_eq!(other.table.capacity(), 13);
        let missing = build(Kind::Directory, b"HD0:nothing", 0x8000_0001, &env).unwrap();
        assert_eq!((missing.table.capacity(), missing.table.len()), (1, 0));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn encapsulated_failures() {
        let root = temp_install("erf");
        let env = ResMan::new(&root);
        fs::create_dir_all(root.join("modules")).unwrap();
        assert!(build(Kind::Encapsulated, b"MODULES:none", 0x4000_0001, &env).is_err());
        // An ERF must say "ERF ", a MOD/SAV "MOD "; an empty one builds nothing.
        let empty = tsl_formats::erf::write(b"MOD ", &[]);
        fs::write(root.join("modules").join("empty.mod"), &empty).unwrap();
        assert!(build(Kind::Encapsulated, b"MODULES:empty", 0x4000_0001, &env).is_err());
        let one = tsl_formats::erf::write(b"MOD ", &[(tsl_formats::ResRef::new("x"), tsl_formats::ResType(2017), vec![1])]);
        fs::write(root.join("modules").join("wrong.erf"), &one).unwrap();
        assert!(build(Kind::Encapsulated, b"MODULES:wrong", 0x4000_0001, &env).is_err());
        fs::write(root.join("modules").join("right.sav"), &one).unwrap();
        let built = build(Kind::Encapsulated, b"MODULES:right", 0x4000_0001, &env).unwrap();
        assert_eq!(built.table.capacity(), 1);
        assert!(matches!(built.files, Files::Encapsulated { ext_index: 1, .. }));
        fs::remove_dir_all(root).unwrap();
    }

    /// Every key the source holds is in the table where FindKey looks, duplicates resolved
    /// first-come, nothing else in it.
    fn check_consistent(built: &Built, keys: &[(ResRefBytes, u16)]) {
        let t = &built.table;
        let mut first = std::collections::HashMap::new();
        for (i, k) in keys.iter().enumerate() {
            first.entry(*k).or_insert(i);
        }
        assert_eq!(t.len(), first.len());
        assert_eq!(built.duplicates as usize, keys.len() - first.len() - built.skipped as usize);
        for (resref, restype) in first.keys() {
            let at = t.find(resref, *restype).unwrap_or_else(|| panic!("{} missing", display_resref(resref)));
            assert_eq!(table_index(t.capacity(), resref, *restype, |i| (t.entries[i as usize].resref, t.entries[i as usize].restype)), Some(at));
        }
        for e in t.entries.iter().filter(|e| e.is_empty()) {
            assert_eq!((e.id, e.restype, e.res, e.refs), (EMPTY_ID, EMPTY_TYPE, 0, 0));
        }
        let table_number = t.table_id & 0x0fff_ffff;
        assert!(t.entries.iter().filter(|e| !e.is_empty()).all(|e| (e.id >> 14) & 0x3f == table_number));
    }

    fn install() -> Option<ResMan> {
        Path::new(INSTALL).join("chitin.key").is_file().then(|| ResMan::new(INSTALL))
    }

    #[test]
    fn real_chitin_key() {
        let Some(env) = install() else { return };
        let built = build(Kind::KeyFile, b"HD0:CHITIN", 0x0000_0001, &env).unwrap();
        let key = tsl_formats::key::parse(&fs::read(Path::new(INSTALL).join("chitin.key")).unwrap()).unwrap();
        let keys: Vec<_> = key.entries.iter().map(|e| (rr(e.resref.as_str()), e.restype.0)).collect();
        assert_eq!(built.table.capacity(), key_file_capacity(keys.len() as u32, Precision::Double));
        check_consistent(&built, &keys);
        let Files::Bifs(bifs) = &built.files else { panic!() };
        assert_eq!(bifs.len(), key.bifs.len());
        assert_eq!(bifs[0].name, b"HD0:data\\2da");
        // BIF index in bits 20-29, loader 0.
        let at = built.table.find(&rr("appearance"), 2017).unwrap() as usize;
        assert_eq!(built.table.entries[at].id >> 30, 0);
        assert_eq!(built.table.entries[at].id >> 20 & 0x3ff, key.entries.iter().find(|e| e.resref.as_str() == "appearance").unwrap().bif as u32);
    }

    #[test]
    fn real_override_folder() {
        let Some(env) = install() else { return };
        let built = build(Kind::Directory, b"OVERRIDE:", 0x8000_0003, &env).unwrap();
        let names = list_directory(&Path::new(INSTALL).join("override"), false);
        assert_eq!(built.table.capacity(), directory_capacity(names.len() as u32));
        let keys: Vec<_> = names
            .iter()
            .filter_map(|n| restype_from_file(n).map(|t| (resref_from_file(n), t)))
            .filter(|(r, _)| r[0] != 0)
            .collect();
        check_consistent(&Built { skipped: 0, ..built.clone() }, &keys);
        // The resman mirror sees the same resources where both read the name the same way.
        let mut r = ResMan::new(INSTALL);
        let source = r.add("OVERRIDE:", Kind::Directory, 0).unwrap();
        for (resref, restype) in &keys {
            let name = display_resref(resref);
            if name.len() < 16 && GAME_EXTENSIONS.iter().any(|(_, t)| t == restype) {
                assert!(source.contains(&(tsl_formats::ResRef::new(&name), tsl_formats::ResType(*restype))) || name.contains('.'), "{name}");
            }
        }
    }

    #[test]
    fn real_module_save_and_texture_pack() {
        let Some(env) = install() else { return };
        let modules = Path::new(INSTALL).join("modules");
        let mut checked = 0;
        let mut cases: Vec<(String, PathBuf)> = Vec::new();
        if let Some(m) = fs::read_dir(&modules).ok().into_iter().flatten().flatten().map(|e| e.path()).find(|p| {
            p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mod"))
        }) {
            cases.push((format!("MODULES:{}", m.file_stem().unwrap().to_string_lossy()), m));
        }
        let tex = Path::new(INSTALL).join("texturepacks").join("swpc_tex_gui.erf");
        if tex.is_file() {
            cases.push(("TEXTUREPACKS:swpc_tex_gui".into(), tex));
        }
        for dir in ["saves", "cloudsaves"] {
            let saves = fs::read_dir(Path::new(INSTALL).join(dir)).ok().into_iter().flatten().flatten();
            for save in saves.map(|e| e.path()).filter(|p| p.join("SAVEGAME.sav").is_file()).take(1) {
                cases.push((format!("HD0:{dir}\\{}\\SAVEGAME", save.file_name().unwrap().to_string_lossy()), save.join("SAVEGAME.sav")));
            }
        }
        for (name, path) in cases {
            let built = build(Kind::Encapsulated, name.as_bytes(), 0x4000_0007, &env).unwrap();
            let archive = tsl_formats::Archive::open(&path).unwrap();
            let keys: Vec<_> = archive.entries.iter().map(|e| (rr(e.resref.as_str()), e.restype.0)).collect();
            assert_eq!(built.table.capacity(), archive_capacity(keys.len() as u32, Precision::Double), "{name}");
            check_consistent(&built, &keys);
            checked += 1;
        }
        assert!(checked >= 2);
    }

    #[test]
    fn real_rim() {
        let Some(env) = install() else { return };
        let Some(rim) = fs::read_dir(Path::new(INSTALL).join("modules")).unwrap().flatten().map(|e| e.path()).find(|p| {
            p.extension().is_some_and(|e| e.eq_ignore_ascii_case("rim"))
        }) else {
            return;
        };
        let name = format!("MODULES:{}", rim.file_stem().unwrap().to_string_lossy());
        let built = build(Kind::Image, name.as_bytes(), 0x2000_0001, &env).unwrap();
        let archive = tsl_formats::Archive::open(&rim).unwrap();
        let keys: Vec<_> = archive.entries.iter().map(|e| (rr(e.resref.as_str()), e.restype.0)).collect();
        check_consistent(&built, &keys);
        assert!(built.table.entries.iter().filter(|e| !e.is_empty()).all(|e| e.id >> 30 == 1));
    }
}
