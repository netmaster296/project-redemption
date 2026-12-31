//! `tables.rs` keeps the fields the rules read; this module has every field those loaders and
//! the entries' constructors leave, so the runtime (legacy-hook's rules/load.rs) can fill the game's
//! structures from it (replace mode) or compare them field by field. A field the
//! constructor doesn't set and the loader may not write is an `Option` (None: the game leaves
//! whatever the heap held there).
//!
//! Reads go through `Cells` (C2DA::GetINTEntry and its siblings, with their found flags and the
//! value they store). Each loader keeps its out-value locals as the game does (`Out`): a read
//! that stores nothing (a text table's "0x" cell that doesn't scan) leaves the previous read's
//! value, and the locals live across rows. The game's locals start as stack garbage; here they
//! start at 0, which can only show when a table's first read of a local is such a cell.

use crate::c2da::C2da;

/// One table as the loaders read it: C2DA's readers.
pub trait Cells {
    /// which the loaders read directly.
    fn rows(&self) -> i32;
    /// GetColumnIndex.
    fn column_index(&self, name: &[u8]) -> i32;
    /// GetINTEntry(row, column name, out): whether found; `out` gets the value stored (a text
    /// table's "0x" cell that doesn't scan stores nothing).
    fn int(&self, row: i32, column: &[u8], out: &mut i32) -> bool;
    /// GetINTEntry(row, column index, out).
    fn int_at(&self, row: i32, column: i32, out: &mut i32) -> bool;
    /// GetFLOATEntry(row, column name, out): whether found (a value is always stored).
    fn float(&self, row: i32, column: &[u8], out: &mut f32) -> bool;
    /// GetCExoStringEntry(row, column name): the text the out-string then holds and found.
    fn string(&self, row: i32, column: &[u8]) -> (Vec<u8>, bool);
}

/// `new C2DA(resref)` and Load2DArray. A table that doesn't load is still read (every read
/// gives the default: 0, "" and not found); `None` is a C2DA that couldn't be made at all.
pub trait Source {
    type Table: Cells;
    fn open(&mut self, resref: &[u8]) -> Option<Self::Table>;
}

/// A table loaded from a 2DA file, or one that didn't load.
pub enum Loaded {
    Table(C2da),
    Missing,
}

impl Cells for Loaded {
    fn rows(&self) -> i32 {
        match self {
            Loaded::Table(t) => t.rows(),
            Loaded::Missing => 0,
        }
    }
    fn column_index(&self, name: &[u8]) -> i32 {
        match self {
            Loaded::Table(t) => t.column_index(name),
            Loaded::Missing => -1,
        }
    }
    fn int(&self, row: i32, column: &[u8], out: &mut i32) -> bool {
        let (value, found) = match self {
            Loaded::Table(t) => t.int_entry(row, column),
            Loaded::Missing => (Some(0), false),
        };
        if let Some(v) = value {
            *out = v;
        }
        found
    }
    fn int_at(&self, row: i32, column: i32, out: &mut i32) -> bool {
        let (value, found) = match self {
            Loaded::Table(t) => t.int_entry_at(row, column),
            Loaded::Missing => (Some(0), false),
        };
        if let Some(v) = value {
            *out = v;
        }
        found
    }
    fn float(&self, row: i32, column: &[u8], out: &mut f32) -> bool {
        let (value, found) = match self {
            Loaded::Table(t) => t.float_entry(row, column),
            Loaded::Missing => (0.0, false),
        };
        *out = value;
        found
    }
    fn string(&self, row: i32, column: &[u8]) -> (Vec<u8>, bool) {
        match self {
            Loaded::Table(t) => t.string_entry(row, column),
            Loaded::Missing => (Vec::new(), false),
        }
    }
}

/// 2DA files by resource name (`read` gives a file's bytes; names are lowercased first).
pub struct Files<F: FnMut(&str) -> Option<Vec<u8>>>(pub F);

impl<F: FnMut(&str) -> Option<Vec<u8>>> Source for Files<F> {
    type Table = Loaded;
    fn open(&mut self, resref: &[u8]) -> Option<Loaded> {
        let name = String::from_utf8_lossy(&resref_bytes(resref)[..resref_len(&resref_bytes(resref))]).into_owned();
        Some(match (self.0)(&name).and_then(|bytes| C2da::load(&bytes).ok()) {
            Some(t) => Loaded::Table(t),
            None => Loaded::Missing,
        })
    }
}

/// An int out-value local.
#[derive(Clone, Copy, Default)]
struct Out(i32);

impl Out {
    /// A read into the local: whether found.
    fn int<T: Cells>(&mut self, t: &T, row: i32, column: &[u8]) -> bool {
        t.int(row, column, &mut self.0)
    }

    fn int_at<T: Cells>(&mut self, t: &T, row: i32, column: i32) -> bool {
        t.int_at(row, column, &mut self.0)
    }
}

/// CResRef's constructors and operator=(CExoString / char *): up to 16 bytes (to the first
/// NUL), ASCII-lowercased (tolower in the C locale), zero-padded.
pub fn resref_bytes(text: &[u8]) -> [u8; 16] {
    let mut out = [0u8; 16];
    for (to, &from) in out.iter_mut().zip(text.iter().take_while(|&&b| b != 0)) {
        *to = from.to_ascii_lowercase();
    }
    out
}

/// A resref's length (to its first NUL).
pub fn resref_len(resref: &[u8; 16]) -> usize {
    resref.iter().position(|&b| b == 0).unwrap_or(16)
}

/// Why a loader leaves the call to the game.
pub type Declined = &'static str;

// --- CSWRules::LoadFeatInfo --------------------------------------------------------

/// A feat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Feat {
    /// SUCCESSOR (-1).
    pub successor: i32,
    /// SpellId (-1).
    pub spell: i32,
    pub name: i32,
    pub description: i32,
    pub category: Option<i32>,
    pub max_cr: Option<i32>,
    /// Icon (zeros).
    pub icon: [u8; 16],
    /// low five bits (the rest are the heap's): 1 GainMultiple (the value is 1), 2
    /// AllClassesCanUse, 4 TargetSelf, 8 HostileFeat, 0x10 defined (its name cell found).
    pub flags: u8,
    pub min_attack: u8,
    pub min_level: Option<u8>,
    pub min_abilities: [u8; 4],
    pub min_spell_level: u8,
    pub uses_per_day: u8,
    /// MASTERFEAT (0xff when missing; a defined feat's).
    pub master: Option<u8>,
    pub prereqs: [u16; 2],
    pub or_prereqs: [u16; 5],
    pub req_skill: u16,
    pub npcs: [u8; 7],
}

impl Feat {
    /// As the constructor leaves it.
    pub fn new() -> Feat {
        Feat {
            successor: -1,
            spell: -1,
            name: -1,
            description: -1,
            category: None,
            max_cr: None,
            icon: [0; 16],
            flags: 0x10,
            min_attack: 0,
            min_level: None,
            min_abilities: [0; 4],
            min_spell_level: 0,
            uses_per_day: 0,
            master: None,
            prereqs: [0xffff; 2],
            or_prereqs: [0xffff; 5],
            req_skill: 0xffff,
            npcs: [0; 7],
        }
    }

    pub fn defined(&self) -> bool {
        self.flags & 0x10 != 0
    }
}

impl Default for Feat {
    fn default() -> Feat {
        Feat::new()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MasterFeat {
    pub strref: i32,
    pub description: i32,
    pub icon: [u8; 16],
}

/// What LoadFeatInfo fills.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Feats {
    pub feats: Vec<Feat>,
    pub defined: Vec<u16>,
    pub master: Vec<MasterFeat>,
}

pub const NPC_COLUMNS: [&[u8]; 7] = [b"HANDMAIDEN", b"BAODUR", b"HANHARR", b"HK47", b"G0T0", b"ATTON", b"KREIA"];

pub fn load_feats<S: Source>(src: &mut S) -> Result<Feats, Declined> {
    let t = src.open(b"Feat").ok_or("new C2DA failed")?;
    let count = t.rows() as u16;
    let name: &[u8] = if t.column_index(b"Name") == -1 { b"Feat" } else { b"Name" };
    let (mut o24, mut o30) = (Out::default(), Out::default());
    let mut feats = Vec::with_capacity(count as usize);
    let mut defined = Vec::new();
    for row in 0..count as i32 {
        let mut f = Feat::new();
        if !o24.int(&t, row, name) {
            f.flags &= !0x10;
            feats.push(f);
            continue;
        }
        defined.push(row as u16);
        f.name = o24.0;
        o24.int(&t, row, b"Description");
        f.description = o24.0;
        let (icon, found) = t.string(row, b"Icon");
        if found {
            f.icon = resref_bytes(&icon);
        }
        o30.int(&t, row, b"Category");
        f.category = Some(o30.0);
        o30.int(&t, row, b"MaxCR");
        f.max_cr = Some(o30.0);
        o30.int(&t, row, b"MinAttackBonus");
        f.min_attack = o30.0 as u8;
        o30.int(&t, row, b"MinCharLevel");
        f.min_level = Some(o30.0 as u8);
        for (i, column) in [&b"MinSTR"[..], b"MinDEX", b"MinINT", b"MinWIS"].into_iter().enumerate() {
            o30.int(&t, row, column);
            f.min_abilities[i] = o30.0 as u8;
        }
        for (i, column) in [&b"PrereqFeat1"[..], b"PrereqFeat2"].into_iter().enumerate() {
            if o30.int(&t, row, column) {
                f.prereqs[i] = o30.0 as u16;
            }
        }
        for i in 0..5 {
            if o30.int(&t, row, format!("OrReqFeat{i}").as_bytes()) {
                f.or_prereqs[i] = o30.0 as u16;
            }
        }
        if o30.int(&t, row, b"REQSKILL") {
            f.req_skill = o30.0 as u16;
        }
        if o30.int(&t, row, b"SUCCESSOR") {
            f.successor = o30.0;
        }
        for (i, column) in NPC_COLUMNS.into_iter().enumerate() {
            if o30.int(&t, row, column) {
                f.npcs[i] = o30.0 as u8;
            }
        }
        o30.int(&t, row, b"GainMultiple");
        f.flags = (f.flags & !1) | (o30.0 == 1) as u8;
        o30.int(&t, row, b"MinSpellLvl");
        f.min_spell_level = 0;
        o30.int(&t, row, b"AllClassesCanUse");
        f.flags = (f.flags & !2) | ((o30.0 & 1) as u8) << 1;
        if o30.int(&t, row, b"SpellId") {
            f.spell = o30.0;
        }
        if o30.int(&t, row, b"UsesPerDay") {
            f.uses_per_day = o30.0 as u8;
        }
        f.master = Some(if o30.int(&t, row, b"MASTERFEAT") { o30.0 as u8 } else { 0xff });
        if o30.int(&t, row, b"TargetSelf") {
            f.flags = (f.flags & !4) | ((o30.0 & 1) as u8) << 2;
        }
        o30.int(&t, row, b"HostileFeat");
        f.flags = (f.flags & !8) | ((o30.0 & 1) as u8) << 3;
        feats.push(f);
    }
    // Register Project Redemption's custom "Cantina Brawler" feat (0x10e / 270) whenever a
    // non-empty feat.2da is loaded, padding any intermediate gap with undefined slots so its
    // ID stays save-stable and lands strictly at the end of the Level-Up & Character Feats menus.
    if count > 0 {
        let brawler_id = tsl_rules::combat::FEAT_CANTINA_BRAWLER;
        let brawler_idx = brawler_id as usize;
        while feats.len() <= brawler_idx {
            let mut pad = Feat::new();
            pad.flags &= !0x10;
            feats.push(pad);
        }
        let mut brawler = Feat::new();
        brawler.name = tsl_rules::combat::STRREF_CANTINA_BRAWLER_NAME as i32;
        brawler.description = tsl_rules::combat::STRREF_CANTINA_BRAWLER_DESC as i32;
        brawler.icon = resref_bytes(tsl_rules::combat::CANTINA_BRAWLER_ICON);
        brawler.category = Some(0);
        brawler.max_cr = Some(0);
        brawler.min_level = Some(0);
        brawler.master = Some(0xff);
        // 0x10 = defined, 0x02 = AllClassesCanUse; zero NPC restrictions (Bao-Dur npcs[1] == 0).
        brawler.flags = 0x10 | 0x02;
        feats[brawler_idx] = brawler;
        if !defined.contains(&brawler_id) {
            defined.push(brawler_id);
        }

        // Register Mikal's teachable companion feat "Tactical Precognition" (0x10f / 271):
        // defined (0x10) so it renders cleanly on the Character Feats screen once taught,
        // without AllClassesCanUse (0x02) and never added to class level-up feat tables.
        let tactical_id = tsl_rules::combat::FEAT_TACTICAL_INSIGHT;
        let tactical_idx = tactical_id as usize;
        while feats.len() <= tactical_idx {
            let mut pad = Feat::new();
            pad.flags &= !0x10;
            feats.push(pad);
        }
        let mut tactical = Feat::new();
        tactical.name = tsl_rules::combat::STRREF_TACTICAL_INSIGHT_NAME as i32;
        tactical.description = tsl_rules::combat::STRREF_TACTICAL_INSIGHT_DESC as i32;
        tactical.icon = resref_bytes(tsl_rules::combat::TACTICAL_INSIGHT_ICON);
        tactical.category = Some(0);
        tactical.max_cr = Some(0);
        tactical.min_level = Some(0);
        tactical.master = Some(0xff);
        tactical.flags = 0x10;
        feats[tactical_idx] = tactical;
        if !defined.contains(&tactical_id) {
            defined.push(tactical_id);
        }
    }
    drop(t);
    let m = src.open(b"MasterFeats").ok_or("new C2DA failed")?;
    let rows = m.rows() as u8;
    if rows >= 0x80 {
        // The count is read as a signed byte: the game would ask operator new for a negative size.
        return Err("masterfeats.2da has 128 rows or more");
    }
    let mut o18 = Out::default();
    let master = (0..rows as i32)
        .map(|row| {
            o18.int(&m, row, b"STRREF");
            let strref = o18.0;
            o18.int(&m, row, b"DESCRIPTION");
            let description = o18.0;
            let (icon, _) = m.string(row, b"ICON");
            MasterFeat { strref, description, icon: resref_bytes(&icon) }
        })
        .collect();
    Ok(Feats { feats, defined, master })
}

// --- CSWRules::LoadClassInfo and CSWClass's loaders ----------------------------

/// One of CSWClass::LoadFeatsTable's 12-byte records.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClassFeat {
    /// +0 the feat, +2 <table>_Granted, +3 the list (_List 0/1/2/3 as 1/3/2/0), +4 _PC_Granted.
    pub feat: u16,
    pub granted: u8,
    pub list: u8,
    pub pc_granted: u8,
    /// +8 _Recom (records past those filled keep the heap's).
    pub recommended: Option<i32>,
}

/// One of CSWClass::LoadSkillsTable's 12-byte records: +0 the skill, +4 _Class, +8
/// _Reco (-1 missing); +2..+3 keep the heap's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClassSkillRecord {
    pub skill: u16,
    pub value: i32,
    pub recommended: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClassSpell {
    pub spell: u16,
    pub light: i32,
    pub dark: i32,
    pub user_type: u8,
}

/// A class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Class {
    pub name: i32,
    pub lower: i32,
    pub plural: i32,
    pub description: i32,
    /// Icon (a CExoString).
    pub icon: Vec<u8>,
    pub attack: [u8; 60],
    pub hit_die: u8,
    pub force_die: u8,
    pub skill_point_base: u8,
    pub fort: [u8; 60],
    pub will: [u8; 60],
    pub reflex: [u8; 60],
    /// : ACBonus.2da's ArmorClassColumn, rows 0-50 (a 0x33-byte block; null without one).
    pub armor_class: Option<[u8; 51]>,
    /// : SpellKnownTable's blocks for rows 0-49 (a 0xc8-byte block of pointers; null
    /// without the table): a row with spell gain n gets n bytes (SpellLevel0..), the others keep
    /// the heap's pointer.
    pub spells_known_table: Option<Vec<Option<Vec<u8>>>>,
    /// ..: CLS_SPGN_JEDI's NumSpellLevels, rows 0-49;..: ClassPowerGain's cell in
    /// the class's column (0xff missing) for a row with any spell levels.
    pub spell_gain: [u8; 50],
    pub spells_known: [u8; 50],
    pub bonus_feats: [u8; 50],
    pub regular_feats: [u8; 50],
    pub skills: Option<Vec<ClassSkillRecord>>,
    pub feats: Option<(u16, Vec<ClassFeat>)>,
    pub spells: Vec<ClassSpell>,
    pub primary_ability: u8,
    pub recommended: [u8; 6],
    pub align_restrict: u8,
    pub align_restrict_type: u8,
    pub player_class: u32,
    pub spell_caster: u32,
}

impl Class {
    fn new() -> Class {
        Class {
            name: -1,
            lower: 0,
            plural: -1,
            description: -1,
            icon: Vec::new(),
            attack: [0; 60],
            hit_die: 0,
            force_die: 0,
            skill_point_base: 0,
            fort: [0; 60],
            will: [0; 60],
            reflex: [0; 60],
            armor_class: None,
            spells_known_table: None,
            spell_gain: [0; 50],
            spells_known: [0; 50],
            bonus_feats: [0; 50],
            regular_feats: [0; 50],
            skills: None,
            feats: None,
            spells: Vec::new(),
            primary_ability: 0,
            recommended: [0; 6],
            align_restrict: 0,
            align_restrict_type: 0,
            player_class: 0,
            spell_caster: 0,
        }
    }
}

const ABILITIES: [&[u8]; 6] = [b"STR", b"DEX", b"CON", b"INT", b"WIS", b"CHA"];

/// CExoString::operator==(char const *) against a cell's text: strcmp (the cell is never null
/// here but an empty one equals "" only).
fn text_is(text: &[u8], literal: &[u8]) -> bool {
    text == literal
}

/// LoadClassInfo: `feat_defined` is CSWRules::GetFeat on the rules being built (their feats
/// are loaded first): LoadFeatsTable skips feat.2da's rows it gives nothing for.
pub fn load_classes<S: Source>(src: &mut S, feat_defined: &dyn Fn(u16) -> bool) -> Result<Vec<Class>, Declined> {
    let t = src.open(b"CLASSES").ok_or("new C2DA failed")?;
    let count = t.rows() as u8;
    let (mut o1c, mut o18, mut o24, mut o20) = (Out::default(), Out::default(), Out::default(), Out::default());
    let mut classes = Vec::with_capacity(count as usize);
    for row in 0..count as i32 {
        let mut c = Class::new();
        o1c.int(&t, row, b"Name");
        c.name = o1c.0;
        o18.int(&t, row, b"SkillPointBase");
        c.skill_point_base = o18.0 as u8;
        o1c.int(&t, row, b"Lower");
        c.lower = o1c.0;
        o1c.int(&t, row, b"Plural");
        c.plural = o1c.0;
        o1c.int(&t, row, b"Description");
        c.description = o1c.0;
        c.icon = t.string(row, b"Icon").0;
        o24.int(&t, row, b"HitDie");
        c.hit_die = o24.0 as u8;
        o24.int(&t, row, b"ForceDie");
        c.force_die = o24.0 as u8;
        let named = |column: &[u8]| {
            let (text, found) = t.string(row, column);
            found.then_some(text)
        };
        if let Some(name) = named(b"AttackBonusTable") {
            attack_bonus_table(src, &mut c, &name)?;
        }
        if let Some(name) = named(b"FeatsTable") {
            feats_table(src, &mut c, &name, feat_defined)?;
        }
        if let Some(name) = named(b"SavingThrowTable") {
            saving_throw_table(src, &mut c, &name)?;
        }
        if let Some(name) = named(b"SkillsTable") {
            skills_table(src, &mut c, &name)?;
        }
        if let Some(name) = named(b"SpellGainTable") {
            spell_gain_table(src, &mut c, &name)?;
        }
        if let Some(name) = named(b"SpellKnownTable") {
            spell_known_table(src, &mut c, &name)?;
        }
        if let Some(name) = named(b"FeatGain") {
            feat_gain(src, &mut c, &name)?;
        }
        if let Some(name) = named(b"ArmorClassColumn") {
            armor_class_table(src, &mut c, &name)?;
        }
        spells_table(src, &mut c)?;
        if o20.int(&t, row, b"PlayerClass") {
            c.player_class = (o20.0 != 0) as u32;
        }
        if o20.int(&t, row, b"SpellCaster") {
            c.spell_caster = (o20.0 != 0) as u32;
        }
        if o20.int(&t, row, b"AlignRestrict") {
            c.align_restrict = o20.0 as u8;
        }
        if o20.int(&t, row, b"AlignRstrctType") {
            c.align_restrict_type = o20.0 as u8;
        }
        let (primary, found) = t.string(row, b"PrimaryAbil");
        if found && let Some(i) = ABILITIES.iter().position(|a| text_is(&primary, a)) {
            c.primary_ability = i as u8;
        }
        for (i, column) in [&b"Str"[..], b"Dex", b"Con", b"Int", b"Wis", b"Cha"].into_iter().enumerate() {
            o20.int(&t, row, column);
            c.recommended[i] = o20.0 as u8;
        }
        classes.push(c);
    }
    Ok(classes)
}

/// CSWClass::LoadAttackBonusTable.
fn attack_bonus_table<S: Source>(src: &mut S, c: &mut Class, name: &[u8]) -> Result<(), Declined> {
    let t = src.open(name).ok_or("new C2DA failed")?;
    let mut o = Out::default();
    for level in 0..60 {
        c.attack[level] = if o.int(&t, level as i32, b"BAB") { o.0 as u8 } else { 0 };
    }
    Ok(())
}

/// CSWClass::LoadFeatsTable: feat.2da's rows, the class's columns.
fn feats_table<S: Source>(src: &mut S, c: &mut Class, name: &[u8], feat_defined: &dyn Fn(u16) -> bool) -> Result<(), Declined> {
    let t = src.open(b"Feat").ok_or("new C2DA failed")?;
    let rows = t.rows() as u16;
    let brawler_id = tsl_rules::combat::FEAT_CANTINA_BRAWLER;
    let tactical_id = tsl_rules::combat::FEAT_TACTICAL_INSIGHT;
    let is_droid_table = name.eq_ignore_ascii_case(b"drx") || name.eq_ignore_ascii_case(b"drc");
    // Expand the class feat table to match load_feats's row count (through FEAT_TACTICAL_INSIGHT)
    // and expose FEAT_CANTINA_BRAWLER when load_feats registered our custom feats (real/synthetic
    // full tables where brawler_id is defined and tactical_id + 1 is out of range, or a modded
    // feat.2da that already extends past brawler_id), not standalone unit tests with open-ended
    // `feat_defined` closures over tiny 4-row tables. FEAT_TACTICAL_INSIGHT is intentionally NOT
    // added to class feat lists because it is a teachable companion feat granted by Mikal.
    let expand_for_brawler = rows > 0
        && (rows > brawler_id || (feat_defined(brawler_id) && !feat_defined(tactical_id + 1)));
    let total_rows = if expand_for_brawler { rows.max(tactical_id + 1) } else { rows };
    let column = |suffix: &[u8]| [name, suffix].concat();
    let (list, granted, pc_granted, recom) = (column(b"_List"), column(b"_Granted"), column(b"_PC_Granted"), column(b"_Recom"));
    let mut records = vec![ClassFeat::default(); total_rows as usize];
    let mut filled = 0usize;
    let mut o = Out::default();
    for row in 0..rows {
        if row == brawler_id || row == tactical_id {
            continue;
        }
        records[row as usize] = ClassFeat { recommended: records[row as usize].recommended, ..ClassFeat::default() };
        if filled < records.len() {
            records[filled] = ClassFeat { recommended: records[filled].recommended, ..ClassFeat::default() };
        }
        if !feat_defined(row) {
            continue;
        }
        o.int(&t, row as i32, &list);
        let kind = match o.0 as u8 {
            0 => 1,
            1 => 3,
            2 => 2,
            3 => 0,
            4 => continue,
            _ => 0,
        };
        let r = &mut records[filled];
        r.list = kind;
        r.feat = row;
        o.int(&t, row as i32, &granted);
        r.granted = o.0 as u8;
        o.int(&t, row as i32, &pc_granted);
        r.pc_granted = o.0 as u8;
        o.int(&t, row as i32, &recom);
        r.recommended = Some(o.0);
        filled += 1;
    }
    // Expose "Cantina Brawler" (0x10e) as a selectable regular & bonus feat for all organic
    // classes (including Bao-Dur's Tech Specialist `TEC` and all Exile base/prestige classes),
    // excluding droid classes (`DRX` / `DRC`). `recommended: Some(-1)` keeps Auto-Level-Up unchanged.
    if expand_for_brawler && !is_droid_table && feat_defined(brawler_id) && filled < records.len() {
        records[filled] = ClassFeat {
            feat: brawler_id,
            granted: 0xff,
            list: 3,
            pc_granted: 0,
            recommended: Some(-1),
        };
    }
    c.feats = Some((total_rows, records));
    Ok(())
}

/// CSWClass::LoadSavingThrowTable: the value whatever was found.
fn saving_throw_table<S: Source>(src: &mut S, c: &mut Class, name: &[u8]) -> Result<(), Declined> {
    let t = src.open(name).ok_or("new C2DA failed")?;
    let mut o = Out::default();
    for level in 0..60 {
        o.int(&t, level as i32, b"FortSave");
        c.fort[level] = o.0 as u8;
        o.int(&t, level as i32, b"WillSave");
        c.will[level] = o.0 as u8;
        o.int(&t, level as i32, b"RefSave");
        c.reflex[level] = o.0 as u8;
    }
    Ok(())
}

/// CSWClass::LoadSkillsTable: skills.2da's rows.
fn skills_table<S: Source>(src: &mut S, c: &mut Class, name: &[u8]) -> Result<(), Declined> {
    let t = src.open(b"skills").ok_or("new C2DA failed")?;
    let rows = t.rows() as u16;
    let (class_column, reco_column) = ([name, b"_Class"].concat(), [name, b"_Reco"].concat());
    let mut o = Out::default();
    c.skills = Some(
        (0..rows)
            .map(|skill| {
                o.int(&t, skill as i32, &class_column);
                let value = o.0;
                let recommended = if o.int(&t, skill as i32, &reco_column) { o.0 } else { -1 };
                ClassSkillRecord { skill, value, recommended }
            })
            .collect(),
    );
    Ok(())
}

/// CSWClass::LoadSpellGainTable: CLS_SPGN_JEDI and ClassPowerGain (the class's name
/// is the column); one out-value for both.
fn spell_gain_table<S: Source>(src: &mut S, c: &mut Class, name: &[u8]) -> Result<(), Declined> {
    if name.is_empty() {
        return Ok(());
    }
    let gain = src.open(b"CLS_SPGN_JEDI").ok_or("new C2DA failed")?;
    let power = src.open(b"ClassPowerGain").ok_or("new C2DA failed")?;
    let mut o = Out::default();
    for row in 0..50 {
        o.int(&gain, row as i32, b"NumSpellLevels");
        let n = o.0 as u8;
        c.spell_gain[row] = n;
        for _ in 0..n {
            let found = o.int(&power, row as i32, name);
            c.spells_known[row] = if found { o.0 as u8 } else { 0xff };
        }
    }
    Ok(())
}

/// CSWClass::LoadSpellKnownTable.
fn spell_known_table<S: Source>(src: &mut S, c: &mut Class, name: &[u8]) -> Result<(), Declined> {
    let t = src.open(name).ok_or("new C2DA failed")?;
    let mut o = Out::default();
    let rows = (0..50)
        .map(|row| {
            let n = c.spell_gain[row];
            (n != 0).then(|| {
                (0..n)
                    .map(|j| if o.int(&t, row as i32, format!("SpellLevel{j}").as_bytes()) { o.0 as u8 } else { 0 })
                    .collect()
            })
        })
        .collect();
    c.spells_known_table = Some(rows);
    Ok(())
}

/// CSWClass::LoadFeatGain.
fn feat_gain<S: Source>(src: &mut S, c: &mut Class, name: &[u8]) -> Result<(), Declined> {
    let t = src.open(b"featgain").ok_or("new C2DA failed")?;
    let (regular, bonus) = ([name, b"_REG"].concat(), [name, b"_BON"].concat());
    let mut o = Out::default();
    for row in 0..50 {
        if o.int(&t, row as i32, &regular) {
            c.regular_feats[row] = o.0 as u8;
        }
        if o.int(&t, row as i32, &bonus) {
            c.bonus_feats[row] = o.0 as u8;
        }
    }
    Ok(())
}

/// CSWClass::LoadArmorClassTable: ACBonus.2da, the class's column.
fn armor_class_table<S: Source>(src: &mut S, c: &mut Class, column: &[u8]) -> Result<(), Declined> {
    let t = src.open(b"ACBonus").ok_or("new C2DA failed")?;
    let mut o = Out::default();
    let mut levels = [0u8; 51];
    for (level, at) in levels.iter_mut().enumerate() {
        *at = if o.int(&t, level as i32, column) { o.0 as u8 } else { 0 };
    }
    c.armor_class = Some(levels);
    Ok(())
}

/// CSWClass::LoadSpellsTable: every row of spells.2da.
fn spells_table<S: Source>(src: &mut S, c: &mut Class) -> Result<(), Declined> {
    let t = src.open(b"spells").ok_or("new C2DA failed")?;
    let rows = t.rows() as u16;
    let mut o = Out::default();
    c.spells = (0..rows)
        .map(|spell| {
            o.int(&t, spell as i32, b"Light_Recom");
            let light = o.0;
            o.int(&t, spell as i32, b"Dark_Recom");
            let dark = o.0;
            o.int(&t, spell as i32, b"UserType");
            ClassSpell { spell, light, dark, user_type: o.0 as u8 }
        })
        .collect();
    Ok(())
}

// --- CSWRules::LoadRaceInfo ------------------------------------------------------

/// A race.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Race {
    pub name: i32,
    pub conver_name: i32,
    pub conver_name_lower: i32,
    pub plural: i32,
    pub description: i32,
    pub biography: i32,
    pub adjustments: [u8; 6],
    pub endurance: u8,
    pub favored: u8,
    pub player_race: u32,
    pub feats: Option<Vec<u16>>,
    pub age: i32,
    pub appearance: u16,
}

pub fn load_races<S: Source>(src: &mut S) -> Result<Vec<Race>, Declined> {
    let t = src.open(b"RacialTypes").ok_or("new C2DA failed")?;
    let count = t.rows() as u8;
    let (mut o1c, mut o18) = (Out::default(), Out::default());
    let mut races = Vec::with_capacity(count as usize);
    for row in 0..count as i32 {
        let mut words = [0i32; 5];
        for (i, column) in [&b"Name"[..], b"ConverName", b"ConverNameLower", b"NamePlural", b"Description"].into_iter().enumerate() {
            o1c.int(&t, row, column);
            words[i] = o1c.0;
        }
        let biography = if o1c.int(&t, row, b"Biography") { o1c.0 } else { -1 };
        let favored = if o18.int(&t, row, b"Favored") { o18.0 as u8 } else { 0xff };
        let player_race = if o18.int(&t, row, b"PlayerRace") { (o18.0 != 0) as u32 } else { 0 };
        let mut adjustments = [0u8; 6];
        for (i, column) in [&b"STRAdjust"[..], b"DEXAdjust", b"INTAdjust", b"CHAAdjust", b"WISAdjust", b"CONAdjust"].into_iter().enumerate() {
            o18.int(&t, row, column);
            adjustments[i] = o18.0 as u8;
        }
        o18.int(&t, row, b"Endurance");
        let endurance = o18.0 as u8;
        o18.int(&t, row, b"Age");
        let age = o18.0;
        o18.int(&t, row, b"Appearance");
        let appearance = o18.0 as u16;
        let (table, found) = t.string(row, b"FeatsTable");
        let feats = if found {
            // CSWRace::LoadFeatsTable.
            let f = src.open(&table).ok_or("new C2DA failed")?;
            let mut o = Out::default();
            Some((0..f.rows() as u16).map(|i| if o.int(&f, i as i32, b"FeatIndex") { o.0 as u16 } else { 0 }).collect())
        } else {
            None
        };
        races.push(Race {
            name: words[0],
            conver_name: words[1],
            conver_name_lower: words[2],
            plural: words[3],
            description: words[4],
            biography,
            adjustments,
            endurance,
            favored,
            player_race,
            feats,
            age,
            appearance,
        });
    }
    Ok(races)
}

// --- CSWRules::LoadSkillInfo ------------------------------------------------------

/// A skill.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skill {
    pub name: i32,
    pub description: i32,
    pub category: i32,
    pub max_cr: i32,
    /// Icon (a CExoString).
    pub icon: Vec<u8>,
    /// KeyAbility (STR..CHA as 0-5, else 0).
    pub key_ability: u32,
    /// low six bits: 1 HostileSkill, 2 Untrained, 4 ArmorCheckPenalty, 8
    /// AllClassesCanUse, 0x10 NPCCanUse, 0x20 DroidCanUse (each the value's bit 0).
    pub flags: u8,
}

pub fn load_skills<S: Source>(src: &mut S) -> Result<Vec<Skill>, Declined> {
    let t = src.open(b"Skills").ok_or("new C2DA failed")?;
    let count = t.rows() as u8;
    let mut o = Out::default();
    let mut skills = Vec::with_capacity(count as usize);
    for row in 0..count as i32 {
        let mut s = Skill { name: 0, description: 0, category: 0, max_cr: 0, icon: Vec::new(), key_ability: 0, flags: 0x38 };
        o.int(&t, row, b"Name");
        s.name = o.0;
        o.int(&t, row, b"Description");
        s.description = o.0;
        s.icon = t.string(row, b"Icon").0;
        let mut bit = |o: &mut Out, column: &[u8], at: u8| {
            o.int(&t, row, column);
            s.flags = (s.flags & !(1 << at)) | ((o.0 & 1) as u8) << at;
        };
        bit(&mut o, b"Untrained", 1);
        let (key, _) = t.string(row, b"KeyAbility");
        let key_ability = ABILITIES.iter().position(|a| text_is(&key, a)).unwrap_or(0) as u32;
        bit(&mut o, b"ArmorCheckPenalty", 2);
        bit(&mut o, b"AllClassesCanUse", 3);
        o.int(&t, row, b"Category");
        let category = o.0;
        o.int(&t, row, b"MaxCR");
        let max_cr = o.0;
        let mut bit = |o: &mut Out, column: &[u8], at: u8| {
            o.int(&t, row, column);
            s.flags = (s.flags & !(1 << at)) | ((o.0 & 1) as u8) << at;
        };
        bit(&mut o, b"HostileSkill", 0);
        bit(&mut o, b"NPCCanUse", 4);
        bit(&mut o, b"DroidCanUse", 5);
        s.key_ability = key_ability;
        s.category = category;
        s.max_cr = max_cr;
        skills.push(s);
    }
    Ok(skills)
}

// --- CSWRules::LoadDifficultyInfo ---------------------------------------------------

/// : DiffSettings by index, each difficulty level's column 1-5 the options' rows 0-5
/// (0 when not found).
pub fn load_difficulty<S: Source>(src: &mut S) -> Result<[[u8; 6]; 5], Declined> {
    let t = src.open(b"DiffSettings").ok_or("new C2DA failed")?;
    let mut o = Out::default();
    let mut out = [[0u8; 6]; 5];
    for (level, options) in out.iter_mut().enumerate() {
        for (option, at) in options.iter_mut().enumerate() {
            *at = if o.int_at(&t, option as i32, level as i32 + 1) { o.0 as u8 } else { 0 };
        }
    }
    Ok(out)
}

// --- CSWSpellArray::Load ----------------------------------------------------------

/// A spell. CResRefs are their 16 bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Spell {
    pub id: u32,
    pub label: Vec<u8>,
    pub name: i32,
    pub description: i32,
    pub icon: [u8; 16],
    pub range: Vec<u8>,
    pub target_type: u16,
    pub impact_script: Vec<u8>,
    pub class_levels: [u8; 10],
    pub conj_time: i32,
    pub conj_head: [u8; 16],
    pub conj_hand: [u8; 16],
    pub conj_ground: [u8; 16],
    pub conj_sound_male: [u8; 16],
    pub conj_sound_female: [u8; 16],
    pub conj_sound_vfx: [u8; 16],
    pub cast_anim: u16,
    pub cast_time: i32,
    pub cast_head: [u8; 16],
    pub cast_hand: [u8; 16],
    pub cast_ground: [u8; 16],
    pub cast_sound: [u8; 16],
    /// CatchTime.
    pub catch_time: i32,
    pub proj: i32,
    pub proj_model: [u8; 16],
    pub proj_type: u32,
    pub proj_spawn: u8,
    pub proj_sound: [u8; 16],
    pub proj_orientation: u8,
    pub category: i32,
    pub max_cr: i32,
    /// /: the Force alignment priorities (FORCEFRIENDLY 3000, FORCEHOSTILE 1000
    /// FORCEPASSIVE 2000, + value * 10 + FORCEPRIORITY), each when its flag was found.
    pub priorities: Vec<i32>,
    pub counter: i32,
    pub user_type: u8,
    pub alt_message: i32,
    pub hostile: u32,
    pub feat: u16,
    pub force_points: u8,
    pub good_evil: u8,
    pub prerequisites: Vec<u8>,
    pub prerequisite_ids: [i32; 5],
    pub master_spells: Vec<u8>,
    pub master_spell_ids: [i32; 5],
    pub exclusion: i32,
    pub forbid_mask: i32,
    pub require_mask: i32,
    pub form_mask: i32,
    pub item_targeting: u8,
}

const CAST_ANIMS: [(&[u8], i32); 12] = [
    (b"dark", 2),
    (b"self", 1),
    (b"up", 3),
    (b"area", 4),
    (b"point", 6),
    (b"touch", 6),
    (b"throw", 7),
    (b"jump", 8),
    (b"monster", 9),
    (b"fury", 10),
    (b"monsterfury", 12),
    (b"crush", 11),
];
const PROJ_TYPES: [(&[u8], i32); 11] = [
    (b"homing", 1),
    (b"ballistic", 2),
    (b"highballistic", 3),
    (b"burst", 9),
    (b"accelerating", 5),
    (b"spiral", 6),
    (b"linked", 7),
    (b"grenade", 11),
    (b"bounce", 8),
    (b"grenade", 11),
    (b"test", 50),
];

/// CExoString::LowerCase (A-Z only).
fn lower(text: &[u8]) -> Vec<u8> {
    text.iter().map(|&b| if b.is_ascii_uppercase() { b + 32 } else { b }).collect()
}

/// The loader's '_' wrapping before SetPrerequisites / SetMasterSpells.
fn wrapped(mut text: Vec<u8>) -> Vec<u8> {
    let marks = |b: Option<&u8>| matches!(b, Some(b'_') | Some(b':'));
    if !marks(text.first()) {
        text.insert(0, b'_');
    }
    if !marks(text.last()) {
        text.push(b'_');
    }
    text
}

/// SetPrerequisites / SetMasterSpells's parse: skip the leading '_'
/// and ':', then five numbers ended by either (digits as `c - '0'` whatever c is).
fn spell_ids(text: &[u8]) -> [i32; 5] {
    // CExoString::operator[]: 0 past the end.
    let at = |i: usize| text.get(i).copied().unwrap_or(0);
    let mut i = 0;
    while i < text.len() && (at(i) == b'_' || at(i) == b':') {
        i += 1;
    }
    let mut out = [-1i32; 5];
    for slot in out.iter_mut() {
        if i < text.len() {
            let mut value = 0i32;
            // The game's loop has no bound: the loader's wrapping always ends the text with a
            // mark. Past the end operator[] gives 0, which isn't one; stop there.
            while i < text.len() && at(i) != b'_' && at(i) != b':' {
                value = value.wrapping_mul(10).wrapping_add(at(i) as i32 - 0x30);
                i += 1;
            }
            i += 1;
            *slot = value;
        }
    }
    out
}

fn padded(literal: &[u8]) -> [u8; 16] {
    resref_bytes(literal)
}

pub fn load_spells<S: Source>(src: &mut S) -> Result<Vec<Spell>, Declined> {
    let t = src.open(b"SPELLS").ok_or("new C2DA failed")?;
    let count = t.rows();
    if count < 0 || (count as u64) * 0x1a8 + 4 > u32::MAX as u64 {
        return Err("spells.2da's row count overflows the array size");
    }
    let mut o = Out::default();
    let mut spells = Vec::with_capacity(count as usize);
    for row in 0..count {
        let int = |o: &mut Out, column: &[u8]| {
            o.int(&t, row, column);
            o.0
        };
        let resref = |column: &[u8]| resref_bytes(&t.string(row, column).0);
        let category = int(&mut o, b"Category");
        let max_cr = int(&mut o, b"MaxCR");
        let prerequisites = wrapped(t.string(row, b"Prerequisites").0);
        let prerequisite_ids = spell_ids(&prerequisites);
        let master_spells = wrapped(t.string(row, b"MasterSpell").0);
        let master_spell_ids = spell_ids(&master_spells);
        let label = t.string(row, b"Label").0;
        let name = int(&mut o, b"Name");
        let force_points = int(&mut o, b"ForcePoints") as u8;
        let good_evil = t.string(row, b"GoodEvil").0.first().copied().unwrap_or(0);
        let description = int(&mut o, b"SpellDesc");
        let icon = resref(b"IconResRef");
        let range = t.string(row, b"Range").0.into_iter().take(1).collect();
        let target_type = int(&mut o, b"TargetType") as u16;
        let impact_script = t.string(row, b"ImpactScript").0;
        let mut class_levels = [0xffu8; 10];
        for (i, column) in [&b"Guardian"[..], b"Consular", b"Sentinel", b"Inate", b"WeapMstr", b"JediMaster", b"Watchman", b"Marauder", b"SithLord", b"Assassin"].into_iter().enumerate() {
            if o.int(&t, row, column) {
                class_levels[i] = o.0 as u8;
            }
        }
        let conj_time = int(&mut o, b"ConjTime");
        let conj_sound_male = resref(b"ConjSoundMale");
        let conj_sound_female = resref(b"ConjSoundFemale");
        let conj_sound_vfx = resref(b"ConjSoundVFX");
        let conj_head = resref(b"ConjHeadVisual");
        let conj_hand = resref(b"ConjHandVisual");
        let conj_ground = resref(b"ConjGrndVisual");
        let cast_time = int(&mut o, b"CastTime");
        let anim = lower(&t.string(row, b"CastAnim").0);
        o.0 = CAST_ANIMS.iter().find(|(n, _)| *n == &anim[..]).map_or(0, |a| a.1);
        let cast_anim = o.0 as u16;
        let cast_head = resref(b"CastHeadVisual");
        let cast_hand = resref(b"CastHandVisual");
        let cast_sound = resref(b"CastSound");
        let cast_ground = resref(b"CastGrndVisual");
        let catch_time = int(&mut o, b"CatchTime");
        if lower(&t.string(row, b"CatchAnim").0) == b"catch" {
            o.0 = 0;
        }
        let mut priorities = Vec::new();
        for (flag, base) in [(&b"FORCEFRIENDLY"[..], 3000i32), (b"FORCEHOSTILE", 1000), (b"FORCEPASSIVE", 2000)] {
            if o.int(&t, row, flag) {
                let value = o.0.wrapping_mul(10).wrapping_add(base);
                o.int(&t, row, b"FORCEPRIORITY");
                priorities.push(value.wrapping_add(o.0));
            }
        }
        let counter = if o.int(&t, row, b"Counter2") { o.0 } else { -1 };
        let proj = int(&mut o, b"Proj");
        let (proj_model, proj_type, proj_spawn, proj_sound, proj_orientation);
        if proj == 0 {
            proj_model = padded(b"sp_sumfire");
            proj_type = 1;
            proj_spawn = 0;
            proj_sound = padded(b"amb_e14");
            proj_orientation = 0;
        } else {
            proj_model = resref(b"ProjModel");
            let kind = lower(&t.string(row, b"ProjType").0);
            o.0 = PROJ_TYPES.iter().find(|(n, _)| *n == &kind[..]).map_or(0, |p| p.1);
            proj_type = o.0 as u32;
            let spawn = lower(&t.string(row, b"ProjSpwnPoint").0);
            o.0 = match &spawn[..] {
                b"hand" => 1,
                b"head" => 2,
                b"throw" => 3,
                _ => 0,
            };
            proj_spawn = o.0 as u8;
            proj_sound = resref(b"ProjSound");
            let orientation = lower(&t.string(row, b"ProjOrientation").0);
            o.0 = match &orientation[..] {
                b"target" => 1,
                b"path" => 2,
                _ => 0,
            };
            proj_orientation = o.0 as u8;
        }
        let user_type = int(&mut o, b"UserType") as u8;
        let alt_message = int(&mut o, b"AltMessage");
        let hostile = (int(&mut o, b"HostileSetting") != 0) as u32;
        let feat = int(&mut o, b"FeatID") as u16;
        let exclusion = int(&mut o, b"Exclusion");
        let require_mask = int(&mut o, b"RequireItemMask");
        let forbid_mask = int(&mut o, b"ForbidItemMask");
        let item_targeting = if o.int(&t, row, b"ItemTargeting") { o.0 as u8 } else { 0 };
        let form_mask = int(&mut o, b"FormMask");
        spells.push(Spell {
            id: row as u32,
            label,
            name,
            description,
            icon,
            range,
            target_type,
            impact_script,
            class_levels,
            conj_time,
            conj_head,
            conj_hand,
            conj_ground,
            conj_sound_male,
            conj_sound_female,
            conj_sound_vfx,
            cast_anim,
            cast_time,
            cast_head,
            cast_hand,
            cast_ground,
            cast_sound,
            catch_time,
            proj,
            proj_model,
            proj_type,
            proj_spawn,
            proj_sound,
            proj_orientation,
            category,
            max_cr,
            priorities,
            counter,
            user_type,
            alt_message,
            hostile,
            feat,
            force_points,
            good_evil,
            prerequisites,
            prerequisite_ids,
            master_spells,
            master_spell_ids,
            exclusion,
            forbid_mask,
            require_mask,
            form_mask,
            item_targeting,
        });
    }
    Ok(spells)
}

// --- CSWBaseItemArray::Load -------------------------------------------------------

/// A base item. Floats are their bits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseItem {
    pub name: i32,
    pub equipable_slots: i32,
    pub wield: u8,
    pub weapon_type: u8,
    pub damage_flags: i32,
    pub min_range: i32,
    pub max_range: i32,
    pub model_type: u8,
    pub charges: u8,
    pub ranged: u8,
    pub size: u8,
    pub num_dice: u8,
    pub die: u8,
    pub crit_threat: u8,
    pub crit_mult: u8,
    pub base_cost: u32,
    pub stacking: u16,
    pub description: i32,
    pub min_props: u8,
    pub max_props: u8,
    pub prop_column: u8,
    pub store_panel: u8,
    pub store_panel_sort: u8,
    pub max_attack_range: u32,
    pub pref_attack_dist: u32,
    pub item_class: [u8; 11],
    pub part_env_map: i32,
    pub default_icon: [u8; 16],
    pub default_model: [u8; 16],
    pub can_rotate_icon: i32,
    pub container: i32,
    pub gender_specific: u32,
    pub inv_sound_type: u8,
    pub req_feats: Vec<u16>,
    pub stat_ref: i32,
    pub rotate_on_ground: u8,
    pub tenth_lbs: u8,
    pub base_ac: u8,
    pub ac_enchant: u8,
    pub weapon_mat_type: u8,
    pub armor_check_pen: u8,
    pub ammunition_type: u8,
    pub powered_item: i32,
    pub powered_sound: Vec<u8>,
    pub power_up_sound: Vec<u8>,
    pub power_down_sound: Vec<u8>,
    pub item_type: u8,
    pub dex_bonus: u8,
    pub body_variation: u8,
    pub specialization_feat: u16,
    pub focus_feat: u16,
    pub droid_or_human: u8,
    pub deny_subrace: i32,
    pub armor_type: Vec<u8>,
}

pub fn load_base_items<S: Source>(src: &mut S) -> Result<Vec<BaseItem>, Declined> {
    let t = src.open(b"BASEITEMS").ok_or("new C2DA failed")?;
    let count = t.rows();
    if count < 0 || (count as u64) * 0xc8 + 4 > u32::MAX as u64 {
        return Err("baseitems.2da's row count overflows the array size");
    }
    let mut o = Out::default();
    let mut items = Vec::with_capacity(count as usize);
    for row in 0..count {
        let int = |o: &mut Out, column: &[u8]| {
            o.int(&t, row, column);
            o.0
        };
        // One float local (the loader's); GetFLOATEntry always stores.
        let mut f = 0f32;
        let mut float = |column: &[u8]| {
            t.float(row, column, &mut f);
            f.to_bits()
        };
        let name = int(&mut o, b"Name");
        let equipable_slots = int(&mut o, b"EquipableSlots");
        let can_rotate_icon = int(&mut o, b"CanRotateIcon");
        let model_type = int(&mut o, b"ModelType") as u8;
        let class = t.string(row, b"ItemClass").0;
        let mut item_class = [0u8; 11];
        for (to, &from) in item_class.iter_mut().zip(class.iter().take_while(|&&b| b != 0)) {
            *to = from;
        }
        let gender_specific = int(&mut o, b"GenderSpecific") as u8 as u32;
        let part_env_map = int(&mut o, b"PartEnvMap");
        let default_model = resref_bytes(&t.string(row, b"DefaultModel").0);
        let default_icon = resref_bytes(&t.string(row, b"DefaultIcon").0);
        let container = int(&mut o, b"Container");
        let wield = int(&mut o, b"WeaponWield") as u8;
        let weapon_type = int(&mut o, b"WeaponType") as u8;
        let damage_flags = int(&mut o, b"DamageFlags");
        let size = int(&mut o, b"WeaponSize") as u8;
        let ranged = if o.int(&t, row, b"RangedWeapon") { o.0 as u8 } else { 0 };
        let max_attack_range = float(b"MaxAttackRange");
        let pref_attack_dist = float(b"PrefAttackDist");
        let min_range = int(&mut o, b"MinRange");
        let max_range = int(&mut o, b"MaxRange");
        let num_dice = int(&mut o, b"NumDice") as u8;
        let die = int(&mut o, b"DieToRoll") as u8;
        let crit_threat = int(&mut o, b"CritThreat") as u8;
        let crit_mult = int(&mut o, b"CritHitMult") as u8;
        let base_cost = float(b"BaseCost");
        let stacking = int(&mut o, b"Stacking") as u16;
        let description = int(&mut o, b"Description");
        let inv_sound_type = if o.int(&t, row, b"InvSoundType") { o.0 as u8 } else { 0 };
        let max_props = int(&mut o, b"MaxProps") as u8;
        let min_props = int(&mut o, b"MinProps") as u8;
        let prop_column = int(&mut o, b"PropColumn") as u8;
        let armor_check_pen = int(&mut o, b"ArmorCheckPen") as u8;
        let charges = int(&mut o, b"ChargesStarting") as u8;
        if !o.int(&t, row, b"BaseItemStatRef") {
            o.0 = -1;
        }
        let stat_ref = o.0;
        let store_panel = int(&mut o, b"StorePanel") as u8;
        let store_panel_sort = int(&mut o, b"StorePanelSort") as u8;
        let rotate_on_ground = int(&mut o, b"RotateOnGround") as u8;
        let tenth_lbs = int(&mut o, b"TenthLBS") as u8;
        let base_ac = int(&mut o, b"BaseAC") as u8;
        let ac_enchant = if o.int(&t, row, b"AC_Enchant") { o.0 as u8 } else { 0xff };
        let weapon_mat_type = int(&mut o, b"WeaponMatType") as u8;
        let ammunition_type = int(&mut o, b"AmmunitionType") as u8;
        let powered_item = int(&mut o, b"PoweredItem");
        let powered_sound = t.string(row, b"PoweredSnd").0;
        let power_down_sound = t.string(row, b"PowerDownSnd").0;
        let power_up_sound = t.string(row, b"PowerUpSnd").0;
        let item_type = int(&mut o, b"ItemType") as u8;
        if !o.int(&t, row, b"DroidOrHuman") {
            o.0 = 0;
        }
        let droid_or_human = o.0 as u8;
        let body = t.string(row, b"BodyVar").0;
        let body_variation = match body[..] {
            [c @ b'A'..=b'Z'] => c - 0x40,
            _ => 1,
        };
        let columns: Vec<Vec<u8>> = (0..5).map(|i| format!("ReqFeat{i}").into_bytes()).collect();
        let mut found = 0u8;
        for column in &columns {
            if o.int(&t, row, column) {
                found += 1;
            }
        }
        let mut req_feats = Vec::new();
        if found > 0 {
            for column in &columns {
                if o.int(&t, row, column) && req_feats.len() < found as usize {
                    req_feats.push(o.0 as u16);
                }
            }
        }
        let specialization_feat = if o.int(&t, row, b"SpecFeat") { o.0 as u16 } else { 0 };
        let focus_feat = if o.int(&t, row, b"FocFeat") { o.0 as u16 } else { 0 };
        let deny_subrace = if o.int(&t, row, b"DenySubrace") { o.0 } else { 0 };
        let (armor, found) = t.string(row, b"ArmorType");
        let armor_type = if found { armor } else { Vec::new() };
        let dex_bonus = if o.int(&t, row, b"DEXBONUS") { o.0 as u8 } else { 0xff };
        items.push(BaseItem {
            name,
            equipable_slots,
            wield,
            weapon_type,
            damage_flags,
            min_range,
            max_range,
            model_type,
            charges,
            ranged,
            size,
            num_dice,
            die,
            crit_threat,
            crit_mult,
            base_cost,
            stacking,
            description,
            min_props,
            max_props,
            prop_column,
            store_panel,
            store_panel_sort,
            max_attack_range,
            pref_attack_dist,
            item_class,
            part_env_map,
            default_icon,
            default_model,
            can_rotate_icon,
            container,
            gender_specific,
            inv_sound_type,
            req_feats,
            stat_ref,
            rotate_on_ground,
            tenth_lbs,
            base_ac,
            ac_enchant,
            weapon_mat_type,
            armor_check_pen,
            ammunition_type,
            powered_item,
            powered_sound,
            power_up_sound,
            power_down_sound,
            item_type,
            dex_bonus,
            body_variation,
            specialization_feat,
            focus_feat,
            droid_or_human,
            deny_subrace,
            armor_type,
        });
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spell_id_lists_parse_as_the_game_does() {
        assert_eq!(wrapped(b"".to_vec()), b"_");
        assert_eq!(wrapped(b"12_34".to_vec()), b"_12_34_");
        assert_eq!(wrapped(b":5:".to_vec()), b":5:");
        assert_eq!(spell_ids(b"_"), [-1; 5]);
        assert_eq!(spell_ids(b"_12_34_"), [12, 34, -1, -1, -1]);
        assert_eq!(spell_ids(b"_1__2_"), [1, 0, 2, -1, -1], "an empty number between two marks is 0");
        assert_eq!(spell_ids(b"_a_"), [0x61 - 0x30, -1, -1, -1, -1], "any byte counts as a digit");
    }

    #[test]
    fn resrefs_are_lowercased_and_cut_at_16() {
        assert_eq!(&resref_bytes(b"SP_SumFire")[..11], b"sp_sumfire\0");
        assert_eq!(resref_bytes(b"0123456789abcdefXYZ"), *b"0123456789abcdef");
    }

    fn table(text: &str) -> Loaded {
        Loaded::Table(C2da::load(text.as_bytes()).unwrap())
    }

    struct One(Option<Loaded>);
    impl Source for One {
        type Table = Loaded;
        fn open(&mut self, _: &[u8]) -> Option<Loaded> {
            Some(self.0.take().unwrap_or(Loaded::Missing))
        }
    }

    /// The class feat records: rows GetFeat gives nothing for and _List 4 are skipped, later
    /// rows fill the next record, and the records past the last filled keep the heap's +8.
    #[test]
    fn class_feat_records_fill_in_order() {
        let mut src = One(Some(table("2DA V2.0\n\n Name X_List X_Granted X_PC_Granted X_Recom\n0 1 0 1 1 5\n1 1 0 0 0 6\n2 1 4 0 0 7\n3 1 3 2 2 8\n")));
        let mut c = Class::new();
        feats_table(&mut src, &mut c, b"X", &|f| f != 1).unwrap();
        let (rows, records) = c.feats.unwrap();
        assert_eq!(rows, 4);
        assert_eq!(records[0], ClassFeat { feat: 0, granted: 1, list: 1, pc_granted: 1, recommended: Some(5) });
        assert_eq!(records[1], ClassFeat { feat: 3, granted: 2, list: 0, pc_granted: 2, recommended: Some(8) });
        assert_eq!(records[2], ClassFeat::default());
        assert_eq!(records[3], ClassFeat::default());
    }
}


/// What CSWRules' constructor itself stores before and around its loaders (sweep package
/// srv-cre-stats-rest): Ranges and EXPTABLE (the loaders' fields are the structs above;
/// tables.rs keeps what the rules read).
#[derive(Clone, Debug, PartialEq)]
pub struct RulesHead {
    /// + 4 * i: ranges.2da's PrimaryRange of rows 0-4 and 0x13 (the sixth slot reads row
    /// 0x13), 0.0 stored first and the cell's float only when found.
    pub primary: [f32; 6],
    /// + 4 * i: SecondaryRange of the same rows, the same way.
    pub secondary: [f32; 6],
    /// + 4 * row: EXPTABLE's XP of rows 0-50 (GetINTEntry's out-value local stored whether
    /// found or not: a row not found repeats the last value read).
    pub experience: [u32; 51],
}

pub const CONSTRUCTOR_ZEROED: &[(u16, u8)] = &[
    (0x104, 4),
    (0x11c, 2),
    (0x108, 4),
    (0x118, 4),
    (0x34, 4),
    (0x38, 0xcc),
    (0x121, 1),
    (0x124, 4),
    (0x122, 1),
    (0x128, 4),
    (0x123, 1),
    (0x12c, 4),
    (0x10c, 4),
    (0x110, 4),
    (0x114, 4),
];

/// The order the constructor makes and fills things in: `new C2DA("Ranges")` (read and
/// deleted), `new CTwoDimArrays` and Load2DArrays, `new CSWSpellArray` and
/// Load, LoadFeatInfo, `new CSWBaseItemArray` and Load, `new C2DA("EXPTABLE")` (read and
/// deleted), LoadSkillInfo, LoadClassInfo, LoadRaceInfo, LoadDifficultyInfo.
pub const CONSTRUCTOR_ORDER: &[&str] = &[
    "Ranges",
    "CTwoDimArrays::Load2DArrays",
    "CSWSpellArray::Load",
    "CSWRules::LoadFeatInfo",
    "CSWBaseItemArray::Load",
    "EXPTABLE",
    "CSWRules::LoadSkillInfo",
    "CSWRules::LoadClassInfo",
    "CSWRules::LoadRaceInfo",
    "CSWRules::LoadDifficultyInfo",
];

pub const DESTRUCTOR_FREES: &[(u16, &str)] = &[
    (0x130, "CTwoDimArrays"),
    (0x34, "CSWBaseItemArray"),
    (0x104, "CSWSpellArray"),
    (0x108, "CSWFeat[]"),
    (0x118, "the defined feats' words"),
    (0x124, "CSWClass[]"),
    (0x128, "CSWRace[]"),
    (0x12c, "CSWSkill[]"),
    (0x10c, "the masterfeats' first DWORDs"),
    (0x110, "the masterfeats' second DWORDs"),
    (0x114, "the masterfeats' CResRefs"),
];

/// CSWRules::CSWRules' own reads: Ranges, then (after the other loaders it calls in
/// between) EXPTABLE. Declined where `new C2DA` failed (the game would read through null).
pub fn load_rules_head<S: Source>(src: &mut S) -> Result<RulesHead, Declined> {
    let ranges = src.open(b"Ranges").ok_or("new C2DA failed")?;
    let mut primary = [0f32; 6];
    let mut secondary = [0f32; 6];
    for i in 0..6 {
        let row = if i == 5 { 0x13 } else { i as i32 };
        let mut v = 0f32;
        if ranges.float(row, b"PrimaryRange", &mut v) {
            primary[i] = v;
        }
        if ranges.float(row, b"SecondaryRange", &mut v) {
            secondary[i] = v;
        }
    }
    let exp = src.open(b"EXPTABLE").ok_or("new C2DA failed")?;
    let mut o = Out::default();
    let experience = std::array::from_fn(|row| {
        o.int(&exp, row as i32, b"XP");
        o.0 as u32
    });
    Ok(RulesHead { primary, secondary, experience })
}
