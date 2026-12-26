//! The listings go through the operating system's own search (FindFirstFile on Windows, the same
//! call the game makes, so "*.tga" matches what it matches and the order is the file system's)
//! elsewhere through `read_dir` and the wildcard. Names are the ANSI code page's (Windows-1252
//! for the English game).

use std::path::{Path, PathBuf};

use crate::keytable::{GAME_EXTENSIONS, restype_from_file};

pub const EXO_BASE_FIELDS: [(usize, &str); 6] =
    [(0x00, "CExoIni"), (0x04, "CExoTimers"), (0x08, "CExoDebug"), (0x0c, "CExoAliasList"), (0x10, "CExoRand"), (0x14, "CExoBaseInternal")];
/// The order the constructor fills them in.
pub const EXO_BASE_CTOR_ORDER: [usize; 6] = [0x08, 0x04, 0x0c, 0x00, 0x10, 0x14];
/// The order the destructor empties them in.
pub const EXO_BASE_DTOR_ORDER: [usize; 6] = [0x14, 0x00, 0x0c, 0x04, 0x08, 0x10];

pub const INSIDE_SIZES: [(&str, usize); 2] = [("CExoTimersInternal", 0x20), ("CExoIniInternal", 0xc)];

/// CExoBaseInternal::CreateResourceExtensionTable: 0x58 slots of (type, extension)
/// slot 87 is "" (0xffff), returned for an unknown type or extension. GetResourceExtension and
/// GetResTypeFromExtension search it.
pub const EXTENSION_SLOTS: usize = 0x58;

/// CExoBase::GetResourceExtension: the extension of a type, "" when unknown.
pub fn resource_extension(restype: u16) -> &'static str {
    GAME_EXTENSIONS.iter().find(|&&(_, t)| t == restype).map_or("", |&(e, _)| e)
}

/// CExoBase::GetResTypeFromExtension: the type of an extension (any case), 0xffff.
pub fn restype_from_extension(ext: &[u8]) -> u16 {
    GAME_EXTENSIONS.iter().find(|(e, _)| e.as_bytes().eq_ignore_ascii_case(ext)).map_or(0xffff, |&(_, t)| t)
}

/// CExoResMan::GetResTypeFromFile: the type of up to three characters after the
/// first dot, 0xffff without a dot or a known extension.
pub fn res_type_from_file(name: &[u8]) -> u16 {
    restype_from_file(name).unwrap_or(0xffff)
}

/// CExoBaseInternal::AddAlias: the path of `alias` is the [Alias] entry of the ini
/// (`ini` answers it), else `default`; it then goes into the alias list.
pub fn alias_path<'a>(ini: Option<&'a [u8]>, default: &'a [u8]) -> &'a [u8] {
    ini.unwrap_or(default)
}

/// Forwarder from `CExoBase::LoadAliases` to the internal alias loader.
pub fn load_aliases<T, F: FnOnce(&str) -> T>(ini_name: &str, internal_load_aliases: F) -> T {
    internal_load_aliases(ini_name)
}

// --- Finding files --------------------------------------------------------------------------

/// One WIN32_FIND_DATA as the game reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// cFileName in the ANSI code page.
    pub name: Vec<u8>,
    pub attributes: u32,
    /// nFileSizeLow.
    pub size_low: u32,
    /// ftLastWriteTime.
    pub written: u64,
}

pub const ATTRIBUTE_DIRECTORY: u32 = 0x10;

/// FindFirstFile / FindNextFile over `pattern` until ERROR_NO_MORE_FILES; None when the first
/// call fails. (The game loops while the error isn't 0x12, so another error would spin it.)
pub fn find_files(pattern: &Path) -> Option<Vec<Found>> {
    os::find_files(pattern)
}

/// Where `name` ("ALIAS:rest") is on disk, with the type's extension when it has one:
/// CExoAliasList::ResolveFileName. None when it resolves to "".
pub trait Resolve {
    fn resolve_file(&self, name: &[u8], restype: u16) -> Option<PathBuf>;
}

impl Resolve for crate::ResMan {
    fn resolve_file(&self, name: &[u8], restype: u16) -> Option<PathBuf> {
        let text = tsl_formats::text::decode(name);
        let colon = text.find(':')?;
        if colon == 0 {
            return None;
        }
        let rest = text[colon + 1..].trim_start_matches(['\\', '/']);
        let base = self.resolve(&format!("{}:{}", &text[..colon], rest));
        let ext = resource_extension(restype);
        let full = if ext.is_empty() { base } else { crate::keytable::with_extension(&base, ext) };
        Some(tsl_formats::install::resolve_existing_ci(&full))
    }
}

/// The search pattern GetDirectoryList and GetDirectorySize build: the folder, a path separator
/// unless it ends with one, then "*." and the extension.
pub fn pattern(folder: &Path, ext: &str) -> PathBuf {
    #[cfg(windows)]
    {
        let mut s = folder.as_os_str().to_owned();
        if !folder.as_os_str().to_string_lossy().ends_with('\\') {
            s.push("\\");
        }
        s.push(format!("*.{ext}"));
        PathBuf::from(s)
    }
    #[cfg(not(windows))]
    {
        folder.join(format!("*.{ext}"))
    }
}

/// How GetDirectoryList orders what it adds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    /// 0: in the file system's order.
    None,
    /// 1: by name (files by a binary search, folders by a linear one).
    Name,
    /// 2: files newest first (folders by name).
    Newest,
}

impl Sort {
    pub fn from_raw(raw: i32) -> Sort {
        match raw {
            0 => Sort::None,
            1 => Sort::Name,
            2 => Sort::Newest,
            // Any other value: the folder branch sorts by name, files are appended.
            _ => Sort::None,
        }
    }
}

/// CExoBaseInternal::GetDirectoryList over the search's results, into `out` (the
/// caller's CExoArrayList<CExoString>): each name lowercased and added once (a name already in
/// `out` is skipped). With `folders` only folders other than "." and "..", by name unless `sort`
/// is 0; else only files, appended (0), by name (1, a binary search) or newest first (2).
pub fn directory_list_from(found: &[Found], folders: bool, sort: i32, out: &mut Vec<Vec<u8>>) {
    let mut times: Vec<u64> = Vec::new();
    for f in found {
        let name = f.name.to_ascii_lowercase();
        if out.contains(&name) {
            continue;
        }
        let is_folder = f.attributes & ATTRIBUTE_DIRECTORY != 0;
        if folders {
            if !is_folder || name == b"." || name == b".." {
                continue;
            }
            if sort != 0 {
                let at = out.iter().position(|o| o.to_ascii_lowercase() >= name).unwrap_or(out.len());
                out.insert(at, name);
            } else {
                out.push(name);
            }
        } else if !is_folder {
            match sort {
                1 => {
                    let mut lo = 0i32;
                    let mut hi = out.len() as i32 - 1;
                    let mut mid = (lo + hi) / 2;
                    while lo < hi {
                        if out[mid as usize].to_ascii_lowercase() < name {
                            lo = mid + 1;
                        } else {
                            hi = mid;
                        }
                        mid = (lo + hi) / 2;
                    }
                    let after = hi >= 0 && out[mid as usize].to_ascii_lowercase() < name;
                    out.insert(if after { mid + 1 } else { mid } as usize, name);
                }
                2 => {
                    // CompareFileTime(this file, slot i) == 1: the first older one.
                    let at = (0..out.len()).find(|&i| f.written > times.get(i).copied().unwrap_or(0)).unwrap_or(out.len());
                    times.insert(at.min(times.len()), f.written);
                    out.insert(at, name);
                }
                _ => out.push(name),
            }
        }
    }
}

/// CExoBaseInternal::GetDirectoryList: `name`'s folder searched for "*.<type's
/// extension>" ("*.*" for 0xffff, an unknown type or `folders`). False when the search fails.
pub fn get_directory_list(resolve: &dyn Resolve, name: &[u8], restype: u16, folders: bool, sort: i32, out: &mut Vec<Vec<u8>>) -> bool {
    let ext = resource_extension(restype);
    let ext = if ext.is_empty() || folders { "*" } else { ext };
    let folder = resolve.resolve_file(name, 0xffff).unwrap_or_default();
    let Some(found) = find_files(&pattern(&folder, ext)) else { return false };
    directory_list_from(&found, folders, sort, out);
    true
}

/// CExoBaseInternal::GetDirectorySize: the sum, as a 32-bit
/// int, of nFileSizeLow over everything "*.*" finds in the folder (folders count 0; no
/// recursion); 0 when the search fails.
pub fn get_directory_size(resolve: &dyn Resolve, name: &[u8]) -> i32 {
    let folder = resolve.resolve_file(name, 0xffff).unwrap_or_default();
    find_files(&pattern(&folder, "*")).map_or(0, |found| found.iter().fold(0i32, |s, f| s.wrapping_add(f.size_low as i32)))
}

// --- CExoResMan's file functions -----------------------------------------------------------

/// CExoResMan::GetFreeDiskSpace: the bytes free to the caller on the disk of the
/// resolved path (GetDiskFreeSpaceEx); None when the name resolves to "".
pub fn get_free_disk_space(resolve: &dyn Resolve, name: &[u8]) -> Option<u64> {
    let path = resolve.resolve_file(name, 0xffff)?;
    if path.as_os_str().is_empty() {
        return None;
    }
    Some(os::free_space(&path).unwrap_or(0))
}

/// CExoResMan::CreateDirectory2: CreateDirectory on the resolved path (one level).
pub fn create_directory(resolve: &dyn Resolve, name: &[u8]) -> bool {
    match resolve.resolve_file(name, 0xffff) {
        Some(p) if !p.as_os_str().is_empty() => std::fs::create_dir(p).is_ok(),
        _ => false,
    }
}

/// CExoResMan::RemoveFile: the file `name.<type's extension>`; false when it resolves
/// to "", doesn't exist or is a folder; its read-only bit is cleared (_chmod _S_IWRITE), then
/// it is unlinked.
pub fn remove_file(resolve: &dyn Resolve, name: &[u8], restype: u16) -> bool {
    let Some(path) = resolve.resolve_file(name, restype).filter(|p| !p.as_os_str().is_empty()) else { return false };
    let Ok(meta) = std::fs::metadata(&path) else { return false };
    if meta.is_dir() {
        return false;
    }
    let mut perms = meta.permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    let _ = std::fs::set_permissions(&path, perms);
    std::fs::remove_file(&path).is_ok()
}

/// CExoResMan::FileCopy: 0 when the two names are the same string; else `from` opened
/// "rb" and `to` "wb" (created or emptied whether or not `from` opened), and when both are open
/// the whole file copied. `to_type` -1 takes `from_type`.
pub fn file_copy(resolve: &dyn Resolve, from: &[u8], to: &[u8], from_type: u16, to_type: u16) -> bool {
    if from == to {
        return false;
    }
    let to_type = if to_type == 0xffff { from_type } else { to_type };
    let source = resolve.resolve_file(from, from_type).and_then(|p| std::fs::File::open(p).ok());
    let target = resolve.resolve_file(to, to_type).and_then(|p| std::fs::File::create(p).ok());
    let (Some(mut source), Some(mut target)) = (source, target) else { return false };
    let mut bytes = Vec::new();
    use std::io::{Read, Write};
    source.read_to_end(&mut bytes).is_ok()
        && target.write_all(&bytes).is_ok()
        && target.flush().is_ok()
}

/// CExoResMan::WipeDirectory: with `files`, every file of the folder whose name has a
/// known type is removed by RemoveFile(folder\stem, type), the stem being up to the first dot
/// (so "a.tga.bak" removes "a.tga"; a failure stops it, false); then the subfolders: with
/// `recursive` each wiped whole (files, itself, subfolders, recursive), else with `subfolders`
/// each emptied of files (and of its own subfolders' files, not removed); then with `remove_self`
/// the folder itself removed (RemoveDirectory, its answer).
pub fn wipe_directory(resolve: &dyn Resolve, name: &[u8], files: bool, remove_self: bool, subfolders: bool, recursive: bool) -> bool {
    if files {
        let mut list = Vec::new();
        get_directory_list(resolve, name, 0xffff, false, 0, &mut list);
        for file in &list {
            let restype = res_type_from_file(file);
            if restype == 0xffff {
                continue;
            }
            let Some(dot) = file.iter().position(|&c| c == b'.') else { return false };
            let target = [name, b"\\", &file[..dot]].concat();
            if !remove_file(resolve, &target, restype) {
                return false;
            }
        }
    }
    if recursive || subfolders {
        let mut list = Vec::new();
        get_directory_list(resolve, name, 0xffff, true, 0, &mut list);
        for folder in &list {
            let target = [name, b"\\", folder].concat();
            let ok = if recursive {
                wipe_directory(resolve, &target, files, true, true, true)
            } else {
                wipe_directory(resolve, &target, files, false, true, false)
            };
            if !ok {
                return false;
            }
        }
    }
    if remove_self {
        return match resolve.resolve_file(name, 0xffff) {
            Some(p) if !p.as_os_str().is_empty() => std::fs::remove_dir(p).is_ok(),
            _ => false,
        };
    }
    true
}

/// CExoResMan::CleanDirectory: WipeDirectory(name, files 1, remove 0, subfolders
/// recursive).
pub fn clean_directory(resolve: &dyn Resolve, name: &[u8], recursive: bool, subfolders: bool) -> bool {
    wipe_directory(resolve, name, true, false, subfolders, recursive)
}

/// CExoResMan::NukeDirectory: WipeDirectory(name, files, remove 1, subfolders 0
/// recursive).
pub fn nuke_directory(resolve: &dyn Resolve, name: &[u8], files: bool, recursive: bool) -> bool {
    wipe_directory(resolve, name, files, true, false, recursive)
}

// --- GetGameVersionInfo ----------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VersionInfo {
    pub product_version: Vec<u8>,
    pub internal_name: Vec<u8>,
    pub legal_copyright: Vec<u8>,
}

fn rd16(b: &[u8], at: usize) -> Option<u16> {
    b.get(at..at + 2).map(|x| u16::from_le_bytes([x[0], x[1]]))
}

fn rd32(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}

/// The VS_VERSIONINFO block of a PE file (the first RT_VERSION resource's first name and language).
pub fn version_resource(pe: &[u8]) -> Option<&[u8]> {
    let nt = rd32(pe, 0x3c)? as usize;
    let sections = rd16(pe, nt + 6)? as usize;
    let optional = rd16(pe, nt + 20)? as usize;
    let directories = nt + 24 + if rd16(pe, nt + 24)? == 0x20b { 112 } else { 96 };
    let rsrc_rva = rd32(pe, directories + 2 * 8)?;
    let table = nt + 24 + optional;
    let to_file = |rva: u32| -> Option<usize> {
        (0..sections).find_map(|i| {
            let s = table + 40 * i;
            let (vsize, va, raw) = (rd32(pe, s + 8)?, rd32(pe, s + 12)?, rd32(pe, s + 20)?);
            (rva >= va && rva < va + vsize.max(rd32(pe, s + 16)?)).then(|| (raw + rva - va) as usize)
        })
    };
    let root = to_file(rsrc_rva)?;
    // A directory's entries: (name or id, offset); the high bit of the offset marks a subdirectory.
    let entries = |dir: usize| -> Option<Vec<(u32, u32)>> {
        let n = rd16(pe, dir + 12)? as usize + rd16(pe, dir + 14)? as usize;
        (0..n).map(|i| Some((rd32(pe, dir + 16 + 8 * i)?, rd32(pe, dir + 20 + 8 * i)?))).collect()
    };
    let (_, types) = entries(root)?.into_iter().find(|&(id, _)| id == 16)?;
    let names = root + (types & 0x7fff_ffff) as usize;
    let (_, langs) = *entries(names)?.first()?;
    let langs = root + (langs & 0x7fff_ffff) as usize;
    let (_, leaf) = *entries(langs)?.first()?;
    let leaf = root + leaf as usize;
    let (rva, size) = (rd32(pe, leaf)?, rd32(pe, leaf + 4)? as usize);
    let at = to_file(rva)?;
    pe.get(at..at + size)
}

/// One node of a VS_VERSIONINFO tree: (key, value bytes, children's span).
fn node(b: &[u8], at: usize) -> Option<(String, &[u8], usize, usize, usize)> {
    let len = rd16(b, at)? as usize;
    let value_len = rd16(b, at + 2)? as usize;
    let kind = rd16(b, at + 4)?;
    let mut p = at + 6;
    let mut key = Vec::new();
    loop {
        let c = rd16(b, p)?;
        p += 2;
        if c == 0 {
            break;
        }
        key.push(c);
    }
    p = (p + 3) & !3;
    let value_bytes = if kind == 1 { value_len * 2 } else { value_len };
    let value = b.get(p..(p + value_bytes).min(at + len))?;
    let children = (p + value_bytes + 3) & !3;
    Some((String::from_utf16_lossy(&key), value, children, at + len, (at + len + 3) & !3))
}

fn children(b: &[u8], from: usize, end: usize) -> Vec<(String, &[u8], usize, usize)> {
    let mut out = Vec::new();
    let mut at = from;
    while at + 6 <= end {
        let Some((key, value, kids, stop, next)) = node(b, at) else { break };
        if stop <= at {
            break;
        }
        out.push((key, value, kids, stop));
        at = next;
    }
    out
}

/// VerQueryValue("\StringFileInfo\040904B0\<field>") over a VS_VERSIONINFO block, in the ANSI
/// code page (the A function's conversion), up to the first NUL.
pub fn query_string(block: &[u8], field: &str) -> Option<Vec<u8>> {
    let (_, _, kids, end, _) = node(block, 0)?;
    let (_, _, sfi, sfi_end) = children(block, kids, end).into_iter().find(|(k, ..)| k.eq_ignore_ascii_case("StringFileInfo"))?;
    let (_, _, table, table_end) = children(block, sfi, sfi_end).into_iter().find(|(k, ..)| k.eq_ignore_ascii_case("040904B0"))?;
    let (_, value, _, _) = children(block, table, table_end).into_iter().find(|(k, ..)| k.eq_ignore_ascii_case(field))?;
    let units: Vec<u16> = value.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&c| c != 0).collect();
    Some(tsl_formats::text::encode(&String::from_utf16_lossy(&units)))
}

/// GetGameVersionInfo over the game's bytes. None when it has no version resource
/// (GetFileVersionInfoSize 0: the globals keep what they held).
pub fn game_version_info(pe: &[u8]) -> Option<VersionInfo> {
    let block = version_resource(pe)?;
    let q = |f: &str| query_string(block, f).unwrap_or_default();
    Some(VersionInfo { product_version: q("ProductVersion"), internal_name: q("InternalName"), legal_copyright: q("LegalCopyright") })
}

// --- The operating system ----------------------------------------------------------------------

#[cfg(windows)]
mod os {
    use super::Found;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    #[repr(C)]
    struct FindData {
        attributes: u32,
        created: [u32; 2],
        accessed: [u32; 2],
        written: [u32; 2],
        size_high: u32,
        size_low: u32,
        reserved: [u32; 2],
        name: [u16; 260],
        alternate: [u16; 14],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn FindFirstFileW(name: *const u16, data: *mut FindData) -> isize;
        fn FindNextFileW(handle: isize, data: *mut FindData) -> i32;
        fn FindClose(handle: isize) -> i32;
        fn GetDiskFreeSpaceExW(path: *const u16, caller: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    }

    fn wide(p: &Path) -> Vec<u16> {
        p.as_os_str().encode_wide().chain([0]).collect()
    }

    fn found(d: &FindData) -> Found {
        let n = d.name.iter().position(|&c| c == 0).unwrap_or(260);
        Found {
            name: tsl_formats::text::encode(&String::from_utf16_lossy(&d.name[..n])),
            attributes: d.attributes,
            size_low: d.size_low,
            written: (d.written[1] as u64) << 32 | d.written[0] as u64,
        }
    }

    pub fn find_files(pattern: &Path) -> Option<Vec<Found>> {
        let name = wide(pattern);
        // SAFETY: FindData is the Win32 layout; the handle is closed below.
        unsafe {
            let mut d: FindData = std::mem::zeroed();
            let h = FindFirstFileW(name.as_ptr(), &mut d);
            if h == -1 {
                return None;
            }
            let mut out = vec![found(&d)];
            while FindNextFileW(h, &mut d) != 0 {
                out.push(found(&d));
            }
            FindClose(h);
            Some(out)
        }
    }

    pub fn free_space(path: &Path) -> Option<u64> {
        // Win32 GetDiskFreeSpaceExW fails on non-existent leaf folders; walk up to the nearest
        // existing ancestor first.
        let mut probe = path;
        while !probe.exists() {
            let Some(parent) = probe.parent() else { break };
            if parent.as_os_str().is_empty() {
                break;
            }
            probe = parent;
        }
        let name = wide(probe);
        let (mut caller, mut total, mut free) = (0u64, 0u64, 0u64);
        // SAFETY: three out-pointers to locals.
        (unsafe { GetDiskFreeSpaceExW(name.as_ptr(), &mut caller, &mut total, &mut free) } != 0).then_some(caller)
    }
}

#[cfg(not(windows))]
mod os {
    use super::{ATTRIBUTE_DIRECTORY, Found};
    use std::path::Path;

    /// `*` and `?` over the lowercase name (the dot of "*.*" matching a name without one).
    fn matches(p: &[u8], n: &[u8]) -> bool {
        match (p.first(), n.first()) {
            (None, None) => true,
            (Some(b'*'), _) => matches(&p[1..], n) || (!n.is_empty() && matches(p, &n[1..])),
            (Some(b'.'), None) => matches(&p[1..], n),
            (Some(b'?'), Some(_)) => matches(&p[1..], &n[1..]),
            (Some(a), Some(b)) if a.eq_ignore_ascii_case(b) => matches(&p[1..], &n[1..]),
            _ => false,
        }
    }

    pub fn find_files(pattern: &Path) -> Option<Vec<Found>> {
        let folder = pattern.parent()?;
        let wild = pattern.file_name()?.to_string_lossy().into_owned();
        let mut out = vec![
            Found { name: b".".to_vec(), attributes: ATTRIBUTE_DIRECTORY, size_low: 0, written: 0 },
            Found { name: b"..".to_vec(), attributes: ATTRIBUTE_DIRECTORY, size_low: 0, written: 0 },
        ];
        out.retain(|f| matches(wild.as_bytes(), &f.name));
        for e in std::fs::read_dir(folder).ok()?.flatten() {
            let name = tsl_formats::text::encode(&e.file_name().to_string_lossy());
            if !matches(wild.as_bytes(), &name) {
                continue;
            }
            let Ok(meta) = e.metadata() else { continue };
            let written = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64 / 100);
            let is_dir = meta.is_dir();
            out.push(Found {
                name,
                attributes: if is_dir { ATTRIBUTE_DIRECTORY } else { 0 },
                size_low: if is_dir { 0 } else { meta.len() as u32 },
                written,
            });
        }
        (!out.is_empty()).then_some(out)
    }

    pub fn free_space(_path: &Path) -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ResMan;

    fn f(name: &str, dir: bool, size: u32, written: u64) -> Found {
        Found { name: name.as_bytes().to_vec(), attributes: if dir { ATTRIBUTE_DIRECTORY } else { 0x20 }, size_low: size, written }
    }

    fn names(v: &[Vec<u8>]) -> Vec<String> {
        v.iter().map(|n| String::from_utf8_lossy(n).into_owned()).collect()
    }

    #[test]
    fn listing_orders() {
        let found = [f(".", true, 0, 0), f("..", true, 0, 0), f("B.tga", false, 1, 30), f("a.tga", false, 2, 10), f("Sub", true, 0, 0), f("c.TGA", false, 3, 20), f("A.TGA", false, 4, 50), f("aa", true, 0, 0)];
        let mut out = Vec::new();
        directory_list_from(&found, false, 0, &mut out);
        assert_eq!(names(&out), ["b.tga", "a.tga", "c.tga"]);
        let mut out = Vec::new();
        directory_list_from(&found, false, 1, &mut out);
        assert_eq!(names(&out), ["a.tga", "b.tga", "c.tga"]);
        let mut out = Vec::new();
        directory_list_from(&found, false, 2, &mut out);
        assert_eq!(names(&out), ["b.tga", "c.tga", "a.tga"]);
        let mut out = Vec::new();
        directory_list_from(&found, true, 0, &mut out);
        assert_eq!(names(&out), ["sub", "aa"]);
        let mut out = Vec::new();
        directory_list_from(&found, true, 2, &mut out);
        assert_eq!(names(&out), ["aa", "sub"]);
    }

    #[test]
    fn binary_insertion_matches_a_sort() {
        let words = ["m", "q", "a", "z", "k", "b", "y", "c", "x", "d", "w", "e", "v", "n", "o", "p", "l", "f"];
        let found: Vec<Found> = words.iter().map(|w| f(w, false, 0, 0)).collect();
        let mut out = Vec::new();
        directory_list_from(&found, false, 1, &mut out);
        let mut sorted: Vec<Vec<u8>> = words.iter().map(|w| w.as_bytes().to_vec()).collect();
        sorted.sort();
        assert_eq!(out, sorted);
    }

    #[test]
    fn extensions() {
        assert_eq!(resource_extension(2017), "2da");
        assert_eq!(resource_extension(0xffff), "");
        assert_eq!(restype_from_extension(b"TGA"), 3);
        assert_eq!(restype_from_extension(b""), 0xffff);
        assert_eq!(res_type_from_file(b"x.2da"), 2017);
        assert_eq!(res_type_from_file(b"x"), 0xffff);
    }

    fn temp(tag: &str) -> (PathBuf, ResMan) {
        let root = std::env::temp_dir().join(format!("tsl-exo-base-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("work").join("sub").join("deep")).unwrap();
        for (p, n) in [("work", "a.tga"), ("work", "b.2da"), ("work", "c.unknown"), ("work/sub", "d.wav"), ("work/sub/deep", "e.txt")] {
            std::fs::write(root.join(p).join(n), vec![0u8; n.len()]).unwrap();
        }
        let r = ResMan::new(&root);
        (root, r)
    }

    #[test]
    fn real_folder_listing_and_size() {
        let (root, r) = temp("list");
        let mut out = Vec::new();
        assert!(get_directory_list(&r, b"WORK:", 3, false, 1, &mut out));
        assert_eq!(names(&out), ["a.tga"]);
        let mut out = Vec::new();
        get_directory_list(&r, b"WORK:", 0xffff, true, 1, &mut out);
        assert_eq!(names(&out), ["sub"]);
        assert_eq!(get_directory_size(&r, b"WORK:"), 5 + 5 + 9);
        assert!(!get_directory_list(&r, b"NOWHERE:", 0xffff, false, 0, &mut out));
        assert_eq!(get_directory_size(&r, b"NOWHERE:"), 0);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn wipe_clean_nuke_remove_copy() {
        let (root, r) = temp("wipe");
        assert!(file_copy(&r, b"WORK:a", b"WORK:copy", 3, 0xffff));
        assert!(root.join("work").join("copy.tga").is_file());
        assert!(!file_copy(&r, b"WORK:a", b"WORK:a", 3, 3));
        // A missing source still creates (empties) the target.
        assert!(!file_copy(&r, b"WORK:none", b"WORK:made", 3, 3));
        assert!(root.join("work").join("made.tga").is_file());
        assert!(remove_file(&r, b"WORK:made", 3));
        assert!(!remove_file(&r, b"WORK:made", 3));
        assert!(!remove_file(&r, b"WORK:sub", 0xffff));
        // Clean without subfolders: files with known types only.
        assert!(clean_directory(&r, b"WORK:", false, false));
        assert!(root.join("work").join("c.unknown").is_file());
        assert!(!root.join("work").join("a.tga").exists());
        assert!(root.join("work").join("sub").join("d.wav").is_file());
        // Clean with subfolders: their files go, the folders stay.
        assert!(clean_directory(&r, b"WORK:", false, true));
        assert!(!root.join("work").join("sub").join("d.wav").exists());
        assert!(root.join("work").join("sub").join("deep").is_dir());
        assert!(create_directory(&r, b"WORK:new"));
        assert!(!create_directory(&r, b"WORK:new"));
        // Nuke recursive: the folders go, but c.unknown keeps "work" itself.
        assert!(!nuke_directory(&r, b"WORK:", true, true));
        assert!(!root.join("work").join("sub").exists());
        assert!(root.join("work").join("c.unknown").is_file());
        assert!(get_free_disk_space(&r, b"WORK:").is_some());
        std::fs::remove_dir_all(root).unwrap();
    }


}
