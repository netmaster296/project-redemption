//! The game's resource manager (CExoResMan) rewritten: where a resource named `resref.type`
//! is loaded from, given the sources ("key tables") registered so far, and its bytes.
//!
//! Mirrors the game exactly (see engine reference notes):
//! - Sources come in four kinds, each kept in its own list with the newest at the front.
//! Registering a name that is already in its list rebuilds that source in place.
//! - A lookup searches, in order: directories, ERFs registered with class 1, RIMs, ERFs with
//! class 2, then chitin.key. ERFs with any other class are never searched.
//! - Names use the alias syntax "ALIAS:rest", where each alias is a folder of the install.
//!
//! Each source keeps an index of where every resource's bytes are; files are opened again
//! to read, so the manager never holds a file the game might want to rewrite (saved games
//! for instance). The exception is `Source::image`, the whole-file copy the game's way of
//! serving RIMs needs.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::UNIX_EPOCH;

use tsl_formats::key::{self};
use tsl_formats::{Archive, Error, ResRef, ResType, Result, bif};

pub mod exo_base;
pub mod exo_keytable;
pub mod exo_resman;
pub mod keytable;
pub mod res2da;

type Name = (ResRef, ResType);

/// CExoResKeyTableType: the `type` argument of CExoResMan::AddKeyTable.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    /// chitin.key and its BIFs.
    KeyFile = 1,
    /// A folder of loose files, such as override/.
    Directory = 2,
    /// An ERF, MOD, SAV or HAK archive.
    Encapsulated = 3,
    /// A RIM archive.
    Image = 4,
}

impl Kind {
    pub fn from_raw(raw: u32) -> Option<Kind> {
        match raw {
            1 => Some(Kind::KeyFile),
            2 => Some(Kind::Directory),
            3 => Some(Kind::Encapsulated),
            4 => Some(Kind::Image),
            _ => None,
        }
    }

    fn list(self) -> usize {
        self as usize - 1
    }
}

/// Extensions tried for an encapsulated source, in the order CExoKeyTable tries them.
const ENCAPSULATED_EXTENSIONS: [&str; 4] = ["mod", "sav", "erf", "hak"];

/// Where a resource's bytes are: `size` bytes at `offset` in `path`, or the whole file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub path: PathBuf,
    pub offset: u64,
    pub size: Option<u32>,
}

/// A resource inside one of a packed source's files.
#[derive(Clone, Copy, Debug)]
struct Span {
    file: u16,
    offset: u32,
    size: u32,
}

/// One registered source and what it contains.
pub struct Source {
    /// As registered, e.g. "OVERRIDE:" or "MODULES:001ebo_s".
    pub name: String,
    pub kind: Kind,
    /// Search class for encapsulated sources (1 = before RIMs, 2 = after); unused otherwise.
    pub class: u32,
    /// The file or folder the name resolved to, or None if nothing exists there.
    pub path: Option<PathBuf>,
    /// Free for the host to tag the source with (the runtime stores the game's CExoKeyTable).
    pub handle: usize,
    content: Content,
    image: Option<Vec<u8>>,
}

type PackedEntry = (Arc<Vec<PathBuf>>, Arc<HashMap<Name, Span>>);
type PackedCacheKey = (PathBuf, u64, u128);

/// Process-wide cache of immutable packed archive indices (`chitin.key`, `.erf`, `.rim`, `.mod`,
/// `.sav`) keyed by `(path, file_len, modified_nanos)`. Eliminates redundant 35,000-entry BIF/ERF
/// re-parses across `Resources::new` / `ResMan::add` while automatically invalidating whenever a
/// file's length or modification timestamp changes (e.g., rewritten `.sav` archives).
static PACKED_CACHE: OnceLock<RwLock<HashMap<PackedCacheKey, PackedEntry>>> = OnceLock::new();

fn packed_cache() -> &'static RwLock<HashMap<PackedCacheKey, PackedEntry>> {
    PACKED_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn file_cache_key(path: &Path) -> Option<PackedCacheKey> {
    let meta = fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    Some((path.to_path_buf(), meta.len(), mtime))
}

enum Content {
    /// chitin.key (one file per BIF) or a single ERF/RIM archive.
    Packed { files: Arc<Vec<PathBuf>>, index: Arc<HashMap<Name, Span>> },
    Directory { index: HashMap<Name, PathBuf> },
    Missing,
}

impl Source {
    pub fn len(&self) -> usize {
        match &self.content {
            Content::Packed { index, .. } => index.len(),
            Content::Directory { index } => index.len(),
            Content::Missing => 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn contains(&self, name: &Name) -> bool {
        match &self.content {
            Content::Packed { index, .. } => index.contains_key(name),
            Content::Directory { index } => index.contains_key(name),
            Content::Missing => false,
        }
    }

    /// The names of the resources of one type in this source (lower case, unordered).
    pub fn names_of(&self, restype: ResType) -> Vec<String> {
        let keep = |(name, t): &Name| (*t == restype).then(|| name.as_str().to_string());
        match &self.content {
            Content::Packed { index, .. } => index.keys().filter_map(keep).collect(),
            Content::Directory { index } => index.keys().filter_map(keep).collect(),
            Content::Missing => Vec::new(),
        }
    }

    /// Where `resref.restype` is stored in this source.
    pub fn locate(&self, resref: &str, restype: ResType) -> Option<Location> {
        let name = (ResRef::new(resref), restype);
        match &self.content {
            Content::Packed { files, index } => index.get(&name).map(|s| Location {
                path: files[s.file as usize].clone(),
                offset: s.offset as u64,
                size: Some(s.size),
            }),
            Content::Directory { index } => {
                index.get(&name).map(|path| Location { path: path.clone(), offset: 0, size: None })
            }
            Content::Missing => None,
        }
    }

    /// The whole archive file, read once and kept until the source is dropped, with the
    /// `(offset, size)` of `resref.restype` in it. The game serves RIM resources as pointers
    /// into such a copy, so callers can rely on the bytes staying put.
    pub fn image_span(&mut self, resref: &str, restype: ResType) -> Result<Option<(&[u8], usize, usize)>> {
        let Content::Packed { files, index } = &self.content else { return Ok(None) };
        let Some(span) = index.get(&(ResRef::new(resref), restype)).copied() else { return Ok(None) };
        if files.len() != 1 {
            return Err(Error::Format(format!("{}: not a single-file archive", self.name)));
        }
        if self.image.is_none() {
            self.image = Some(fs::read(&files[0])?);
        }
        let image = self.image.as_deref().unwrap_or_default();
        let (offset, size) = (span.offset as usize, span.size as usize);
        if offset.checked_add(size).is_none_or(|end| end > image.len()) {
            return Err(Error::Format(format!("{}: {resref}.{restype} runs past the end", self.name)));
        }
        Ok(Some((image, offset, size)))
    }
}

/// Folders laid out like an install (modules/, override/) that tools search in front of it
/// newest first: a converted module tried without installing it (`redemption --resources DIR`
/// ). The game itself never has any.
static OVERLAYS: std::sync::RwLock<Vec<PathBuf>> = std::sync::RwLock::new(Vec::new());

/// Puts `dir` in front of the install for every resource setup that asks for overlays.
pub fn add_overlay(dir: impl Into<PathBuf>) {
    if let Ok(mut list) = OVERLAYS.write() {
        list.insert(0, dir.into());
    }
}

/// The overlay folders, newest first.
pub fn overlays() -> Vec<PathBuf> {
    OVERLAYS.read().map(|list| list.clone()).unwrap_or_default()
}

/// `modules/<module>.mod` in the newest overlay that has one, as a name to register with
/// `ResMan::add(.., Kind::Encapsulated, 2)` in place of the install's module files.
pub fn overlay_module(module: &str) -> Option<String> {
    overlays().into_iter().find_map(|dir| {
        let file = tsl_formats::install::resolve_path_ci(&dir, &format!("modules/{}.mod", module.to_ascii_lowercase()));
        file.is_file().then(|| {
            let base = file.with_extension("");
            format!("FULLPATH:{}", base.display())
        })
    })
}

/// Registers each overlay's override/ folder (call after the install's OVERRIDE:, so the
/// overlays are searched first; the newest overlay ends up in front).
pub fn add_overlay_overrides(resman: &mut ResMan) -> Result<()> {
    for dir in overlays().iter().rev() {
        let folder = tsl_formats::install::resolve_path_ci(dir, "override");
        if folder.is_dir() {
            resman.add(&format!("FULLPATH:{}", folder.display()), Kind::Directory, 0)?;
        }
    }
    Ok(())
}

/// The bytes at a location.
pub fn read_location(location: &Location) -> Result<Vec<u8>> {
    let Some(size) = location.size else { return Ok(fs::read(&location.path)?) };
    let mut file = File::open(&location.path)?;
    let file_len = file.metadata()?.len();
    if location.offset.checked_add(size as u64).is_none_or(|end| end > file_len) {
        return Err(Error::Format(format!(
            "{}: {size} bytes at {:#x} runs past the end ({file_len:#x})",
            location.path.display(),
            location.offset
        )));
    }
    file.seek(SeekFrom::Start(location.offset))?;
    let mut bytes = vec![0; size as usize];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// Maps an alias (without the colon) to its folder, absolute or relative to the install.
pub type AliasResolver = Box<dyn Fn(&str) -> Option<PathBuf> + Send>;

pub struct ResMan {
    root: PathBuf,
    /// Indexed by `Kind::list`; front = most recently registered.
    lists: [Vec<Source>; 4],
    aliases: Option<AliasResolver>,
    /// Folders kept in memory (`set_virtual_folder`), by alias in upper case.
    virtual_folders: HashMap<String, Vec<PathBuf>>,
}

impl ResMan {
    /// An empty manager for the install at `root` (the folder holding the game).
    pub fn new(root: impl Into<PathBuf>) -> ResMan {
        ResMan { root: root.into(), lists: Default::default(), aliases: None, virtual_folders: HashMap::new() }
    }

    /// Makes the folder `alias` (without the colon) hold exactly `files`, each a real file
    /// elsewhere standing in under its own name: a directory source of "ALIAS:" lists them, and
    /// "ALIAS:name" as an archive is the one of them with that stem. The standalone engine's
    /// CURRENTGAME: is one: the game copies the module's file there (LoadModule), the engine
    /// points at it. An empty list makes the folder empty; `clear_virtual_folder` removes it.
    pub fn set_virtual_folder(&mut self, alias: &str, files: Vec<PathBuf>) {
        self.virtual_folders.insert(alias.to_ascii_uppercase(), files);
    }

    pub fn clear_virtual_folder(&mut self, alias: &str) {
        self.virtual_folders.remove(&alias.to_ascii_uppercase());
    }

    /// The files a virtual folder holds.
    pub fn virtual_folder(&self, alias: &str) -> Option<&[PathBuf]> {
        self.virtual_folders.get(&alias.to_ascii_uppercase()).map(Vec::as_slice)
    }

    /// The file or folder registering `name` as `kind` would read (None: nothing there): what
    /// CExoKeyTable's builders open, so an archive's AddKeyTable fails without it.
    pub fn file_for(&self, name: &str, kind: Kind) -> Option<PathBuf> {
        if let Some((alias, rest)) = name.split_once(':')
            && let Some(files) = self.virtual_folder(alias)
        {
            let pick = |ext: &str| {
                files.iter().find(|f| {
                    let stem = f.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                    let e = f.extension().and_then(|s| s.to_str()).unwrap_or("");
                    stem.eq_ignore_ascii_case(rest) && e.eq_ignore_ascii_case(ext)
                })
            };
            return match kind {
                Kind::Directory if rest.is_empty() => Some(PathBuf::from(format!("{}:", alias.to_ascii_uppercase()))),
                Kind::Directory | Kind::KeyFile => None,
                Kind::Image => pick("rim").cloned(),
                Kind::Encapsulated => ENCAPSULATED_EXTENSIONS.iter().find_map(|ext| pick(ext)).cloned(),
            };
        }
        let base = self.resolve(name);
        match kind {
            Kind::KeyFile => Some(tsl_formats::install::resolve_existing_ci(&base.with_extension("key"))),
            Kind::Image => Some(tsl_formats::install::resolve_existing_ci(&base.with_extension("rim"))),
            Kind::Directory => Some(tsl_formats::install::resolve_existing_ci(&base)),
            Kind::Encapsulated => ENCAPSULATED_EXTENSIONS
                .iter()
                .map(|ext| tsl_formats::install::resolve_existing_ci(&base.with_extension(ext)))
                .find(|p| p.is_file()),
        }
        .filter(|p| p.exists())
    }

    /// Looks aliases up with `resolver` before the default rule (alias = folder of that name
    /// in the install). Inside the game this reads the game's own alias table, which is how
    /// SAVES ends up in Steam's cloudsaves folder.
    pub fn set_alias_resolver(&mut self, resolver: AliasResolver) {
        self.aliases = Some(resolver);
    }

    /// CExoResMan::AddKeyTable. A source whose file is missing is still registered, empty.
    /// Re-registering a name rebuilds that source in place, keeping its position and handle.
    pub fn add(&mut self, name: &str, kind: Kind, class: u32) -> Result<&mut Source> {
        let source = self.build(name, kind, class)?;
        let list = &mut self.lists[kind.list()];
        let at = match list.iter().position(|s| s.name.eq_ignore_ascii_case(name)) {
            Some(i) => {
                let handle = list[i].handle;
                let _old = std::mem::replace(&mut list[i], Source { handle, ..source });
                i
            }
            None => {
                list.insert(0, source);
                0
            }
        };
        Ok(&mut list[at])
    }

    /// CExoResMan::RemoveKeyTable.
    pub fn remove(&mut self, name: &str, kind: Kind) -> bool {
        let list = &mut self.lists[kind.list()];
        let before = list.len();
        list.retain(|s| !s.name.eq_ignore_ascii_case(name));
        list.len() != before
    }

    /// CExoResMan::AddFixedKeyTableFile: AddKeyTable(name, 1, 0).
    pub fn add_fixed_key_table_file(&mut self, name: &str) -> Result<&mut Source> {
        self.add(name, Kind::KeyFile, 0)
    }

    /// CExoResMan::AddResourceDirectory: AddKeyTable(name, 2, 0).
    pub fn add_resource_directory(&mut self, name: &str) -> Result<&mut Source> {
        self.add(name, Kind::Directory, 0)
    }

    /// CExoResMan::AddEncapsulatedResourceFile: AddKeyTable(name, 3, class).
    pub fn add_encapsulated_resource_file(&mut self, name: &str, class: u32) -> Result<&mut Source> {
        self.add(name, Kind::Encapsulated, class)
    }

    /// CExoResMan::AddResourceImageFile: AddKeyTable(name, 4, 0).
    pub fn add_resource_image_file(&mut self, name: &str) -> Result<&mut Source> {
        self.add(name, Kind::Image, 0)
    }

    pub fn remove_of_kind(&mut self, name: &str, kind: Kind) -> bool {
        self.remove(name, kind)
    }

    /// CExoResMan::UpdateDirectoryKeyTable: UpdateKeyTable(name, 2).
    pub fn update_directory_key_table(&mut self, name: &str) -> Result<bool> {
        self.update(name, Kind::Directory)
    }

    /// CExoResMan::UpdateKeyTable: re-reads a source's contents, keeping its place.
    pub fn update(&mut self, name: &str, kind: Kind) -> Result<bool> {
        let Some(class) = self.lists[kind.list()].iter().find(|s| s.name.eq_ignore_ascii_case(name)).map(|s| s.class) else {
            return Ok(false);
        };
        self.add(name, kind, class)?;
        Ok(true)
    }

    /// Every registered source, in the order a lookup considers them.
    pub fn search_order(&self) -> impl Iterator<Item = &Source> {
        let [keys, dirs, erfs, rims] = &self.lists;
        dirs.iter()
            .chain(erfs.iter().filter(|s| s.class == 1))
            .chain(rims.iter())
            .chain(erfs.iter().filter(|s| s.class == 2))
            .chain(keys.iter())
    }

    /// The names of every resource of one type in the registered sources, each once, sorted (the standalone's
    /// stand-in for CExoResMan::GetResOfType's merged list: the game's order is its key tables').
    pub fn names_of(&self, restype: ResType) -> Vec<String> {
        let mut all: Vec<String> = self.search_order().flat_map(|s| s.names_of(restype)).collect();
        all.sort();
        all.dedup();
        all
    }

    /// CExoResMan::GetResOfType: the names of one type in the game's order: the lists of the
    /// encapsulated files (the ERFs, MODs and SAVs), then of the RIMs, the folders and the key file, each merged into what came before
    /// (`exo_resman::merge`: CExoStringList::AddSorted, without duplicates). AddSorted puts every string where a plain sort does
    /// (exo_resman's `the_sorted_insert_is_a_sort_in_any_arrival_order`), so the order does not depend on a table's slot order, which a source
    /// does not keep; the list is the one `names_of` answers, built the way the engine builds it.
    pub fn res_of_type(&self, restype: ResType) -> Vec<String> {
        let mut out: Option<Vec<Vec<u8>>> = None;
        for kind in [Kind::Encapsulated, Kind::Image, Kind::Directory, Kind::KeyFile] {
            for source in self.sources(kind) {
                let mut found: Vec<Vec<u8>> = Vec::new();
                for name in source.names_of(restype) {
                    exo_resman::add_sorted(&mut found, name.into_bytes());
                }
                if found.is_empty() {
                    continue;
                }
                out = Some(match out {
                    None => found,
                    Some(list) => exo_resman::merge(&list, Some(&found)),
                });
            }
        }
        out.unwrap_or_default().into_iter().map(|n| String::from_utf8_lossy(&n).into_owned()).collect()
    }

    /// CExoResMan::GetKeyEntry: the source a resource is loaded from. `usable` can veto
    /// sources, as the game skips tables that are flagged while being rebuilt.
    pub fn lookup(&self, resref: &str, restype: ResType, usable: impl Fn(&Source) -> bool) -> Option<&Source> {
        let name = (ResRef::new(resref), restype);
        self.search_order().find(|s| usable(s) && s.contains(&name))
    }

    /// Where the resource `lookup` picks is stored.
    pub fn locate(&self, resref: &str, restype: ResType) -> Option<Location> {
        self.lookup(resref, restype, |_| true)?.locate(resref, restype)
    }

    /// The bytes of the resource `lookup` picks.
    pub fn read(&self, resref: &str, restype: ResType) -> Result<Option<Vec<u8>>> {
        self.locate(resref, restype).map(|l| read_location(&l)).transpose()
    }

    pub fn sources(&self, kind: Kind) -> &[Source] {
        &self.lists[kind.list()]
    }

    pub fn sources_mut(&mut self, kind: Kind) -> &mut [Source] {
        &mut self.lists[kind.list()]
    }

    /// The path an alias name refers to, before any extension is added.
    pub fn resolve(&self, name: &str) -> PathBuf {
        resolve_name(&self.root, name, |alias| self.aliases.as_ref().and_then(|lookup| lookup(alias)))
    }

    fn build(&self, name: &str, kind: Kind, class: u32) -> Result<Source> {
        let path = self.file_for(name, kind);
        let virtual_files = match (name.split_once(':'), kind) {
            (Some((alias, "")), Kind::Directory) => self.virtual_folder(alias),
            _ => None,
        };

        let content = match (&path, kind) {
            (None, _) => Content::Missing,
            (Some(_), Kind::Directory) if virtual_files.is_some() => {
                let mut index = HashMap::new();
                for file in virtual_files.unwrap_or_default() {
                    if let Some((resref, restype)) = file_name(file) {
                        index.entry((resref, restype)).or_insert(file.clone());
                    }
                }
                Content::Directory { index }
            }
            (Some(path), Kind::KeyFile) => index_key_file_cached(&self.root, path)?,
            (Some(path), Kind::Directory) => {
                let include_subdirs = (name.len() >= 8 && name[..8].eq_ignore_ascii_case("OVERRIDE"))
                    || path.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("override"));
                Content::Directory { index: index_directory(path, include_subdirs)? }
            }
            (Some(path), Kind::Encapsulated | Kind::Image) => index_archive_cached(path)?,
        };
        Ok(Source { name: name.to_string(), kind, class, path, handle: 0, content, image: None })
    }
}

fn index_archive_cached(path: &Path) -> Result<Content> {
    let key = file_cache_key(path);
    if let Some(ref k) = key
        && let Ok(guard) = packed_cache().read()
        && let Some((files, index)) = guard.get(k)
    {
        return Ok(Content::Packed { files: Arc::clone(files), index: Arc::clone(index) });
    }
    let archive = Archive::open(path)?;
    let mut index = HashMap::with_capacity(archive.entries.len());
    for e in &archive.entries {
        let span = Span { file: 0, offset: e.offset, size: e.size };
        index.entry((e.resref.clone(), e.restype)).or_insert(span);
    }
    let files = Arc::new(vec![path.to_path_buf()]);
    let index = Arc::new(index);
    if let Some(k) = key
        && let Ok(mut guard) = packed_cache().write()
    {
        guard.insert(k, (Arc::clone(&files), Arc::clone(&index)));
    }
    Ok(Content::Packed { files, index })
}

fn index_key_file_cached(root: &Path, key_path: &Path) -> Result<Content> {
    let key = file_cache_key(key_path);
    if let Some(ref k) = key
        && let Ok(guard) = packed_cache().read()
        && let Some((files, index)) = guard.get(k)
    {
        return Ok(Content::Packed { files: Arc::clone(files), index: Arc::clone(index) });
    }
    let content = index_key_file(root, key_path)?;
    if let Content::Packed { ref files, ref index } = content
        && let Some(k) = key
        && let Ok(mut guard) = packed_cache().write()
    {
        guard.insert(k, (Arc::clone(files), Arc::clone(index)));
    }
    Ok(content)
}

/// chitin.key's resources, with their BIF offsets read up front in parallel so a read is one seek.
/// When a name appears more than once, the first key entry wins, as in the game's key table.
fn index_key_file(root: &Path, key_path: &Path) -> Result<Content> {
    let key = key::parse(&fs::read(key_path)?)?;
    if key.bifs.len() > u16::MAX as usize {
        return Err(Error::Format(format!("{}: too many BIF entries ({})", key_path.display(), key.bifs.len())));
    }
    let files: Vec<PathBuf> = key
        .bifs
        .iter()
        .map(|b| tsl_formats::install::resolve_path_ci(root, &b.path))
        .collect();
    // Read all BIF variable-resource tables in parallel across CPU cores!
    let raw_tables: Result<Vec<Vec<(u32, u32, u32)>>> = std::thread::scope(|s| {
        let handles: Vec<_> = files
            .iter()
            .map(|path| s.spawn(move || bif::read_table_entries(path)))
            .collect();
        let mut out = Vec::with_capacity(handles.len());
        for h in handles {
            out.push(h.join().map_err(|_| Error::Format("BIF index thread panicked".into()))??);
        }
        Ok(out)
    });
    let raw_tables = raw_tables?;
    // Fast O(N) single-pass BIF table index: avoid re-scanning all 33k key entries per BIF or
    // building temporary String/ResRef HashMaps for each archive.
    let mut bif_tables: Vec<Vec<(u32, u32)>> = Vec::with_capacity(raw_tables.len());
    let mut bif_sparse: Vec<HashMap<u32, (u32, u32)>> = Vec::with_capacity(raw_tables.len());
    for raw in raw_tables {
        let sequential = raw.iter().enumerate().all(|(i, &(id, _, _))| id as usize == i);
        if sequential {
            bif_tables.push(raw.into_iter().map(|(_, off, sz)| (off, sz)).collect());
            bif_sparse.push(HashMap::new());
        } else {
            let mut map = HashMap::with_capacity(raw.len());
            for (id, off, sz) in raw {
                map.insert(id, (off, sz));
            }
            bif_tables.push(Vec::new());
            bif_sparse.push(map);
        }
    }
    let mut index = HashMap::with_capacity(key.entries.len());
    for e in &key.entries {
        let Ok(file_idx) = u16::try_from(e.bif) else {
            return Err(Error::Format(format!("{}: BIF index {} exceeds u16", key_path.display(), e.bif)));
        };
        let lookup = if !bif_tables[e.bif].is_empty() {
            bif_tables[e.bif].get(e.index as usize).copied()
        } else {
            bif_sparse[e.bif].get(&e.index).copied()
        };
        if let Some((offset, size)) = lookup {
            index
                .entry((e.resref.clone(), e.restype))
                .or_insert(Span { file: file_idx, offset, size });
        }
    }
    Ok(Content::Packed { files: Arc::new(files), index: Arc::new(index) })
}

/// "ALIAS:rest" -> <alias folder>/rest, the folder coming from `lookup` or else the default
/// rule (HD0 is the install folder itself, others a folder of the alias's name in it). A
/// plain path (including "C:\...") is taken relative to the install folder.
pub fn resolve_name(root: &Path, name: &str, lookup: impl Fn(&str) -> Option<PathBuf>) -> PathBuf {
    let bytes = name.as_bytes();
    let is_drive = bytes.len() > 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'\\' | b'/');
    let Some((alias, rest)) = name.split_once(':').filter(|_| !is_drive) else {
        return if is_drive { PathBuf::from(name) } else { root.join(name) };
    };
    let upper = alias.to_ascii_uppercase();
    let folder = if upper == "FULLPATH" {
        // The Steam build registers each Workshop mod's override folder this way.
        return PathBuf::from(rest);
    } else if let Some(folder) = lookup(alias) {
        root.join(folder)
    } else {
        match upper.as_str() {
            "HD0" => root.to_path_buf(),
            "NWMFILES" => root.join("nwm"),
            other => root.join(other.to_ascii_lowercase()),
        }
    };
    if rest.is_empty() {
        folder
    } else {
        #[cfg(windows)]
        let rel = rest.replace('/', "\\");
        #[cfg(not(windows))]
        let rel = rest.replace('\\', "/");
        folder.join(rel)
    }
}

/// A loose file's resource name and type; None for a name longer than a ResRef can hold or
/// an extension that is no resource type.
fn file_name(file: &Path) -> Option<Name> {
    let (Some(stem), Some(ext)) = (file.file_stem().and_then(|s| s.to_str()), file.extension().and_then(|e| e.to_str())) else {
        return None;
    };
    let restype = ResType::from_extension(ext)?;
    (stem.len() <= 16).then(|| (ResRef::new(stem), restype))
}

/// Loose files keyed by name and type. Names longer than a ResRef can hold are skipped.
/// When `include_subdirs` is true (used for `OVERRIDE:` and overlay `override/` folders),
/// immediate subdirectories are also scanned after top-level files so top-level entries retain
/// precedence, matching retail KOTOR II and `keytable.rs`.
fn index_directory(path: &Path, include_subdirs: bool) -> Result<HashMap<Name, PathBuf>> {
    let mut index = HashMap::new();
    let mut subdirs = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let ft = entry.file_type()?;
        if ft.is_file() {
            let file = entry.path();
            if let Some(name) = file_name(&file) {
                index.entry(name).or_insert(file);
            }
        } else if include_subdirs && ft.is_dir() {
            subdirs.push(entry.path());
        }
    }
    if include_subdirs {
        subdirs.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()));
        for sub in subdirs {
            let Ok(listing) = fs::read_dir(&sub) else { continue };
            for entry in listing.flatten() {
                if entry.file_type().is_ok_and(|t| t.is_file()) {
                    let file = entry.path();
                    if let Some(name) = file_name(&file) {
                        index.entry(name).or_insert(file);
                    }
                }
            }
        }
    }
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal ERF (or MOD) holding `files` of (resref, restype, bytes).
    fn erf(tag: &[u8; 4], files: &[(&str, u16, &[u8])]) -> Vec<u8> {
        let count = files.len() as u32;
        let keys_offset = 160u32;
        let resources_offset = keys_offset + 24 * count;
        let mut data_offset = resources_offset + 8 * count;
        let mut out = tag.to_vec();
        out.extend(b"V1.0");
        for v in [0, 0, count, 0, keys_offset, resources_offset] {
            out.extend(u32::to_le_bytes(v));
        }
        out.resize(160, 0);
        for (i, (name, restype, _)) in files.iter().enumerate() {
            let mut resref = name.as_bytes().to_vec();
            resref.resize(16, 0);
            out.extend(resref);
            out.extend((i as u32).to_le_bytes());
            out.extend(restype.to_le_bytes());
            out.extend([0, 0]);
        }
        for (_, _, bytes) in files {
            out.extend(data_offset.to_le_bytes());
            out.extend((bytes.len() as u32).to_le_bytes());
            data_offset += bytes.len() as u32;
        }
        for (_, _, bytes) in files {
            out.extend(*bytes);
        }
        out
    }

    fn install() -> (PathBuf, ResMan) {
        let root = std::env::temp_dir().join(format!("tsl-resman-test-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("override")).unwrap();
        fs::create_dir_all(root.join("modules")).unwrap();
        fs::write(root.join("override").join("shared.2da"), b"override").unwrap();
        fs::write(root.join("modules").join("high.erf"), erf(b"ERF ", &[("shared", 2017, b"high"), ("both", 2017, b"high")])).unwrap();
        fs::write(root.join("modules").join("low.mod"), erf(b"MOD ", &[("both", 2017, b"low"), ("onlylow", 2017, b"low")])).unwrap();
        let resman = ResMan::new(&root);
        (root, resman)
    }

    fn twoda() -> ResType {
        ResType::from_extension("2da").unwrap()
    }

    fn winner<'a>(r: &'a ResMan, name: &str) -> Option<&'a str> {
        r.lookup(name, twoda(), |_| true).map(|s| s.name.as_str())
    }

    #[test]
    fn search_order_matches_the_game() {
        let (root, mut r) = install();
        r.add("MODULES:low", Kind::Encapsulated, 2).unwrap();
        r.add("MODULES:high", Kind::Encapsulated, 1).unwrap();
        r.add("OVERRIDE:", Kind::Directory, 0).unwrap();
        assert_eq!(winner(&r, "shared"), Some("OVERRIDE:"));
        assert_eq!(winner(&r, "BOTH"), Some("MODULES:high"));
        assert_eq!(winner(&r, "onlylow"), Some("MODULES:low"));
        assert_eq!(winner(&r, "absent"), None);
        assert_eq!(r.read("both", twoda()).unwrap().as_deref(), Some(&b"high"[..]));
        // The game never searches ERFs registered with other classes.
        r.remove("MODULES:low", Kind::Encapsulated);
        r.add("MODULES:low", Kind::Encapsulated, 0).unwrap();
        assert_eq!(winner(&r, "onlylow"), None);
        fs::remove_dir_all(root).unwrap();
    }

    /// GetResOfType's merged list is every name once, sorted: the sources overlap (one name in several) and the order is the same
    /// whichever the registration order.
    #[test]
    fn res_of_type_lists_each_name_once_in_order() {
        let (root, mut r) = install();
        r.add("MODULES:low", Kind::Encapsulated, 2).unwrap();
        r.add("MODULES:high", Kind::Encapsulated, 1).unwrap();
        r.add("OVERRIDE:", Kind::Directory, 0).unwrap();
        assert_eq!(r.res_of_type(twoda()), ["both", "onlylow", "shared"]);
        assert_eq!(r.res_of_type(twoda()), r.names_of(twoda()));
        let mut other = ResMan::new(&root);
        other.add("OVERRIDE:", Kind::Directory, 0).unwrap();
        other.add("MODULES:high", Kind::Encapsulated, 1).unwrap();
        other.add("MODULES:low", Kind::Encapsulated, 2).unwrap();
        assert_eq!(other.res_of_type(twoda()), r.res_of_type(twoda()));
        assert!(r.res_of_type(ResType::from_extension("uti").unwrap()).is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn newest_first_and_rebuild_in_place() {
        let (root, mut r) = install();
        r.add("MODULES:high", Kind::Encapsulated, 1).unwrap();
        r.add("MODULES:low", Kind::Encapsulated, 1).unwrap();
        assert_eq!(winner(&r, "both"), Some("MODULES:low"));
        // Re-registering "high" rebuilds it where it is rather than moving it to the front.
        r.add("modules:HIGH", Kind::Encapsulated, 1).unwrap();
        assert_eq!(winner(&r, "both"), Some("MODULES:low"));
        assert!(r.remove("MODULES:LOW", Kind::Encapsulated));
        assert_eq!(winner(&r, "both"), Some("modules:HIGH"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn mod_is_preferred_and_missing_files_register_empty() {
        let (root, mut r) = install();
        fs::write(root.join("modules").join("low.erf"), erf(b"ERF ", &[("fromerf", 2017, b"x")])).unwrap();
        let source = r.add("MODULES:low", Kind::Encapsulated, 1).unwrap();
        assert_eq!(source.path.as_ref().and_then(|p| p.extension()).unwrap(), "mod");
        let missing = r.add("MODULES:nothing", Kind::Encapsulated, 1).unwrap();
        assert!(missing.path.is_none() && missing.is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn locate_read_and_image() {
        let (root, mut r) = install();
        r.add("MODULES:high", Kind::Encapsulated, 1).unwrap();
        r.add("OVERRIDE:", Kind::Directory, 0).unwrap();
        let packed = r.locate("both", twoda()).unwrap();
        assert_eq!(packed.path, root.join("modules").join("high.erf"));
        assert_eq!(read_location(&packed).unwrap(), b"high");
        let loose = r.locate("shared", twoda()).unwrap();
        assert_eq!((loose.size, read_location(&loose).unwrap()), (None, b"override".to_vec()));

        let source = &mut r.sources_mut(Kind::Encapsulated)[0];
        let (image, offset, size) = source.image_span("both", twoda()).unwrap().unwrap();
        assert_eq!(&image[offset..offset + size], b"high");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn overlays_come_first() {
        let (root, mut r) = install();
        let overlay = root.join("overlay");
        fs::create_dir_all(overlay.join("override")).unwrap();
        fs::create_dir_all(overlay.join("modules")).unwrap();
        fs::write(overlay.join("override").join("shared.2da"), b"overlay").unwrap();
        fs::write(overlay.join("modules").join("ported.mod"), erf(b"MOD ", &[("inside", 2017, b"ported")])).unwrap();
        add_overlay(&overlay);
        let module = overlay_module("PORTED").unwrap();
        r.add(&module, Kind::Encapsulated, 2).unwrap();
        r.add("OVERRIDE:", Kind::Directory, 0).unwrap();
        add_overlay_overrides(&mut r).unwrap();
        assert_eq!(r.read("shared", twoda()).unwrap().as_deref(), Some(&b"overlay"[..]));
        assert_eq!(r.read("inside", twoda()).unwrap().as_deref(), Some(&b"ported"[..]));
        assert!(overlay_module("absent").is_none());
        OVERLAYS.write().unwrap().retain(|d| d != &overlay);
        fs::remove_dir_all(root).unwrap();
    }

    /// A folder in memory: CURRENTGAME: holding a module's file found elsewhere, as the game's
    /// copy of it would.
    #[test]
    fn virtual_folders_stand_in_for_their_files() {
        let (root, mut r) = install();
        r.set_virtual_folder("currentgame", vec![root.join("modules").join("low.mod")]);
        assert_eq!(r.file_for("CURRENTGAME:low", Kind::Encapsulated), Some(root.join("modules").join("low.mod")));
        assert_eq!(r.file_for("CURRENTGAME:low", Kind::Image), None);
        assert_eq!(r.file_for("CURRENTGAME:high", Kind::Encapsulated), None);
        assert_eq!(r.file_for("MODULES:high", Kind::Encapsulated), Some(root.join("modules").join("high.erf")));
        assert_eq!(r.file_for("MODULES:none", Kind::Encapsulated), None);
        r.add("CURRENTGAME:", Kind::Directory, 0).unwrap();
        let mod_type = ResType::from_extension("mod").unwrap();
        assert!(r.lookup("low", mod_type, |_| true).is_some());
        assert!(r.lookup("high", ResType::from_extension("erf").unwrap(), |_| true).is_none());
        r.remove("CURRENTGAME:", Kind::Directory);
        r.add("CURRENTGAME:low", Kind::Encapsulated, 2).unwrap();
        assert_eq!(r.read("onlylow", twoda()).unwrap().as_deref(), Some(&b"low"[..]));
        r.clear_virtual_folder("CURRENTGAME");
        assert_eq!(r.file_for("CURRENTGAME:low", Kind::Encapsulated), None);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn aliases() {
        let root = Path::new(r"C:\Games\TSL");
        let default = |name: &str| resolve_name(root, name, |_| None);
        assert_eq!(default("HD0:CHITIN"), root.join("CHITIN"));
        assert_eq!(default("OVERRIDE:"), root.join("override"));
        assert_eq!(default("MODULES:001ebo_s"), root.join("modules").join("001ebo_s"));
        assert_eq!(default(r"D:\mods\override"), PathBuf::from(r"D:\mods\override"));
        assert_eq!(default(r"FULLPATH:D:\workshop\123\override"), PathBuf::from(r"D:\workshop\123\override"));

        // The game's alias table wins over the default rule (Steam Cloud moves SAVES).
        let mut r = ResMan::new(root);
        r.set_alias_resolver(Box::new(|alias| alias.eq_ignore_ascii_case("saves").then(|| Path::new("cloudsaves").join("7"))));
        assert_eq!(r.resolve("SAVES:000016 - Game15"), root.join("cloudsaves").join("7").join("000016 - Game15"));
        assert_eq!(r.resolve("OVERRIDE:"), root.join("override"));
    }

    #[test]
    fn override_subdirectories_are_indexed_with_top_level_precedence() {
        let (root, mut r) = install();
        let sub = root.join("override").join("SubMod");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("shared.2da"), b"from_subdir").unwrap();
        fs::write(sub.join("subonly.2da"), b"sub_unique").unwrap();
        r.add("OVERRIDE:", Kind::Directory, 0).unwrap();
        assert_eq!(r.read("shared", twoda()).unwrap().as_deref(), Some(&b"override"[..]));
        assert_eq!(r.read("subonly", twoda()).unwrap().as_deref(), Some(&b"sub_unique"[..]));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn read_location_rejects_oversized_span_without_oom() {
        let (root, _) = install();
        let tiny = root.join("override").join("shared.2da");
        let loc = Location { path: tiny, offset: 0, size: Some(u32::MAX) };
        assert!(read_location(&loc).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn packed_cache_reuses_arc_index_and_invalidates_on_mutation() {
        let (root, mut r1) = install();
        r1.add("MODULES:high", Kind::Encapsulated, 1).unwrap();
        assert_eq!(r1.read("both", twoda()).unwrap().as_deref(), Some(&b"high"[..]));

        let mut r2 = ResMan::new(&root);
        r2.add("MODULES:high", Kind::Encapsulated, 1).unwrap();
        // Both managers share the exact same Arc<HashMap> from PACKED_CACHE.
        let p1 = match &r1.sources(Kind::Encapsulated)[0].content {
            Content::Packed { index, .. } => Arc::as_ptr(index),
            _ => panic!("expected packed"),
        };
        let p2 = match &r2.sources(Kind::Encapsulated)[0].content {
            Content::Packed { index, .. } => Arc::as_ptr(index),
            _ => panic!("expected packed"),
        };
        assert_eq!(p1, p2, "identical immutable archive must reuse cached Arc index");

        // Mutating the archive changes its file length, auto-invalidating the cache entry.
        fs::write(
            root.join("modules").join("high.erf"),
            erf(b"ERF ", &[("both", 2017, b"mutated_longer_payload"), ("added", 2017, b"new")]),
        )
        .unwrap();
        let mut r3 = ResMan::new(&root);
        r3.add("MODULES:high", Kind::Encapsulated, 1).unwrap();
        assert_eq!(r3.read("both", twoda()).unwrap().as_deref(), Some(&b"mutated_longer_payload"[..]));
        assert_eq!(r3.read("added", twoda()).unwrap().as_deref(), Some(&b"new"[..]));
        fs::remove_dir_all(root).unwrap();
    }
}
