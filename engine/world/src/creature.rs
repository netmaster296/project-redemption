//! Modelled: the scripts; ReadStatsFromGff's fields (names, tag, abilities and the modifiers
//! their setters cache, appearance, alignment, colours, faction, the creature flags it sets
//! perception ranges, the classes and their levels, a PC's level-up records, the saving throw
//! bonuses, the hit and Force points and the current ones it works out, the feats, the skill
//! ranks, the spell-like abilities) and the appearance it copies into the creature at the end
//! ReadSpellsFromGff's known Force powers; LoadCreature's own fields; PostProcess's and
//! LoadObjectState's effects, through ApplyEffect with their handlers (effects.rs
//! creature_load.rs). What the loaders work out with the rules (tsl-rules, through
//! rules_view.rs) needs the rules' tables (`Rules::rule_tables`); without them it's flagged
//! (`rules_pending`). Not yet (flagged): the perception list, combat round data, movement
//! rate, spells per day, the inventory's stacking, the activities and animation, PostProcess's
//! faction, the follow info and the object state's variables and actions.

use tsl_rules::Ability;

use crate::effects::{Effect, EffectFields};
use crate::gff::{Reader, Reads};
use crate::item::Item;
use crate::loc::{Loc, Talk};
use crate::object::{Object, ObjectId, resref_of_text, resref_text};
use crate::round::CombatRound;
use crate::rules::{self, Rules, Table};
use crate::rules_view::{RulesServer, RulesView};
use crate::stats::{COMBAT_INFO_HEAD, CombatInfo, CombatNode, FeatUse, LevelStats, RulesStats};

pub const SCRIPTS: [&str; 14] = [
    "ScriptHeartbeat",
    "ScriptOnNotice",
    "ScriptSpellAt",
    "ScriptAttacked",
    "ScriptDamaged",
    "ScriptDisturbed",
    "ScriptEndRound",
    "ScriptDialogue",
    "ScriptSpawn",
    "ScriptRested",
    "ScriptDeath",
    "ScriptUserDefine",
    "ScriptOnBlocked",
    "ScriptEndDialogue",
];

/// The abilities in read order (labels; `CreatureStats::abilities` is in this order).
pub const ABILITIES: [&str; 6] = ["Str", "Dex", "Int", "Wis", "Con", "Cha"];
/// The same abilities as tsl-rules names them.
const ABILITY_OF: [Ability; 6] = [Ability::Str, Ability::Dex, Ability::Int, Ability::Wis, Ability::Con, Ability::Cha];
/// The effect types UpdateAttributesOnEffect acts on.
const ABILITY_INCREASE: u16 = 36;
const ABILITY_DECREASE: u16 = 37;

/// ReadStatsFromGff's failures.
pub const RACE_OUT_OF_RANGE: u32 = 0x5f4;
pub const NO_PERCEPTION_RANGE: u32 = 0x5f5;
pub const NO_CLASSES: u32 = 0x5f6;
/// A class past the rules' classes, or the same class in both slots.
pub const BAD_CLASS: u32 = 0x5f7;
/// No ClassList, and no level in the first class slot.
pub const NO_CLASS_LEVEL: u32 = 0x5f8;

/// : a class's spells per day at a class level ( over the
/// class's tables: levels 1..=50 with a spell gain have their spells known, 0xff counting as 0).
pub fn spells_per_day(tables: &crate::tables::RuleTables, class: u8, level: u8) -> u8 {
    let Some(c) = tables.classes.get(class as usize) else { return 0 };
    let level = level as usize;
    if level == 0 || level > 50 || c.spell_gain[level] == 0 {
        return 0;
    }
    match c.spell_known[level] {
        0xff => 0,
        n => n,
    }
}

/// CSWSCreatureStats' fields ReadStatsFromGff sets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreatureStats {
    pub first_name: Loc,
    pub last_name: Loc,
    /// Lowercased.
    pub conversation: [u8; 16],
    pub interruptable: u32,
    pub description: Loc,
    pub age: u32,
    pub gender: u8,
    pub experience: u32,
    pub is_pc: u32,
    pub faction: u32,
    /// Float bits.
    pub blind_spot: u32,
    pub challenge_rating: u32,
    pub starting_package: u8,
    pub race: u16,
    pub subrace: Vec<u8>,
    pub subrace_index: u8,
    /// In `ABILITIES` order.
    pub abilities: [u8; 6],
    pub natural_ac: u8,
    pub fury_damage_bonus: u8,
    pub ai_state: u16,
    /// Lowercased (CSWSCreature::SetPortrait puts it here).
    pub portrait: [u8; 16],
    pub good_evil: u16,
    pub base_alignment: u16,
    /// Skin, hair, tattoo 1, tattoo 2.
    pub colors: [u8; 4],
    pub appearance_type: u16,
    pub phenotype: u8,
    pub head: u8,
    pub duplicating_head: u8,
    pub use_backup_head: u32,
    pub head_extra: [u8; 2],
    pub deity: Vec<u8>,
    pub will_bonus: u8,
    pub fort_bonus: u8,
    pub ref_bonus: u8,
    /// : ForcePoints (the stats' maximum Force points before the computed parts).
    pub force_points: u16,
    /// What the rules read besides (stats.rs).
    pub rules: RulesStats,
    /// The rate SetMovementRate was last given: MovementRate (a byte), else WalkRate
    /// (an int), as read (7: the appearance's MOVERATE row, which `speeds` holds). 0 as
    /// constructed.
    pub movement_rate: u32,
    /// What SetMovementRate left in the stats (None: not worked out, for want of the tables).
    pub speeds: Option<Speeds>,
    /// The CSWSCombatInfo the stats point at.
    pub combat_info: CombatInfo,
}

/// An entry of the creature's visible list (CExoArrayList of pointers to 8-byte
/// entries): the object's id and the flags byte (+4) AddToVisibleList sets - bit 0 seen, 1
/// heard, 2 (2-3 as a pair), 4; bits 5-7 are what the allocation held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Perceived {
    pub id: u32,
    pub flags: u8,
}

impl Perceived {
    /// The PerceptionData byte SaveCreature writes for it.
    pub fn saved_data(&self) -> u8 {
        let b = self.flags;
        (b & 1) | ((b >> 1) & 1) << 1 | ((b >> 2) & 3) << 2 | ((b >> 4) & 1) << 1
    }
}

/// SetMovementRate's row (rules-reference --stats-rest runs the game's against it over every
/// appearance): rate 7 is the creaturespeed.2da row whose 2DAName (found) equals the appearance's
/// MOVERATE (found), both through CExoString::LowerCase and TypeMatch (strcmp; an empty text
/// equals another); row 0 when the appearance's cell isn't found or no row matches; any other
/// rate is the row. None without the tables.
pub fn movement_rate_row(rate: u32, appearance_type: u16, rules: &dyn Rules) -> Option<i32> {
    if rate != 7 {
        return Some(rate as i32);
    }
    let (name, found) = rules.string(Table::Appearance, appearance_type as i32, "MOVERATE")?;
    if !found {
        return Some(0);
    }
    let want = name.to_ascii_lowercase();
    let rows = rules.rows(Table::CreatureSpeed)?;
    for row in 0..rows {
        let (n, f) = rules.string(Table::CreatureSpeed, row, "2DAName")?;
        if f && n.to_ascii_lowercase() == want {
            return Some(row);
        }
    }
    Some(0)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Speeds {
    pub row: i32,
    pub walk: u32,
    pub run: u32,
    /// Not the game's: a call of this load picked row 1, which set the creature's to
    /// 0xfffd.
    pub immobilized: bool,
}

/// The appearance ReadStatsFromGff copies into its creature at the end (its third argument).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AppearanceBlock {
    pub appearance_type: u16,
    pub phenotype: u8,
    pub gender: u8,
    pub colors: [u8; 4],
    pub head: u8,
    pub head_extra: [u8; 2],
    pub use_backup_head: u32,
    pub duplicating_head: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Creature {
    pub object: Object,
    pub stats: CreatureStats,
    pub appearance: AppearanceBlock,
    pub commandable: u32,
    pub is_destroyable: u32,
    pub is_raiseable: u32,
    pub dead_selectable: u32,
    pub listening: u32,
    /// CSWSObject : the listen patterns (SetListenPattern's), as (number, pattern) in
    /// the list's order; LoadCreature's reads the GFF's ExpressionList
    /// (ExpressionId, ExpressionString) through the same. (The savers here don't
    /// write it back.)
    pub expressions: Vec<(i32, Vec<u8>)>,
    pub party_interact: u32,
    pub not_reorienting: u32,
    pub hologram: u32,
    pub multiplier_set: u8,
    pub pc_level_at_spawn: u8,
    pub will_not_render: u32,
    pub confused: u32,
    pub force_always_update: u32,
    pub ignore_cre_path: u8,
    /// Script names, in `SCRIPTS` order.
    pub scripts: [Vec<u8>; 14],
    pub creation_script_fired: u32,
    pub disarmable: u32,
    pub creature_size: u32,
    /// Float bits (ranges.2da).
    pub primary_range: u32,
    pub secondary_range: u32,
    pub gold: u32,
    pub sound_set: u16,
    pub body_bag: u8,
    pub item_component: u32,
    pub chemicals: u32,
    pub current_form: u32,
    pub is_disguised: u32,
    pub disguise_appearance: u16,
    /// Set for a party member (whose gold and components are the party table's).
    pub party_member: u32,
    pub bonus_force_points: u32,
    /// The CurrentHitPoints ReadStatsFromGff reads (default the HitPoints just read), which it
    /// keeps in a local: the current hit points are worked out from it with the CON modifier
    /// and the level (not modelled).
    pub current_hit_points_read: i16,
    pub assigned_pup: u32,
    pub player_created: u32,
    /// : a UTC's JoiningXP (LoadFromTemplate).
    pub joining_xp: u32,
    /// The Equip_ItemList items by slot (the list element's struct id), in list order. Not
    /// modelled: whether each can be equipped (one that can't goes into the
    /// inventory instead).
    pub equipment: Vec<(u32, Item)>,
    /// The ItemList items in repository order: a loaded creature's are the file's reversed (AddItem
    /// inserts at index 0). The stacking isn't modelled.
    pub inventory: Vec<Item>,
    /// Not the game's: the perception ranges weren't worked out (no tables).
    pub ranges_pending: bool,
    /// Not the game's: ReadStatsFromGff's result in the last load (LoadCreature stops after a
    /// failure, still returning 1).
    pub stats_error: u32,
    /// CSWSObject : the effects, sorted by type.
    pub effects: Vec<Effect>,
    /// What the effects change on it besides its stats.
    pub effect_fields: EffectFields,
    /// : the combat round (fresh, as constructed).
    pub combat_round: CombatRound,
    /// : the visible list (ReadStatsFromGff's PerceptionList adds to it).
    pub perception: Vec<Perceived>,
    /// : the ambient animation state (SetAmbientAnimationState).
    pub ambient_animation: u8,
    /// : StealthMode read from UTC/GIT ("StealthMode").
    pub stealth_mode: u8,
    /// Not the game's: what the loaders work out with the rules (the cached ability modifiers,
    /// the current hit and Force points, skill ranks' defaults) wasn't, for want of tables or
    /// of G_PC_LEVEL for a scaled creature.
    pub rules_pending: bool,
    /// What the constructor took from the server: its `rand` draws, the world time, the fade
    /// (creature_new.rs).
    pub construction: crate::creature_new::Construction,
    /// : a party member's follow info (creature_follow.rs).
    pub follow_info: Option<crate::creature_follow::FollowInfo>,
}

impl CreatureStats {
    /// CSWSCreatureStats' constructor: a player character (IsPC 1)
    /// interruptable, race 6, no faction (-1), a blind spot of 120 degrees, base alignment -1
    /// FuryDamageBonus and DuplicatingHead 0xff, the rest empty or 0.
    pub fn new() -> CreatureStats {
        CreatureStats {
            interruptable: 1,
            is_pc: 1,
            faction: u32::MAX,
            blind_spot: 120f32.to_bits(),
            race: 6,
            fury_damage_bonus: 0xff,
            base_alignment: 0xffff,
            duplicating_head: 0xff,
            rules: RulesStats::new(),
            ..CreatureStats::default()
        }
    }
}

impl Creature {
    /// CSWSCreature::CSWSCreature(id, 0) without a server: `rand` 0, the clock at
    /// 0 (creature_new.rs's `construct`, which documents every field): CSWSObject's
    /// defaults for the flags it holds (commandable, destroyable, raiseable, reorienting
    /// MultiplierSet 3), disarmable, no sound set (0xffff), AssignedPup -1, new stats, every
    /// script "default", itself in its visible list, the appearance block's head 1 and
    /// duplicating head 0xff, the detect mode on.
    pub fn new(id: ObjectId) -> Creature {
        Creature::construct(id, &mut crate::creature_new::NoServer::default())
    }

    /// The rules on this creature as it is now: `f` with a view of it alone (None without the
    /// rules' tables).
    pub(crate) fn ruled<T>(&self, rules: &dyn Rules, f: impl FnOnce(&RulesView, ObjectId) -> T) -> Option<T> {
        let tables = rules.rule_tables()?;
        let server = RulesServer { pc_level: rules.pc_level(), played_npc: rules.played_npc(), ..RulesServer::default() };
        let view = RulesView::of(tables, self, server);
        Some(f(&view, self.object.id))
    }

    /// A value the rules work out, or (flagging the creature) None when they can't.
    fn rule<T>(&mut self, rules: &dyn Rules, f: impl FnOnce(&RulesView, ObjectId) -> tsl_rules::Answer<T>) -> Option<T> {
        let value = self.ruled(rules, f).and_then(|v| v.ok());
        if value.is_none() {
            self.rules_pending = true;
        }
        value
    }

    /// The rules changing this creature (a view of it alone, held to change), or (flagging
    /// the creature) None when they can't.
    fn rule_mut<T>(&mut self, rules: &dyn Rules, f: impl FnOnce(&mut RulesView, ObjectId) -> tsl_rules::Answer<T>) -> Option<T> {
        let id = self.object.id;
        let value = match rules.rule_tables() {
            Some(tables) => {
                let server = RulesServer { pc_level: rules.pc_level(), played_npc: rules.played_npc(), ..RulesServer::default() };
                let mut view = RulesView::new_mut(tables, vec![self], server);
                f(&mut view, id).ok()
            }
            None => None,
        };
        if value.is_none() {
            self.rules_pending = true;
        }
        value
    }

    /// An effect a load's ApplyEffect(effect, 1, 0) has already kept, put in again: inserted
    /// after every effect of its type or lower, UpdateEffectPtrs, then UpdateAttributesOnEffect
    /// (an ability effect's recompute of the cached modifier, with the hit or Force points
    /// following CON, WIS and CHA; a death it would schedule is dropped here). Its handler isn't
    /// run: this is for a list the game's handlers made (the runtime ReadStatsFromGff replay over
    /// the live list). The loaders' own effects go through their handlers
    /// (`apply_effect_handled`, creature_load.rs).
    pub fn apply_at_load(&mut self, effect: Effect, rules: &dyn Rules) {
        let (key, kind) = (effect.key, effect.kind);
        crate::effects::apply(&mut self.effects, &mut self.stats.rules.effect_ptrs, effect);
        if kind == ABILITY_INCREASE || kind == ABILITY_DECREASE {
            self.rule_mut(rules, |v, id| tsl_rules::attributes::update_attributes_on_effect(v, id, Some((id, key))));
        }
    }

    /// CSWSCreature::SetAmbientAnimationState: 3 and 4 become 0xe while the creature
    /// plays animation 0x279b, 0x2785 or 0x28a0.
    pub fn set_ambient_animation_state(&mut self, state: u8) {
        let playing = matches!(self.object.animation, 0x279b | 0x2785 | 0x28a0);
        self.ambient_animation = if matches!(state, 3 | 4) && playing { 0xe } else { state };
    }

    /// The score setter: the score, then the modifier
    /// CalcStatModifier(GetXStat) cached. (The CON setter can also adjust hit points, not
    /// when ReadStatsFromGff calls it; INT, WIS and CHA's adjust spell uses: not modelled.)
    fn set_ability(&mut self, i: usize, score: u8, rules: &dyn Rules) {
        self.stats.abilities[i] = score;
        let ability = ABILITY_OF[i];
        if let Some(score) = self.rule(rules, |v, id| tsl_rules::stats::ability_score(v, id, ability)) {
            self.stats.rules.ability_modifiers[ability.index() as usize] = tsl_rules::tables::stat_modifier(score) as i8;
        }
        if matches!(ability, Ability::Int | Ability::Wis | Ability::Cha) {
            self.adjust_spell_uses(rules);
        }
    }

    fn adjust_spell_uses(&mut self, rules: &dyn Rules) {
        let Some(tables) = rules.rule_tables() else {
            self.rules_pending = true;
            return;
        };
        let st = &mut self.stats.rules;
        for slot in 0..st.class_count.min(st.classes.len() as u8) {
            let class = st.slot_class(slot);
            if !tsl_rules::tables::is_jedi(class as i32) {
                continue;
            }
            let c = &mut st.classes[slot as usize];
            let per_day = spells_per_day(tables, class, c.level);
            let difference = per_day.wrapping_sub(c.spell_slots) as i8;
            c.spell_slots = per_day;
            if difference < 0 {
                c.spell_uses = if (difference as i32) < c.spell_uses as i32 { (c.spell_uses as i32 + difference as i32) as u8 } else { 0 };
            }
        }
    }

    /// CSWSCreatureStats::SetMovementRate: rate 7 picks the creaturespeed.2da row
    /// whose 2DAName is the appearance's MOVERATE (both lowercased; row 0 when the appearance
    /// has none or no row matches), any other rate is the row; then that row's WALKRATE and
    /// RUNRATE (stored whether found or not: the table's default). (Row 1 also sets the
    /// creature's to 0xfffd: the runtime adapter predicts that.)
    pub fn set_movement_rate(&mut self, rate: u32, rules: &dyn Rules) {
        self.stats.movement_rate = rate;
        let row = movement_rate_row(rate, self.stats.appearance_type, rules);
        let read = |row: i32, column: &str| rules.float(Table::CreatureSpeed, row, column).map(|(v, _)| v.to_bits());
        let before = self.stats.speeds.is_some_and(|s| s.immobilized);
        self.stats.speeds = row.and_then(|row| Some(Speeds { row, walk: read(row, "WALKRATE")?, run: read(row, "RUNRATE")?, immobilized: before || row == 1 }));
    }

    /// GetLevel(0), as the loader asks it.
    fn level(&mut self, rules: &dyn Rules) -> Option<i32> {
        self.rule(rules, |v, id| tsl_rules::stats::level(v, id, false)).map(|l| l as i32)
    }

    /// GetMaxHitPoints(1) and GetMaxForcePoints, as the loader asks them.
    fn maximums(&mut self, rules: &dyn Rules) -> Option<(i16, i16)> {
        let hp = self.rule(rules, |v, id| tsl_rules::creature::max_hit_points(v, id, true))?;
        let fp = self.rule(rules, |v, id| tsl_rules::creature::max_force_points(v, id))?;
        Some((hp, fp))
    }

    /// CSWSCreatureStats::AddFeat: a defined feat, once; one with uses per day also
    /// gets a use record.
    fn add_feat(&mut self, feat: u16, rules: &dyn Rules) {
        let Some(tables) = rules.rule_tables() else {
            self.rules_pending = true;
            return;
        };
        let Some(def) = tables.feats.get(feat as usize).filter(|f| f.defined) else { return };
        let st = &mut self.stats.rules;
        if !st.feats.contains(&feat) {
            st.feats.push(feat);
        }
        if def.uses_per_day != 0 && !st.feat_uses.iter().any(|u| u.feat == feat) {
            st.feat_uses.push(FeatUse { feat, used: 0 });
        }
    }

    /// The class list (ReadStatsFromGff's part): 0, or BAD_CLASS / NO_CLASSES /
    /// NO_CLASS_LEVEL.
    fn read_classes<R: Reader + ?Sized>(&mut self, r: &R, s: u32, rules: &dyn Rules) -> u32 {
        let st = &mut self.stats.rules;
        match r.list(s, b"ClassList") {
            None => {
                // GetClassLevel(0, 0).
                let level = if st.class_count > 0 { st.classes[0].level } else { 0 };
                if level == 0 {
                    return NO_CLASS_LEVEL;
                }
            }
            Some(list) => {
                let count = r.list_count(&list);
                if count == 0 {
                    return NO_CLASSES;
                }
                st.class_count = (count as u8).min(2);
                let class_count = rules.rule_tables().map_or(u8::MAX as usize, |t| t.classes.len() as u8 as usize);
                for slot in 0..st.class_count {
                    let Some(e) = r.list_element(&list, slot as u32) else { continue };
                    let (found, class) = r.int(e, "Class", st.slot_class(slot) as u32);
                    if found && class != u32::MAX {
                        if class as i32 >= class_count as i32 {
                            return BAD_CLASS;
                        }
                        st.set_class(slot, class as u8);
                    }
                    if st.slot_class(slot) != 0xff {
                        let level = r.short(e, "ClassLevel", st.classes[slot as usize].level as u16).1;
                        st.set_class_level(slot, level as u8);
                        st.classes[slot as usize].drained = 0;
                        // A Jedi class's SpellsPerDayList: each element's NumSpellsLeft (default
                        // 0) is offered to the slot's uses and slots, which take element 0's
                        if tsl_rules::tables::is_jedi(st.slot_class(slot) as i32)
                            && let Some(days) = r.list(e, b"SpellsPerDayList")
                            && r.list_count(&days) > 0
                        {
                            let left = r.list_element(&days, 0).map_or(0, |x| r.byte(x, "NumSpellsLeft", 0).1);
                            let c = &mut st.classes[slot as usize];
                            c.spell_uses = left;
                            c.spell_slots = left;
                        }
                    }
                }
                if st.class_count > 1 && st.slot_class(1) == 0xff {
                    st.class_count = 1;
                }
            }
        }
        if st.class_count > 1 && st.slot_class(0) == st.slot_class(1) {
            return BAD_CLASS;
        }
        0
    }

    /// A PC's LvlStatList: for each level (GetLevel(0)) a record - the constructor's first, new
    /// ones after - with what the element holds. (Its SkillList zeroes the stats' first 8 skill
    /// ranks, as the game does.)
    fn read_level_stats<R: Reader + ?Sized>(&mut self, r: &R, s: u32, rules: &dyn Rules) {
        let Some(level) = self.level(rules) else { return };
        let list = r.list(s, b"LvlStatList");
        for i in 0..level.max(0) as u8 {
            let st = &mut self.stats.rules;
            if i != 0 || st.level_stats.is_empty() {
                st.level_stats.push(LevelStats::default());
            }
            let index = if i == 0 { 0 } else { st.level_stats.len() - 1 };
            let Some(e) = list.as_ref().and_then(|l| r.list_element(l, i as u32)) else { continue };
            let skill_points = st.skill_points;
            let rec = &mut st.level_stats[index];
            rec.ability = r.byte(e, "LvlStatAbility", rec.ability).1;
            rec.hit_die = r.byte(e, "LvlStatHitDie", rec.hit_die).1;
            rec.force = r.byte(e, "LvlStatForce", rec.force).1;
            rec.class = r.byte(e, "LvlStatClass", rec.class).1;
            for (label, out) in [(&b"KnownList0"[..], &mut rec.known), (b"KnownRemoveList0", &mut rec.removed)] {
                if let Some(spells) = r.list(e, label) {
                    for j in 0..r.list_count(&spells) {
                        if let Some(x) = r.list_element(&spells, j) {
                            out.push(r.word(x, "Spell", 0xffff).1 as u32);
                        }
                    }
                }
            }
            rec.skill_points = r.word(e, "SkillPoints", skill_points).1;
            if let Some(skills) = r.list(e, b"SkillList") {
                let ranks = &mut st.skill_ranks;
                let zeroed = ranks.len().min(8);
                ranks[..zeroed].fill(0);
                let rec = &mut st.level_stats[index];
                for k in 0..8u32 {
                    if let Some(x) = r.list_element(&skills, k) {
                        rec.skill_changes[k as usize] = r.byte(x, "Rank", rec.skill_changes[k as usize]).1;
                    }
                }
            }
            if let Some(feats) = r.list(e, b"FeatList") {
                let rec = &mut st.level_stats[index];
                for k in 0..r.list_count(&feats) {
                    if let Some(x) = r.list_element(&feats, k) {
                        let (found, feat) = r.word(x, "Feat", 0);
                        if found && !rec.feats.contains(&feat) {
                            rec.feats.push(feat);
                        }
                    }
                }
            }
        }
    }

    /// ReadStatsFromGff's current hit and Force points: a non-PC's from CurrentHitPoints and
    /// CurrentForce with the CON and WIS modifiers times its level (at least its level); a PC
    /// takes the difference its maximums make.
    fn work_out_current(&mut self, hit_points: i16, force_points: i16, current: i16, current_force: i16, rules: &dyn Rules) {
        if self.stats.is_pc == 0 {
            let level = self.level(rules).unwrap_or_else(|| {
                let st = &self.stats.rules;
                (0..st.class_count as usize)
                    .map(|i| i32::from(st.classes[i].level))
                    .sum::<i32>()
                    .max(1)
            });
            let con = self.stats.rules.ability_modifiers[Ability::Con.index() as usize] as i32;
            let wis = self.stats.rules.ability_modifiers[Ability::Wis.index() as usize] as i32;
            let (cur, hp) = (current as i32, hit_points as i32);
            let (cur_f, fp) = (current_force as i32, force_points as i32);
            let with_con = cur + con * level;
            self.object.set_current_hp(if with_con < level { level } else { with_con });
            let with_wis = cur_f + wis * level;
            // The Force points are stored as shorts.
            let force = |at_least_level: bool| -> i16 { if at_least_level { level as u16 as i16 } else { with_wis as i16 } };
            self.stats.rules.current_force_points = force(with_wis < level);
            let hp_con = hp + con * level;
            self.object.set_current_hp(if cur < hp {
                if level < hp_con { with_con } else { level - (hp - cur) }
            } else if level < hp_con {
                with_con
            } else {
                level
            });
            self.stats.rules.current_force_points = force(with_wis < level);
            let fp_wis = fp + wis * level;
            self.stats.rules.current_force_points = if cur_f < fp {
                if level < fp_wis { with_wis as i16 } else { (level - (fp - cur_f)) as i16 }
            } else if level < fp_wis {
                with_wis as i16
            } else {
                level as i16
            };
        } else {
            let Some((max_hp, max_fp)) = self.maximums(rules) else { return };
            let cur = current.wrapping_add(max_hp.wrapping_sub(self.object.max_hp as i16));
            self.object.set_current_hp(cur as i32);
            self.stats.rules.current_force_points = current_force.wrapping_add(max_fp.wrapping_sub(self.stats.force_points as i16));
        }
    }

    /// CSWSCreatureStats::ReadSpellsFromGff: each class slot's ClassList element's
    /// KnownList0 (every Spell read, 0xffff included: the game's check of it never fails) into
    /// the slot's known Force powers (a spell the rules have; a PC's only in a
    /// Jedi class; once).
    pub fn read_spells<R: Reader + ?Sized>(&mut self, r: &R, s: u32, rules: &dyn Rules) {
        let Some(list) = r.list(s, b"ClassList") else { return };
        let spells = rules.rule_tables().map(|t| t.spells.len());
        for slot in 0..self.stats.rules.class_count {
            let Some(e) = r.list_element(&list, slot as u32) else { continue };
            let Some(known) = r.list(e, b"KnownList0") else { continue };
            for j in 0..r.list_count(&known) {
                let Some(x) = r.list_element(&known, j) else { continue };
                let spell = r.word(x, "Spell", 0xffff).1 as i32;
                let Some(spells) = spells else {
                    self.rules_pending = true;
                    continue;
                };
                let st = &mut self.stats;
                if spell as usize >= spells {
                    continue;
                }
                if st.is_pc != 0 && !tsl_rules::tables::is_jedi(st.rules.slot_class(slot) as i32) {
                    continue;
                }
                let known = &mut st.rules.classes[slot as usize].known[0];
                if !known.contains(&spell) {
                    known.push(spell);
                }
            }
        }
    }


    /// The stats' and creature's perception ranges, from ranges.2da: None when a column is
    /// missing (with `missing_fails`) or there's no table.
    fn ranges(rules: &dyn Rules, row: i32, missing_fails: bool) -> Option<[u32; 2]> {
        let mut out = [0; 2];
        for (k, column) in ["PrimaryRange", "SecondaryRange"].into_iter().enumerate() {
            let (v, found) = rules.float(Table::Ranges, row, column)?;
            if missing_fails && !found {
                return None;
            }
            out[k] = v.to_bits();
        }
        Some(out)
    }

    /// CSWSCreature::SetPortraitId: up an empty portrait; below
    /// portraits.2da's BaseResRef (no "po_" here) as a CResRef, which CSWSCreature::SetPortrait
    /// puts in the stats; then the id in the creature.
    pub fn set_portrait_id(&mut self, id: u16, rules: &dyn Rules) {
        let name = if id >= 0xfffe { [0; 16] } else { resref_of_text(&rules::string_or(rules, Table::Portraits, id as i32, "BaseResRef", b"").0) };
        self.stats.portrait = name.map(|b| b.to_ascii_lowercase());
        self.object.portrait_id = id;
    }

    pub fn read_expressions<R: Reader + ?Sized>(&mut self, r: &R, s: u32) {
        let Some(list) = r.list(s, b"ExpressionList") else { return };
        for i in 0..r.list_count(&list) {
            let Some(e) = r.list_element(&list, i) else { continue };
            let number = r.int(e, "ExpressionId", 0).1 as i32;
            let pattern = r.string(e, b"ExpressionString", b"").1;
            match self.expressions.iter_mut().find(|(n, _)| *n == number) {
                Some(x) => x.1 = pattern,
                None => self.expressions.push((number, pattern)),
            }
        }
    }

    pub fn read_scripts<R: Reader + ?Sized>(&mut self, r: &R, s: u32) {
        for (i, label) in SCRIPTS.into_iter().enumerate() {
            let default = resref_of_text(&self.scripts[i]);
            self.scripts[i] = resref_text(&r.resref(s, label.as_bytes(), default).1);
        }
    }

    pub fn read_stats<R: Reader + ?Sized>(&mut self, r: &R, s: u32, talk: &dyn Talk, rules: &dyn Rules) -> u32 {
        let st = &mut self.stats;
        st.first_name = Loc::read(r, s, "FirstName", &Loc::default(), talk).1;
        st.last_name = Loc::read(r, s, "LastName", &Loc::default(), talk).1;
        let current = st.description.clone();
        st.description = Loc::read(r, s, "Description", &current, talk).1;
        st.is_pc = r.byte(s, "IsPC", st.is_pc as u8).1 as u32;
        self.object.tag = r.text(s, "Tag", &self.object.tag.clone()).1.to_ascii_lowercase();
        let st = &mut self.stats;
        st.conversation = r.resref(s, b"Conversation", st.conversation).1.map(|b| b.to_ascii_lowercase());
        st.interruptable = r.byte(s, "Interruptable", st.interruptable as u8).1 as u32;
        st.age = r.int(s, "Age", st.age).1;
        st.gender = r.byte(s, "Gender", st.gender).1.min(4);
        st.starting_package = r.byte(s, "StartingPackage", st.starting_package).1;
        let race = r.byte(s, "Race", st.race as u8).1;
        if race >= rules.race_count() {
            return RACE_OUT_OF_RANGE;
        }
        st.race = race as u16;
        st.subrace = r.text(s, "Subrace", &st.subrace.clone()).1;
        st.subrace_index = r.byte(s, "SubraceIndex", st.subrace_index).1;
        st.deity = r.text(s, "Deity", &st.deity.clone()).1;
        for (i, label) in ABILITIES.into_iter().enumerate() {
            let score = r.byte(s, label, self.stats.abilities[i]).1;
            self.set_ability(i, score, rules);
        }
        let st = &mut self.stats;
        st.natural_ac = r.byte(s, "NaturalAC", st.natural_ac).1;
        self.sound_set = r.word(s, "SoundSetFile", self.sound_set).1;
        if self.party_member == 0 {
            // GetGold / SetGold and the components and chemicals: the creature's own, at most
            // 999999999 (a party member's are the party table's).
            for (label, at) in [("Gold", &mut self.gold), ("ItemComponent", &mut self.item_component), ("Chemicals", &mut self.chemicals)] {
                *at = (r.dword(s, label, *at).1 as i32).min(999_999_999) as u32;
            }
        }
        let (found, mut plot) = r.byte(s, "Invulnerable", self.object.plot as u8);
        if !found {
            plot = r.byte(s, "Plot", self.object.plot as u8).1;
        }
        self.object.plot = plot as u32;
        self.object.min_one_hp = r.byte(s, "Min1HP", self.object.min_one_hp as u8).1 as u32;
        self.party_interact = r.byte(s, "PartyInteract", self.party_interact as u8).1 as u32;
        let v = r.byte(s, "NotReorienting", (self.not_reorienting == 0) as u8).1;
        self.not_reorienting = (v == 0) as u32;
        self.hologram = r.byte(s, "Hologram", self.hologram as u8).1 as u32;
        self.ignore_cre_path = (r.byte(s, "IgnoreCrePath", self.ignore_cre_path).1 != 0) as u8;
        self.multiplier_set = r.byte(s, "MultiplierSet", self.multiplier_set).1;
        self.pc_level_at_spawn = r.byte(s, "PCLevelAtSpawn", self.pc_level_at_spawn).1;
        self.will_not_render = r.byte(s, "WillNotRender", self.will_not_render as u8).1 as u32;
        self.confused = r.byte(s, "Confused", self.confused as u8).1 as u32;
        self.disarmable = r.byte(s, "Disarmable", self.disarmable as u8).1 as u32;
        // SetExperience(xp, 0): never lowered.
        let xp = r.dword(s, "Experience", self.stats.experience).1;
        if xp >= self.stats.experience {
            self.stats.experience = xp;
        }
        let portrait_id = r.word(s, "PortraitId", 0xffff).1;
        self.set_portrait_id(portrait_id, rules);
        if portrait_id >= 0xfffe {
            self.stats.portrait = r.resref(s, b"Portrait", self.stats.portrait).1.map(|b| b.to_ascii_lowercase());
        }
        let st = &mut self.stats;
        st.good_evil = (r.byte(s, "GoodEvil", st.good_evil as u8).1 as u16).min(100);
        let base = r.char(s, "BaseCNPCAlignment", 0xff).1;
        let base = if base as i8 == -1 { st.good_evil as u8 } else { base };
        st.base_alignment = (base as i8 as i16).clamp(-1, 100) as u16;
        st.fury_damage_bonus = r.char(s, "FuryDamageBonus", 0xff).1;
        self.current_form = r.dword(s, "CurrentForm", 0).1;
        let st = &mut self.stats;
        for (i, label) in ["Color_Skin", "Color_Hair", "Color_Tattoo1", "Color_Tattoo2"].into_iter().enumerate() {
            st.colors[i] = r.byte(s, label, st.colors[i]).1;
        }
        st.phenotype = r.int(s, "Phenotype", st.phenotype as u32).1 as u8;
        st.appearance_type = r.word(s, "Appearance_Type", st.appearance_type).1;
        let head = r.byte(s, "Appearance_Head", st.head).1;
        st.head = if head == 0 { 1 } else { head };
        st.duplicating_head = r.byte(s, "DuplicatingHead", st.duplicating_head).1;
        st.use_backup_head = r.byte(s, "UseBackupHead", st.use_backup_head as u8).1 as u32;
        st.head_extra = [0, 0];
        st.faction = r.word(s, "FactionID", st.faction as u16).1 as u32;
        st.blind_spot = r.float(s, "BlindSpot", st.blind_spot).1;
        st.challenge_rating = r.float(s, "ChallengeRating", st.challenge_rating).1;
        st.ai_state = r.int(s, "AIState", st.ai_state as u32).1 as u16;
        self.body_bag = r.byte(s, "BodyBag", self.body_bag).1;
        // Perception ranges (ranges.2da, and appearance.2da's PERCEPTIONDIST).
        let tables = rules.has(Table::Ranges) && rules.has(Table::Appearance);
        let range = if !tables {
            self.ranges_pending = true;
            None
        } else if self.stats.is_pc != 0 {
            Self::ranges(rules, 12, false)
        } else {
            match r.byte(s, "PerceptionRange", 0xb).1 {
                0xc => return NO_PERCEPTION_RANGE,
                0xb => match rules::int_value(rules, Table::Appearance, self.stats.appearance_type as i32, "PERCEPTIONDIST") {
                    Some(dist) => match Self::ranges(rules, dist, true) {
                        Some(r) => Some(r),
                        None => return NO_PERCEPTION_RANGE,
                    },
                    None => return NO_PERCEPTION_RANGE,
                },
                row => match Self::ranges(rules, row as i32, true) {
                    Some(r) => Some(r),
                    None => return NO_PERCEPTION_RANGE,
                },
            }
        };
        if let Some([primary, secondary]) = range {
            self.primary_range = primary;
            self.secondary_range = secondary;
        }
        let code = self.read_classes(r, s, rules);
        if code != 0 {
            return code;
        }
        // After the classes: the saving throw bonuses (SHORTs stored as bytes; the default the
        // byte sign-extended), a PC's level records, the hit and Force points' maximums, the
        // creature's three ints.
        let st = &mut self.stats;
        st.will_bonus = r.short(s, "willbonus", st.will_bonus as i8 as i16 as u16).1 as u8;
        st.fort_bonus = r.short(s, "fortbonus", st.fort_bonus as i8 as i16 as u16).1 as u8;
        st.ref_bonus = r.short(s, "refbonus", st.ref_bonus as i8 as i16 as u16).1 as u8;
        if self.stats.is_pc != 0 {
            self.read_level_stats(r, s, rules);
        }
        let hit_points = r.short(s, "HitPoints", self.object.max_hp as u16).1 as i16;
        self.object.max_hp = hit_points as i32 as u32;
        let force_points = r.short(s, "ForcePoints", self.stats.force_points).1;
        self.stats.force_points = force_points;
        self.current_hit_points_read = r.short(s, "CurrentHitPoints", self.object.max_hp as u16).1 as i16;
        let current_force = r.short(s, "CurrentForce", force_points).1 as i16;
        self.bonus_force_points = r.int(s, "BonusForcePoints", 0).1;
        self.player_created = r.int(s, "PlayerCreated", 0).1;
        self.assigned_pup = r.int(s, "AssignedPup", u32::MAX).1;
        self.work_out_current(hit_points, force_points as i16, self.current_hit_points_read, current_force, rules);
        // The feats, and what they change of the maximums moved into the current points.
        let before = self.maximums(rules);
        if let Some(list) = r.list(s, b"FeatList") {
            for i in 0..r.list_count(&list) {
                if let Some(e) = r.list_element(&list, i) {
                    let (found, feat) = r.word(e, "Feat", 0);
                    if found {
                        self.add_feat(feat, rules);
                    }
                }
            }
        }
        if let (Some((hp_before, fp_before)), Some((hp_after, fp_after))) = (before, self.maximums(rules)) {
            if hp_before != hp_after {
                // GetCurrentHitPoints(1): the current points alone, as a short.
                let current = self.object.current_hp as i16 as i32;
                self.object.set_current_hp(current + (hp_after as i32 - hp_before as i32));
            }
            if fp_before != fp_after {
                let force = &mut self.stats.rules.current_force_points;
                *force = force.wrapping_add(fp_after.wrapping_sub(fp_before));
            }
        }
        // PerceptionList: CSWSCreature::AddToVisibleList for each object not listed
        // yet (CheckVisibleList: by id), its flags from the data's bits 0-3.
        if let Some(list) = r.list(s, b"PerceptionList") {
            for i in 0..r.list_count(&list) {
                let Some(e) = r.list_element(&list, i) else { continue };
                let id = r.dword(e, "ObjectId", 0).1;
                let d = r.byte(e, "PerceptionData", 0).1;
                if !self.perception.iter().any(|p| p.id == id) {
                    self.perception.push(Perceived { id, flags: (d & 1) | ((d >> 1) & 1) << 1 | ((d >> 2) & 1) << 2 | ((d >> 3) & 1) << 4 });
                }
            }
        }
        // CombatRoundData: not modelled.

        // At the end, the appearance copied into the creature's block.
        let st = &self.stats;
        self.appearance = AppearanceBlock {
            appearance_type: st.appearance_type,
            phenotype: st.phenotype,
            gender: st.gender,
            colors: st.colors,
            head: st.head,
            head_extra: st.head_extra,
            use_backup_head: st.use_backup_head,
            duplicating_head: st.duplicating_head,
        };
        self.read_skills(r, s, rules);
        // SetMovementRate(MovementRate), else SetMovementRate(WalkRate), each defaulting to
        // the row the stats hold.
        let row = |st: &CreatureStats| st.speeds.map_or(st.movement_rate, |s| s.row as u32);
        let (found, rate) = r.byte(s, "MovementRate", row(&self.stats) as u8);
        self.set_movement_rate(rate as u32, rules);
        if !found {
            let rate = r.int(s, "WalkRate", row(&self.stats)).1;
            self.set_movement_rate(rate, rules);
        }
        if let Some(list) = r.list(s, b"SpecAbilityList") {
            let count = r.list_count(&list) as u8;
            for i in 0..count {
                if let Some(e) = r.list_element(&list, i as u32) {
                    let spell = r.word(e, "Spell", 0).1 as i32;
                    let flags = r.byte(e, "SpellFlags", 0).1 as i32;
                    let level = r.byte(e, "SpellCasterLevel", 0).1;
                    self.stats.rules.add_spell_like(spell, flags as u8, level);
                }
            }
        }
        self.read_combat_info(r, s, rules);
        0
    }

    /// (ReadStatsFromGff's last step): the CombatInfo struct's fields into the
    /// stats' CSWSCombatInfo, each defaulting to what it holds but for the strings (empty) and
    /// the damage dice (0); ArcaneSpellFail is read and dropped. Its AttackList and DamageList
    /// are looked up in the creature's struct, not the CombatInfo one (where SaveStats writes
    /// them): each element there appends a node.
    fn read_combat_info<R: Reader + ?Sized>(&mut self, r: &R, s: u32, rules: &dyn Rules) {
        let Some(ci) = r.struct_from_struct(s, b"CombatInfo") else { return };
        let info = &mut self.stats.combat_info;
        for (i, (label, signed)) in COMBAT_INFO_HEAD.into_iter().enumerate() {
            let v = if signed { r.char(ci, label, info.head[i]).1 } else { r.byte(ci, label, info.head[i]).1 };
            if i != 6 {
                info.head[i] = v;
            }
        }
        info.off_hand_weapon = r.byte(ci, "OffHandWeaponEq", info.off_hand_weapon as u8).1 as u32;
        info.off_hand_crit[0] = r.byte(ci, "OffHandCritRng", info.off_hand_crit[0]).1;
        info.off_hand_crit[1] = r.byte(ci, "OffHandCritMult", info.off_hand_crit[1]).1;
        info.left_equip = r.dword(ci, "LeftEquip", info.left_equip).1;
        info.right_equip = r.dword(ci, "RightEquip", info.right_equip).1;
        info.left_string = r.text(ci, "LeftString", b"").1;
        info.right_string = r.text(ci, "RightString", b"").1;
        info.damage_dice = r.byte(ci, "DamageDice", 0).1;
        info.damage_die = r.byte(ci, "DamageDie", 0).1;
        info.nodes_pending = true;
        // CCombatInformationNode's constructor: VersusRace the rules' race count.
        let race_count = rules.race_count();
        for (label, damage) in [(&b"AttackList"[..], false), (b"DamageList", true)] {
            let Some(list) = r.list(s, label) else { continue };
            for i in 0..r.list_count(&list) {
                let Some(e) = r.list_element(&list, i) else { continue };
                let mut n = CombatNode { bytes: [0, 0, 0, 0, race_count] };
                n.bytes[0] = r.char(e, "Modifier", 0).1;
                if damage {
                    n.bytes[1] = r.byte(e, "ModifierType", 0).1;
                }
                n.bytes[2] = r.byte(e, "WeaponWield", 0).1;
                n.bytes[3] = r.byte(e, "VersusGoodEvil", 0).1;
                n.bytes[4] = r.byte(e, "VersusRace", race_count).1;
                let info = &mut self.stats.combat_info;
                if damage { info.damages.push(n) } else { info.attacks.push(n) }
            }
        }
    }

    /// SkillPoints and SkillList: the first 8 ranks zeroed, then each element's Rank, which
    /// defaults to GetSkillRank(skill, none, 0) as the creature stands.
    fn read_skills<R: Reader + ?Sized>(&mut self, r: &R, s: u32, rules: &dyn Rules) {
        self.stats.rules.skill_points = r.word(s, "SkillPoints", self.stats.rules.skill_points).1;
        let Some(list) = r.list(s, b"SkillList") else { return };
        let skill_count = rules.rule_tables().map_or(8, |t| t.skills.len() as u8);
        let ranks = &mut self.stats.rules.skill_ranks;
        if ranks.len() < 8 {
            ranks.resize(8, 0);
        }
        ranks[..8].fill(0);
        for skill in 0..8u8 {
            let Some(e) = r.list_element(&list, skill as u32) else { continue };
            let default = self.rule(rules, |v, id| tsl_rules::stats::skill_rank(v, id, skill, None, false)).unwrap_or(0);
            let rank = r.byte(e, "Rank", default).1;
            self.stats.rules.set_skill_rank(skill, rank as i8, skill_count);
        }
    }


    /// The lists the loaders append to, as the constructor leaves them: the feats and their use
    /// records, a PC's level records, the spell-like abilities, the known Force powers, the
    /// effects and what their handlers changed besides the stats (`EffectFields`: a lasting
    /// visual's entry, the movement rate a speed effect multiplies), the visible list, the
    /// listen patterns. Loading a creature again over itself (the runtime areas self-test, whose
    /// creature holds the constructor's `EffectFields`) starts from here, so that what the
    /// loaders work out from them (the maximums' change moved into the current points, the
    /// effects' order) comes out as it did.
    pub fn clear_loaded_lists(&mut self) {
        let fresh = RulesStats::new();
        let st = &mut self.stats.rules;
        st.feats = fresh.feats;
        st.feat_uses = fresh.feat_uses;
        st.level_stats = fresh.level_stats;
        st.spell_like = fresh.spell_like;
        for slot in &mut st.classes {
            slot.known = Default::default();
        }
        self.effects.clear();
        self.effect_fields = EffectFields::default();
        // The constructor's AddToVisibleList(itself, 1, 1, 0, 0).
        self.perception = vec![Perceived { id: self.object.id.0, flags: 3 }];
        self.expressions.clear();
    }

    pub fn load<R: Reader + ?Sized>(&mut self, r: &R, s: u32, from_save: bool, talk: &dyn Talk, rules: &dyn Rules) -> u32 {
        if !self.load_head(r, s, from_save, talk, rules) {
            return 0;
        }
        self.load_tail(r, s, rules);
        1
    }

    /// LoadCreature up to ReadScriptsFromGff (AreaId, ReadStatsFromGff, its own fields, the
    /// scripts): false when ReadStatsFromGff failed (nothing after it runs).
    pub fn load_head<R: Reader + ?Sized>(&mut self, r: &R, s: u32, from_save: bool, talk: &dyn Talk, rules: &dyn Rules) -> bool {
        self.object.area = ObjectId(r.dword(s, "AreaId", 0).1);
        self.stats_error = self.read_stats(r, s, talk, rules);
        if self.stats_error != 0 {
            return false;
        }
        self.stealth_mode = r.byte(s, "StealthMode", 0).1;
        if self.stealth_mode != 0 {
            self.set_field(crate::creature_new::STEALTH_MODE, 1, u32::from(self.stealth_mode));
        }
        self.creature_size = r.int(s, "CreatureSize", 3).1;
        self.is_destroyable = r.byte(s, "IsDestroyable", 1).1 as u32;
        self.is_raiseable = r.byte(s, "IsRaiseable", 1).1 as u32;
        self.dead_selectable = r.byte(s, "DeadSelectable", 1).1 as u32;
        self.bonus_force_points = r.int(s, "BonusForcePoints", 7).1;
        self.assigned_pup = r.int(s, "AssignedPup", u32::MAX).1;
        self.player_created = r.int(s, "PlayerCreated", 0).1;
        let state = r.byte(s, "AmbientAnimState", 0).1;
        self.set_ambient_animation_state(state);
        // Animation: not modelled.
        let (found, fired) = r.byte(s, "CreatnScrptFird", 0);
        if found {
            self.creation_script_fired = fired as u32;
        } else if from_save {
            self.creation_script_fired = 1;
        }
        self.read_scripts(r, s);
        true
    }

    /// LoadCreature after ReadItemsFromGff (git.rs's): ReadSpellsFromGff, the disguise,
    /// Listening, the expressions, ForceAlwaysUpdate, PostProcess (raiseable, the racial type
    /// effect), LoadFollowInfo, LoadObjectState (the effects, Commandable). The effects go through
    /// ApplyEffect with their handlers (creature_load.rs) as the game's load runs them, so the list
    /// holds what the handlers keep and make: a saved beam (32) applies a copy of itself as a visual
    /// (30) again at every load, while the copy saved beside it is skipped (SkipOnLoad).
    pub fn load_tail<R: Reader + ?Sized>(&mut self, r: &R, s: u32, rules: &dyn Rules) {
        self.read_spells(r, s, rules);
        let disguised = r.byte(s, "PM_IsDisguised", 0).1;
        self.is_disguised = disguised as u32;
        if disguised != 0 {
            self.disguise_appearance = r.word(s, "PM_Appearance", 0).1;
        }
        self.listening = r.byte(s, "Listening", 0).1 as u32;
        self.read_expressions(r, s);
        self.force_always_update = r.byte(s, "ForceAlwaysUpdate", 0).1 as u32;
        // PostProcess (creature_template.rs): the faction, the racial type effect, the death state,
        // a player character raiseable (IsPC as the stats read it).
        self.post_process(rules);
        // LoadFollowInfo: a FollowInfo struct's follow info.
        self.load_follow_info(r, s);
        // LoadObjectState, last: the effects, then Commandable (its variables and actions:
        // not modelled).
        self.load_effects_handled(r, s, rules, false);
        self.commandable = r.byte(s, "Commandable", 1).1 as u32;
    }
}
