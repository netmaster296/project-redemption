//! The character the character generation builds: the client creature the
//! chargen screens edit, the client-side
//! stats functions those screens call, offset for offset, and the character file the "Play"
//! step writes (the BIC the server's LoadLocalCharacter reads back, tsl-world's
//! `git::load_player_character`).
//!
//! The screens themselves (which button calls what) are the renderer's (render/src/gui_chargen.rs)
//! everything that decides a value of the character is here:
//!
//! - the class selection's six characters (CSWGuiClassSelection's constructor : the
//! class, gender and sound set of each slot from the table at, a random portrait of
//! that gender from portraits.2da, the appearance column by class)
//! - the character file, field for field.
/// The level up's client side (CSWGuiLevelUpCharGen, CSWGuiLevelUpPanel and the step screens'
/// level-up modes).
#[path = "chargen_levelup.rs"]
pub mod levelup;

use tsl_formats::ResRef;
use tsl_formats::gff::{Field, Gff, LocString, Struct, Value};

use crate::c2da::C2da;
use crate::rules_load::{self, Class, ClassFeat, Feats, Files, Race, Skill};

/// The class selection's six characters: class
/// gender, sound set and the description's strref, in the screen's order (BTN_SEL1-6).
pub const SLOTS: [Slot; 6] = [
    Slot { class: 4, gender: 0, sound_set: 0x55, description: 0xbb9f },
    Slot { class: 5, gender: 0, sound_set: 0x55, description: 0xbba0 },
    Slot { class: 3, gender: 0, sound_set: 0x55, description: 0xbba1 },
    Slot { class: 3, gender: 1, sound_set: 0x53, description: 0xbba1 },
    Slot { class: 5, gender: 1, sound_set: 0x53, description: 0xbba0 },
    Slot { class: 4, gender: 1, sound_set: 0x53, description: 0xbb9f },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub class: u8,
    pub gender: u8,
    pub sound_set: u16,
    pub description: u32,
}

/// The class selection's label for a slot: "Male"
/// (0x286) or "Female" (0x287), a space, and the class's name (Consular 0x162, Sentinel 0x163
/// Guardian 0x161 for any other class).
pub fn slot_label_strrefs(slot: &Slot) -> (u32, u32) {
    let gender = if slot.gender == 0 { 0x286 } else { 0x287 };
    let class = match slot.class {
        4 => 0x162,
        5 => 0x163,
        _ => 0x161,
    };
    (gender, class)
}

/// Skills a feat makes class skills: skill 4 (Persuade) has none.
const SKILL_FEATS: [Option<u16>; 8] = [Some(0xb8), Some(0xb9), Some(0xbc), Some(0xb7), None, Some(0xba), Some(0xbb), Some(0xbd)];

/// CSWClass::IsJedi.
pub fn is_jedi(class: u8) -> bool {
    matches!(class, 3 | 4 | 5 | 0xb..=0x10)
}

/// CSWCCreatureStats::GetWISMod, the ability modifier: floor(score / 2) as a byte
/// minus 5.
pub fn modifier(score: u8) -> i8 {
    ((score / 2) as i32 - 5) as i8
}

/// The MSVC CRT's rand: its own state, seeded as srand seeds it.
#[derive(Clone, Debug)]
pub struct Rand(pub u32);

impl Rand {
    pub fn rand(&mut self) -> i32 {
        self.0 = self.0.wrapping_mul(214013).wrapping_add(2531011);
        ((self.0 >> 16) & 0x7fff) as i32
    }
}

// --- The rules' tables ------------------------------------------------------------------------

/// CSWRules' tables the character generation reads, as its loaders fill them (rules_load.rs),
/// and portraits.2da.
pub struct Tables {
    pub classes: Vec<Class>,
    pub races: Vec<Race>,
    pub skills: Vec<Skill>,
    pub feats: Feats,
    pub portraits: Option<C2da>,
}

impl Tables {
    /// The tables from 2DA files by resource name.
    pub fn load(mut read: impl FnMut(&str) -> Option<Vec<u8>>) -> Result<Tables, String> {
        let mut src = Files(&mut read);
        let feats = rules_load::load_feats(&mut src).map_err(|e| format!("feat.2da: {e}"))?;
        let defined = |id: u16| feats.feats.get(id as usize).is_some_and(|f| f.defined());
        let classes = rules_load::load_classes(&mut src, &defined).map_err(|e| format!("classes.2da: {e}"))?;
        let races = rules_load::load_races(&mut src).map_err(|e| format!("racialtypes.2da: {e}"))?;
        let skills = rules_load::load_skills(&mut src).map_err(|e| format!("skills.2da: {e}"))?;
        let portraits = read("portraits").and_then(|b| C2da::load(&b).ok());
        Ok(Tables { classes, races, skills, feats, portraits })
    }

    pub fn class(&self, id: u8) -> Option<&Class> {
        self.classes.get(id as usize)
    }

    pub fn race(&self, id: u16) -> Option<&Race> {
        self.races.get(id as usize)
    }

    /// : the skill count (a byte).
    pub fn skill_count(&self) -> usize {
        (self.skills.len() as u8) as usize
    }

    /// : feat.2da's rows (a WORD).
    pub fn feat_count(&self) -> u16 {
        self.feats.feats.len() as u16
    }

    /// CSWRules::GetFeat: a defined feat.
    pub fn feat(&self, id: u16) -> Option<&rules_load::Feat> {
        self.feats.feats.get(id as usize).filter(|f| f.defined())
    }

    /// A portraits.2da cell as an int (GetINTEntry: None when missing).
    pub fn portrait_int(&self, row: i32, column: &str) -> Option<i32> {
        let t = self.portraits.as_ref()?;
        let (v, found) = t.int_entry(row, column.as_bytes());
        if found { v } else { None }
    }

    /// portraits.2da's BaseResRef (GetCExoStringEntry).
    pub fn portrait_resref(&self, row: u16) -> Vec<u8> {
        self.portraits.as_ref().map(|t| t.string_entry(row as i32, b"BaseResRef").0).unwrap_or_default()
    }
}

/// The class's feat records the table loader left (of them: one per feat.2da
/// row; the records past those filled are zeroed, their recommendation the heap's, taken as 0).
fn feat_records(c: &Class) -> &[ClassFeat] {
    c.feats.as_ref().map_or(&[], |(_, r)| &r[..])
}

fn recom(r: &ClassFeat) -> i32 {
    r.recommended.unwrap_or(0)
}

/// : the first record of `feat`; a granted one (list 0) gives its level.
pub(crate) fn class_grants(c: &Class, feat: u16) -> Option<u8> {
    let r = feat_records(c).iter().find(|r| r.feat == feat)?;
    (r.list == 0).then_some(r.granted)
}

/// : the first record of `feat` has _PC_Granted 1.
pub(crate) fn class_pc_granted(c: &Class, feat: u16) -> bool {
    feat_records(c).iter().find(|r| r.feat == feat).is_some_and(|r| r.pc_granted == 1)
}

/// (selectable as a regular feat: list bit 0) and (as a bonus feat:
/// bit 1), by the first record of `feat`.
pub(crate) fn class_lists(c: &Class, feat: u16) -> (bool, bool) {
    match feat_records(c).iter().find(|r| r.feat == feat) {
        Some(r) => (r.list & 1 != 0, r.list & 2 != 0),
        None => (false, false),
    }
}

/// : the level of the first granted record of `feat`, else 0xff.
pub(crate) fn class_granted_level(c: &Class, feat: u16) -> u8 {
    feat_records(c).iter().find(|r| r.feat == feat && r.list == 0).map_or(0xff, |r| r.granted)
}

/// : the feat recommended `n`th; failing one, the (n+1)th record recommended 0 (or
/// the last of them; 0xffff when there is none).
pub fn recommended_feat(c: &Class, n: i32) -> u16 {
    let mut zeros = -1;
    let mut last = 0xffff_u16;
    for r in feat_records(c) {
        if recom(r) == n {
            return r.feat;
        }
        if recom(r) == 0 && zeros != n {
            zeros += 1;
            last = r.feat;
        }
    }
    last
}

/// : the skill recommended `n`th; failing one, the (n+1)th record recommended 0 (or
/// the last of them; None, the game's 0xffffffff, when there is none), as does for
/// feats.
pub fn recommended_skill(c: &Class, n: i32) -> Option<u16> {
    let records = c.skills.as_deref().unwrap_or(&[]);
    let mut zeros = -1;
    let mut last = None;
    for r in records {
        if r.recommended == n {
            return Some(r.skill);
        }
        if r.recommended == 0 && zeros != n {
            zeros += 1;
            last = Some(r.skill);
        }
    }
    last
}

/// : the class can use the skill (AllClassesCanUse, or its table lists it).
pub(crate) fn class_can_use(t: &Tables, c: &Class, skill: u16) -> bool {
    if (skill as usize) >= t.skill_count() {
        return false;
    }
    let Some(s) = t.skills.get(skill as usize) else { return false };
    s.flags & 8 != 0 || c.skills.as_ref().is_some_and(|k| k.iter().any(|r| r.skill == skill))
}

/// CSWClass::IsSkillClassSkill: the table's _Class value.
pub(crate) fn class_skill_value(t: &Tables, c: &Class, skill: u16) -> i32 {
    if (skill as usize) >= t.skill_count() {
        return 0;
    }
    c.skills.as_ref().and_then(|k| k.iter().find(|r| r.skill == skill)).map_or(0, |r| r.value)
}

pub(crate) fn table_at(table: &[u8; 60], level: u8) -> i8 {
    if level == 0 || level > 60 { 0 } else { table[level as usize - 1] as i8 }
}

// --- CSWCLevelUpStats ---------------------------------------------------------------------------

/// A class slot: the class (0xff empty) and its level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClassSlot {
    pub class: u8,
    pub level: u8,
}

/// The CSWCLevelUpStats the chargen's creature holds: the fields the character generation and
/// the character file touch, by their offsets.
#[derive(Clone, Debug, PartialEq)]
pub struct Stats {
    /// Conversation.
    pub conversation: [u8; 16],
    pub first_name: Vec<u8>,
    pub last_name: Vec<u8>,
    /// Race (6, human).
    pub race: u16,
    pub subrace: Vec<u8>,
    pub subrace_index: u8,
    pub gender: u8,
    pub class_count: u8,
    pub starting_package: u8,
    pub abilities: [u8; 6],
    pub base: [u8; 6],
    /// : added to the DEX modifier in the reflex save, the armour class and DEX skills.
    pub dex_bonus: i8,
    /// the hit points (no chargen code writes them: 0), the current, the
    /// maximum (GetMaxHitPoints).
    pub hit_points: i16,
    pub current_hit_points: i16,
    pub max_hit_points: i16,
    /// the armour class.
    pub armor_class: i16,
    /// Experience.
    pub experience: u32,
    pub fort: i8,
    pub will: i8,
    pub reflex: i8,
    /// the portrait's resref (SetPortraitId's).
    pub portrait: [u8; 16],
    pub good_evil: u16,
    pub base_cnpc_alignment: u16,
    /// the tag (empty: the chargen's NPC checks compare it with "handmaiden" and so on).
    pub tag: Vec<u8>,
    pub skill_totals: Vec<u8>,
    pub skill_ranks: Vec<u8>,
    pub appearance: u16,
    pub colors: [u8; 4],
    pub phenotype: u8,
    pub head: u8,
    pub duplicating_head: u8,
    pub use_backup_head: u32,
    pub tail: u8,
    pub wings: u8,
    /// Description.
    pub description: Vec<u8>,
    pub age: i32,
    pub ability_points: u8,
    pub skill_points: u16,
    pub feats: Vec<u16>,
    pub bonus_feats: Vec<u16>,
    /// .. the two class slots (their known spell lists stay empty in the chargen).
    pub classes: [ClassSlot; 2],
    /// The class slots' known Force powers (each slot's list of kind 0; the level up's copy of
    /// the creature fills them, the chargen leaves them empty).
    pub known: [Vec<i32>; 2],
    /// Deity.
    pub deity: Vec<u8>,
    pub portrait_id: u16,
    pub max_force_points: i16,
    pub force_points: i16,
    pub force_adjust: [i16; 2],
    pub inventory: Vec<[u8; 16]>,
    pub derived: Option<crate::client_stats::Derived>,
    pub derived_set: u32,
    pub feat_uses: Vec<(u16, u8)>,
    /// Each class slot's : its spells per day left (GetSpellsPerDayLeft's kind 0).
    pub spells_per_day: [u8; 2],
}

impl Stats {
    /// CSWCCreatureStats::CSWCCreatureStats and CSWCLevelUpStats': the
    /// first class 0 at level 1, abilities 8 (each through its setter), 30 attribute points.
    pub fn new(t: &Tables) -> Stats {
        let mut s = Stats::constructed(t);
        // CSWCLevelUpStats: the points, then each ability through its setter.
        s.ability_points = 30;
        s.skill_points = 0;
        s.set_str(t, 8);
        s.set_dex(t, 8, false);
        s.set_int(t, 8);
        s.set_wis(t, 8);
        s.set_cha(t, 8);
        s.set_con(t, 8);
        s
    }

    pub fn constructed(t: &Tables) -> Stats {
        let skills = t.skill_count();
        Stats {
            conversation: [0; 16],
            first_name: Vec::new(),
            last_name: Vec::new(),
            race: 6,
            subrace: Vec::new(),
            subrace_index: 0,
            gender: 0,
            class_count: 1,
            starting_package: 0,
            abilities: [8; 6],
            base: [0; 6],
            dex_bonus: 0,
            hit_points: 0,
            current_hit_points: 0,
            max_hit_points: 0,
            armor_class: 0,
            experience: 0,
            fort: 0,
            will: 0,
            reflex: 0,
            portrait: [0; 16],
            good_evil: 50,
            base_cnpc_alignment: 0xffff,
            tag: Vec::new(),
            skill_totals: vec![0; skills],
            skill_ranks: vec![0; skills],
            appearance: 6,
            colors: [0; 4],
            phenotype: 0,
            head: 0,
            duplicating_head: 0xff,
            use_backup_head: 0,
            tail: 0,
            wings: 0,
            description: Vec::new(),
            age: 0,
            ability_points: 0,
            skill_points: 0,
            feats: Vec::new(),
            bonus_feats: Vec::new(),
            classes: [ClassSlot { class: 0, level: 1 }, ClassSlot { class: 0xff, level: 0 }],
            known: [Vec::new(), Vec::new()],
            deity: Vec::new(),
            portrait_id: 0xffff,
            max_force_points: 0,
            force_points: 0,
            force_adjust: [0; 2],
            inventory: Vec::new(),
            derived: Some(crate::client_stats::Derived::new()),
            derived_set: 0,
            feat_uses: Vec::new(),
            spells_per_day: [0; 2],
        }
    }

    /// CSWCCreatureStats::GetClass.
    pub fn class(&self, i: u8) -> u8 {
        self.classes.get(i as usize).map_or(0xff, |c| c.class)
    }

    /// : the slot's level.
    pub fn class_level(&self, i: u8) -> u8 {
        self.classes.get(i as usize).map_or(0, |c| c.level)
    }

    /// CSWCCreatureStats::SetClass.
    pub fn set_class(&mut self, i: u8, class: u8) {
        if let Some(c) = self.classes.get_mut(i as usize) {
            c.class = class;
        }
    }

    /// The last class (GetClass(class count - 1)) and its row.
    pub fn last_class<'a>(&self, t: &'a Tables) -> (u8, Option<&'a Class>) {
        let c = self.class(self.class_count.wrapping_sub(1));
        (c, t.class(c))
    }

    /// : the total level (the class levels' sum; the level multiplier needs a
    /// server creature, which the chargen's doesn't have).
    pub fn level(&self) -> u8 {
        self.total_level(None)
    }

    fn adjustment(&self, t: &Tables, at: usize) -> u8 {
        t.race(self.race).map_or(0, |r| r.adjustments[at])
    }

    /// : STR.
    pub fn set_str(&mut self, t: &Tables, v: u8) {
        self.base[0] = v;
        self.abilities[0] = v.wrapping_add(self.adjustment(t, 0));
        self.update_derived(t);
    }

    /// : DEX, the reflex save, the armour class (`keep`: the armour class keeps
    /// what isn't the DEX modifier and; else 10 plus them).
    pub fn set_dex(&mut self, t: &Tables, v: u8, keep: bool) {
        let old = (modifier(self.abilities[1]) as i32 + self.dex_bonus as i32) as i8;
        let old_ac = self.armor_class;
        self.base[1] = v;
        self.abilities[1] = v.wrapping_add(self.adjustment(t, 1));
        self.set_reflex(t);
        let new = (self.dex_bonus as i32 + modifier(self.abilities[1]) as i32) as i8;
        self.armor_class = if keep { (new as i16).wrapping_add(old_ac.wrapping_sub(old as i16)) } else { (new as i16).wrapping_add(10) };
        self.update_derived(t);
    }

    /// : CON; at level 1 without experience the hit points become plus the
    /// CON modifier (at least 1), then the fortitude save.
    pub fn set_con(&mut self, t: &Tables, v: u8) {
        self.set_con_with(t, v, None)
    }

    pub fn set_con_with(&mut self, t: &Tables, v: u8, server: Option<&crate::client_stats::Server>) {
        self.base[2] = v;
        self.abilities[2] = v.wrapping_add(self.adjustment(t, 5));
        if self.total_level(server) == 1 && self.experience == 0 && self.last_class(t).1.is_some() {
            let hp = self.hit_points.wrapping_add(modifier(self.abilities[2]) as i16).max(1);
            self.max_hit_points = hp;
            self.current_hit_points = hp;
        }
        self.set_fort(t);
    }

    /// : INT.
    pub fn set_int(&mut self, t: &Tables, v: u8) {
        self.base[3] = v;
        self.abilities[3] = v.wrapping_add(self.adjustment(t, 2));
    }

    /// : WIS, then the will save.
    pub fn set_wis(&mut self, t: &Tables, v: u8) {
        self.base[4] = v;
        self.abilities[4] = v.wrapping_add(self.adjustment(t, 4));
        self.set_will(t);
    }

    /// : CHA.
    pub fn set_cha(&mut self, t: &Tables, v: u8) {
        self.base[5] = v;
        self.abilities[5] = v.wrapping_add(self.adjustment(t, 3));
    }

    fn save_sum(&self, t: &Tables, table: fn(&Class) -> &[u8; 60]) -> i8 {
        let mut sum = 0i8;
        for i in 0..self.class_count {
            if let Some(c) = t.class(self.class(i)) {
                sum = sum.wrapping_add(table_at(table(c), self.class_level(i)));
            }
        }
        sum
    }

    /// CSWCLevelUpStats::SetFortSavingThrow: the classes' fortitude plus the CON
    /// modifier.
    pub fn set_fort(&mut self, t: &Tables) {
        self.fort = self.save_sum(t, |c| &c.fort).wrapping_add(modifier(self.abilities[2]));
    }

    /// SetWillSavingThrow: plus the WIS modifier.
    pub fn set_will(&mut self, t: &Tables) {
        self.will = self.save_sum(t, |c| &c.will).wrapping_add(modifier(self.abilities[4]));
    }

    pub fn set_reflex(&mut self, t: &Tables) {
        self.reflex = self.save_sum(t, |c| &c.reflex).wrapping_add(modifier(self.abilities[1])).wrapping_add(self.dex_bonus);
    }

    /// CSWCLevelUpStats::AddSkillPointsPerLevel: at level 1, (SkillPointBase + the
    /// base INT's modifier, at least 1) times 4; later levels add it once.
    pub fn add_skill_points_per_level(&mut self, t: &Tables) {
        self.add_skill_points_per_level_with(t, None)
    }

    /// AddSkillPointsPerLevel with the server creature level reads.
    pub fn add_skill_points_per_level_with(&mut self, t: &Tables, server: Option<&crate::client_stats::Server>) {
        let Some(c) = self.last_class(t).1 else { return };
        let per = c.skill_point_base as i32 + modifier(self.base[3]) as i32;
        let per = if per < 2 { 1 } else { per as i16 };
        if self.total_level(server) == 1 {
            self.skill_points = (per << 2) as u16;
        } else {
            self.skill_points = self.skill_points.wrapping_add(per as u16);
        }
    }

    pub fn skill_modifier(&self, t: &Tables, skill: u16) -> i8 {
        let Some(s) = t.skills.get(skill as usize) else { return 0 };
        match s.key_ability {
            0 => modifier(self.abilities[0]),
            1 => (self.dex_bonus as i32 + modifier(self.abilities[1]) as i32) as i8,
            2 => modifier(self.abilities[2]),
            3 => modifier(self.abilities[3]),
            4 => modifier(self.abilities[4]),
            5 => modifier(self.abilities[5]),
            _ => 0,
        }
    }

    pub(crate) fn rank(&self, skill: u16) -> u8 {
        self.skill_ranks.get(skill as usize).copied().unwrap_or(0)
    }

    /// The rank, by skill (0 past the skill count).
    pub fn skill_rank(&self, skill: u16) -> u8 {
        self.rank(skill)
    }

    /// : sets the rank and the total (0 for an untrained-forbidden skill at rank 0
    /// else rank plus the modifier).
    pub fn set_skill_rank(&mut self, t: &Tables, skill: u16, rank: u8) {
        let i = skill as usize;
        if i >= t.skill_count() {
            return;
        }
        self.skill_ranks[i] = rank;
        let untrained = t.skills.get(i).is_some_and(|s| s.flags & 2 != 0);
        if !untrained && rank == 0 {
            self.skill_totals[i] = 0;
            return;
        }
        self.skill_totals[i] = rank.wrapping_add(self.skill_modifier(t, skill) as u8);
    }

    /// : every skill's total from its rank (an untrained-forbidden skill without a
    /// rank: 0).
    pub fn update_skill_totals(&mut self, t: &Tables) {
        for i in 0..t.skill_count() {
            let untrained = t.skills.get(i).is_some_and(|s| s.flags & 2 != 0);
            let rank = self.skill_ranks[i];
            if !untrained && rank == 0 {
                self.skill_totals[i] = 0;
            } else {
                self.skill_totals[i] = rank.wrapping_add(self.skill_modifier(t, i as u16) as u8);
            }
        }
    }

    /// : both skill arrays cleared.
    pub fn clear_skills(&mut self) {
        self.skill_totals.iter_mut().for_each(|v| *v = 0);
        self.skill_ranks.iter_mut().for_each(|v| *v = 0);
    }

    pub fn has_feat(&self, feat: u16) -> bool {
        self.feats.contains(&feat) || self.bonus_feats.contains(&feat)
    }

    /// : a feat makes the skill a class skill.
    pub fn skill_feat(&self, skill: u16) -> bool {
        SKILL_FEATS.get(skill as usize).copied().flatten().is_some_and(|f| self.has_feat(f))
    }

    /// CSWGuiSkillsCharGen::IsClassSkill: by feat, or any class's table.
    pub fn is_class_skill(&self, t: &Tables, skill: u16) -> bool {
        if self.skill_feat(skill) {
            return true;
        }
        (0..self.class_count).any(|i| t.class(self.class(i)).is_some_and(|c| class_skill_value(t, c, skill) != 0))
    }

    fn skill_kind(&self, t: &Tables, skill: u16) -> Option<(bool, bool)> {
        let s = t.skills.get(skill as usize)?;
        let mut usable = s.flags & 8 != 0;
        let mut class_skill = false;
        for i in 0..self.class_count {
            let Some(c) = t.class(self.class(i)) else { continue };
            if class_can_use(t, c, skill) {
                usable = true;
                if class_skill_value(t, c, skill) != 0 || self.skill_feat(skill) {
                    class_skill = true;
                    break;
                }
            }
        }
        Some((usable, class_skill))
    }

    /// : a rank's cost (1 a class skill, 2 another usable one, 0 unusable)
    /// negative unless `raise`.
    pub fn skill_cost(&self, t: &Tables, skill: u16, raise: bool) -> i32 {
        match self.skill_kind(t, skill) {
            Some((true, class_skill)) => {
                let c = 2 - class_skill as i32;
                if raise { c } else { -c }
            }
            _ => 0,
        }
    }

    /// The rank a skill can reach: the level plus 3, halved for a cross-class skill.
    pub fn max_rank(&self, t: &Tables, skill: u16) -> u8 {
        let m = self.level().wrapping_add(3);
        if self.is_class_skill(t, skill) { m } else { m / 2 }
    }

    /// : one rank more if the points and the cap allow; whether it was raised.
    pub fn raise_skill(&mut self, t: &Tables, skill: u16) -> bool {
        self.raise_skill_with(t, skill, None)
    }

    pub fn raise_skill_with(&mut self, t: &Tables, skill: u16, server: Option<&crate::client_stats::Server>) -> bool {
        let Some((usable, class_skill)) = self.skill_kind(t, skill) else { return false };
        if !usable || (!class_skill && self.skill_points <= 1) || (class_skill && self.skill_points == 0) {
            return false;
        }
        let mut cap = self.total_level(server).wrapping_add(3);
        if !class_skill {
            cap /= 2;
        }
        if (self.rank(skill) as i8 as i32) < cap as i32 {
            let r = self.rank(skill).wrapping_add(1);
            self.set_skill_rank(t, skill, r);
            self.skill_points = self.skill_points.wrapping_sub(if class_skill { 1 } else { 2 });
            true
        } else {
            false
        }
    }

    /// : one rank less unless it is at `floor`, the points given back.
    pub fn lower_skill(&mut self, t: &Tables, skill: u16, floor: u8) {
        let Some((usable, class_skill)) = self.skill_kind(t, skill) else { return };
        if usable && self.rank(skill) as i8 as i32 != floor as i32 {
            let r = self.rank(skill).wrapping_sub(1);
            self.set_skill_rank(t, skill, r);
            self.skill_points = self.skill_points.wrapping_add(if class_skill { 1 } else { 2 });
        }
    }

    /// : the class's recommended skills in order (1, 2,...), each raised as far as
    /// it goes while points are left. `all`: every skill (the quick character's 1); otherwise
    /// only those an NPC can use (NPCCanUse) and, for a droid, a droid can (DroidCanUse).
    pub fn recommended_skills(&mut self, t: &Tables, class: u8, all: bool) {
        self.recommended_skills_whole(t, class, all, None)
    }

    /// : the regular (_REG) and bonus (_BON) feats the last class gains at its
    /// level.
    pub fn feat_gains(&self, t: &Tables) -> (u8, u8) {
        let (_, c) = self.last_class(t);
        let level = self.class_level(self.class_count.wrapping_sub(1));
        let Some(c) = c else { return (0, 0) };
        // + level and + level for level - 1 < 0x32: at level 0 the bytes before
        // the tables (the bonus table's last, the Force powers' last).
        if (level as i32 - 1) < 0x32 {
            match level {
                0 => (c.bonus_feats[49], c.spells_known[49]),
                l => (c.regular_feats[l as usize - 1], c.bonus_feats[l as usize - 1]),
            }
        } else {
            (0, 0)
        }
    }

    /// : the feats this level gives: the race's at level 1 without experience; the
    /// last class's granted ones at their level (a Jedi's 0xd4-0xdb at the Jedi level)
    /// `pc` (the player character): those with _PC_Granted 1, and feat 0xce. Each is added to the
    /// feats (AddUnique) and returned in order.
    pub fn grant_level_feats(&mut self, t: &Tables, pc: bool) -> Vec<u16> {
        self.grant_level_feats_whole(t, pc, None)
    }

    /// : the feat is had, or picked already in `pending`.
    pub fn has_or_pending(&self, feat: u16, pending: &[u16]) -> bool {
        feat != 0xffff && (self.has_feat(feat) || pending.contains(&feat))
    }

    /// : the feat's prerequisites (both PrereqFeats, and one of the OrReqFeats if
    /// any) had or pending.
    pub fn prerequisites_met(&self, f: &rules_load::Feat, pending: &[u16]) -> bool {
        for p in f.prereqs {
            if p != 0xffff && !self.has_or_pending(p, pending) {
                return false;
            }
        }
        let listed: Vec<u16> = f.or_prereqs.iter().copied().filter(|&p| p != 0xffff).collect();
        listed.is_empty() || listed.iter().any(|&p| self.has_or_pending(p, pending))
    }

    /// : the base attack bonus (the classes' BAB at their levels).
    pub fn base_attack(&self, t: &Tables) -> i8 {
        let mut sum = 0i8;
        for i in 0..self.class_count {
            if let Some(c) = t.class(self.class(i)) {
                sum = sum.wrapping_add(table_at(&c.attack, self.class_level(i)));
            }
        }
        sum
    }

    /// : the feat is selectable by the last class as a regular feat, as a bonus
    /// feat.
    pub fn feat_lists(&self, t: &Tables, feat: u16) -> (bool, bool) {
        match (t.feat(feat), self.last_class(t).1) {
            (Some(_), Some(c)) => class_lists(c, feat),
            _ => (false, false),
        }
    }

    /// : whether `feat` can be taken with `regular` and `bonus` picks left, given
    /// the feats `pending` already picked (each of those spending a pick first, regular-only ones
    /// from the regular picks, bonus-only from the bonus ones, the rest from either).
    pub fn feat_eligible(&self, t: &Tables, feat: u16, regular: u8, bonus: u8, pending: &[u16]) -> bool {
        self.feat_eligible_whole(t, feat, regular, bonus, pending, None)
    }

    /// : the class's recommended feats (1, 2,... feat.2da's count) the picks allow
    /// (`regular`/`bonus`: whether this level's regular and bonus picks count), in order
    /// returns them.
    pub fn recommended_feats(&self, t: &Tables, class: u8, regular: bool, bonus: bool) -> Vec<u16> {
        let (mut reg, mut bon) = self.feat_gains(t);
        if !regular {
            reg = 0;
        }
        if !bonus {
            bon = 0;
        }
        let mut left = reg.wrapping_add(bon);
        let mut out: Vec<u16> = Vec::new();
        let Some(c) = t.class(class) else { return out };
        let mut n = 1i32;
        while left != 0 && n <= t.feat_count() as i32 {
            let feat = recommended_feat(c, n);
            if feat != 0xffff && self.feat_eligible(t, feat, reg, bon, &out) {
                out.push(feat);
                left -= 1;
            }
            n += 1;
        }
        out
    }

    /// : the feat lists emptied (and the level's spell picks).
    pub fn clear_feats(&mut self) {
        self.clear_feat_lists();
    }

    /// CSWCCreatureStats::SetPortraitId: the id, and the portrait's resref when
    /// portraits.2da has the row (CSWPortrait::SetPortraitId: BaseResRef, with the client's gore
    /// option on as it ships).
    pub fn set_portrait_id(&mut self, t: &Tables, id: u16) {
        if id < 0xfffe {
            self.portrait = resref16(&t.portrait_resref(id));
        }
        self.portrait_id = id;
    }

    /// The "MClassLevUpIn" byte and friends need the class count; the main panel's class line
    /// needs the class's name strref.
    pub fn class_name_strref(&self, t: &Tables) -> Option<i32> {
        t.class(self.class(0)).map(|c| c.name)
    }
}

pub fn name_first_word(name: &[u8]) -> Vec<u8> {
    match name.iter().position(|&b| b == b' ') {
        Some(i) => name[..i].to_vec(),
        None => name.to_vec(),
    }
}

pub fn name_after_first_word(name: &[u8]) -> Vec<u8> {
    match name.iter().position(|&b| b == b' ') {
        Some(i) => name[i + 1..].to_vec(),
        None => Vec::new(),
    }
}
/// A CResRef's 16 bytes (lowercased, NUL-padded).
pub fn resref16(text: &[u8]) -> [u8; 16] {
    rules_load::resref_bytes(text)
}

// --- The client creature --------------------------------------------------------------------------

/// The chargen's CSWCCreature: its stats and the creature's own fields the character file
/// writes.
#[derive(Clone, Debug, PartialEq)]
pub struct Character {
    pub stats: Stats,
    pub gold: u32,
    pub item_component: u32,
    pub chemicals: u32,
    /// the sound set (CSWCCreature::SetSoundSet).
    pub sound_set: u16,
    /// The body type the appearance struct gets (the class selection's: 1 large, 2 medium, 3
    /// small).
    pub body: u8,
}

/// One portraits.2da row a gender may take: the row and the appearance its
/// column by class gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Portrait {
    pub row: u16,
    pub appearance: u16,
}

/// The appearance column a class takes: Guardian
/// Appearance_L (body 1), Consular Appearance_S (body 3), the others AppearanceNumber (body 2).
pub fn appearance_column(class: u8) -> (&'static str, u8) {
    match class {
        3 => ("Appearance_L", 1),
        4 => ("Appearance_S", 3),
        _ => ("AppearanceNumber", 2),
    }
}

/// : the portraits of `gender` (Sex) a player may take (ForPC 1), in row order
/// with the appearance for `class`.
pub fn portraits(t: &Tables, gender: u8, class: u8) -> Vec<Portrait> {
    let Some(p) = &t.portraits else { return Vec::new() };
    let (column, _) = appearance_column(class);
    let mut out = Vec::new();
    // Sex's local is -1 at each row; ForPC and the appearance share one that lives across rows.
    let mut shared = 0;
    for row in 0..p.rows() {
        if t.portrait_int(row, "Sex").unwrap_or(-1) != gender as i32 {
            continue;
        }
        if let Some(v) = t.portrait_int(row, "ForPC") {
            shared = v;
        }
        if shared != 1 {
            continue;
        }
        if let Some(v) = t.portrait_int(row, column) {
            shared = v;
        }
        out.push(Portrait { row: row as u16, appearance: shared as u16 });
    }
    out
}

impl Character {
    /// The class selection's character for each of the six slots:
    /// the creature's stats, the slot's gender, class and sound set; a portrait of that gender
    /// drawn with rand from the rows not drawn yet (portraits.2da's PC rows by Sex: the male
    /// list for slots 1-3, the female for 4-6), its appearance by class; then SetPortraitId.
    pub fn class_selection(t: &Tables, rand: &mut Rand) -> Vec<Character> {
        let Some(p) = &t.portraits else { return Vec::new() };
        // The constructor's two lists: rows by Sex 0 and 1 with a non-zero ForPC. The out-value
        // locals live across rows (a cell that isn't found leaves the previous value).
        let mut lists: [Vec<u16>; 2] = [Vec::new(), Vec::new()];
        let (mut for_pc, mut sex) = (0, 0);
        for row in 0..p.rows() {
            if let Some(v) = t.portrait_int(row, "ForPC") {
                for_pc = v;
            }
            if for_pc == 0 {
                continue;
            }
            if let Some(v) = t.portrait_int(row, "Sex") {
                sex = v;
            }
            match sex {
                0 => lists[0].push(row as u16),
                1 => lists[1].push(row as u16),
                _ => {}
            }
        }
        let mut out = Vec::new();
        // The appearance's out-value local, across the slots.
        let mut appearance = 0;
        for slot in SLOTS {
            let mut c = Character::new(t);
            c.stats.gender = slot.gender;
            c.stats.set_class(0, slot.class);
            c.sound_set = slot.sound_set;
            let list = &mut lists[slot.gender as usize & 1];
            let row = if list.is_empty() {
                0
            } else {
                let i = (rand.rand() % list.len() as i32) as usize;
                list.remove(i)
            };
            let (column, body) = appearance_column(slot.class);
            if let Some(v) = t.portrait_int(row as i32, column) {
                appearance = v;
            }
            c.stats.set_portrait_id(t, row);
            c.stats.appearance = appearance as u16;
            c.body = body;
            out.push(c);
        }
        out
    }

    /// A fresh creature (CSWCCreature with its CSWCLevelUpStats; the sound set 0xffff).
    pub fn new(t: &Tables) -> Character {
        Character { stats: Stats::new(t), gold: 0, item_component: 0, chemicals: 0, sound_set: 0xffff, body: 2 }
    }

    /// The portrait screen's accept: the portrait id and the appearance.
    pub fn set_portrait(&mut self, t: &Tables, p: Portrait) {
        self.stats.set_portrait_id(t, p.row);
        self.stats.appearance = p.appearance;
    }

    /// CSWGuiQuickPanel::OnPanelAdded's : the quick character. The class's
    /// recommended attributes through the setters (STR, DEX keeping the armour class, CON
    /// WIS, INT, CHA), the feats cleared, this level's feats granted (as the player), the
    /// Jedi's level powers (none at level 1), the class's recommended feats, the skill points
    /// and the recommended skills, the skill totals.
    pub fn quick(&mut self, t: &Tables) {
        let (class, row) = self.stats.last_class(t);
        let Some(c) = row else { return };
        let r = c.recommended;
        let s = &mut self.stats;
        s.set_str(t, r[0]);
        s.set_dex(t, r[1], true);
        s.set_con(t, r[2]);
        s.set_wis(t, r[4]);
        s.set_int(t, r[3]);
        s.set_cha(t, r[5]);
        s.grant_level_feats(t, true);
        levelup::automatic_powers(s);
        for f in s.recommended_feats(t, class, true, true) {
            if !s.feats.contains(&f) {
                s.feats.push(f);
            }
        }
        s.skill_points = 0;
        s.add_skill_points_per_level(t);
        s.recommended_skills(t, class, true);
        s.update_skill_totals(t);
    }

    /// : the custom panel's reset (back to its first step): sets the
    /// abilities to 8 again and clears the skills, feats and inventory and grants
    /// the level's feats again (not as the player); then the 30 attribute points.
    pub fn reset(&mut self, t: &Tables) {
        let s = &mut self.stats;
        s.set_str(t, 8);
        s.set_int(t, 8);
        s.set_wis(t, 8);
        s.set_con(t, 8);
        s.set_dex(t, 8, true);
        s.set_cha(t, 8);
        s.set_fort(t);
        s.set_will(t);
        s.set_reflex(t);
        s.skill_points = 0;
        s.clear_skills();
        s.update_skill_totals(t);
        s.clear_feats();
        s.grant_level_feats(t, false);
        s.inventory.clear();
        s.ability_points = 30;
    }

    /// The name screen's accept: the text with its trailing
    /// spaces cut becomes the first name, the last name empty. None (the game's message 0xa578)
    /// for an empty name.
    pub fn set_name(&mut self, name: &[u8]) -> Option<()> {
        if name.is_empty() {
            return None;
        }
        let mut n = name.to_vec();
        while n.last() == Some(&b' ') {
            n.pop();
        }
        self.stats.first_name = n;
        self.stats.last_name = Vec::new();
        Some(())
    }

    /// The name the character file writes: the first name's first word, a space
    /// and the rest, trailing spaces cut.
    pub fn file_name(&self) -> Vec<u8> {
        let n = &self.stats.first_name;
        let mut s = [name_first_word(n).as_slice(), b" ", name_after_first_word(n).as_slice()].concat();
        while s.last() == Some(&b' ') {
            s.pop();
        }
        s
    }

    /// The "Play" step's character file: a BIC with every
    /// field the game writes, in its order. The game writes it to TEMP:temp.bic.
    pub fn bic(&self, t: &Tables) -> Vec<u8> {
        let s = &self.stats;
        let text = |b: &[u8]| tsl_formats::text::decode(b);
        let loc = |b: &[u8]| Value::LocString(LocString { strref: None, strings: vec![(0, text(b))] });
        let resref = |r: &[u8; 16]| Value::ResRef(ResRef::from_bytes(r));
        let mut root = Struct { id: u32::MAX, fields: Vec::new() };
        let put = |st: &mut Struct, label: &str, value: Value| st.fields.push(Field { label: label.to_string(), value });
        put(&mut root, "FirstName", loc(&self.file_name()));
        put(&mut root, "LastName", loc(b""));
        put(&mut root, "Description", loc(&s.description));
        put(&mut root, "Gold", Value::Dword(self.gold));
        put(&mut root, "PlayerCreated", Value::Int(1));
        put(&mut root, "ItemComponent", Value::Dword(self.item_component));
        put(&mut root, "Chemicals", Value::Dword(self.chemicals));
        put(&mut root, "Conversation", resref(&s.conversation));
        put(&mut root, "Age", Value::Int(s.age));
        put(&mut root, "Gender", Value::Byte(s.gender));
        put(&mut root, "Race", Value::Byte(s.race as u8));
        put(&mut root, "Subrace", Value::String(text(&s.subrace)));
        put(&mut root, "SubraceIndex", Value::Byte(s.subrace_index));
        put(&mut root, "StartingPackage", Value::Byte(s.starting_package));
        put(&mut root, "Deity", Value::String(text(&s.deity)));
        // : the armour class (no server creature: no feat 0xb3 bonus).
        put(&mut root, "ArmorClass", Value::Short(s.armor_class));
        put(&mut root, "RefSaveThrow", Value::Char(s.reflex));
        put(&mut root, "WillSaveThrow", Value::Char(s.will));
        put(&mut root, "FortSaveThrow", Value::Char(s.fort));
        put(&mut root, "MClassLevUpIn", Value::Byte(s.class_count.wrapping_sub(1)));
        put(&mut root, "SoundSetFile", Value::Word(self.sound_set));
        // The class list: the first class only (its known spells: none in the chargen).
        let mut class = Struct::default();
        put(&mut class, "ClassLevel", Value::Short(s.class_level(0) as i16));
        put(&mut class, "Class", Value::Int(s.class(0) as i32));
        put(&mut root, "ClassList", Value::List(vec![class]));
        let skill_list = || -> Vec<Struct> {
            (0..t.skill_count())
                .map(|i| Struct { id: 0, fields: vec![Field { label: "Rank".into(), value: Value::Byte(s.skill_ranks.get(i).copied().unwrap_or(0)) }] })
                .collect()
        };
        let feat_list = || -> Vec<Struct> { s.feats.iter().map(|&f| Struct { id: 0, fields: vec![Field { label: "Feat".into(), value: Value::Word(f) }] }).collect() };
        put(&mut root, "SkillPoints", Value::Word(s.skill_points));
        put(&mut root, "SkillList", Value::List(skill_list()));
        put(&mut root, "FeatList", Value::List(feat_list()));
        let race = t.race(s.race);
        let adjust = |at: usize| race.map_or(0, |r| r.adjustments[at] as i8);
        // Str, Dex, Con, Int, Wis, Cha: the totals less the race's adjustments.
        for (label, ability, at) in [("Str", 0, 0), ("Dex", 1, 1), ("Con", 2, 5), ("Int", 3, 2), ("Wis", 4, 4), ("Cha", 5, 3)] {
            put(&mut root, label, Value::Byte((s.abilities[ability] as i32 - adjust(at) as i32) as u8));
        }
        let current = s.hit_points.wrapping_sub(s.max_hit_points.wrapping_sub(s.current_hit_points));
        let force = s.force_points.wrapping_sub(s.max_force_points.wrapping_sub(s.force_adjust[0].wrapping_add(s.force_adjust[1])));
        put(&mut root, "CurrentHitPoints", Value::Short(current));
        put(&mut root, "HitPoints", Value::Short(s.hit_points));
        put(&mut root, "MaxHitPoints", Value::Short(s.max_hit_points));
        put(&mut root, "PregameCurrent", Value::Short(s.current_hit_points));
        put(&mut root, "CurrentForce", Value::Short(force));
        put(&mut root, "ForcePoints", Value::Short(s.force_points));
        put(&mut root, "MaxForcePoints", Value::Short(s.max_force_points));
        let mut level = Struct::default();
        put(&mut level, "LvlStatHitDie", Value::Byte(t.class(s.class(0)).map_or(0, |c| c.hit_die)));
        put(&mut level, "LvlStatClass", Value::Byte(s.class(0)));
        put(&mut level, "SkillPoints", Value::Word(s.skill_points));
        put(&mut level, "SkillList", Value::List(skill_list()));
        put(&mut level, "FeatList", Value::List(feat_list()));
        put(&mut root, "LvlStatList", Value::List(vec![level]));
        put(&mut root, "Experience", Value::Dword(s.experience));
        put(&mut root, "PortraitId", Value::Word(s.portrait_id));
        put(&mut root, "Portrait", resref(&s.portrait));
        put(&mut root, "GoodEvil", Value::Byte(s.good_evil as u8));
        put(&mut root, "BaseCNPCAlignment", Value::Char(s.base_cnpc_alignment as u8 as i8));
        for (label, v) in ["Color_Skin", "Color_Hair", "Color_Tattoo1", "Color_Tattoo2"].iter().zip(s.colors) {
            put(&mut root, label, Value::Byte(v));
        }
        put(&mut root, "Phenotype", Value::Int(s.phenotype as i32));
        put(&mut root, "Appearance_Type", Value::Word(s.appearance));
        put(&mut root, "Appearance_Head", Value::Byte(s.head));
        put(&mut root, "DuplicatingHead", Value::Byte(s.duplicating_head));
        put(&mut root, "UseBackupHead", Value::Byte(s.use_backup_head as u8));
        put(&mut root, "Tail", Value::Byte(s.tail));
        put(&mut root, "Wings", Value::Byte(s.wings));
        let items = s.inventory.iter().map(|r| Struct { id: 0, fields: vec![Field { label: "InventoryRes".into(), value: resref(r) }] }).collect();
        put(&mut root, "ItemList", Value::List(items));
        for (label, script) in [
            ("ScriptHeartbeat", "k_hen_heartbt01"),
            ("ScriptOnNotice", "k_hen_percept01"),
            ("ScriptSpellAt", "k_def_spellat01"),
            ("ScriptAttacked", "k_hen_attacked01"),
            ("ScriptDamaged", "k_def_damage01"),
            ("ScriptDisturbed", ""),
            ("ScriptEndRound", "k_hen_combend01"),
            ("ScriptDialogue", "k_hen_dialogue01"),
            ("ScriptSpawn", "k_hen_spawn01"),
            ("ScriptRested", ""),
            ("ScriptDeath", ""),
            ("ScriptUserDefine", "k_def_userdef01"),
            ("ScriptOnBlocked", "k_def_blocked01"),
            ("ScriptEndDialogue", ""),
        ] {
            put(&mut root, label, Value::ResRef(ResRef::new(script)));
        }
        Gff { file_type: "BIC ".into(), root }.write()
    }
}

// --- The feats screen ---------------------------------------------------------------------------

/// A feat's place on the feats screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeatState {
    /// Can be picked (0).
    Available,
    /// Picked on this screen (1).
    Picked,
    /// Granted at this level (2: message 0xa4c7 if clicked).
    Granted,
    /// Had before (3: 0xa4c6).
    Had,
    /// Not available (4: 0xa4c8).
    Unavailable,
}

/// The feats screen (CSWGuiFeatsCharGen) in the character generation: its lists, the picks left
/// and the chart its list box shows (rows of up to three feats of one progression).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatPicker {
    /// The second panel the regular one opens for this level's bonus feats.
    pub bonus: bool,
    /// The character's feats on entry.
    pub had: Vec<u16>,
    /// This level's granted feats.
    pub granted: Vec<u16>,
    /// The feats that can be picked.
    pub available: Vec<u16>,
    /// The picks, in their names' order.
    pub picks: Vec<u16>,
    /// The picks left and the budgets the eligibility test gets (
    /// the level's regular and bonus picks plus one, 0 for none).
    pub left: u8,
    pub budget: (u8, u8),
    /// The level's regular and bonus picks.
    pub gains: (u8, u8),
    /// The chart: (first, second, third) feats of each row (0xffff empty).
    pub chart: Vec<[u16; 3]>,
    /// The feat shown.
    pub selected: u16,
}

/// The defined feats with a name, ordered by tier: none, one or two prerequisites, feat order
/// within a tier.
pub fn tiered_feats(t: &Tables) -> Vec<u16> {
    let tier = |f: &rules_load::Feat| if f.prereqs[0] == 0xffff { 0 } else if f.prereqs[1] == 0xffff { 1 } else { 2 };
    let mut out: Vec<u16> = Vec::new();
    for id in 0..t.feat_count() {
        let Some(f) = t.feat(id) else { continue };
        if id == 0xcf || id == 0xee || f.name == 0 {
            continue;
        }
        let mine = tier(f);
        let at = out.iter().position(|&o| t.feat(o).is_some_and(|g| mine < tier(g)));
        match at {
            Some(i) => out.insert(i, id),
            None => out.push(id),
        }
    }
    // Guarantee Project Redemption custom feats sit strictly at the end of tier 0
    // (Cantina Brawler last in Level-Up menus; Tactical Precognition right after it on the
    // Character Feats screen once taught by Mikal), even if a mod adds feat rows past 0x10f.
    for custom_id in [
        tsl_rules::combat::FEAT_CANTINA_BRAWLER,
        tsl_rules::combat::FEAT_TACTICAL_INSIGHT,
    ] {
        if let Some(pos) = out.iter().position(|&id| id == custom_id) {
            out.remove(pos);
            let tier0_end = out.iter().position(|&o| t.feat(o).is_some_and(|g| tier(g) > 0)).unwrap_or(out.len());
            out.insert(tier0_end, custom_id);
        }
    }
    out
}

/// The class lists the feat.
fn class_lists_feat(c: &Class, feat: u16) -> bool {
    feat_records(c).iter().any(|r| r.feat == feat)
}

/// : the chart's rows for the regular (`bonus` false) or the bonus feats panel:
/// each feat without a prerequisite that the character has or the class lists, shown when it
/// is selectable in this panel's list (or granted and had); with the progression's next feat
/// (its PrereqFeat1, no PrereqFeat2) and the one after (PrereqFeat1 and PrereqFeat2), each had
/// or listed.
pub fn feat_chart(t: &Tables, s: &Stats, bonus: bool) -> Vec<[u16; 3]> {
    let Some(c) = s.last_class(t).1 else { return Vec::new() };
    let list = tiered_feats(t);
    let mut rows = Vec::new();
    for (i, &id) in list.iter().enumerate() {
        let Some(f) = t.feat(id) else { continue };
        if f.prereqs[0] != 0xffff {
            break;
        }
        let had = s.feats.contains(&id);
        if !(had || class_lists_feat(c, id)) {
            continue;
        }
        let show = if class_grants(c, id).is_none() || !had {
            let (regular, bonus_list) = class_lists(c, id);
            if bonus { bonus_list } else { regular }
        } else {
            true
        };
        if !show {
            continue;
        }
        let (mut second, mut third) = (0xffff_u16, 0xffff_u16);
        let mut k = i;
        loop {
            k += 1;
            if k >= list.len() || (second != 0xffff && third != 0xffff) {
                break;
            }
            let g = list[k];
            let Some(gf) = t.feat(g) else { continue };
            if gf.prereqs[0] == id && (s.feats.contains(&g) || class_lists_feat(c, g)) {
                if gf.prereqs[1] == 0xffff {
                    second = g;
                } else {
                    third = g;
                }
            }
        }
        rows.push([id, second, third]);
    }
    rows
}

impl FeatPicker {
    /// : the regular panel clears the character's feats and grants this level's
    /// again (the ones it had already left out of the granted list); the picks and budgets of
    /// the level; the chart and the available feats.
    pub fn new(t: &Tables, s: &mut Stats, bonus: bool) -> FeatPicker {
        FeatPicker::new_for(t, s, bonus, false)
    }

    /// The same for the level up: the feats aren't
    /// cleared and the level's granted ones are the non-player ones.
    pub fn new_for(t: &Tables, s: &mut Stats, bonus: bool, level_up: bool) -> FeatPicker {
        if !bonus && !level_up {
            s.clear_feats();
        }
        let had: Vec<u16> = s.feats.iter().copied().filter(|&f| f != 0xcf && f != 0xee).collect();
        let mut granted = Vec::new();
        if !bonus {
            granted = s.grant_level_feats(t, !level_up);
            granted.retain(|f| !had.contains(f));
        }
        let gains = s.feat_gains(t);
        let (reg, bon) = gains;
        let budget = (if reg == 0 { 0 } else { reg + 1 }, if bon == 0 { 0 } else { bon + 1 });
        let left = if bonus { bon } else { reg };
        let mut p = FeatPicker { bonus, had, granted, available: Vec::new(), picks: Vec::new(), left, budget, gains, chart: Vec::new(), selected: 0xffff };
        if left != 0 {
            p.chart = feat_chart(t, s, bonus);
            p.refresh_available(t, s);
            p.selected = p.chart.first().map_or(0xffff, |r| r[0]);
        }
        p
    }

    pub fn state(&self, feat: u16) -> FeatState {
        if self.available.contains(&feat) {
            FeatState::Available
        } else if self.picks.contains(&feat) {
            FeatState::Picked
        } else if self.had.contains(&feat) {
            FeatState::Had
        } else if self.granted.contains(&feat) {
            FeatState::Granted
        } else {
            FeatState::Unavailable
        }
    }

    /// : each defined feat on none of the lists that the eligibility test passes
    /// (with the budgets and the picks) joins the available ones.
    pub fn refresh_available(&mut self, t: &Tables, s: &Stats) {
        for &id in &t.feats.defined {
            if self.available.contains(&id) || self.picks.contains(&id) || self.had.contains(&id) || self.granted.contains(&id) {
                continue;
            }
            if s.feat_eligible(t, id, self.budget.0, self.budget.1, &self.picks) {
                self.available.push(id);
            }
        }
    }

    /// : an available feat picked (into the picks before the first whose name is
    /// greater, strcmp), one pick less, the available feats topped up.
    pub fn pick(&mut self, t: &Tables, s: &Stats, feat: u16, name: &dyn Fn(u16) -> Vec<u8>) {
        let Some(i) = self.available.iter().position(|&f| f == feat) else { return };
        self.available.remove(i);
        // CExoString::operator>: strcmp of the names.
        let n = name(feat);
        let at = self.picks.iter().position(|&p| name(p) > n);
        match at {
            Some(i) => self.picks.insert(i, feat),
            None => self.picks.push(feat),
        }
        self.left = self.left.wrapping_sub(1);
        self.refresh_available(t, s);
    }

    /// : a pick undone, one pick more; a pick whose prerequisites that breaks is
    /// undone too; then the available feats made again.
    pub fn unpick(&mut self, t: &Tables, s: &Stats, feat: u16) {
        let Some(i) = self.picks.iter().position(|&f| f == feat) else { return };
        self.picks.remove(i);
        self.left = self.left.wrapping_add(1);
        let broken = self.picks.iter().copied().find(|&p| t.feat(p).is_some_and(|f| !s.prerequisites_met(f, &self.picks)));
        match broken {
            Some(b) => self.unpick(t, s, b),
            None => {
                self.available.clear();
                self.refresh_available(t, s);
            }
        }
    }

    /// (the select button): picks or undoes the feat; the message strref when it
    /// can't (0xa622 no picks left, 0xa4c7 granted, 0xa4c6 had, 0xa4c8 not available).
    pub fn toggle(&mut self, t: &Tables, s: &Stats, feat: u16, name: &dyn Fn(u16) -> Vec<u8>) -> Result<(), u32> {
        match self.state(feat) {
            FeatState::Available => {
                if self.left == 0 {
                    return Err(0xa622);
                }
                self.pick(t, s, feat, name);
                Ok(())
            }
            FeatState::Picked => {
                self.unpick(t, s, feat);
                Ok(())
            }
            FeatState::Granted => Err(0xa4c7),
            FeatState::Had => Err(0xa4c6),
            FeatState::Unavailable => Err(0xa4c8),
        }
    }

    /// : the class's recommended feats for this panel's picks, in place of the
    /// picks made.
    pub fn recommended(&mut self, t: &Tables, s: &Stats, name: &dyn Fn(u16) -> Vec<u8>) -> Vec<u16> {
        let class = s.class(s.class_count.wrapping_sub(1));
        let rec = s.recommended_feats(t, class, !self.bonus, self.bonus);
        while let Some(&p) = self.picks.first() {
            self.unpick(t, s, p);
        }
        for &f in &rec {
            self.pick(t, s, f, name);
        }
        rec
    }

    /// : OK; with picks left and feats available refused (0xbe5a); else the picks
    /// join the character's feats (AddUnique). Returns whether the bonus feats' panel follows
    /// (the regular panel, with bonus picks at this level).
    pub fn accept(&self, s: &mut Stats) -> Result<bool, u32> {
        if self.left != 0 && !self.available.is_empty() {
            return Err(0xbe5a);
        }
        for &p in &self.picks {
            if !s.feats.contains(&p) {
                s.feats.push(p);
            }
        }
        Ok(!self.bonus && self.gains.1 != 0)
    }
}

// --- The random name (CSWNameGen) ---------------------------------------------------------------

/// A name table (CResLTR, "LTR V1.0"): the letter count and the cumulative probabilities of a
/// letter starting, continuing and ending a name, alone, after one letter and after two
/// (OnResourceServiced, : singles, then each letter's doubles, then each pair's
/// triples, each as start, middle, end).
#[derive(Clone, Debug)]
pub struct Ltr {
    pub letters: usize,
    /// [start, middle, end][letter].
    pub singles: [Vec<f32>; 3],
    /// [start, middle, end][first][letter].
    pub doubles: [Vec<Vec<f32>>; 3],
    /// [start, middle, end][first][second][letter].
    pub triples: [Vec<Vec<Vec<f32>>>; 3],
}

impl Ltr {
    pub fn parse(data: &[u8]) -> Option<Ltr> {
        if data.get(..8)? != b"LTR V1.0" {
            return None;
        }
        let n = *data.get(8)? as usize;
        let mut at = 9;
        let mut floats = |count: usize| -> Option<Vec<f32>> {
            let v = (0..count).map(|i| data.get(at + 4 * i..at + 4 * i + 4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))).collect::<Option<Vec<f32>>>()?;
            at += 4 * count;
            Some(v)
        };
        let singles = [floats(n)?, floats(n)?, floats(n)?];
        let mut doubles: [Vec<Vec<f32>>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        for _ in 0..n {
            for d in doubles.iter_mut() {
                d.push(floats(n)?);
            }
        }
        let mut triples: [Vec<Vec<Vec<f32>>>; 3] = [vec![Vec::new(); n], vec![Vec::new(); n], vec![Vec::new(); n]];
        for i in 0..n {
            for _ in 0..n {
                for t in triples.iter_mut() {
                    t[i].push(floats(n)?);
                }
            }
        }
        Some(Ltr { letters: n, singles, doubles, triples })
    }
}

fn letter(i: usize) -> u8 {
    match i {
        0x1a => b'\'',
        0x1b => b'-',
        _ => b'a' + i as u8,
    }
}

fn index(c: u8) -> usize {
    match c {
        b'\'' => 0x1a,
        b'-' => 0x1b,
        _ => c.wrapping_sub(b'a') as usize,
    }
}

/// rand / 32767.0, stored as a float.
fn unit(rand: &mut Rand) -> f32 {
    (rand.rand() as f64 / 32767.0) as f32
}

/// The first index whose cumulative probability is above `r` (n if none).
fn pick(probs: &[f32], r: f32) -> usize {
    probs.iter().position(|&p| p > r).unwrap_or(probs.len())
}

pub fn random_name(t: &Ltr, max: u8, rand: &mut Rand, filtered: &dyn Fn(&[u8]) -> bool) -> Vec<u8> {
    let n = t.letters;
    let mut name = [0u8; 64];
    let (mut i, mut j, mut k) = (0usize, 0usize, 0usize);
    let mut len = 0usize;
    let mut start = true;
    let mut done = false;
    let mut failures = 0u8;
    loop {
        if done {
            let mut out = name[..len].to_vec();
            if let Some(c) = out.first_mut() {
                *c = c.to_ascii_uppercase();
            }
            if filtered(&out) {
                // the game's redraw drops the limit.
                return random_name(t, 0, rand, filtered);
            }
            return out;
        }
        if start {
            loop {
                i = pick(&t.singles[0], unit(rand));
                if i < n {
                    j = pick(&t.doubles[0][i], unit(rand));
                    if j < n {
                        k = pick(&t.triples[0][i][j], unit(rand));
                    }
                }
                if i < n && j < n && k < n {
                    break;
                }
            }
            name[0] = letter(i);
            name[1] = letter(j);
            name[2] = letter(k);
            len = 3;
            start = false;
        }
        if k < n {
            i = j;
            j = k;
        }
        let r = unit(rand);
        let roll = rand.rand() % 0xc;
        if roll <= len as i32 || (max != 0 && len == max as usize - 1) {
            match t.triples[2][i][j].iter().position(|&p| r < p) {
                Some(x) => {
                    k = x;
                    done = true;
                }
                None => {
                    start = true;
                    failures += 1;
                }
            }
        }
        if !start {
            if !done {
                k = pick(&t.triples[1][i][j], r);
            }
            if k < n {
                if len < name.len() {
                    name[len] = letter(k);
                }
                len += 1;
            } else if len < 4 {
                start = true;
                failures += 1;
            } else {
                j = index(name[len - 2]);
                i = index(name[len - 3]);
                len -= 1;
            }
        }
        if failures >= 5 {
            return Vec::new();
        }
    }
}

/// CSWNameGen::GetRandomName(race, flags, max) for a first and a last name table
/// (the chargen's : race 6, human; flags 5 a man's "humanm" and "humanl", 6 a
/// woman's "humanf" and "humanl"; max 15): from l = max/3 + rand % (max/3) down, each split
/// k = l.. 2max/3 tried: a first name of at most k letters and a last name of at most max - k
/// the first split giving both is "First Last".
pub fn random_full_name(first: &Ltr, last: &Ltr, max: u8, rand: &mut Rand, filtered: &dyn Fn(&[u8]) -> bool) -> Vec<u8> {
    let third = (max / 3) as i32;
    if max == 0 || third == 0 {
        let a = random_name(first, 0, rand, filtered);
        let b = random_name(last, 0, rand, filtered);
        return if a.is_empty() || b.is_empty() { Vec::new() } else { [a, b" ".to_vec(), b].concat() };
    }
    let mut l = third + rand.rand() % third;
    let two_thirds = ((max as u64) << 1) / 3;
    while l > 0 {
        let (mut a, mut b) = (Vec::new(), Vec::new());
        let mut k = l;
        while (k as i64) < two_thirds as i64 {
            a = random_name(first, k as u8, rand, filtered);
            b = random_name(last, max.wrapping_sub(k as u8), rand, filtered);
            if !a.is_empty() && !b.is_empty() {
                break;
            }
            k += 1;
        }
        if !a.is_empty() && !b.is_empty() {
            return [a, b" ".to_vec(), b].concat();
        }
        l -= 1;
    }
    Vec::new()
}


/// CSWNameGen's dispatch table (the constructor's store at +0).
pub const NAME_GEN_VTABLE: u32 = 0x009b_9688;

#[derive(Clone, Debug)]
pub struct NameGen {
    pub loaded: bool,
    pub race: u16,
    pub flags: u8,
    table: Option<Ltr>,
}

impl Default for NameGen {
    fn default() -> NameGen {
        NameGen::new()
    }
}

impl NameGen {
    /// The constructor: no table, race 0, flags 1.
    pub fn new() -> NameGen {
        NameGen { loaded: false, race: 0, flags: 1, table: None }
    }

    /// UnloadNameTable: the flag cleared, the resource released, when it was set.
    pub fn unload(&mut self) {
        if self.loaded {
            self.loaded = false;
            self.table = None;
        }
    }

    /// LoadNameTable: the table `load` finds by the resref, flagged loaded.
    fn load_table(&mut self, name: &[u8], load: &mut dyn FnMut(&[u8]) -> Option<Ltr>) -> bool {
        match load(name) {
            Some(t) => {
                self.table = Some(t);
                self.loaded = true;
                true
            }
            None => false,
        }
    }

    /// GetRandomName(max) over the loaded table (an empty name when none).
    fn name_from_table(&self, max: u8, rand: &mut Rand, filtered: &dyn Fn(&[u8]) -> bool) -> Vec<u8> {
        match &self.table {
            Some(t) => random_name(t, max, rand, filtered),
            None => Vec::new(),
        }
    }

    /// GetRandomName(race, flags, max). The race (0xffff animal, 0 dwarf, 1 elf, 2
    /// gnome, 3 halfling, 4 half-elf: human or elf by the parity of a rand draw, 5 halforc, 6
    /// human; any other: "") and the flags (1 a man's table "<race>m", 2 a woman's "<race>f", 4
    /// the last names "<race>l", 5 and 6 a first and a last name table, any other: "") name the
    /// tables `load` finds. A first and a last table give "First Last" (the limit split as
    /// `random_full_name` does; the engine divides by max / 3, so a limit of 1 or 2 faults in it and
    /// no caller gives one); one table gives a name from it, unless it is the one still loaded
    /// for this race and these flags (the empty name). The animal's has no table: "".
    pub fn random_name(&mut self, race: u16, flags: u8, max: u8, rand: &mut Rand, load: &mut dyn FnMut(&[u8]) -> Option<Ltr>, filtered: &dyn Fn(&[u8]) -> bool) -> Vec<u8> {
        let race_name: &[u8] = match race {
            0xffff => b"animal",
            0 => b"dwarf",
            1 => b"elf",
            2 => b"gnome",
            3 => b"halfling",
            4 => {
                if rand.rand() & 1 == 0 {
                    b"human"
                } else {
                    b"elf"
                }
            }
            5 => b"halforc",
            6 => b"human",
            _ => return Vec::new(),
        };
        let named = |suffix: u8| [race_name, &[suffix][..]].concat();
        let (mut first, mut last) = (Vec::new(), Vec::new());
        let mut both = false;
        if race != 0xffff {
            match flags {
                1 => first = named(b'm'),
                2 => first = named(b'f'),
                4 => last = named(b'l'),
                _ => {
                    if flags & 1 != 0 && flags & 2 != 0 {
                        return Vec::new();
                    }
                    if flags & 1 != 0 {
                        first = named(b'm');
                    } else if flags & 2 != 0 {
                        first = named(b'f');
                    }
                    if flags & 4 != 0 {
                        last = named(b'l');
                    }
                    if first.is_empty() || last.is_empty() {
                        return Vec::new();
                    }
                    both = true;
                }
            }
        }
        if !both {
            return self.single(race, flags, max, &first, &last, rand, load, filtered);
        }
        self.unload();
        let join = |a: Vec<u8>, b: Vec<u8>| if !a.is_empty() && !b.is_empty() { [a, b" ".to_vec(), b].concat() } else { Vec::new() };
        if max == 0 {
            if !self.load_table(&first, load) {
                return Vec::new();
            }
            let a = self.name_from_table(0, rand, filtered);
            self.unload();
            if !self.load_table(&last, load) {
                return Vec::new();
            }
            let b = self.name_from_table(0, rand, filtered);
            self.unload();
            return join(a, b);
        }
        let third = (max / 3) as i32;
        // the game's idiv by max / 3: a fault for a limit of 1 or 2 (never given).
        if third == 0 {
            return Vec::new();
        }
        let two_thirds = ((max as u64) << 1) / 3;
        let (mut a, mut b) = (Vec::new(), Vec::new());
        let mut l = third + rand.rand() % third;
        while l > 0 {
            let mut k = l;
            while (k as i64) < two_thirds as i64 {
                if !self.load_table(&first, load) {
                    return Vec::new();
                }
                a = self.name_from_table(k as u8, rand, filtered);
                self.unload();
                if !self.load_table(&last, load) {
                    return Vec::new();
                }
                b = self.name_from_table(max.wrapping_sub(k as u8), rand, filtered);
                self.unload();
                if !a.is_empty() && !b.is_empty() {
                    break;
                }
                k += 1;
            }
            if !a.is_empty() && !b.is_empty() {
                return join(a, b);
            }
            l -= 1;
        }
        Vec::new()
    }

    /// The one-table path: the race and flags the table is loaded for are kept.
    #[allow(clippy::too_many_arguments)]
    fn single(&mut self, race: u16, flags: u8, max: u8, first: &[u8], last: &[u8], rand: &mut Rand, load: &mut dyn FnMut(&[u8]) -> Option<Ltr>, filtered: &dyn Fn(&[u8]) -> bool) -> Vec<u8> {
        if self.loaded && self.race == race && self.flags == flags & 0xfb {
            return Vec::new();
        }
        self.unload();
        let table = if !first.is_empty() {
            first
        } else if !last.is_empty() {
            last
        } else {
            return Vec::new();
        };
        if !self.load_table(table, load) {
            return Vec::new();
        }
        self.race = race;
        self.flags = flags & 0xfb;
        self.name_from_table(max, rand, filtered)
    }
}

// --- The attributes screen ------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PointBuy {
    pub values: [i32; 6],
    pub points: i32,
}

pub const POINT_BUY_ORDER: [usize; 6] = [0, 1, 2, 4, 3, 5];

/// Why a step of the point buy didn't happen: the game's message box strrefs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// 0xa4c4: an ability can't go below 8.
    AtMinimum,
    /// 0xa4c5: or above 18.
    AtMaximum,
    /// 0xbe59: OK with points left.
    PointsLeft,
}

impl Refused {
    pub fn strref(self) -> u32 {
        match self {
            Refused::AtMinimum => 0xa4c4,
            Refused::AtMaximum => 0xa4c5,
            Refused::PointsLeft => 0xbe59,
        }
    }
}

impl PointBuy {
    /// The constructor: the stats' base abilities and points.
    pub fn new(s: &Stats) -> PointBuy {
        PointBuy { values: POINT_BUY_ORDER.map(|i| s.base[i] as i32), points: s.ability_points as i32 }
    }

    /// : raising from `v` costs 1 below 14, 2 at 14-15, 3 from 16.
    pub fn cost(v: i32) -> i32 {
        if v < 14 {
            1
        } else if v < 16 {
            2
        } else {
            3
        }
    }

    /// : lowering from `v` gives back 1 at 9-14, 2 at 15-16, 3 from 17 (0 below 9
    /// as negative costs).
    pub fn refund(v: i32) -> i32 {
        if (9..15).contains(&v) {
            -1
        } else if (15..=16).contains(&v) {
            -2
        } else if v < 17 {
            0
        } else {
            -3
        }
    }

    /// : one more if the points allow (the message at 18).
    pub fn raise(&mut self, i: usize) -> Result<(), Refused> {
        if self.points <= 0 {
            return Ok(());
        }
        let v = self.values[i];
        if v == 18 {
            return Err(Refused::AtMaximum);
        }
        let c = PointBuy::cost(v);
        if self.points - c >= 0 && v < 18 {
            self.points -= c;
            self.values[i] += 1;
        }
        Ok(())
    }

    /// : one less (the message at 8).
    pub fn lower(&mut self, i: usize) -> Result<(), Refused> {
        let v = self.values[i];
        if v == 8 {
            return Err(Refused::AtMinimum);
        }
        if v > 8 {
            self.points -= PointBuy::refund(v);
            self.values[i] -= 1;
        }
        Ok(())
    }

    /// : the class's recommended values, no points left.
    pub fn recommended(&mut self, t: &Tables, s: &Stats) {
        if let (_, Some(c)) = s.last_class(t) {
            let r = c.recommended;
            self.values = [r[0], r[1], r[2], r[4], r[3], r[5]].map(|v| v as i32);
        }
        self.points = 0;
    }

    /// and : with no points left, the values into the stats (STR, CHA
    /// INT, WIS, CON, DEX keeping the armour class) and the stats' points 0.
    pub fn apply(&self, t: &Tables, s: &mut Stats) -> Result<(), Refused> {
        if self.points >= 1 {
            return Err(Refused::PointsLeft);
        }
        let v = self.values.map(|v| v as u8);
        s.set_str(t, v[0]);
        s.set_cha(t, v[5]);
        s.set_int(t, v[4]);
        s.set_wis(t, v[3]);
        s.set_con(t, v[2]);
        s.set_dex(t, v[1], true);
        s.ability_points = 0;
        Ok(())
    }
}

pub fn modifier_text(score: i32) -> String {
    let m = modifier(score as u8) as i32;
    match m {
        0 => "-".to_string(),
        m if m > 0 => format!("+{m}"),
        m => m.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_point_buy_costs_are_the_games() {
        assert_eq!((8..=18).map(PointBuy::cost).collect::<Vec<_>>(), vec![1, 1, 1, 1, 1, 1, 2, 2, 3, 3, 3]);
        assert_eq!((8..=18).map(PointBuy::refund).collect::<Vec<_>>(), vec![0, -1, -1, -1, -1, -1, -1, -2, -2, -3, -3]);
        // From 8, 30 points buy 14 and 14 (12 points), then 16 (4 + 2 + 2 = 8)...
        let mut p = PointBuy { values: [8; 6], points: 30 };
        for _ in 0..6 {
            p.raise(0).unwrap();
        }
        assert_eq!((p.values[0], p.points), (14, 24));
        p.raise(0).unwrap();
        assert_eq!((p.values[0], p.points), (15, 22));
        p.lower(0).unwrap();
        assert_eq!((p.values[0], p.points), (14, 24));
        assert_eq!(p.lower(1), Err(Refused::AtMinimum));
    }

    /// A name table of `n` letters whose every row is the uniform cumulative distribution.
    fn tiny_ltr(n: usize) -> Ltr {
        let mut data = b"LTR V1.0".to_vec();
        data.push(n as u8);
        let row: Vec<f32> = (1..=n).map(|i| i as f32 / n as f32).collect();
        let rows = 3 + 3 * n + 3 * n * n;
        for _ in 0..rows {
            for v in &row {
                data.extend_from_slice(&v.to_le_bytes());
            }
        }
        Ltr::parse(&data).expect("a table")
    }

    #[test]
    fn name_gen_0x942c80_tables_and_the_loaded_table() {
        let table = tiny_ltr(3);
        let asked = std::cell::RefCell::new(Vec::<Vec<u8>>::new());
        let mut load = |n: &[u8]| {
            asked.borrow_mut().push(n.to_vec());
            Some(table.clone())
        };
        let none = |_: &[u8]| false;
        let mut g = NameGen::new();
        assert_eq!((g.loaded, g.race, g.flags), (false, 0, 1));
        let mut rand = Rand(5);
        // No table for the animal, a race past the human, both sex bits or no bit.
        for (race, flags) in [(0xffffu16, 1u8), (7, 1), (6, 3), (6, 0), (6, 8), (6, 9), (6, 12)] {
            assert!(g.random_name(race, flags, 0, &mut rand, &mut load, &none).is_empty(), "{race} {flags}");
        }
        assert!(asked.borrow().is_empty());
        assert_eq!(rand.0, 5, "no draw");
        // One table: a man's, loaded and kept; the same call again: "", nothing loaded.
        let name = g.random_name(6, 1, 0, &mut rand, &mut load, &none);
        assert!(!name.is_empty());
        assert_eq!((g.loaded, g.race, g.flags), (true, 6, 1));
        assert_eq!(asked.borrow().as_slice(), [b"humanm".to_vec()]);
        assert!(g.random_name(6, 1, 0, &mut rand, &mut load, &none).is_empty());
        assert_eq!(asked.borrow().len(), 1);
        // The last-name bit is not kept: flags 5 is not 1, but 4 alone is "humanl" for its own flags (4 & 0xfb = 0).
        assert!(!g.random_name(6, 2, 0, &mut rand, &mut load, &none).is_empty());
        assert_eq!(asked.borrow().last().unwrap().as_slice(), b"humanf");
        assert_eq!(g.flags, 2);
        // A first and a last name: both tables, unloaded after, the race and flags kept as they were.
        asked.borrow_mut().clear();
        let full = g.random_name(6, 5, 0, &mut rand, &mut load, &none);
        assert!(full.contains(&b' '));
        assert_eq!(asked.borrow().as_slice(), [b"humanm".to_vec(), b"humanl".to_vec()]);
        assert_eq!((g.loaded, g.race, g.flags), (false, 6, 2));
        // Half-elves draw a coin first: an even draw is human, an odd one elf (the table "elfl" here).
        asked.borrow_mut().clear();
        let mut probe = Rand(11);
        let coin = probe.rand() & 1;
        let mut g = NameGen::new();
        g.random_name(4, 4, 0, &mut Rand(11), &mut load, &none);
        assert_eq!(asked.borrow().as_slice(), [if coin == 0 { b"humanl".to_vec() } else { b"elfl".to_vec() }]);
        // A table that isn't there: "", nothing kept.
        let mut g = NameGen::new();
        assert!(g.random_name(6, 1, 0, &mut Rand(1), &mut |_: &[u8]| None, &none).is_empty());
        assert_eq!((g.loaded, g.race, g.flags), (false, 0, 1));
    }

    /// pushes 0: a name NameFilter.2da lists is drawn again without the limit.
    #[test]
    fn name_filter_redraw_drops_the_limit_0x942360() {
        let t = tiny_ltr(5);
        let mut longer = 0;
        for seed in 1..300u32 {
            let mut after_first = Rand(seed);
            random_name(&t, 4, &mut after_first, &|_| false);
            let mut unlimited_rand = after_first.clone();
            let expected = random_name(&t, 0, &mut unlimited_rand, &|_| false);
            longer += (expected.len() > 4) as u32;
            let calls = std::cell::Cell::new(0);
            let mut rand = Rand(seed);
            let got = random_name(&t, 4, &mut rand, &|_| {
                calls.set(calls.get() + 1);
                calls.get() == 1
            });
            assert_eq!((got, rand.0), (expected, unlimited_rand.0), "seed {seed}");
        }
        assert!(longer > 20, "{longer} redraws over the limit: the test sees the difference");
    }

    #[test]
    fn modifiers_round_down() {
        assert_eq!([7, 8, 9, 10, 11, 18].map(modifier), [-2, -1, -1, 0, 0, 4]);
        assert_eq!(modifier_text(14), "+2");
        assert_eq!(modifier_text(10), "-");
        assert_eq!(modifier_text(8), "-1");
    }

    #[test]
    fn cantina_brawler_registered_last_in_menu_and_eligible_for_baodur_and_exile() {
        let feat_2da = concat!(
            "2DA V2.0\n\n",
            "  Label Name Description Icon MinCharLevel MinAttackBonus MinSTR MinDEX MinINT MinWIS MinSpellLvl PrereqFeat1 PrereqFeat2 GainMultiple AllClassesCanUse Category MaxCR SpellId Successor UsesPerDay MasterFeat TargetSelf OrReqFeat0 OrReqFeat1 OrReqFeat2 OrReqFeat3 OrReqFeat4 ReqSkill HostileFeat JGD_List JGD_Granted JGD_PC_Granted JGD_Recom TEC_List TEC_Granted TEC_PC_Granted TEC_Recom DRC_List DRC_Granted DRC_PC_Granted DRC_Recom HANDMAIDEN BAODUR HANHARR HK47 G0T0 ATTON KREIA\n",
            "0 TOUGHNESS 100 101 if_toughn01 1 0 0 0 0 0 0 **** **** 0 1 0 0 **** **** 0 **** 0 **** **** **** **** **** **** 0 1 0 0 1 0 0 0 1 1 0 0 1 0 0 0 0 0 0 0\n",
            "1 IMP_TOUGH 102 103 if_toughn02 1 0 0 0 0 0 0 0 **** 0 1 0 0 **** **** 0 **** 0 **** **** **** **** **** **** 0 1 0 0 2 0 0 0 2 1 0 0 2 0 0 0 0 0 0 0\n",
            "2 CONDITION 104 105 if_cond01 1 0 0 0 0 0 0 **** **** 0 1 0 0 **** **** 0 **** 0 **** **** **** **** **** **** 0 1 0 0 3 0 0 0 3 4 0 0 **** 0 0 0 0 0 0 0\n",
        );
        let classes_2da = concat!(
            "2DA V2.0\n\n",
            "  Label Name Lower Plural Description Icon HitDie ForceDie AttackBonusTable FeatsTable SavingThrowTable SkillsTable FeatGain PlayerClass SpellCaster PrimaryAbil Str Dex Con Int Wis Cha\n",
            "0 JGD 10 10 10 11 ic 10 4 bab JGD sav sk JGD 1 1 STR 14 12 14 10 12 10\n",
            "1 TEC 12 12 12 13 ic 8 0 bab TEC sav sk TEC 0 0 INT 14 12 14 16 10 10\n",
            "2 DRC 14 14 14 15 ic 10 0 bab DRC sav sk DRC 0 0 DEX 10 16 14 12 10 10\n",
        );
        let featgain_2da = concat!(
            "2DA V2.0\n\n",
            "  Label JGD_REG JGD_BON TEC_REG TEC_BON DRC_REG DRC_BON\n",
            "0 1 1 0 1 0 1 0\n",
            "1 2 1 0 1 0 1 0\n",
        );
        let bab_2da = "2DA V2.0\n\n  Label BAB\n0 1 1\n1 2 2\n";
        let sav_2da = "2DA V2.0\n\n  Label FortSave WillSave RefSave\n0 1 2 2 2\n1 2 3 3 3\n";
        let skills_2da = "2DA V2.0\n\n  Label Name Description Icon Untrained KeyAbility ArmorCheckPenalty AllClassesCanUse Category MaxCR NPCCanUse DroidCanUse JGD_Class JGD_Reco TEC_Class TEC_Reco DRC_Class DRC_Reco\n0 Comp 20 21 ic 1 INT 0 1 0 0 1 1 1 1 1 1 1 1\n";
        let races_2da = "2DA V2.0\n\n  Label Name ConverName ConverNameLower NamePlural Description STRAdjust DEXAdjust INTAdjust CHAAdjust WISAdjust CONAdjust Endurance Age Appearance\n0 Human 30 30 30 30 31 0 0 0 0 0 0 0 25 6\n";
        let master_2da = "2DA V2.0\n\n  Label STRREF DESCRIPTION ICON\n0 1 2 ic\n";
        let spells_2da = "2DA V2.0\n\n  Label Name SpellDesc IconResRef ForcePoints GoodEvil UserType\n0 1 2 ic 0 N 1\n";

        let read = |name: &str| -> Option<Vec<u8>> {
            let text = match name.to_ascii_lowercase().as_str() {
                "feat" => feat_2da,
                "classes" => classes_2da,
                "featgain" => featgain_2da,
                "bab" => bab_2da,
                "sav" => sav_2da,
                "skills" => skills_2da,
                "racialtypes" => races_2da,
                "masterfeats" => master_2da,
                "spells" => spells_2da,
                _ => return None,
            };
            Some(text.as_bytes().to_vec())
        };

        let t = Tables::load(read).expect("synthetic tables");
        let brawler_id = tsl_rules::combat::FEAT_CANTINA_BRAWLER;
        let bf = t.feat(brawler_id).expect("Cantina Brawler must be defined");
        assert_eq!(bf.name, tsl_rules::combat::STRREF_CANTINA_BRAWLER_NAME as i32);
        assert_eq!(bf.description, tsl_rules::combat::STRREF_CANTINA_BRAWLER_DESC as i32);
        assert_eq!(&bf.icon[..15], b"pr_feat_brawler");
        assert_eq!(bf.prereqs, [0xffff, 0xffff]);
        assert_eq!(bf.npcs[1], 0, "Bao-Dur NPC column must NOT forbid Cantina Brawler");

        // Strictly last in tier 0 of tiered_feats (Cantina Brawler, followed by teachable Tactical Precognition).
        let tactical_id = tsl_rules::combat::FEAT_TACTICAL_INSIGHT;
        let tf = t.feat(tactical_id).expect("Tactical Precognition must be defined");
        assert_eq!(tf.name, tsl_rules::combat::STRREF_TACTICAL_INSIGHT_NAME as i32);
        assert_eq!(tf.description, tsl_rules::combat::STRREF_TACTICAL_INSIGHT_DESC as i32);
        assert_eq!(&tf.icon[..9], b"ip_precog");
        assert_eq!(tf.prereqs, [0xffff, 0xffff]);
        assert_eq!(tf.flags & 0x02, 0, "Tactical Precognition must NOT set AllClassesCanUse");

        let tiered = tiered_feats(&t);
        let tier0: Vec<u16> = tiered.iter().copied().take_while(|&id| t.feat(id).is_some_and(|f| f.prereqs[0] == 0xffff)).collect();
        assert_eq!(
            &tier0[tier0.len() - 2..],
            &[brawler_id, tactical_id],
            "Cantina Brawler and Tactical Precognition must sit at the end of tier 0: {tier0:?}"
        );

        // Bao-Dur (tag = "baodur", class 1 = Tech Specialist `TEC`) sees Cantina Brawler strictly
        // at the very end of the Level-Up Feats chart and can pick + accept it immediately, while
        // Mikal's teachable Tactical Precognition NEVER appears in Level-Up menus!
        let mut baodur = Stats::new(&t);
        baodur.tag = b"baodur".to_vec();
        baodur.classes[0] = ClassSlot { class: 1, level: 1 };
        let mut picker = FeatPicker::new_for(&t, &mut baodur, false, true);
        assert_eq!(picker.chart.last().copied(), Some([brawler_id, 0xffff, 0xffff]), "Cantina Brawler must be last row in Bao-Dur's Level-Up Feats menu");
        assert!(!picker.chart.iter().any(|r| r[0] == tactical_id), "Tactical Precognition must NOT appear in level-up menu");
        assert_eq!(picker.state(tactical_id), FeatState::Unavailable, "Tactical Precognition must NOT be pickable on level-up");
        assert_eq!(picker.state(brawler_id), FeatState::Available, "Bao-Dur must be eligible to pick Cantina Brawler");
        let rec = baodur.recommended_feats(&t, 1, true, false);
        assert!(!rec.contains(&brawler_id), "Auto-Level-Up recommendations must not be hijacked");
        assert!(!rec.contains(&tactical_id), "Auto-Level-Up must never pick Tactical Precognition");
        picker.toggle(&t, &baodur, brawler_id, &|f| format!("{f:05}").into_bytes()).expect("Bao-Dur picks Cantina Brawler");
        assert_eq!(picker.state(brawler_id), FeatState::Picked);
        picker.accept(&mut baodur).expect("accept level-up feat");
        assert!(baodur.has_feat(brawler_id));

        // Exile (Jedi Guardian `JGD`) is also eligible for Cantina Brawler, NEVER offered Tactical Precognition on level-up.
        let mut exile = Stats::new(&t);
        exile.classes[0] = ClassSlot { class: 0, level: 1 };
        let exile_picker = FeatPicker::new_for(&t, &mut exile, false, true);
        assert_eq!(exile_picker.chart.last().copied(), Some([brawler_id, 0xffff, 0xffff]));
        assert_eq!(exile_picker.state(brawler_id), FeatState::Available);
        assert!(!exile_picker.chart.iter().any(|r| r[0] == tactical_id));
        assert_eq!(exile_picker.state(tactical_id), FeatState::Unavailable);

        // Droid (`DRC`) is NOT offered Cantina Brawler or Tactical Precognition.
        let mut droid = Stats::new(&t);
        droid.classes[0] = ClassSlot { class: 2, level: 1 };
        let droid_picker = FeatPicker::new_for(&t, &mut droid, false, true);
        assert!(!droid_picker.chart.iter().any(|r| r[0] == brawler_id));
        assert!(!droid_picker.chart.iter().any(|r| r[0] == tactical_id));
        assert_eq!(droid_picker.state(brawler_id), FeatState::Unavailable);
        assert_eq!(droid_picker.state(tactical_id), FeatState::Unavailable);

        // Server-side RuleTables & LevelRules agree with client Tables (parity check).
        let rt = crate::tables::RuleTables::load(read);
        assert_eq!(rt.feats.len(), t.feats.feats.len());
        assert!(rt.feats[brawler_id as usize].defined);
        assert!(rt.feats[tactical_id as usize].defined);
        assert_eq!(rt.level_rules.as_ref().unwrap().feats.len(), rt.feats.len());
    }
}
