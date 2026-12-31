//! CSWRules' tables (`g_pRules`) as its constructor loads them from the 2DAs, as far
//! as the rules (tsl-rules) read them: the feats (LoadFeatInfo), classes and their per-level
//! skill and armor class tables (LoadClassInfo and CSWClass::Load*), races (LoadRaceInfo)
//! skills (LoadSkillInfo), spells (CSWSpellArray::Load), base items (CSWBaseItemArray::Load)
//! the experience table (EXPTABLE), the difficulty options (LoadDifficultyInfo), and the two
//! 2DAs the rules read cell by cell (autobalance.2da and forceadjust.2da, CTwoDimArrays').
//!
//! C2DA::GetINTEntry writes its out-value even when it reports the cell missing (the default
//! or 0 for an empty text cell); where the game stores the out-value regardless, the value
//! carried over from the previous read is kept the same way (`Reads::last`).

use crate::c2da::C2da;

/// A feat (CSWFeat, 0x50 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FeatDef {
    /// Bit 4 : its name cell was found.
    pub defined: bool,
    /// : Category, the talent category the AI's choice matches (stored for a defined feat
    /// only; the others keep the constructor's 0) and : MaxCR, the rank it is chosen by.
    pub category: i32,
    pub max_cr: i32,
    /// feat.2da's "Exclusion" cell, as reads it from the table when the talent
    /// choice asks whether the feat is included: found and not 0 excludes it.
    pub excluded: bool,
    /// : UsesPerDay (0 none).
    pub uses_per_day: u8,
}

/// A class skill entry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClassSkill {
    /// +0: the skill (its row in skills.2da).
    pub skill: u16,
    /// +4: the class's "<table>_Class" cell (1: a class skill).
    pub value: i32,
    /// +8: the "<table>_Reco" cell, -1 when missing.
    pub recommended: i32,
}

/// A class (CSWClass, 0x238 bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassDef {
    /// Per-level tables, indexed by level (1-60; index 0 is what the game keeps before the
    /// table: SkillPointBase for the fortitude one, 0 for the others).
    pub attack: [u8; 61],
    pub fort: [u8; 61],
    pub will: [u8; 61],
    pub reflex: [u8; 61],
    /// : the natural armor class by level (ACBonus.2da's ArmorClassColumn, rows 0-50)
    /// None when the class has no column.
    pub natural_ac: Option<[i8; 51]>,
    pub skills: Vec<ClassSkill>,
    /// and : the spell gain and spells known tables by level (1-50), both filled
    /// by CSWClass::LoadSpellGainTable for a class whose SpellGainTable is named (the Jedi
    /// classes: JGD, JCN,...; the others stay 0). LoadSpellKnownTable isn't called (every
    /// SpellKnownTable is ****). The DLL's areas check compares them with the game's.
    pub spell_gain: [u8; 61],
    pub spell_known: [u8; 61],
}

/// A race (CSWRace, 0x34 bytes): its ability adjustments, in tsl-rules'
/// Ability order (STR, DEX, CON, INT, WIS, CHA).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RaceDef {
    pub adjustments: [i8; 6],
    /// Favored: the class a multiclass character's experience penalty spares (0xff: none
    /// found; LoadRaceInfo's `Favored` read).
    pub favored: u8,
}

/// A skill (CSWSkill, 0x20 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkillDef {
    /// : 0-5 (STR, DEX, CON, INT, WIS, CHA).
    pub key_ability: i32,
    /// : bit 0 hostile, bit 1 usable untrained, bit 2 armor check penalty, bit 3 every
    /// class may use it, bit 4 an NPC may use it, bit 5 a droid may.
    pub flags: u32,
}

/// A spell (CSWSpell, 0x1a8 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpellDef {
    /// : Category (the talent category the AI's choice matches) and : MaxCR (the
    /// rank it is chosen by), the first two reads of every row.
    pub category: i32,
    pub max_cr: i32,
    /// spells.2da's "Exclusion" cell as reads it (found and not 0 excludes it).
    pub excluded: bool,
    /// : ForcePoints.
    pub force_cost: u8,
    /// : GoodEvil's first letter ('G', 'E', or 0).
    pub side: i8,
    /// : UserType (the value whatever was found).
    pub user_type: u8,
    pub range: u8,
    pub impact_script: [u8; 16],
    pub class_levels: [u8; 10],
    pub conj_time: i32,
    pub cast_anim: u16,
    pub cast_time: i32,
    pub catch_time: i32,
    pub proj: i32,
    pub proj_type: u32,
    pub alt_message: i32,
    pub hostile: bool,
    /// FORCEHOSTILE as AIActionCombat's item cast reads it at run time (C2DA::GetINTEntry into a
    /// local set to 0 first: what GetINTEntry stores, else 0).
    pub force_hostile: i32,
    pub require_mask: u32,
    pub forbid_mask: u32,
}

impl SpellDef {
    /// ImpactScript as a resref (its bytes up to the first 0).
    pub fn impact_script(&self) -> &[u8] {
        let n = self.impact_script.iter().position(|&b| b == 0).unwrap_or(16);
        &self.impact_script[..n]
    }
}

/// CSWSpellArray::Load's CastAnim names (compared as given, no case change) and their numbers;
/// anything else 0.
const CAST_ANIMS: [(&[u8], u16); 12] = [(b"dark", 2), (b"self", 1), (b"up", 3), (b"area", 4), (b"point", 6), (b"touch", 6), (b"throw", 7), (b"jump", 8), (b"monster", 9), (b"fury", 10), (b"monsterfury", 12), (b"crush", 11)];
const PROJ_TYPES: [(&[u8], u32); 10] = [(b"homing", 1), (b"ballistic", 2), (b"highballistic", 3), (b"burst", 9), (b"accelerating", 5), (b"spiral", 6), (b"linked", 7), (b"grenade", 11), (b"bounce", 8), (b"test", 50)];

/// A base item's fields the rules read (CSWBaseItem, 200 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BaseItemDef {
    /// : EquipableSlots (the value whatever was found): 0 for an item that can't be
    /// equipped (grenades, medical supplies: the talent choice reads those from the inventory).
    pub equipable_slots: i32,
    pub wield: u8,
    pub weapon_type: u8,
    pub damage_flags: u32,
    pub model_type: u8,
    pub ranged: u8,
    pub size: u8,
    pub num_dice: u8,
    pub die: u8,
    pub critical_threat: u8,
    pub critical_multiplier: u8,
    pub base_ac: u8,
    /// : AC_Enchant (0xff when the cell isn't found): the armour class type the Armor item
    /// property's effect (48) gives.
    pub ac_enchant: u8,
    pub ammunition_type: u8,
    pub item_type: u8,
    pub dex_bonus: u8,
    pub specialization_feat: u16,
    pub focus_feat: u16,
    pub droid_or_human: u8,
    pub deny_subrace: u32,
    pub required_feats: [u16; 5],
    pub required_feat_count: u8,
}

/// The 2DAs the combat code reads cell by cell (CTwoDimArrays', by the offset of each table's
/// pointer; tsl-combat's `Table` names them).
#[derive(Default)]
pub struct CombatTables {
    /// : iprp_damagecost (Rank, NumDice, Die).
    pub damage_cost: Option<C2da>,
    /// : ammunitiontypes (ShieldHit).
    pub ammunition_types: Option<C2da>,
    /// : difficultyopt (MULTIPLIER).
    pub difficulty_opt: Option<C2da>,
    /// : iprp_monstcost (NumDice, Die).
    pub monster_damage: Option<C2da>,
    pub on_hit: Option<C2da>,
    pub on_hit_duration: Option<C2da>,
    /// : weapondischarge (Shots, Hits, SwitchMask, ShotN).
    pub weapon_discharge: Option<C2da>,
    /// : combatanimations (hits, hitN, by animation row).
    pub combat_animations: Option<C2da>,
    /// : gameeffects (an effect type's row: the immunities that stop it, by column).
    pub game_effects: Option<C2da>,
    /// : appearance (MODELTYPE: the client's sized models).
    pub appearance: Option<C2da>,
    /// The item property cost tables (iprp_costtable's Name column, by row): GetIPRPCostTable.
    pub cost_tables: Vec<Option<C2da>>,
    /// : IPRP_MeleeCost (Value: the Enhancement and AttackBonus item properties' bonus).
    pub melee_cost: Option<C2da>,
    /// : effecticon (IconResRef, Good, Priority, NameStrRef: the icon effect's entry).
    pub effect_icons: Option<C2da>,
    /// : forceshields (Load2DArrays_ForceShields: the Force shield effect's visual and
    /// damage resistance, by row label).
    pub force_shields: Option<C2da>,
    /// : damagehitvisual (VisualEffect, RangedEffect by damage type bit).
    pub damage_visuals: Option<C2da>,
    /// : visualeffects (Type_FD: "F" for a fire-and-forget effect), by row label.
    pub visual_effects: Option<C2da>,
    /// : removefxondeath (EffectType: the effect types a death leaves alone).
    pub remove_fx_on_death: Option<C2da>,
    pub ranges: Option<C2da>,
    /// : droiddischarge.2da (a droid race's prefix for a discharge row: GetWeaponDischargeRow).
    pub droid_discharge: Option<C2da>,
    /// : regeneration.2da (row VALUE: TimePerHP, the HP and FP bases and bonuses; tsl-actions'
    /// heartbeat.rs).
    pub regeneration: Option<C2da>,
}

/// CSWRules' tables.
pub struct RuleTables {
    /// feat.2da's rows (the count, a WORD, is the rows' low 16 bits).
    pub feats: Vec<FeatDef>,
    /// classes.2da (count a byte).
    pub classes: Vec<ClassDef>,
    /// racialtypes.2da (count a byte).
    pub races: Vec<RaceDef>,
    /// skills.2da (count a byte).
    pub skills: Vec<SkillDef>,
    pub spells: Vec<SpellDef>,
    pub base_items: Vec<BaseItemDef>,
    /// : EXPTABLE's XP for rows 0-50.
    pub experience: [u32; 51],
    /// : DiffSettings rows 1-5, columns 0-5 (by index).
    pub difficulty: [[u8; 6]; 5],
    pub autobalance: Option<C2da>,
    pub force_adjust: Option<C2da>,
    pub poison: Option<C2da>,
    pub disease: Option<C2da>,
    /// CTwoDimArrays (IPRP_PC: ExpectedTag) and the ItemValue table GetMinEquipLevel
    /// reads (MAXSINGLEITEMVALUE): what CanEquipItem's limitations ask.
    pub iprp_pc: Option<C2da>,
    pub item_value: Option<C2da>,
    /// CTwoDimArrays (Load2DArrays_PersistentVisualEffect, VFX_Persistent): the rows
    /// CSWSAreaOfEffectObject::LoadAreaEffect reads.
    pub persistent: Option<C2da>,
    /// The GoodCost and EvilCost column indexes Load2DArrays_ForceAdjust cached (
    /// -1 when missing, 0 when the table didn't load).
    pub force_adjust_columns: [i32; 2],
    /// The combat code's tables.
    pub combat: CombatTables,
    /// CSWRules +4..: ranges.2da's PrimaryRange of rows 0-4 and 19 (the constructor
    /// 0 for a cell it didn't find): ComputeSpellRange's P, T, S, M, L and W.
    pub spell_ranges: [f32; 6],
    /// What levelling up reads that the tables above don't keep (tsl-rules' LevelTables;
    /// levelup_view.rs): the classes, feats and spells as rules_load.rs fills them. None when
    /// one of the three didn't load.
    pub level_rules: Option<LevelRules>,
}

/// CSWRules' classes, feats and spells as their loaders fill them (rules_load.rs), for the
/// level-up code.
pub struct LevelRules {
    pub classes: Vec<crate::rules_load::Class>,
    pub feats: Vec<crate::rules_load::Feat>,
    pub spells: Vec<crate::rules_load::Spell>,
}

impl LevelRules {
    /// LoadFeatInfo, LoadClassInfo and CSWSpellArray::Load over the 2DAs `read` gives.
    pub fn load(read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Option<LevelRules> {
        use crate::rules_load::{Files, load_classes, load_feats, load_spells};
        let mut src = Files(|name: &str| read(name));
        let feats = load_feats(&mut src).ok()?;
        let defined = |id: u16| feats.feats.get(id as usize).is_some_and(|f| f.defined());
        let classes = load_classes(&mut src, &defined).ok()?;
        let spells = load_spells(&mut src).ok()?;
        Some(LevelRules { classes, feats: feats.feats, spells })
    }
}

/// A table's reads, with the out-value the game's local keeps between them.
struct Reads<'a> {
    table: Option<&'a C2da>,
    last: i32,
}

impl<'a> Reads<'a> {
    fn new(table: Option<&'a C2da>) -> Reads<'a> {
        Reads { table, last: 0 }
    }

    fn rows(&self) -> i32 {
        self.table.map_or(0, |t| t.rows())
    }

    /// GetINTEntry(row, column name): whether found; `last` takes the value it stores.
    fn int(&mut self, row: i32, column: &[u8]) -> bool {
        let Some(t) = self.table else { return false };
        let (value, found) = t.int_entry(row, column);
        if let Some(v) = value {
            self.last = v;
        }
        found
    }

    /// GetINTEntry(row, column index).
    fn int_at(&mut self, row: i32, column: i32) -> bool {
        let Some(t) = self.table else { return false };
        let (value, found) = t.int_entry_at(row, column);
        if let Some(v) = value {
            self.last = v;
        }
        found
    }

    /// GetCExoStringEntry(row, column): the text and whether found.
    fn string(&self, row: i32, column: &[u8]) -> (Vec<u8>, bool) {
        self.table.map_or((Vec::new(), false), |t| t.string_entry(row, column))
    }
}

/// The rows as the game counts them in a byte.
fn byte_count(rows: i32) -> usize {
    rows as u8 as usize
}

impl RuleTables {
    /// The tables from the 2DAs `read` gives (a 2DA file's bytes by resource name).
    pub fn load(mut read: impl FnMut(&str) -> Option<Vec<u8>>) -> RuleTables {
        let level_rules = LevelRules::load(&mut read);
        let mut table = |name: &str| read(name).and_then(|bytes| C2da::load(&bytes).ok());
        let feat = table("feat");
        let classes = table("classes");
        let races = table("racialtypes");
        let skills = table("skills");
        let spells = table("spells");
        let base_items = table("baseitems");
        let exp = table("exptable");
        let diff = table("diffsettings");
        let autobalance = table("autobalance");
        let force_adjust = table("forceadjust");
        let poison = table("poison");
        let disease = table("disease");
        let iprp_pc = table("iprp_pc");
        let item_value = table("itemvalue");
        let persistent = table("vfx_persistent");
        let ranges = table("ranges");
        let spell_ranges = std::array::from_fn(|i| {
            let row = if i == 5 { 0x13 } else { i as i32 };
            ranges.as_ref().map(|t| t.float_entry(row, b"PrimaryRange")).filter(|f| f.1).map_or(0.0, |f| f.0)
        });
        let class_defs = load_classes(classes.as_ref(), skills.as_ref(), &mut table);
        let force_adjust_columns = force_adjust.as_ref().map_or([0, 0], |t| [t.column_index(b"GoodCost"), t.column_index(b"EvilCost")]);
        let combat = CombatTables {
            damage_cost: table("iprp_damagecost"),
            game_effects: table("gameeffects"),
            damage_visuals: table("damagehitvisual"),
            visual_effects: table("visualeffects"),
            appearance: table("appearance"),
            remove_fx_on_death: table("removefxondeath"),
            cost_tables: {
                let index = table("iprp_costtable");
                let mut tables = Vec::new();
                if let Some(index) = &index {
                    for row in 0..index.rows() {
                        let (name, _) = index.string_entry(row, b"Name");
                        let name = String::from_utf8_lossy(&name).to_string();
                        tables.push(if name.is_empty() || name == "****" { None } else { table(&name) });
                    }
                }
                tables
            },
            melee_cost: table("iprp_meleecost"),
            effect_icons: table("effecticon"),
            force_shields: table("forceshields"),
            ammunition_types: table("ammunitiontypes"),
            difficulty_opt: table("difficultyopt"),
            monster_damage: table("iprp_monstcost"),
            on_hit: table("iprp_onhit"),
            on_hit_duration: table("iprp_onhitdur"),
            weapon_discharge: table("weapondischarge"),
            combat_animations: table("combatanimations"),
            ranges: table("ranges"),
            droid_discharge: table("droiddischarge"),
            regeneration: table("regeneration"),
        };
        RuleTables {
            feats: load_feats(feat.as_ref()),
            classes: class_defs,
            races: load_races(races.as_ref()),
            skills: load_skills(skills.as_ref()),
            spells: load_spells(spells.as_ref()),
            base_items: load_base_items(base_items.as_ref()),
            experience: load_experience(exp.as_ref()),
            difficulty: load_difficulty(diff.as_ref()),
            autobalance,
            force_adjust,
            force_adjust_columns,
            combat,
            poison,
            disease,
            iprp_pc,
            item_value,
            persistent,
            spell_ranges,
            level_rules,
        }
    }

    /// The feat count as CSWRules keeps it.
    pub fn feat_count(&self) -> u16 {
        self.feats.len() as u16
    }
}

/// CSWRules::LoadFeatInfo: feat.2da; a feat is defined when its Name cell is found
/// (the column "Feat" when there's no "Name"); UsesPerDay when found.
fn load_feats(t: Option<&C2da>) -> Vec<FeatDef> {
    let mut r = Reads::new(t);
    let count = r.rows() as u16;
    let name: &[u8] = if t.is_some_and(|t| t.column_index(b"Name") == -1) { b"Feat" } else { b"Name" };
    let mut feats: Vec<FeatDef> = (0..count)
        .map(|row| {
            let row = row as i32;
            let mut feat = FeatDef { defined: r.int(row, name), ..FeatDef::default() };
            if feat.defined {
                // The defined feat's reads in the game's order (the integer cells; the
                // out-value is one local, so a cell that doesn't store keeps what the read
                // before it left): Description, Category, MaxCR,...
                // UsesPerDay.
                r.int(row, b"Description");
                r.int(row, b"Category");
                feat.category = r.last;
                r.int(row, b"MaxCR");
                feat.max_cr = r.last;
                if r.int(row, b"UsesPerDay") {
                    feat.uses_per_day = r.last as u8;
                }
            }
            feat.excluded = excluded(t, row);
            feat
        })
        .collect();
    if count > 0 {
        let brawler_idx = tsl_rules::combat::FEAT_CANTINA_BRAWLER as usize;
        while feats.len() <= brawler_idx {
            feats.push(FeatDef::default());
        }
        feats[brawler_idx] = FeatDef { defined: true, category: 0, max_cr: 0, uses_per_day: 0, excluded: false };

        let tactical_idx = tsl_rules::combat::FEAT_TACTICAL_INSIGHT as usize;
        while feats.len() <= tactical_idx {
            feats.push(FeatDef::default());
        }
        feats[tactical_idx] = FeatDef { defined: true, category: 0, max_cr: 0, uses_per_day: 0, excluded: false };
    }
    feats
}

/// read of a talent's "Exclusion" cell: found and not 0 (its out-value starts at
/// 0, so a hex cell that fails to scan isn't an exclusion).
fn excluded(t: Option<&C2da>, row: i32) -> bool {
    t.is_some_and(|t| {
        let (value, found) = t.int_entry(row, b"Exclusion");
        found && value.unwrap_or(0) != 0
    })
}

/// CSWRules::LoadClassInfo and the CSWClass loaders of the tables it names.
fn load_classes(t: Option<&C2da>, skills: Option<&C2da>, table: &mut impl FnMut(&str) -> Option<C2da>) -> Vec<ClassDef> {
    let r = Reads::new(t);
    let count = byte_count(r.rows());
    (0..count as i32)
        .map(|row| {
            let mut class = ClassDef { attack: [0; 61], fort: [0; 61], will: [0; 61], reflex: [0; 61], natural_ac: None, skills: Vec::new(), spell_gain: [0; 61], spell_known: [0; 61] };
            // SkillPointBase lands where the fortitude table's level 0 would be.
            let mut base = Reads::new(t);
            base.int(row, b"SkillPointBase");
            class.fort[0] = base.last as u8;
            let named = |column: &[u8]| {
                let (text, found) = r.string(row, column);
                found.then(|| String::from_utf8_lossy(&text).into_owned())
            };
            if let Some(name) = named(b"AttackBonusTable") {
                let bab = table(&name);
                let mut t = Reads::new(bab.as_ref());
                // CSWClass::LoadAttackBonusTable: BAB rows 0-59, 0 when missing.
                for level in 0..60 {
                    class.attack[level + 1] = if t.int(level as i32, b"BAB") { t.last as u8 } else { 0 };
                }
            }
            if let Some(name) = named(b"SavingThrowTable") {
                let saves = table(&name);
                let mut t = Reads::new(saves.as_ref());
                // CSWClass::LoadSavingThrowTable: the value whatever was found.
                for level in 0..60 {
                    t.int(level as i32, b"FortSave");
                    class.fort[level + 1] = t.last as u8;
                    t.int(level as i32, b"WillSave");
                    class.will[level + 1] = t.last as u8;
                    t.int(level as i32, b"RefSave");
                    class.reflex[level + 1] = t.last as u8;
                }
            }
            if let Some(name) = named(b"SkillsTable") {
                // CSWClass::LoadSkillsTable: every row of skills.2da.
                let mut t = Reads::new(skills);
                let (class_column, reco_column) = (format!("{name}_Class"), format!("{name}_Reco"));
                let rows = t.rows() as u16;
                class.skills = (0..rows)
                    .map(|skill| {
                        t.int(skill as i32, class_column.as_bytes());
                        let value = t.last;
                        let recommended = if t.int(skill as i32, reco_column.as_bytes()) { t.last } else { -1 };
                        ClassSkill { skill, value, recommended }
                    })
                    .collect();
            }
            if let Some(column) = named(b"ArmorClassColumn") {
                // CSWClass::LoadArmorClassTable: ACBonus.2da rows 0-50, 0 missing.
                let ac = table("acbonus");
                let mut t = Reads::new(ac.as_ref());
                let mut levels = [0i8; 51];
                for (level, at) in levels.iter_mut().enumerate() {
                    *at = if t.int(level as i32, column.as_bytes()) { t.last as i8 } else { 0 };
                }
                class.natural_ac = Some(levels);
            }
            if let Some(name) = named(b"SpellGainTable").filter(|n| !n.is_empty()) {
                // CSWClass::LoadSpellGainTable: the class's table name only says to
                // load, and names ClassPowerGain's column. Rows 0-49 of CLS_SPGN_JEDI are
                // levels 1-50: the spell gain byte is the row's NumSpellLevels; for each of that
                // many spell levels the spells known byte is the row's cell in the class's
                // column of ClassPowerGain (0xff where the row hasn't it). One out-value local
                // serves both reads.
                let gain = table("cls_spgn_jedi");
                let power = table("classpowergain");
                let mut g = Reads::new(gain.as_ref());
                let mut p = Reads::new(power.as_ref());
                for row in 0..50 {
                    g.int(row as i32, b"NumSpellLevels");
                    p.last = g.last;
                    let n = g.last as u8;
                    class.spell_gain[row + 1] = n;
                    for _ in 0..n {
                        let found = p.int(row as i32, name.as_bytes());
                        g.last = p.last;
                        class.spell_known[row + 1] = if found { p.last as u8 } else { 0xff };
                    }
                }
            }
            class
        })
        .collect()
}

/// CSWRules::LoadRaceInfo: the adjustments, the value whatever was found (carried
/// from Favored and PlayerRace's reads before them).
fn load_races(t: Option<&C2da>) -> Vec<RaceDef> {
    let mut r = Reads::new(t);
    let count = byte_count(r.rows());
    (0..count as i32)
        .map(|row| {
            let favored = if r.int(row, b"Favored") { r.last as u8 } else { 0xff };
            r.int(row, b"PlayerRace");
            // Read in this order, stored by tsl-rules' Ability order.
            let mut adjustments = [0i8; 6];
            for (column, ability) in [(&b"STRAdjust"[..], 0), (b"DEXAdjust", 1), (b"INTAdjust", 3), (b"CHAAdjust", 5), (b"WISAdjust", 4), (b"CONAdjust", 2)] {
                r.int(row, column);
                adjustments[ability] = r.last as i8;
            }
            RaceDef { adjustments, favored }
        })
        .collect()
}

/// CSWRules::LoadSkillInfo: Untrained (bit 1), KeyAbility, ArmorCheckPenalty (bit
/// 2), AllClassesCanUse (bit 3).
fn load_skills(t: Option<&C2da>) -> Vec<SkillDef> {
    let mut r = Reads::new(t);
    let count = byte_count(r.rows());
    (0..count as i32)
        .map(|row| {
            r.int(row, b"Name");
            r.int(row, b"Description");
            let mut flags = 0u32;
            r.int(row, b"Untrained");
            flags |= (r.last as u32 & 1) << 1;
            let (key, _) = r.string(row, b"KeyAbility");
            let key_ability = match &key[..] {
                b"STR" => 0,
                b"DEX" => 1,
                b"CON" => 2,
                b"INT" => 3,
                b"WIS" => 4,
                b"CHA" => 5,
                _ => 0,
            };
            r.int(row, b"ArmorCheckPenalty");
            flags |= (r.last as u32 & 1) << 2;
            r.int(row, b"AllClassesCanUse");
            flags |= (r.last as u32 & 1) << 3;
            // Then Category and MaxCR, and the last three flags: HostileSkill (bit 0),
            // NPCCanUse (bit 4) and DroidCanUse (bit 5), which the automatic level up reads.
            r.int(row, b"Category");
            r.int(row, b"MaxCR");
            r.int(row, b"HostileSkill");
            flags |= r.last as u32 & 1;
            r.int(row, b"NPCCanUse");
            flags |= (r.last as u32 & 1) << 4;
            r.int(row, b"DroidCanUse");
            flags |= (r.last as u32 & 1) << 5;
            SkillDef { key_ability, flags }
        })
        .collect()
}

/// Every integer cell goes through one out-value (the loader's local at), and an
/// empty cell stores 0 into it (GetINTEntry zeroes it before the packed tables' sscanf; the
/// text tables' empty cell is 0), so Category and MaxCR of a row with an empty cell are 0, not
/// the previous row's. The only cell that leaves the out-value alone is a "0x" one that fails to
/// scan, which then keeps the previous read's value - the previous row's last read for
/// Category. The integer reads below are the loader's in order, so that carry-over is the
/// game's; the loader's other writes to the local (the CastAnim, Proj, ProjSpwnPoint and
/// ProjOrientation name-to-number steps) aren't mirrored, since they could matter only after a
/// failed hex scan.
fn load_spells(t: Option<&C2da>) -> Vec<SpellDef> {
    let mut r = Reads::new(t);
    let count = r.rows().max(0);
    (0..count)
        .map(|row| {
            r.int(row, b"Category");
            let category = r.last;
            r.int(row, b"MaxCR");
            let max_cr = r.last;
            r.int(row, b"Name");
            r.int(row, b"ForcePoints");
            let force_cost = r.last as u8;
            let (side, _) = r.string(row, b"GoodEvil");
            r.int(row, b"SpellDesc");
            let (range, _) = r.string(row, b"Range");
            r.int(row, b"TargetType");
            let (script, _) = r.string(row, b"ImpactScript");
            let mut impact_script = [0u8; 16];
            for (to, from) in impact_script.iter_mut().zip(script.iter().take_while(|&&b| b != 0)) {
                *to = *from;
            }
            let mut class_levels = [0xffu8; 10];
            for (i, column) in [&b"Guardian"[..], b"Consular", b"Sentinel", b"Inate", b"WeapMstr", b"JediMaster", b"Watchman", b"Marauder", b"SithLord", b"Assassin"].into_iter().enumerate() {
                if r.int(row, column) {
                    class_levels[i] = r.last as u8;
                }
            }
            r.int(row, b"ConjTime");
            let conj_time = r.last;
            r.int(row, b"CastTime");
            let cast_time = r.last;
            let (anim, _) = r.string(row, b"CastAnim");
            let cast_anim = CAST_ANIMS.iter().find(|(name, _)| *name == &anim[..]).map_or(0, |a| a.1);
            r.int(row, b"CatchTime");
            let catch_time = r.last;
            // The Force alignment flags: each priority is read when its flag cell was found.
            for (flag, priority) in [(&b"FORCEFRIENDLY"[..], b"FORCEPRIORITY"), (b"FORCEHOSTILE", b"FORCEPRIORITY"), (b"FORCEPASSIVE", b"FORCEPRIORITY")] {
                if r.int(row, flag) {
                    r.int(row, priority);
                }
            }
            r.int(row, b"Counter2");
            r.int(row, b"Proj");
            let proj = r.last;
            // Proj 0: the default model and ProjType 1, the projectile columns skipped.
            let proj_type = if proj == 0 {
                1
            } else {
                let (name, _) = r.string(row, b"ProjType");
                let name = name.to_ascii_lowercase();
                PROJ_TYPES.iter().find(|(n, _)| *n == &name[..]).map_or(0, |p| p.1)
            };
            r.int(row, b"UserType");
            let user_type = r.last as u8;
            r.int(row, b"AltMessage");
            let alt_message = r.last;
            r.int(row, b"HostileSetting");
            let hostile = r.last != 0;
            for column in [&b"FeatID"[..], b"Exclusion"] {
                r.int(row, column);
            }
            r.int(row, b"RequireItemMask");
            let require_mask = r.last as u32;
            r.int(row, b"ForbidItemMask");
            let forbid_mask = r.last as u32;
            for column in [&b"ItemTargeting"[..], b"FormMask"] {
                r.int(row, column);
            }
            SpellDef {
                category,
                max_cr,
                excluded: excluded(t, row),
                force_cost,
                side: side.first().copied().unwrap_or(0) as i8,
                user_type,
                range: range.first().copied().unwrap_or(0),
                impact_script,
                class_levels,
                conj_time,
                cast_anim,
                cast_time,
                catch_time,
                proj,
                proj_type,
                alt_message,
                hostile,
                force_hostile: t.and_then(|t| t.int_entry(row, b"FORCEHOSTILE").0).unwrap_or(0),
                require_mask,
                forbid_mask,
            }
        })
        .collect()
}

/// CSWBaseItemArray::Load: the rules' fields, in its read order.
fn load_base_items(t: Option<&C2da>) -> Vec<BaseItemDef> {
    let mut r = Reads::new(t);
    let count = r.rows().max(0);
    (0..count)
        .map(|row| {
            let mut b = BaseItemDef { dex_bonus: 0xff, ..BaseItemDef::default() };
            r.int(row, b"Name");
            r.int(row, b"EquipableSlots");
            b.equipable_slots = r.last;
            r.int(row, b"CanRotateIcon");
            r.int(row, b"ModelType");
            b.model_type = r.last as u8;
            r.int(row, b"Container");
            r.int(row, b"WeaponWield");
            b.wield = r.last as u8;
            r.int(row, b"WeaponType");
            b.weapon_type = r.last as u8;
            r.int(row, b"DamageFlags");
            b.damage_flags = r.last as u32;
            r.int(row, b"WeaponSize");
            b.size = r.last as u8;
            b.ranged = if r.int(row, b"RangedWeapon") { r.last as u8 } else { 0 };
            r.int(row, b"MinRange");
            r.int(row, b"MaxRange");
            r.int(row, b"NumDice");
            b.num_dice = r.last as u8;
            r.int(row, b"DieToRoll");
            b.die = r.last as u8;
            r.int(row, b"CritThreat");
            b.critical_threat = r.last as u8;
            r.int(row, b"CritHitMult");
            b.critical_multiplier = r.last as u8;
            for column in [&b"Stacking"[..], b"Description", b"InvSoundType", b"MaxProps", b"MinProps", b"PropColumn", b"ArmorCheckPen", b"ChargesStarting", b"BaseItemStatRef", b"StorePanel", b"StorePanelSort", b"RotateOnGround", b"TenthLBS"] {
                r.int(row, column);
            }
            r.int(row, b"BaseAC");
            b.base_ac = r.last as u8;
            b.ac_enchant = if r.int(row, b"AC_Enchant") { r.last as u8 } else { 0xff };
            // AmmunitionType and ItemType are stored whatever was found; both columns are in
            // every baseitems.2da, so an empty cell stores 0 and the read order can't show.
            r.int(row, b"AmmunitionType");
            b.ammunition_type = r.last as u8;
            r.int(row, b"ItemType");
            b.item_type = r.last as u8;
            if !r.int(row, b"DroidOrHuman") {
                r.last = 0;
            }
            b.droid_or_human = r.last as u8;
            let columns: [&[u8]; 5] = [b"ReqFeat0", b"ReqFeat1", b"ReqFeat2", b"ReqFeat3", b"ReqFeat4"];
            let found = columns.iter().filter(|c| r.int(row, c)).count();
            for column in columns {
                if r.int(row, column) && (b.required_feat_count as usize) < found {
                    b.required_feats[b.required_feat_count as usize] = r.last as u16;
                    b.required_feat_count += 1;
                }
            }
            if r.int(row, b"SpecFeat") {
                b.specialization_feat = r.last as u16;
            }
            if r.int(row, b"FocFeat") {
                b.focus_feat = r.last as u16;
            }
            b.deny_subrace = if r.int(row, b"DenySubrace") { r.last as u32 } else { 0 };
            if r.int(row, b"DEXBONUS") {
                b.dex_bonus = r.last as u8;
            }
            b
        })
        .collect()
}

/// The constructor's EXPTABLE loop: XP for rows 0-50 (the value whatever was found).
fn load_experience(t: Option<&C2da>) -> [u32; 51] {
    let mut r = Reads::new(t);
    std::array::from_fn(|row| {
        r.int(row as i32, b"XP");
        r.last as u32
    })
}

/// CSWRules::LoadDifficultyInfo: for each difficulty level (columns 1-5 by index:
/// dmeasy, easy, normal, hardcore, dmplayers) each option (rows 0-5: NoCriticalOnPC...
/// MinHP1), GetINTEntry(row option, column level + 1) as a byte, 0 when not found; stored at
/// + level * 6 + option, which GetDifficultyOption(option, level) reads.
fn load_difficulty(t: Option<&C2da>) -> [[u8; 6]; 5] {
    let mut r = Reads::new(t);
    std::array::from_fn(|level| std::array::from_fn(|option| if r.int_at(option as i32, level as i32 + 1) { r.last as u8 } else { 0 }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A text spells.2da of the columns the loader reads, one row per line in this order.
    fn spells(rows: &[&str]) -> Vec<SpellDef> {
        let file = format!("2DA V2.0

 Category MaxCR Name FormMask
{}", rows.iter().enumerate().map(|(i, r)| format!("{i} {r}
")).collect::<String>());
        let t = C2da::load(file.as_bytes()).unwrap();
        load_spells(Some(&t))
    }

    /// An empty cell stores 0 into the loader's one out-value; only a hex cell that doesn't scan
    /// leaves it alone, and then it holds the read before it - the previous row's last read for
    /// Category (FormMask here), the same row's Category for MaxCR.
    #[test]
    fn category_and_rank_of_empty_and_unreadable_cells() {
        let rows = spells(&["0x1101 6 5 7", "**** 3 5 7", "0xzz 9 5 8", "12 0xzz 5 9"]);
        assert_eq!((rows[0].category, rows[0].max_cr), (0x1101, 6));
        assert_eq!((rows[1].category, rows[1].max_cr), (0, 3), "an empty cell is 0");
        assert_eq!((rows[2].category, rows[2].max_cr), (7, 9), "a hex cell that fails keeps the last read: the row before's FormMask");
        assert_eq!((rows[3].category, rows[3].max_cr), (12, 12), "and MaxCR keeps the row's Category");
    }
}
