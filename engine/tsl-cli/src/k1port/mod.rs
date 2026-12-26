//! `tsl k1 port MODULE OUT`: a KOTOR I module rebuilt as a KOTOR II one (
//! "Porting a module").
//!
//! OUT is laid out like the install, so the result can be tried standalone (redemption
//! --resources OUT MODULE) and installed by copying its folders over the game's:
//!
//! - `modules/MODULE.mod`: the module's own resources, every KOTOR I template, script, item
//! dialog and sound it names that KOTOR II lacks or has differently, its room models in
//! KOTOR II's layout with their walkmeshes, textures and lightmaps, layout and visibility.
//! - `override/`: KOTOR II's 2DAs with KOTOR I's rows appended where a reference had no
//! counterpart (KOTOR II reads 2DAs only from override/ and the BIFs), and the load screen
//! (looked up before the module is open).
//! - `streammusic/`, `streamvoice/`, `lips/`: ambience and music loops, voice-over and lip
//! sync, which KOTOR II streams from those folders.
//! - `k1port.txt`: every decision, file by file, so each can be checked and undone.
//!
//! Nothing is written into either install.

mod scripts;
mod tables;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::error::Error;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use tsl_formats::bwm::Walkmesh;
use tsl_formats::gff::{Gff, LocString, Struct, Value};
use tsl_formats::lyt::Layout;
use tsl_formats::mdl::{Game, Model, Part};
use tsl_formats::tlk::Tlk;
use tsl_formats::twoda::TwoDA;
use tsl_formats::{Archive, Install, ResRef, ResType, erf};
use tsl_nwscript::ncs::Ncs;
use tsl_nwscript::nss::Definitions;
use tsl_resman::{Kind, ResMan};

use crate::k1::{REFERENCE_TYPES, Routines, restype};
use scripts::{Meaning, Value as ConstValue};
use tables::{Resolution, Tables};

pub(crate) type CliResult<T = ()> = Result<T, Box<dyn Error>>;

/// Where exits lead unless `--exit` says otherwise: Dantooine's Khoonda Plains, at its
/// module.ifo entry point (an exit to a module KOTOR II lacks would leave the player stuck).
const DEFAULT_EXIT: &str = "601dan";

/// `--exit keep`: exits stay as KOTOR I has them (for modules ported together).
const KEEP_EXITS: &str = "keep";

/// The manifest OUT gets; its presence marks OUT as a port's (rebuilt freely).
const MANIFEST: &str = "k1port.txt";

/// The GFF types converted field by field.
const GFF_TYPES: [&str; 16] =
    ["are", "git", "ifo", "pth", "utc", "utp", "utd", "uti", "utt", "ute", "uts", "utw", "utm", "dlg", "fac", "jrl"];

/// Fields that index a 2DA, per GFF type: (type, field path, table). A GIT instance list
/// that holds whole objects uses its template type's rules (see `field_table`).
const FIELD_TABLES: &[(&str, &str, &str)] = &[
    ("UTC", "Appearance_Type", "appearance"),
    ("UTC", "SoundSetFile", "soundset"),
    ("UTC", "PortraitId", "portraits"),
    ("UTC", "Race", "racialtypes"),
    ("UTC", "SubraceIndex", "subrace"),
    ("UTC", "Gender", "gender"),
    ("UTC", "FactionID", "repute"),
    ("UTC", "BodyBag", "bodybag"),
    ("UTC", "WalkRate", "creaturespeed"),
    ("UTC", "PerceptionRange", "ranges"),
    ("UTC", "ClassList[].Class", "classes"),
    ("UTC", "ClassList[].KnownList0[].Spell", "spells"),
    ("UTC", "FeatList[].Feat", "feat"),
    ("UTC", "SpecAbilityList[].Spell", "spells"),
    ("UTP", "Appearance", "placeables"),
    ("UTP", "PortraitId", "portraits"),
    ("UTP", "Faction", "repute"),
    ("UTP", "BodyBag", "bodybag"),
    ("UTP", "TrapType", "traps"),
    ("UTD", "GenericType", "genericdoors"),
    ("UTD", "Appearance", "doortypes"),
    ("UTD", "PortraitId", "portraits"),
    ("UTD", "Faction", "repute"),
    ("UTD", "TrapType", "traps"),
    ("UTD", "LoadScreenID", "loadscreens"),
    ("UTE", "CreatureList[].Appearance", "appearance"),
    ("UTE", "Faction", "repute"),
    ("UTE", "DifficultyIndex", "encdifficulty"),
    ("UTT", "Faction", "repute"),
    ("UTT", "PortraitId", "portraits"),
    ("UTT", "TrapType", "traps"),
    ("UTT", "LoadScreenID", "loadscreens"),
    ("UTI", "BaseItem", "baseitems"),
    ("ARE", "CameraStyle", "camerastyle"),
    ("ARE", "LoadScreenID", "loadscreens"),
    ("GIT", "AreaProperties.AmbientSndDay", "ambientsound"),
    ("GIT", "AreaProperties.AmbientSndNight", "ambientsound"),
    ("GIT", "AreaProperties.MusicDay", "ambientmusic"),
    ("GIT", "AreaProperties.MusicNight", "ambientmusic"),
    ("GIT", "AreaProperties.MusicBattle", "ambientmusic"),
];

/// Base item kinds (baseitems.2da labels) whose KOTOR I items are replaced by KOTOR II's item
/// of the same name (see `k2_equivalent_item`).
const EQUIVALENT_ITEMS: [&str; 1] = ["lightsaber_crystals"];

/// An item's name as the game shows it: its LocalizedName (inline, else the talk table's
/// text), without the {...} notes the talk tables carry (shown text drops them).
fn shown_name(uti: &Gff, tlk: &Tlk) -> String {
    let text = match uti.root.get("LocalizedName") {
        Some(Value::LocString(l)) => {
            l.strings.first().map(|(_, s)| s.clone()).or_else(|| l.strref.and_then(|r| tlk.text(r))).unwrap_or_default()
        }
        _ => String::new(),
    };
    let mut out = String::new();
    let mut depth = 0;
    for c in text.chars() {
        match c {
            '{' => depth += 1,
            '}' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.trim().to_ascii_lowercase()
}

/// GIT instance lists and the template type whose fields their entries hold.
const GIT_LISTS: [(&str, &str); 5] =
    [("Creature List", "UTC"), ("Placeable List", "UTP"), ("Door List", "UTD"), ("Encounter List", "UTE"), ("TriggerList", "UTT")];

fn field_table(kind: &str, path: &str) -> Option<&'static str> {
    let (kind, path) = match kind {
        "GIT" => match GIT_LISTS.iter().find_map(|(list, t)| path.strip_prefix(list)?.strip_prefix("[].").map(|rest| (*t, rest))) {
            Some(found) => found,
            None => (kind, path),
        },
        _ => (kind, path),
    };
    FIELD_TABLES.iter().find(|(k, p, _)| *k == kind && *p == path).map(|(_, _, t)| *t)
}

pub fn run(k1: &Install, k2: &Install, args: &[String]) -> CliResult {
    let module = args.first().ok_or(crate::USAGE)?.to_ascii_lowercase();
    let out = PathBuf::from(args.get(1).ok_or(crate::USAGE)?);
    let mut exit = Exit { module: DEFAULT_EXIT.to_string(), tag: String::new() };
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--exit" => {
                let value = args.get(i + 1).ok_or("--exit needs MODULE[:TAG]")?;
                let (module, tag) = value.split_once(':').unwrap_or((value, ""));
                exit = Exit { module: module.to_ascii_lowercase(), tag: tag.to_string() };
                i += 2;
            }
            other => return Err(format!("unknown option {other}").into()),
        }
    }
    let mut port = Port::new(k1, k2, &module, exit)?;
    port.convert()?;
    let written = port.write(&out)?;
    // The manifest goes first, so that a failed check still leaves OUT a port's (rebuilt by
    // the next run) with the failure in it.
    fs::write(out.join(MANIFEST), port.manifest(&written))?;
    let check = match check(&out, &module, &port) {
        Ok(lines) => lines,
        Err(e) => {
            port.problem(format!("check failed: {e}"));
            fs::write(out.join(MANIFEST), port.manifest(&written))?;
            return Err(e);
        }
    };
    for line in &check {
        port.note("check", line.clone());
    }
    fs::write(out.join(MANIFEST), port.manifest(&written))?;
    port.print_summary(&out, &written, &check);
    Ok(())
}

/// Where the module's exits lead in KOTOR II.
struct Exit {
    module: String,
    /// The waypoint tag (LinkedTo); empty for the module's entry point.
    tag: String,
}

/// What a port puts in OUT, by destination folder, with each file's origin.
#[derive(Default)]
struct Output {
    /// The .mod's resources and where each came from.
    module: BTreeMap<(String, ResType), (Vec<u8>, String)>,
    /// override/ files (name.ext) and their bytes.
    overrides: BTreeMap<String, Vec<u8>>,
    /// streammusic/ and streamvoice/ files: name -> KOTOR I file.
    music: BTreeMap<String, PathBuf>,
    voice: BTreeMap<String, PathBuf>,
    /// lips/MODULE_loc.mod from KOTOR I's lips/.
    lips: Option<PathBuf>,
}

struct Port<'a> {
    k1: &'a Install,
    k2: &'a Install,
    module: String,
    area: String,
    k1_res: ResMan,
    k2_res: ResMan,
    /// Resources in the module's own RIMs.
    in_module: HashSet<(String, ResType)>,
    k1_tlk: Tlk,
    k2_tlk: Tlk,
    /// KOTOR II's talk table by text: the first strref with each text (built when needed).
    k2_texts: Option<HashMap<String, u32>>,
    /// The LocString ids inline strings are written under (KOTOR II's talk-table language).
    language_ids: Vec<u32>,
    tables: Tables<'a>,
    routines: Routines,
    exit: Exit,
    exit_name: String,
    queue: VecDeque<(String, ResType, String)>,
    seen: HashSet<(String, ResType)>,
    /// Textures already visited, keyed by `(lowercase_name, k2_model)` so a KOTOR II model
    /// skipping a texture KOTOR II owns does not suppress a later KOTOR I model needing its own.
    seen_textures: HashSet<(String, bool)>,
    /// KOTOR I's streamwaves/ by lowercased file stem (built when needed).
    voice_index: Option<HashMap<String, PathBuf>>,
    /// KOTOR II's item templates of the kinds in EQUIVALENT_ITEMS, by (base item label, shown
    /// name) (built when needed).
    k2_items: Option<HashMap<(String, String), String>>,
    /// The quest tags of KOTOR II's global.jrl (read when needed).
    k2_quests: Option<HashSet<String>>,
    globals: BTreeMap<String, &'static str>,
    /// Appended rows whose resources were collected.
    collected: HashSet<(String, usize)>,
    out: Output,
    /// Manifest sections: title -> lines.
    notes: BTreeMap<&'static str, Vec<String>>,
    problems: Vec<String>,
    /// Counts for the summary: what -> n.
    counts: BTreeMap<&'static str, usize>,
}

impl<'a> Port<'a> {
    fn new(k1: &'a Install, k2: &'a Install, module: &str, exit: Exit) -> CliResult<Port<'a>> {
        let mut in_module = HashSet::new();
        for suffix in ["", "_s"] {
            let path = tsl_formats::install::resolve_path_ci(&k1.root, &format!("modules/{module}{suffix}.rim"));
            if path.is_file() {
                for e in &Archive::open(&path)?.entries {
                    in_module.insert((e.resref.as_str().to_string(), e.restype));
                }
            } else if suffix.is_empty() {
                return Err(format!("KOTOR I has no module {module} ({})", path.display()).into());
            }
        }
        // KOTOR I as it is with the module loaded; KOTOR II as it is with no module (what a
        // module can rely on finding outside itself).
        let mut k1_res = ResMan::new(&k1.root);
        k1_res.add("HD0:CHITIN", Kind::KeyFile, 0)?;
        k1_res.add("TEXTUREPACKS:swpc_tex_tpa", Kind::Encapsulated, 2)?;
        k1_res.add("TEXTUREPACKS:swpc_tex_gui", Kind::Encapsulated, 2)?;
        k1_res.add("RIMS:global", Kind::Image, 0)?;
        k1_res.add(&format!("MODULES:{module}_s"), Kind::Image, 0)?;
        k1_res.add(&format!("MODULES:{module}"), Kind::Image, 0)?;
        k1_res.add("OVERRIDE:", Kind::Directory, 0)?;
        let mut k2_res = ResMan::new(&k2.root);
        k2_res.add("HD0:CHITIN", Kind::KeyFile, 0)?;
        k2_res.add("TEXTUREPACKS:swpc_tex_tpa", Kind::Encapsulated, 2)?;
        k2_res.add("TEXTUREPACKS:swpc_tex_gui", Kind::Encapsulated, 2)?;
        k2_res.add("OVERRIDE:", Kind::Directory, 0)?;

        let ifo = k1_res.read("module", restype("ifo"))?.ok_or("the module has no module.ifo")?;
        let area = match Gff::parse(&ifo)?.root.get("Mod_Entry_Area") {
            Some(Value::ResRef(r)) => r.as_str().to_string(),
            _ => return Err("module.ifo has no Mod_Entry_Area".into()),
        };
        let k2_tlk = k2.talk_table()?;
        let language = k2_tlk.language;
        // CExoLocString::GetString looks for language * 2, plus the gender for
        // languages other than English.
        let language_ids = if language == 0 { vec![0] } else { vec![language * 2, language * 2 + 1] };
        let exit_name = if exit.module == KEEP_EXITS { String::new() } else { exit_area_name(k2, &exit.module, &k2_tlk)? };
        Ok(Port {
            k1,
            k2,
            module: module.to_string(),
            area,
            k1_res,
            k2_res,
            in_module,
            k1_tlk: k1.talk_table()?,
            k2_tlk,
            k2_texts: None,
            language_ids,
            tables: Tables::new(Some(k1), Some(k2)),
            routines: Routines::new(k1, k2)?,
            exit,
            exit_name,
            queue: VecDeque::new(),
            seen: HashSet::new(),
            seen_textures: HashSet::new(),
            voice_index: None,
            k2_items: None,
            k2_quests: None,
            globals: BTreeMap::new(),
            collected: HashSet::new(),
            out: Output::default(),
            notes: BTreeMap::new(),
            problems: Vec::new(),
            counts: BTreeMap::new(),
        })
    }

    fn note(&mut self, section: &'static str, line: impl Into<String>) {
        self.notes.entry(section).or_default().push(line.into());
    }

    fn problem(&mut self, line: impl Into<String>) {
        self.problems.push(line.into());
    }

    fn count(&mut self, what: &'static str) {
        *self.counts.entry(what).or_default() += 1;
    }

    fn enqueue(&mut self, name: &str, restype: ResType, why: impl Into<String>) {
        let name = name.to_ascii_lowercase();
        if name.is_empty() || name.len() > 16 || !self.seen.insert((name.clone(), restype)) {
            return;
        }
        self.queue.push_back((name, restype, why.into()));
    }

    fn k2_has(&self, name: &str, restype: ResType) -> bool {
        self.k2_res.locate(name, restype).is_some()
    }

    fn add(&mut self, name: &str, restype: ResType, data: Vec<u8>, origin: impl Into<String>) {
        self.out.module.insert((name.to_ascii_lowercase(), restype), (data, origin.into()));
    }

    // --- the conversion ---------------------------------------------------------------------

    fn convert(&mut self) -> CliResult {
        let mut own: Vec<(String, ResType)> = self.in_module.iter().cloned().collect();
        own.sort();
        for (name, t) in own {
            self.enqueue(&name, t, "the module's");
        }
        let area = self.area.clone();
        for ext in ["are", "git", "lyt", "vis", "pth"] {
            self.enqueue(&area, restype(ext), "the area's");
        }
        while let Some((name, t, why)) = self.queue.pop_front() {
            if let Err(e) = self.process(&name, t, &why) {
                self.problem(format!("{name}.{t}: {e}"));
            }
        }
        self.extras()?;
        self.globals_to_catalogue()?;
        Ok(())
    }

    fn process(&mut self, name: &str, t: ResType, why: &str) -> CliResult {
        let ext = t.extension().unwrap_or("?").to_string();
        let own = self.in_module.contains(&(name.to_string(), t));
        // Scripts and sounds KOTOR II has by name are KOTOR II's: its default AI (k_def_*),
        // encounter control (k_zon_*) and sound effects, made for its engine. Templates,
        // dialogs and items are KOTOR I's content and come along even where KOTOR II has the
        // name (inside the module, the module's copy wins).
        if !own && matches!(ext.as_str(), "ncs" | "wav") && self.k2_has(name, t) {
            self.note("from KOTOR II", format!("{name}.{ext} ({why})"));
            self.count("names left to KOTOR II");
            return Ok(());
        }
        if ext == "mdl" {
            return self.model(name, why);
        }
        let Some(data) = self.k1_res.read(name, t)? else {
            self.note("missing in KOTOR I too", format!("{name}.{ext} ({why})"));
            return Ok(());
        };
        let origin = if own { format!("{} ({why})", self.module) } else { format!("KOTOR I ({why})") };
        match ext.as_str() {
            e if GFF_TYPES.contains(&e) => {
                let mut gff = Gff::parse(&data)?;
                if ext == "uti"
                    && let Some((theirs, bytes)) = self.k2_equivalent_item(&gff)?
                {
                    self.note("items", format!("{name}.uti: KOTOR II's {theirs}.uti under KOTOR I's name ({why})"));
                    self.count("items replaced by KOTOR II's of the same name");
                    self.add(name, t, bytes, format!("KOTOR II's {theirs}.uti ({why})"));
                    return Ok(());
                }
                self.convert_gff(name, &mut gff)?;
                self.add(name, t, gff.write(), origin);
            }
            "ncs" => {
                let data = self.script(name, data)?;
                self.add(name, t, data, origin);
            }
            "lyt" => {
                let layout = Layout::parse(&data)?;
                for room in &layout.rooms {
                    let room = room.model.as_str().to_string();
                    self.enqueue(&room, restype("mdl"), format!("room of {name}.lyt"));
                    self.enqueue(&room, restype("wok"), format!("room of {name}.lyt"));
                }
                for hook in &layout.door_hooks {
                    self.note("layout", format!("door hook {:?} kept", hook));
                }
                self.add(name, t, data, origin);
            }
            _ => self.add(name, t, data, origin),
        }
        Ok(())
    }

    /// A GFF: its strrefs, 2DA references and exits rewritten, the resources it names queued.
    fn convert_gff(&mut self, name: &str, gff: &mut Gff) -> CliResult {
        let kind = gff.file_type.trim().to_ascii_uppercase();
        let file = format!("{name}.{}", kind.to_ascii_lowercase());
        if kind == "UTI" {
            self.item_properties(&file, &mut gff.root)?;
        }
        self.retarget_exits(&file, &mut gff.root);
        self.walk(&kind, &file, &mut gff.root, "")?;
        Ok(())
    }

    fn walk(&mut self, kind: &str, file: &str, s: &mut Struct, prefix: &str) -> CliResult {
        for field in &mut s.fields {
            let path = format!("{prefix}{}", field.label);
            match &mut field.value {
                Value::Struct(child) => self.walk(kind, file, child, &format!("{path}."))?,
                Value::List(items) => {
                    for item in items {
                        self.walk(kind, file, item, &format!("{path}[]."))?;
                    }
                }
                Value::LocString(text) => self.loc_string(file, &path, text),
                Value::ResRef(r) if !r.as_str().is_empty() => {
                    let r = r.as_str().to_string();
                    self.reference(file, &field.label, &r);
                }
                Value::String(tag) if field.label == "Quest" && kind == "DLG" && !tag.is_empty() => {
                    let tag = tag.clone();
                    self.journal(&format!("{file} {path}"), &tag)?;
                }
                value => {
                    if let Some(table) = field_table(kind, &path) {
                        self.remap(file, &path, table, value)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// A resref field's target, queued if KOTOR I has a resource of that name.
    fn reference(&mut self, file: &str, label: &str, name: &str) {
        match label {
            // The area (queued at the start) and exits (rewritten). TemplateResRef is a
            // template's own name, or in a GIT the instance's template.
            "Mod_Entry_Area" | "Area_Name" | "LinkedToModule" => {}
            "VO_ResRef" => self.voice(file, name),
            "CameraModel" => self.enqueue(name, restype("mdl"), format!("camera of {file}")),
            _ => {
                for ext in REFERENCE_TYPES {
                    let t = restype(ext);
                    if self.k1_res.locate(name, t).is_some() {
                        self.enqueue(name, t, format!("{label} in {file}"));
                    }
                }
            }
        }
    }

    // --- strings ------------------------------------------------------------------------------

    /// A LocString whose strref holds other text in KOTOR II (38,707 of KOTOR I's strings are
    /// blank there) becomes an inline string; one holding the same text keeps its strref (so
    /// its voice and other languages stay).
    fn loc_string(&mut self, file: &str, path: &str, text: &mut LocString) {
        let Some(strref) = text.strref.filter(|&r| r != u32::MAX) else { return };
        let ours = self.k1_tlk.text(strref).unwrap_or_default();
        let theirs = self.k2_tlk.text(strref).unwrap_or_default();
        if ours == theirs {
            self.count("strrefs kept (same text in KOTOR II)");
            return;
        }
        text.strref = None;
        for &id in &self.language_ids {
            if !ours.is_empty() && !text.strings.iter().any(|(i, _)| *i == id) {
                text.strings.push((id, ours.clone()));
            }
        }
        self.count("strrefs made inline strings");
        let short: String = ours.chars().take(60).collect();
        self.note("strings", format!("{file} {path}: strref {strref} -> inline {short:?}"));
    }

    /// KOTOR II's strref holding exactly `text`, if any.
    fn k2_strref_for(&mut self, text: &str) -> Option<u32> {
        if self.k2_texts.is_none() {
            let mut index = HashMap::new();
            for strref in 0..self.k2_tlk.len() as u32 {
                if let Some(t) = self.k2_tlk.text(strref).filter(|t| !t.is_empty()) {
                    index.entry(t).or_insert(strref);
                }
            }
            self.k2_texts = Some(index);
        }
        self.k2_texts.as_ref().and_then(|index| index.get(text).copied())
    }

    // --- 2DA references -----------------------------------------------------------------------

    fn remap(&mut self, file: &str, path: &str, table: &'static str, value: &mut Value) -> CliResult {
        let Some(n) = value.as_int() else { return Ok(()) };
        // -1 and the all-ones of the field's width mean "none".
        if n < 0 || n == 0xff && matches!(value, Value::Byte(_)) || n == 0xffff && matches!(value, Value::Word(_)) || n == 0xffff_ffff {
            return Ok(());
        }
        let spec = tables::spec_of(table).ok_or_else(|| format!("no spec for {table}.2da"))?;
        let resolution = self.tables.resolve(spec, n as usize, &self.k1_tlk, &self.k2_tlk)?;
        // The models of KOTOR II's rows: KOTOR II's, but checked for textures it lacks.
        if let Resolution::Same(r) | Resolution::Moved(r) = resolution
            && matches!(table, "appearance" | "placeables" | "genericdoors")
            && self.collected.insert((table.to_string(), r))
        {
            self.k2_row_models(table, r)?;
        }
        match &resolution {
            Resolution::Same(_) => self.count("2DA references unchanged"),
            Resolution::Unmatched(why) => self.problem(format!("{file} {path} = {n}: {why}; kept")),
            Resolution::Moved(r) | Resolution::Appended(r) | Resolution::Fallback(r) => {
                let r = *r;
                if !set_int(value, r as i64) {
                    self.problem(format!("{file} {path}: KOTOR II row {r} doesn't fit the field; kept {n}"));
                    return Ok(());
                }
                self.count("2DA references rewritten");
                let what = match resolution {
                    Resolution::Moved(_) => "moved",
                    Resolution::Appended(_) => "appended",
                    _ => "fallback",
                };
                let key = self.k1_key(table, n as usize)?;
                self.note("2da references", format!("{file} {path}: {table}.2da {n} {key:?} -> {r} ({what})"));
                if let Resolution::Appended(row) = resolution
                    && self.collected.insert((table.to_string(), row))
                {
                    self.appended_row(table, row)?;
                }
            }
        }
        Ok(())
    }

    fn k1_key(&mut self, table: &str, row: usize) -> CliResult<String> {
        let spec = tables::spec_of(table);
        let t = self.tables.k1(table)?.ok_or("no table")?;
        Ok(match spec.map(|s| s.key) {
            Some(tables::Key::Column(c)) => t.get(row, c).unwrap_or_default().to_string(),
            _ => t.row_labels.get(row).cloned().unwrap_or_default(),
        })
    }

    /// The models a KOTOR II row of appearance, placeables or genericdoors.2da names, queued
    /// as KOTOR II's (see `model`).
    fn k2_row_models(&mut self, table: &str, row: usize) -> CliResult {
        let t = self.tables.k2_table(table).ok_or("no table")?;
        let columns: &[&str] = match table {
            "appearance" => &["race", "modela", "modelb", "modelc", "modeld", "modele", "modelf", "modelg", "modelh", "modeli", "modelj"],
            _ => &["modelname"],
        };
        let models: BTreeSet<String> = columns.iter().filter_map(|c| t.get(row, c)).map(|m| m.trim().to_ascii_lowercase()).collect();
        for m in models {
            self.enqueue(&m, restype("mdl"), format!("KOTOR II's {table}.2da row {row}"));
        }
        Ok(())
    }

    /// What an appended row brings along: the streams an ambience or music row names, the
    /// models of an appearance, placeable or door row, a load screen's image.
    fn appended_row(&mut self, table: &str, row: usize) -> CliResult {
        let cells: Vec<(String, String)> = {
            let t = self.tables.k2_table(table).ok_or("no table")?;
            t.columns.iter().cloned().zip(t.row(row).iter().cloned()).collect()
        };
        let cell = |name: &str| cells.iter().find(|(c, _)| c.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()).unwrap_or_default();
        match table {
            "ambientsound" | "ambientmusic" => {
                for column in ["resource", "stinger1", "stinger2", "stinger3"] {
                    let name = cell(column);
                    if name.is_empty() {
                        continue;
                    }
                    match find_file(&self.k1.root.join("streammusic"), &name, "wav") {
                        Some(path) => {
                            self.note("streams", format!("streammusic/{name}.wav from KOTOR I ({table}.2da row {row} {column})"));
                            self.out.music.insert(format!("{}.wav", name.to_ascii_lowercase()), path);
                        }
                        None => self.note("missing in KOTOR I too", format!("streammusic/{name}.wav ({table}.2da row {row} {column})")),
                    }
                }
            }
            "appearance" => {
                for (c, v) in &cells {
                    let c = c.to_ascii_lowercase();
                    if (c == "race" || c.starts_with("model")) && !v.is_empty() && v != "****" {
                        self.enqueue(v, restype("mdl"), format!("appended appearance.2da row {row}"));
                    }
                }
            }
            "placeables" | "genericdoors" => {
                let model = cell("modelname");
                self.enqueue(&model, restype("mdl"), format!("appended {table}.2da row {row}"));
            }
            "loadscreens" => {
                let image = cell("bmpresref").to_ascii_lowercase();
                self.load_screen(&image, &format!("loadscreens.2da row {row}"))?;
            }
            "portraits" => {
                for (c, v) in &cells {
                    if c.to_ascii_lowercase().starts_with("baseresref") && !v.is_empty() {
                        self.texture(v, &format!("portraits.2da row {row}"), false)?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// An item's properties: each index into itempropdef.2da, its subtype table, its cost table
    /// and its parameter table, found in KOTOR II's (KOTOR II appended to all of them).
    /// A property KOTOR II can't express is dropped and reported.
    fn item_properties(&mut self, file: &str, root: &mut Struct) -> CliResult {
        let Some(Value::List(props)) = root.get_mut("PropertiesList") else { return Ok(()) };
        let mut kept = Vec::new();
        for mut prop in std::mem::take(props) {
            match self.item_property(&mut prop) {
                Ok(()) => kept.push(prop),
                Err(why) => self.problem(format!("{file}: item property dropped: {why}")),
            }
        }
        if let Some(Value::List(props)) = root.get_mut("PropertiesList") {
            *props = kept;
        }
        Ok(())
    }

    fn item_property(&mut self, prop: &mut Struct) -> Result<(), String> {
        let int = |s: &Struct, label: &str| s.get(label).and_then(Value::as_int);
        let e = |e: Box<dyn Error>| e.to_string();
        let name = int(prop, "PropertyName").ok_or("no PropertyName")? as usize;
        let spec = tables::spec_of("itempropdef").ok_or("no spec")?;
        let row = self.tables.resolve(spec, name, &self.k1_tlk, &self.k2_tlk).map_err(e)?.row().ok_or(format!("itempropdef.2da row {name}"))?;
        set_field(prop, "PropertyName", row as i64);
        // The subtype, in the table itempropdef.2da's SubTypeResRef names.
        let subtype_table = self.tables.k1("itempropdef").map_err(e)?.and_then(|t| t.get(name, "subtyperesref")).map(str::to_ascii_lowercase);
        if let (Some(table), Some(sub)) = (subtype_table, int(prop, "Subtype")) {
            self.item_value(prop, "Subtype", &table, sub)?;
        }
        // The cost table (iprp_costtable.2da) and the value in it.
        if let Some(cost_table) = int(prop, "CostTable").filter(|&c| c != 0xff) {
            self.item_value(prop, "CostTable", "iprp_costtable", cost_table)?;
            let table = self.tables.k1("iprp_costtable").map_err(e)?.and_then(|t| t.get(cost_table as usize, "name")).map(str::to_ascii_lowercase);
            if let (Some(table), Some(value)) = (table, int(prop, "CostValue")) {
                self.item_value(prop, "CostValue", &table, value)?;
            }
        }
        // The parameter table (iprp_paramtable.2da) and the value in it.
        if let Some(param) = int(prop, "Param1").filter(|&p| p != 0xff) {
            self.item_value(prop, "Param1", "iprp_paramtable", param)?;
            let table = self.tables.k1("iprp_paramtable").map_err(e)?.and_then(|t| t.get(param as usize, "tableresref")).map(str::to_ascii_lowercase);
            if let (Some(table), Some(value)) = (table, int(prop, "Param1Value")) {
                self.item_value(prop, "Param1Value", &table, value)?;
            }
        }
        self.count("item properties checked");
        Ok(())
    }

    /// One index of an item property into `table`: KOTOR II's row for KOTOR I's. A value
    /// KOTOR I's table has no row for (IPRP_BASE1 is empty in both games; a cost value
    /// beyond a table's rows) means the same in both and is kept; a row KOTOR II lacks is an
    /// error (the property is dropped).
    fn item_value(&mut self, prop: &mut Struct, label: &str, table: &str, value: i64) -> Result<(), String> {
        let e = |e: Box<dyn Error>| e.to_string();
        let rows = self.tables.k1(table).map_err(e)?.map_or(0, TwoDA::rows);
        if value < 0 || value as usize >= rows {
            return Ok(());
        }
        let new = self.tables.same_or_by_key(table, value as usize).map_err(e)?.ok_or(format!("{label} {value}: KOTOR II's {table}.2da lacks it"))?;
        set_field(prop, label, new as i64);
        Ok(())
    }

    // --- exits ----------------------------------------------------------------------------------

    /// Every transition (a struct with LinkedToModule: GIT triggers and doors, trigger and door
    /// templates) to another module leads to `--exit` instead, named after where it goes.
    fn retarget_exits(&mut self, file: &str, s: &mut Struct) {
        if let Some(Value::ResRef(target)) = s.get("LinkedToModule") {
            let target = target.as_str().to_string();
            if !target.is_empty() && target != self.module && self.exit.module == KEEP_EXITS {
                self.note("exits", format!("{file}: to {target} kept (--exit keep: for modules ported together)"));
            } else if !target.is_empty() && target != self.module {
                let tag = match s.get("Tag") {
                    Some(Value::String(t)) => t.clone(),
                    _ => String::new(),
                };
                let old_to = match s.get("LinkedTo") {
                    Some(Value::String(t)) => t.clone(),
                    _ => String::new(),
                };
                s.set("LinkedToModule", Value::ResRef(ResRef::new(&self.exit.module)));
                s.set("LinkedTo", Value::String(self.exit.tag.clone()));
                if s.get("TransitionDestin").is_some() {
                    let strings = self.language_ids.iter().map(|&id| (id, self.exit_name.clone())).collect();
                    s.set("TransitionDestin", Value::LocString(LocString { strref: None, strings }));
                }
                let to = if self.exit.tag.is_empty() { "its entry point".to_string() } else { format!("waypoint {:?}", self.exit.tag) };
                self.note(
                    "exits",
                    format!("{file} {tag:?}: {target} (waypoint {old_to:?}) -> {} ({}), {to}", self.exit.module, self.exit_name),
                );
                self.count("exits retargeted");
            }
        }
        for field in &mut s.fields {
            match &mut field.value {
                Value::Struct(child) => self.retarget_exits(file, child),
                Value::List(items) => items.iter_mut().for_each(|item| self.retarget_exits(file, item)),
                _ => {}
            }
        }
    }

    // --- scripts --------------------------------------------------------------------------------

    /// A compiled script, checked against KOTOR II: routines it numbers differently, strref
    /// constants (patched to KOTOR II's strref with the same text where there is one),
    /// resource names (queued), globals (added to globalcat.2da), party and planet numbers.
    fn script(&mut self, name: &str, mut data: Vec<u8>) -> CliResult<Vec<u8>> {
        let ncs = Ncs::decode(&data)?;
        for routine in self.routines.misfits(&ncs) {
            let theirs = self.routines.k2.functions.get(routine as usize).map_or("none", |f| f.name.as_str()).to_string();
            let ours = self.routines.k1_name(routine).to_string();
            self.problem(format!("{name}.ncs calls {routine} {ours}, which KOTOR II numbers as {theirs}"));
        }
        let defs: &Definitions = &self.routines.k1;
        let args = scripts::const_args(&ncs, defs);
        let calls: Vec<(String, Meaning)> =
            args.iter().map(|a| (defs.functions[a.routine as usize].name.clone(), scripts::meaning(&defs.functions[a.routine as usize], a.param))).collect();
        let global_types: Vec<Option<&'static str>> = args.iter().map(|a| scripts::global_type(&defs.functions[a.routine as usize])).collect();
        for (i, arg) in args.iter().enumerate() {
            let (routine, meaning) = &calls[i];
            match (meaning, &arg.value) {
                (Meaning::StrRef, ConstValue::Int(strref)) if *strref >= 0 => {
                    let strref = *strref as u32;
                    let ours = self.k1_tlk.text(strref).unwrap_or_default();
                    let theirs = self.k2_tlk.text(strref).unwrap_or_default();
                    if theirs == ours {
                        self.note("scripts", format!("{name}.ncs {routine}(.., {}): strref {strref} has the same text in KOTOR II", arg.name));
                        continue;
                    }
                    if !ours.is_empty() && unbracketed(&theirs) == unbracketed(&ours) {
                        self.note(
                            "scripts",
                            format!("{name}.ncs {routine}(.., {}): strref {strref} is {theirs:?} in KOTOR II, KOTOR I's text without its brackets; kept", arg.name),
                        );
                        self.count("script strrefs kept (same text but for brackets)");
                        continue;
                    }
                    let found = self.k2_strref_for(&ours).or_else(|| self.k2_strref_for(unbracketed(&ours)));
                    match found {
                        Some(theirs) if scripts::patch_int(&mut data, arg.operand, theirs as i32) => {
                            self.note("scripts", format!("{name}.ncs {routine}: strref {strref} -> {theirs} (KOTOR II's with the text {ours:?})"));
                            self.count("script strrefs patched");
                        }
                        _ => self.problem(format!(
                            "{name}.ncs {routine}: strref {strref} {ours:?} is not in KOTOR II's talk table (needs a talk-table entry)"
                        )),
                    }
                }
                (Meaning::Resource, ConstValue::Str(s)) => {
                    for ext in REFERENCE_TYPES {
                        let t = restype(ext);
                        if self.k1_res.locate(s, t).is_some() {
                            self.enqueue(s, t, format!("{routine} in {name}.ncs"));
                        }
                    }
                }
                (Meaning::Global, ConstValue::Str(s)) => {
                    if let Some(ty) = global_types[i] {
                        self.globals.insert(s.to_ascii_lowercase(), ty);
                    }
                }
                (Meaning::Journal, ConstValue::Str(tag)) => self.journal(&format!("{name}.ncs {routine}"), tag)?,
                // NPC_PLAYER (-1) and the "none" values are the same in both games.
                (Meaning::Npc | Meaning::Planet, ConstValue::Int(v)) if *v >= 0 => {
                    self.problem(format!("{name}.ncs {routine}({} = {v}): a party or planet number, which means another in KOTOR II", arg.name));
                }
                _ => {}
            }
        }
        // Names held in variables before the call (k_pdan_kath03 picks its treasure that way)
        // aren't arguments the walk sees: any string constant naming a KOTOR I resource
        // KOTOR II lacks comes along too.
        for ins in &ncs.instructions {
            if let tsl_nwscript::ncs::Arg::Str(bytes) = &ins.arg {
                let text = String::from_utf8_lossy(bytes).to_ascii_lowercase();
                if text.is_empty() || text.len() > 16 {
                    continue;
                }
                for ext in REFERENCE_TYPES {
                    let t = restype(ext);
                    if self.k1_res.locate(&text, t).is_some() && !self.k2_has(&text, t) {
                        self.enqueue(&text, t, format!("a string constant in {name}.ncs"));
                    }
                }
            }
        }
        self.count("scripts checked");
        Ok(data)
    }

    /// A journal quest a dialog or script updates: KOTOR II's global.jrl must have its tag (a
    /// KOTOR I quest needs its category added there, which isn't automated yet).
    fn journal(&mut self, at: &str, tag: &str) -> CliResult {
        if self.k2_quests.is_none() {
            let mut tags = HashSet::new();
            if let Some(data) = self.k2_res.read("global", restype("jrl"))?
                && let Some(Value::List(categories)) = Gff::parse(&data)?.root.get("Categories").cloned()
            {
                for c in categories {
                    if let Some(Value::String(t)) = c.get("Tag") {
                        tags.insert(t.to_ascii_lowercase());
                    }
                }
            }
            self.k2_quests = Some(tags);
        }
        if self.k2_quests.as_ref().is_some_and(|t| t.contains(&tag.to_ascii_lowercase())) {
            self.note("journal", format!("{at}: quest {tag:?} is in KOTOR II's global.jrl"));
        } else {
            self.problem(format!("{at}: journal quest {tag:?} is not in KOTOR II's global.jrl"));
        }
        Ok(())
    }

    /// The globals the scripts name: KOTOR II only has the ones its globalcat.2da lists.
    fn globals_to_catalogue(&mut self) -> CliResult {
        let globals = std::mem::take(&mut self.globals);
        for (name, ty) in globals {
            let catalogue = self.tables.k2("globalcat")?.ok_or("KOTOR II has no globalcat.2da")?;
            let present = (0..catalogue.rows()).any(|r| catalogue.get(r, "name").is_some_and(|n| n.eq_ignore_ascii_case(&name)));
            if present {
                self.note("globals", format!("{name} ({ty}): in KOTOR II's globalcat.2da"));
                continue;
            }
            let row = self.tables.append("globalcat", &[("name", name.clone()), ("type", ty.to_string())])?;
            self.note("globals", format!("{name} ({ty}): appended to globalcat.2da as row {row}"));
        }
        Ok(())
    }

    // --- models, textures, sounds -----------------------------------------------------------------

    /// A KOTOR I model in KOTOR II's layout (Model::for_game), with the textures, lightmaps and
    /// models it names. Object models KOTOR II has by name stay KOTOR II's, since the rows that
    /// name them are KOTOR II's too (only appended rows bring KOTOR I's models); their
    /// textures are checked, and one KOTOR II lacks but KOTOR I has comes along (KOTOR II's
    /// crystal placeables name KOTOR I's environment map cm_sabercrys, which it doesn't ship).
    fn model(&mut self, name: &str, why: &str) -> CliResult {
        let ours = why.starts_with("room of") || why.starts_with("appended") || why.starts_with("named by");
        if !ours && self.k2_has(name, restype("mdl")) {
            self.note("from KOTOR II", format!("{name}.mdl ({why})"));
            let mdl = self.k2_res.read(name, restype("mdl"))?.unwrap_or_default();
            let mdx = self.k2_res.read(name, restype("mdx"))?.unwrap_or_default();
            if let Ok(model) = Model::parse(&mdl, &mdx) {
                for texture in model_textures(&model).0 {
                    self.texture(&texture, &format!("KOTOR II's {name}.mdl"), true)?;
                }
            }
            return Ok(());
        }
        let Some(mdl) = self.k1_res.read(name, restype("mdl"))? else {
            self.note("missing in KOTOR I too", format!("{name}.mdl ({why})"));
            return Ok(());
        };
        let mdx = self.k1_res.read(name, restype("mdx"))?.unwrap_or_default();
        let model = Model::parse(&mdl, &mdx)?;
        let converted = model.for_game(Game::Kotor2);
        let (new_mdl, new_mdx) = converted.write()?;
        crate::verify::reads_back(&converted, &new_mdl, &new_mdx).map_err(|e| format!("{name}: {e}"))?;
        let meshes = converted.nodes.iter().filter(|n| n.mesh().is_some()).count();
        let origin = format!("KOTOR I, rewritten in KOTOR II's layout ({why}; {meshes} meshes)");
        self.add(name, restype("mdl"), new_mdl, origin.clone());
        self.add(name, restype("mdx"), new_mdx, origin);
        self.count("models converted");
        let (textures, mut models) = model_textures(&converted);
        for texture in textures {
            self.texture(&texture, &format!("{name}.mdl"), false)?;
        }
        if let Some(sup) = converted.supermodel.clone() {
            models.insert(sup);
        }
        for m in models {
            let m = m.to_ascii_lowercase();
            if !m.is_empty() && m != "null" {
                self.enqueue(&m, restype("mdl"), format!("named by {name}.mdl"));
            }
        }
        // Object walkmeshes (rooms' come from the layout).
        for ext in ["pwk", "dwk"] {
            if let Some(data) = self.k1_res.read(name, restype(ext))? {
                self.add(name, restype(ext), data, format!("KOTOR I ({name}.mdl)"));
            }
        }
        Ok(())
    }

    /// A texture a model names. For KOTOR I's models: KOTOR I's (TPC from the texture pack, or
    /// a TGA lightmap with its TXI) goes into the module, unless KOTOR II has the same bytes
    /// under the name. For KOTOR II's models (`k2_model`): KOTOR II's, unless it lacks the
    /// name and KOTOR I has it. Either way the textures its TXI names (environment and bump
    /// maps) follow the same rule.
    fn texture(&mut self, name: &str, why: &str, k2_model: bool) -> CliResult {
        let name = name.trim().to_ascii_lowercase();
        if name.is_empty() || name == "null" || !self.seen_textures.insert((name.clone(), k2_model)) {
            return Ok(());
        }
        let k2_ext = ["tpc", "dds", "tga"].into_iter().find(|ext| self.k2_has(&name, restype(ext)));
        if k2_model && let Some(ext) = k2_ext {
            for t in texture_txi(&self.k2_res, &name, ext) {
                self.texture(&t, &format!("TXI of KOTOR II's {name}"), true)?;
            }
            return Ok(());
        }
        if !k2_model && self.seen_textures.contains(&(name.clone(), true)) {
            // KOTOR II model visited this name first; if it already bundled KOTOR I's copy
            // (because KOTOR II lacked it), don't duplicate the bundling work.
            if ["tpc", "tga", "dds"].iter().any(|ext| self.out.module.contains_key(&(name.clone(), restype(ext)))) {
                return Ok(());
            }
        }
        let found = ["tpc", "tga", "dds"].iter().find_map(|ext| Some((*ext, self.k1_res.read(&name, restype(ext)).ok()??)));
        let Some((ext, data)) = found else {
            if k2_ext.is_none() {
                self.note("missing in KOTOR I too", format!("{name} texture ({why})"));
            }
            return Ok(());
        };
        if k2_model {
            self.note("textures KOTOR II lacks", format!("{name}.{ext} from KOTOR I ({why})"));
        } else if k2_ext == Some(ext) {
            if self.k2_res.read(&name, restype(ext))?.as_deref() == Some(&data[..]) {
                self.note("from KOTOR II", format!("{name}.{ext}: the same bytes in KOTOR II ({why})"));
                return Ok(());
            }
            self.problem(format!(
                "{name}.{ext}: KOTOR II has another texture under this name; the module's copy wins while it is loaded, \
                 until a texture-quality change re-registers the pack in front"
            ));
        }
        self.add(&name, restype(ext), data, format!("KOTOR I ({why})"));
        self.count("textures");
        if ext == "tga"
            && let Some(txi) = self.k1_res.read(&name, restype("txi"))?
        {
            self.add(&name, restype("txi"), txi, format!("KOTOR I ({why})"));
        }
        for t in texture_txi(&self.k1_res, &name, ext) {
            self.texture(&t, &format!("TXI of {name}"), k2_model)?;
        }
        Ok(())
    }

    /// A load screen image: in override/, since KOTOR II looks for it before the module is
    /// open (load_MODULE, CServerExoAppInternal 0x4893 region: loadscreens.2da's row named
    /// after the module, else load_MODULE, else the DEFAULT row).
    fn load_screen(&mut self, image: &str, why: &str) -> CliResult {
        for ext in ["tpc", "tga"] {
            if let Some(data) = self.k1_res.read(image, restype(ext))? {
                if self.k2_has(image, restype(ext)) {
                    self.problem(format!("{image}.{ext}: KOTOR II has a load screen of this name; not replaced"));
                    return Ok(());
                }
                self.note("override", format!("{image}.{ext} from KOTOR I ({why})"));
                self.out.overrides.insert(format!("{image}.{ext}"), data);
                return Ok(());
            }
        }
        self.note("missing in KOTOR I too", format!("{image} load screen ({why})"));
        Ok(())
    }

    /// A dialog line's voice-over: KOTOR I's streamwaves/ file of that name (searched in
    /// every subfolder), flat in streamvoice/. KOTOR II builds the path from the name, and
    /// names starting with letters (KOTOR I's) are looked for at StreamVoice\NAME.wav.
    fn voice(&mut self, file: &str, name: &str) {
        if self.voice_index.is_none() {
            let mut index = HashMap::new();
            index_files(&tsl_formats::install::resolve_path_ci(&self.k1.root, "streamwaves"), &mut index);
            self.voice_index = Some(index);
        }
        let key = name.to_ascii_lowercase();
        match self.voice_index.as_ref().and_then(|i| i.get(&key)).cloned() {
            Some(path) => {
                self.note("streams", format!("streamvoice/{key}.wav from KOTOR I ({file})"));
                self.out.voice.insert(format!("{key}.wav"), path);
            }
            None => self.note("missing in KOTOR I too", format!("voice-over {key} ({file})")),
        }
    }

    /// KOTOR II's item standing for a KOTOR I item of a kind whose rules KOTOR II changed: the
    /// template with the same base item and the same shown name. A KOTOR I lightsaber crystal
    /// has no properties (KOTOR I gave crystals their colour through upcrystals.2da and their
    /// bonuses in code); KOTOR II's are upgrade items carrying their properties, and it has
    /// KOTOR I's crystals by name ("Crystal, Rubat" is u_l_crys_02, "Crystal, Blue"
    /// u_l_colo_01). The returned bytes are KOTOR II's template as it is.
    fn k2_equivalent_item(&mut self, uti: &Gff) -> CliResult<Option<(String, Vec<u8>)>> {
        let Some(base) = uti.root.get("BaseItem").and_then(Value::as_int) else { return Ok(None) };
        let label = self.tables.k1("baseitems")?.and_then(|t| t.get(base as usize, "label")).unwrap_or_default().to_ascii_lowercase();
        if !EQUIVALENT_ITEMS.contains(&label.as_str()) {
            return Ok(None);
        }
        let ours = shown_name(uti, &self.k1_tlk);
        if self.k2_items.is_none() {
            let mut index = HashMap::new();
            let baseitems = self.tables.k2("baseitems")?.ok_or("KOTOR II has no baseitems.2da")?;
            let mut names: Vec<String> = Vec::new();
            for bif in &self.k2.bifs {
                names.extend(bif.entries.iter().filter(|e| e.restype == restype("uti")).map(|e| e.resref.as_str().to_string()));
            }
            for name in names {
                let Some(theirs) = self.k2_res.read(&name, restype("uti"))?.and_then(|d| Gff::parse(&d).ok()) else { continue };
                let row = theirs.root.get("BaseItem").and_then(Value::as_int).unwrap_or(-1);
                let kind = baseitems.get(row.max(0) as usize, "label").unwrap_or_default().to_ascii_lowercase();
                if EQUIVALENT_ITEMS.contains(&kind.as_str()) {
                    index.entry((kind, shown_name(&theirs, &self.k2_tlk))).or_insert(name);
                }
            }
            self.k2_items = Some(index);
        }
        let Some(theirs) = self.k2_items.as_ref().and_then(|i| i.get(&(label, ours.clone()))).cloned() else {
            self.note("items", format!("{ours:?}: no KOTOR II item of that name; KOTOR I's comes along"));
            return Ok(None);
        };
        let bytes = self.k2_res.read(&theirs, restype("uti"))?.ok_or("lost a template")?;
        Ok(Some((theirs, bytes)))
    }

    /// The area's map image and load screen, and the module's lip sync.
    fn extras(&mut self) -> CliResult {
        let map = format!("lbl_map{}", self.area);
        self.texture(&map, "the area map", false)?;
        let screen = format!("load_{}", self.module);
        self.load_screen(&screen, "KOTOR II looks for load_MODULE")?;
        let lips = find_file(&tsl_formats::install::resolve_path_ci(&self.k1.root, "lips"), &format!("{}_loc", self.module), "mod");
        if let Some(path) = lips {
            self.note("lips", format!("lips/{}_loc.mod from KOTOR I", self.module));
            self.out.lips = Some(path);
        }
        Ok(())
    }

    // --- output ---------------------------------------------------------------------------------

    /// Writes OUT; returns the files written, relative to OUT.
    fn write(&mut self, out: &Path) -> CliResult<Vec<String>> {
        guard_out(out, self.k1, self.k2)?;
        clear_previous(out)?;
        let mut written = Vec::new();
        let mut put = |relative: String, data: &[u8]| -> CliResult {
            let path = out.join(&relative);
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir)?;
            }
            fs::write(&path, data)?;
            written.push(relative);
            Ok(())
        };
        let resources: Vec<(ResRef, ResType, Vec<u8>)> =
            self.out.module.iter().map(|((name, t), (data, _))| (ResRef::new(name), *t, data.clone())).collect();
        put(format!("modules/{}.mod", self.module), &erf::write(b"MOD ", &resources))?;
        // Each extended 2DA: KOTOR II's table as the game loads it, with the rows appended.
        for table in self.tables.appended.keys().cloned().collect::<Vec<_>>() {
            let t = self.tables.k2_table(&table).ok_or("lost a table")?;
            put(format!("override/{table}.2da"), &t.write()?)?;
        }
        for (name, data) in &self.out.overrides {
            put(format!("override/{name}"), data)?;
        }
        for (name, path) in &self.out.music {
            put(format!("streammusic/{name}"), &fs::read(path)?)?;
        }
        for (name, path) in &self.out.voice {
            put(format!("streamvoice/{name}"), &fs::read(path)?)?;
        }
        if let Some(path) = &self.out.lips {
            put(format!("lips/{}_loc.mod", self.module), &fs::read(path)?)?;
        }
        Ok(written)
    }

    fn manifest(&self, written: &[String]) -> String {
        let mut m = String::new();
        let _ = writeln!(m, "tsl k1 port {} (area {}): KOTOR I's module as a KOTOR II one. explains each step.", self.module, self.area);
        let _ = writeln!(m, "KOTOR I: {}\nKOTOR II: {}", self.k1.root.display(), self.k2.root.display());
        let _ = writeln!(m, "\n[files] written under this folder; install = copy each over the game's folder of the same name");
        for f in written {
            let _ = writeln!(m, "  {f}");
        }
        let _ = writeln!(m, "\n[module] {} resources in modules/{}.mod", self.out.module.len(), self.module);
        for ((name, t), (data, origin)) in &self.out.module {
            let _ = writeln!(m, "  {name}.{t} {} bytes: {origin}", data.len());
        }
        let _ = writeln!(m, "\n[2da] KOTOR II's tables with KOTOR I's rows appended (override/; the base is the table KOTOR II loads)");
        for (table, rows) in &self.tables.appended {
            let base = self.tables.k2_source(table);
            let first = rows.first().map_or(0, |r| r.0);
            let _ = writeln!(m, "  {table}.2da: base from KOTOR II's {base}, {} rows appended from {first}", rows.len());
            for (new, old) in rows {
                let _ = writeln!(m, "    row {new} = KOTOR I's row {old}");
            }
        }
        let _ = writeln!(m, "\n[counts]");
        for (what, n) in &self.counts {
            let _ = writeln!(m, "  {what}: {n}");
        }
        for (section, lines) in &self.notes {
            let _ = writeln!(m, "\n[{section}]");
            for line in lines {
                let _ = writeln!(m, "  {line}");
            }
        }
        let _ = writeln!(m, "\n[problems] {}", self.problems.len());
        for line in &self.problems {
            let _ = writeln!(m, "  {line}");
        }
        m
    }

    fn print_summary(&self, out: &Path, written: &[String], check: &[String]) {
        println!("ported {} (area {}) into {}", self.module, self.area, out.display());
        println!("  modules/{}.mod: {} resources", self.module, self.out.module.len());
        for f in written.iter().filter(|f| !f.starts_with("modules/")) {
            println!("  {f}");
        }
        for (what, n) in &self.counts {
            println!("  {what}: {n}");
        }
        for line in check {
            println!("  check: {line}");
        }
        println!("  problems: {}", self.problems.len());
        for line in &self.problems {
            println!("    {line}");
        }
        println!("  every decision: {}", out.join(MANIFEST).display());
    }
}

impl Tables<'_> {
    /// Appends a row to KOTOR II's `table` with these cells (the rest empty); its number.
    pub fn append(&mut self, table: &str, cells: &[(&str, String)]) -> CliResult<usize> {
        self.k2(table)?.ok_or_else(|| format!("KOTOR II has no {table}.2da"))?;
        let t = self.k2_table_mut(table).ok_or("lost a table")?;
        let row = t.rows();
        let numbered = t.row_labels.iter().enumerate().all(|(i, l)| l.trim() == i.to_string());
        let values: Vec<String> = t.columns.iter().map(|c| cells.iter().find(|(n, _)| n.eq_ignore_ascii_case(c)).map(|(_, v)| v.clone()).unwrap_or_default()).collect();
        let label = if numbered { row.to_string() } else { cells.first().map(|(_, v)| v.clone()).unwrap_or_default() };
        t.push_row(label, values);
        self.appended.entry(table.to_string()).or_default().push((row, usize::MAX));
        Ok(row)
    }
}

/// The text inside one pair of enclosing square brackets (KOTOR I bracketed narration that
/// KOTOR II's talk table holds without them), else the text; trimmed.
fn unbracketed(text: &str) -> &str {
    let t = text.trim();
    t.strip_prefix('[').and_then(|t| t.strip_suffix(']')).map(str::trim).unwrap_or(t)
}

/// The textures a model's nodes name (mesh diffuse and lightmap, emitter textures, lens
/// flares) and the models (emitter chunks, references).
fn model_textures(model: &Model) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut textures = BTreeSet::new();
    let mut models = BTreeSet::new();
    for node in model.nodes.iter().chain(model.animations.iter().flat_map(|a| &a.nodes)) {
        match &node.part {
            Part::Emitter(e) => {
                textures.insert(e.texture.clone());
                models.insert(e.chunk_name.clone());
            }
            Part::Light(l) => textures.extend(l.flare_textures.iter().cloned()),
            Part::Reference(r) => {
                models.insert(r.model.clone());
            }
            _ => {}
        }
        if let Some(mesh) = node.mesh() {
            textures.extend(mesh.textures.iter().cloned());
        }
    }
    (textures, models)
}

/// The textures a texture's TXI names (its own, or NAME.txi): environment and bump maps.
fn texture_txi(res: &ResMan, name: &str, ext: &str) -> Vec<String> {
    let Ok(Some(data)) = res.read(name, restype(ext)) else { return Vec::new() };
    let embedded = tsl_formats::texture::Texture::parse(ext, &data).ok().and_then(|t| t.txi);
    let text = match embedded {
        Some(text) => text,
        None => match res.read(name, restype("txi")) {
            Ok(Some(bytes)) => tsl_formats::text::decode(&bytes),
            _ => return Vec::new(),
        },
    };
    let txi = tsl_formats::txi::Txi::parse(&text);
    ["envmaptexture", "bumpmaptexture", "bumpyshinytexture"].iter().filter_map(|k| txi.texture(k).map(str::to_ascii_lowercase)).collect()
}

/// Sets an integer field keeping its width; false if the value doesn't fit.
fn set_int(value: &mut Value, n: i64) -> bool {
    match value {
        Value::Byte(v) => u8::try_from(n).map(|n| *v = n).is_ok(),
        Value::Char(v) => i8::try_from(n).map(|n| *v = n).is_ok(),
        Value::Word(v) => u16::try_from(n).map(|n| *v = n).is_ok(),
        Value::Short(v) => i16::try_from(n).map(|n| *v = n).is_ok(),
        Value::Dword(v) => u32::try_from(n).map(|n| *v = n).is_ok(),
        Value::Int(v) => i32::try_from(n).map(|n| *v = n).is_ok(),
        _ => false,
    }
}

fn set_field(s: &mut Struct, label: &str, n: i64) {
    if let Some(v) = s.get_mut(label) {
        set_int(v, n);
    }
}

/// `dir/name.ext`, matched without case.
fn find_file(dir: &Path, name: &str, ext: &str) -> Option<PathBuf> {
    let want = format!("{name}.{ext}").to_ascii_lowercase();
    fs::read_dir(dir).ok()?.filter_map(Result::ok).map(|e| e.path()).find(|p| {
        p.file_name().is_some_and(|n| n.to_string_lossy().to_ascii_lowercase() == want)
    })
}

/// Every .wav under `dir`, by lowercased stem (the first found wins).
fn index_files(dir: &Path, index: &mut HashMap<String, PathBuf>) {
    let Ok(listing) = fs::read_dir(dir) else { return };
    for entry in listing.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            index_files(&path, index);
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav"))
            && let Some(stem) = path.file_stem()
        {
            index.entry(stem.to_string_lossy().to_ascii_lowercase()).or_insert(path);
        }
    }
}

/// The name of the area KOTOR II's `module` enters (its ARE's Name), for transition labels.
fn exit_area_name(k2: &Install, module: &str, tlk: &Tlk) -> CliResult<String> {
    let mut res = ResMan::new(&k2.root);
    res.add("HD0:CHITIN", Kind::KeyFile, 0)?;
    let mod_name = format!("MODULES:{module}");
    if res
        .file_for(&mod_name, Kind::Encapsulated)
        .is_some_and(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mod")))
    {
        res.add(&mod_name, Kind::Encapsulated, 2)?;
    } else if res.file_for(&mod_name, Kind::Image).is_some() {
        res.add(&mod_name, Kind::Image, 0)?;
    } else {
        let folder = tsl_formats::install::resolve_path_ci(&k2.root, "modules");
        return Err(format!("--exit: KOTOR II has no module {module} in {}", folder.display()).into());
    }
    let name = || -> Option<String> {
        let ifo = Gff::parse(&res.read("module", restype("ifo")).ok()??).ok()?;
        let Some(Value::ResRef(area)) = ifo.root.get("Mod_Entry_Area") else { return None };
        let are = Gff::parse(&res.read(area.as_str(), restype("are")).ok()??).ok()?;
        match are.root.get("Name") {
            Some(Value::LocString(l)) => l.strref.and_then(|r| tlk.text(r)).or_else(|| l.strings.first().map(|(_, s)| s.clone())),
            _ => None,
        }
    };
    Ok(name().filter(|n| !n.is_empty()).unwrap_or_else(|| module.to_string()))
}

/// OUT must not be inside either install (nothing is ever written there).
/// Checked before anything is created: the nearest existing folder above OUT, resolved, with
/// the rest of OUT's path after it.
fn guard_out(out: &Path, k1: &Install, k2: &Install) -> CliResult {
    crate::guard_outside_install(out, &[&k1.root, &k2.root])?;
    fs::create_dir_all(out)?;
    Ok(())
}

/// Removes what an earlier port wrote to OUT (the files its manifest lists); refuses a
/// non-empty OUT without a manifest.
fn clear_previous(out: &Path) -> CliResult {
    let manifest = out.join(MANIFEST);
    if !manifest.is_file() {
        let empty = fs::read_dir(out)?.next().is_none();
        return if empty { Ok(()) } else { Err(format!("{} is not empty and holds no {MANIFEST}; port into a new folder", out.display()).into()) };
    }
    let text = fs::read_to_string(&manifest)?;
    let mut in_files = false;
    for line in text.lines() {
        if line.starts_with('[') {
            in_files = line.starts_with("[files]");
        } else if in_files && let Some(relative) = line.strip_prefix("  ") {
            let relative = relative.trim();
            let rel_path = Path::new(relative);
            let safe = !relative.is_empty()
                && rel_path.components().all(|c| matches!(c, std::path::Component::Normal(_)));
            if safe {
                let path = out.join(rel_path);
                if path.is_file() {
                    fs::remove_file(path)?;
                }
            }
        }
    }
    fs::remove_file(manifest)?;
    Ok(())
}

/// Reads the port back as the game would: every resource in the .mod parses (GFFs, models with
/// their MDX, walkmeshes, layout, scripts, 2DAs, textures), no strref is left whose text
/// differs between the games, and the area's walkmesh holds the entry point.
fn check(out: &Path, module: &str, port: &Port) -> CliResult<Vec<String>> {
    let mut lines = Vec::new();
    let archive = Archive::open(out.join("modules").join(format!("{module}.mod")))?;
    let read = |name: &str, ext: &str| -> Option<Vec<u8>> { archive.find(name, restype(ext)).and_then(|e| archive.read(e).ok()) };
    let (mut parsed, mut strrefs, mut stale) = (0, 0, Vec::new());
    for e in &archive.entries {
        let data = archive.read(e)?;
        let ext = e.restype.extension().unwrap_or("?");
        let name = format!("{}.{ext}", e.resref);
        match ext {
            x if GFF_TYPES.contains(&x) => {
                let gff = Gff::parse(&data).map_err(|err| format!("{name}: {err}"))?;
                // KOTOR II's own templates (items standing in for KOTOR I's) use its strrefs.
                let k2_own = port.out.module.get(&(e.resref.as_str().to_string(), e.restype)).is_some_and(|(_, o)| o.starts_with("KOTOR II's"));
                if k2_own {
                    parsed += 1;
                    continue;
                }
                let mut refs = Vec::new();
                loc_strrefs(&gff.root, &mut refs);
                for r in refs {
                    strrefs += 1;
                    if port.k1_tlk.text(r).unwrap_or_default() != port.k2_tlk.text(r).unwrap_or_default() {
                        stale.push(format!("{name} strref {r}"));
                    }
                }
            }
            "mdl" => {
                let mdx = read(e.resref.as_str(), "mdx").unwrap_or_default();
                let model = Model::parse(&data, &mdx).map_err(|err| format!("{name}: {err}"))?;
                if model.game != Game::Kotor2 {
                    return Err(format!("{name} is not in KOTOR II's layout").into());
                }
            }
            "wok" | "pwk" | "dwk" => drop(Walkmesh::parse(&data).map_err(|err| format!("{name}: {err}"))?),
            "lyt" => drop(Layout::parse(&data).map_err(|err| format!("{name}: {err}"))?),
            "vis" => drop(tsl_formats::vis::Visibility::parse(&data).map_err(|err| format!("{name}: {err}"))?),
            "ncs" => drop(Ncs::decode(&data).map_err(|err| format!("{name}: {err}"))?),
            "tpc" | "tga" => drop(tsl_formats::texture::Texture::parse(ext, &data).map_err(|err| format!("{name}: {err}"))?),
            _ => continue,
        }
        parsed += 1;
    }
    lines.push(format!(
        "{parsed} of {} resources in the .mod read back (the rest are MDX and TXI, read with their model and texture); {strrefs} strrefs left, all with the same text in both games",
        archive.entries.len()
    ));
    if !stale.is_empty() {
        return Err(format!("strrefs whose text differs in KOTOR II were left: {}", stale.join(", ")).into());
    }
    for entry in fs::read_dir(out.join("override")).into_iter().flatten().filter_map(Result::ok) {
        let path = entry.path();
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("2da")) {
            let table = TwoDA::parse(&fs::read(&path)?)?;
            lines.push(format!("override/{} reads back: {} rows", path.file_name().unwrap_or_default().to_string_lossy(), table.rows()));
        }
    }
    // The area's walkmesh from the converted layout, and the entry point on it.
    let ifo = Gff::parse(&read("module", "ifo").ok_or("no module.ifo")?)?;
    let float = |label: &str| match ifo.root.get(label) {
        Some(Value::Float(f)) => *f,
        _ => 0.0,
    };
    let layout = Layout::parse(&read(&port.area, "lyt").ok_or("no layout")?)?;
    let materials = port.k2_res.read("surfacemat", restype("2da"))?.ok_or("no surfacemat.2da")?;
    let materials = tsl_walkmesh::SurfaceMaterials::from_2da(&TwoDA::parse(&materials)?);
    let area = tsl_walkmesh::Area::new(&layout, materials, |room| read(room.as_str(), "wok").map(|d| Walkmesh::parse(&d)).transpose())?;
    let entry = [float("Mod_Entry_X"), float("Mod_Entry_Y"), float("Mod_Entry_Z")];
    let (height, found) = area.compute_height(entry, true, None)?;
    match found.room {
        Some(room) => lines.push(format!(
            "entry point ({:.3}, {:.3}, {:.3}) on room {} face {}, walkmesh height {height:.4}",
            entry[0], entry[1], entry[2], area.rooms[room].model, found.face
        )),
        None => return Err("the entry point is over no room's walkmesh".into()),
    }
    Ok(lines)
}

/// Every strref a GFF's LocStrings still use.
fn loc_strrefs(s: &Struct, out: &mut Vec<u32>) {
    for field in &s.fields {
        match &field.value {
            Value::LocString(l) => out.extend(l.strref.filter(|&r| r != u32::MAX)),
            Value::Struct(child) => loc_strrefs(child, out),
            Value::List(items) => items.iter().for_each(|item| loc_strrefs(item, out)),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_previous_rejects_absolute_and_parent_traversal_paths() {
        let base = std::env::temp_dir().join(format!("pr_k1port_clear_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let out = base.join("port_out");
        let victim_abs = base.join("victim_abs.txt");
        let victim_rel = base.join("victim_rel.txt");
        fs::create_dir_all(out.join("modules")).unwrap();
        fs::write(&victim_abs, b"keep abs").unwrap();
        fs::write(&victim_rel, b"keep rel").unwrap();
        let legit = out.join("modules").join("demo.mod");
        fs::write(&legit, b"old mod").unwrap();
        let manifest = format!(
            "[files]\n  {}\n  ../victim_rel.txt\n  modules/demo.mod\n",
            victim_abs.display()
        );
        fs::write(out.join(MANIFEST), manifest).unwrap();

        clear_previous(&out).unwrap();
        assert!(!legit.exists(), "normal relative file should be removed");
        assert!(victim_abs.is_file(), "absolute path in k1port.txt must never be deleted");
        assert!(victim_rel.is_file(), "parent traversal path in k1port.txt must never be deleted");

        let _ = fs::remove_dir_all(&base);
    }
}
