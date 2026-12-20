//! tsl-rules' level-up traits (`levelup::LevelTables`, `levelup::LevelUp`) over tsl-world's
//! creatures and tables: the writes made on the view's creatures (a view made with
//! `RulesView::new_mut`), the game's own functions the level up calls recorded in
//! `RuleWrites::level_calls` for the caller (tsl-sim) to carry out.
//!
//! The class, feat and spell reads come from `RuleTables::level_rules` (rules_load.rs's
//! structures); a view over tables without them answers 0 and empty lists.

use tsl_rules::levelup::{ClassFeat, ClassSpell, FeatRules, LevelStats as Record, LevelTables, LevelUp};
use tsl_rules::{Ability, Answer, FeatList, Left};

use crate::ObjectId;
use crate::rules_view::{ItemRef, RulesView};
use crate::stats::{FeatUse, LevelStats};
use crate::tables::LevelRules;

/// A call the level up makes into the rest of the game, as the view recorded it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LevelCall {
    Achievement(i32),
    /// CSWSCreatureStats::UpdateCombatInformation on the creature's stats.
    UpdateCombatInformation(ObjectId),
    /// The module's level-up event (CScriptEvent 0x25, AddEventAbsoluteTime(0, 0, creature,
    /// module, 10, event)).
    SignalLevelUp { creature: u32, module: u32 },
    /// on a party NPC.
    RefreshPartyNpc(ObjectId),
    /// UnequipItem.
    Unequip { creature: ObjectId, slot: u32 },
    /// The client's level-up notice.
    NotifyClient { creature: u32, level: u8 },
}

/// A tsl-world level record as tsl-rules' data (the skill changes: the first eight skills, all
/// a KOTOR II save keeps).
pub fn record_of(r: &LevelStats, skill_count: u8) -> Record {
    let mut out = Record::new(skill_count);
    out.known = r.known.iter().map(|&v| v as i32).collect();
    out.removed = r.removed.iter().map(|&v| v as i32).collect();
    out.feats = r.feats.clone();
    for (i, &c) in r.skill_changes.iter().enumerate() {
        out.set_skill_change(i as u16, c as i8);
    }
    out.skill_points = r.skill_points;
    out.ability = r.ability;
    out.hit_die = r.hit_die;
    out.class = r.class;
    out.force_die = r.force;
    out
}

/// tsl-rules' record as tsl-world's (what the stats' list keeps).
pub fn stored(r: &Record) -> LevelStats {
    let mut skill_changes = [0u8; 8];
    for (i, c) in skill_changes.iter_mut().enumerate() {
        *c = r.skill_change(i as u16) as u8;
    }
    LevelStats {
        skill_points: r.skill_points,
        ability: r.ability,
        hit_die: r.hit_die,
        class: r.class,
        force: r.force_die,
        known: r.known.iter().map(|&v| v as u32).collect(),
        removed: r.removed.iter().map(|&v| v as u32).collect(),
        skill_changes,
        feats: r.feats.clone(),
    }
}

/// An ability's place in tsl-world's `abilities` (Str, Dex, Int, Wis, Con, Cha).
fn read_order(ability: Ability) -> usize {
    match ability {
        Ability::Str => 0,
        Ability::Dex => 1,
        Ability::Int => 2,
        Ability::Wis => 3,
        Ability::Con => 4,
        Ability::Cha => 5,
    }
}

impl RulesView<'_> {
    fn level_rules(&self) -> Option<&LevelRules> {
        self.tables.level_rules.as_ref()
    }

    fn class_def(&self, c: u8) -> Option<&crate::rules_load::Class> {
        self.level_rules()?.classes.get(c as usize)
    }
}

impl LevelTables for RulesView<'_> {
    fn class_hit_die(&self, c: u8) -> u8 {
        self.class_def(c).map_or(0, |d| d.hit_die)
    }
    fn class_force_die(&self, c: u8) -> u8 {
        self.class_def(c).map_or(0, |d| d.force_die)
    }
    fn class_skill_point_base(&self, c: u8) -> u8 {
        self.class_def(c).map_or(0, |d| d.skill_point_base)
    }
    fn class_primary_ability(&self, c: u8) -> u8 {
        self.class_def(c).map_or(0, |d| d.primary_ability)
    }
    fn class_spell_caster(&self, c: u8) -> u32 {
        self.class_def(c).map_or(0, |d| d.spell_caster)
    }
    /// + i (regular) and + i (bonus): at 0, the byte before each table.
    fn class_feat_gain(&self, c: u8, bonus: bool, i: u8) -> u8 {
        let Some(d) = self.class_def(c) else { return 0 };
        match (bonus, i) {
            (false, 0) => d.bonus_feats[49],
            (true, 0) => d.spells_known[49],
            (false, i) => d.regular_feats.get(i as usize - 1).copied().unwrap_or(0),
            (true, i) => d.bonus_feats.get(i as usize - 1).copied().unwrap_or(0),
        }
    }
    fn class_feat_count(&self, c: u8) -> u16 {
        self.class_def(c).and_then(|d| d.feats.as_ref()).map_or(0, |(_, r)| r.len() as u16)
    }
    /// A record past those the loader filled is zeroed, its recommendation the heap's (0 here).
    fn class_feat(&self, c: u8, i: u16) -> ClassFeat {
        let r = &self.class_def(c).and_then(|d| d.feats.as_ref()).expect("a class with feat records").1[i as usize];
        ClassFeat { feat: r.feat, granted: r.granted, list: r.list, recommended: r.recommended.unwrap_or(0) }
    }
    fn class_skill_recommended(&self, c: u8, i: u16) -> i32 {
        self.tables.classes[c as usize].skills[i as usize].recommended
    }
    fn class_spell_count(&self, c: u8) -> u16 {
        self.class_def(c).map_or(0, |d| d.spells.len() as u16)
    }
    fn class_spell(&self, c: u8, i: u16) -> ClassSpell {
        let r = self.class_def(c).expect("a class").spells[i as usize];
        ClassSpell { spell: r.spell, light: r.light, dark: r.dark, user_type: r.user_type }
    }
    fn feat_rules(&self, f: u16) -> FeatRules {
        let Some(d) = self.level_rules().and_then(|l| l.feats.get(f as usize)) else { return FeatRules::default() };
        FeatRules {
            min_attack: d.min_attack,
            min_level: d.min_level.unwrap_or(0),
            min_abilities: d.min_abilities,
            min_spell_level: d.min_spell_level,
            prereqs: d.prereqs,
            or_prereqs: d.or_prereqs,
            req_skill: d.req_skill,
            npcs: d.npcs,
        }
    }
    fn spell_count(&self) -> Answer<u32> {
        Ok(self.tables.spells.len() as u32)
    }
    fn spell_class_level(&self, sp: i32, i: u8) -> u8 {
        self.tables.spells[sp as usize].class_levels.get(i as usize).copied().unwrap_or(0xff)
    }
    /// : the prerequisites, the master spells, Exclusion, ForbidItemMask
    /// RequireItemMask, FormMask; Left past them (ItemTargeting's byte and the heap's).
    fn spell_dword(&self, sp: i32, offset: u16) -> Answer<i32> {
        let d = self.level_rules().and_then(|l| l.spells.get(sp as usize)).ok_or(Left)?;
        Ok(match offset {
            0x16c..=0x17f => d.prerequisite_ids[(offset as usize - 0x16c) / 4],
            0x180..=0x193 => d.master_spell_ids[(offset as usize - 0x180) / 4],
            0x194 => d.exclusion,
            0x198 => d.forbid_mask,
            0x19c => d.require_mask,
            0x1a0 => d.form_mask,
            _ => return Err(Left),
        })
    }
}

impl LevelUp for RulesView<'_> {
    fn skill_points(&self, s: ObjectId) -> u16 {
        self.c(s).stats.rules.skill_points
    }
    fn tag_is(&self, c: ObjectId, tag: &[u8]) -> bool {
        self.c(c).object.tag.eq_ignore_ascii_case(tag)
    }
    fn player_made(&self, c: ObjectId) -> i32 {
        self.c(c).player_created as i32
    }
    fn level_record_data(&self, r: (ObjectId, u16)) -> Record {
        let skills = self.tables.skills.len() as u8;
        record_of(&self.c(r.0).stats.rules.level_stats[r.1 as usize], skills)
    }
    fn module_id(&self) -> Option<u32> {
        (self.server.module != crate::INVALID.0).then_some(self.server.module)
    }
    fn party_npc_object(&self, npc: i32) -> u32 {
        let i = npc as usize;
        if self.server.npc_available.get(i).copied().unwrap_or(0) != 0 { self.server.npc_objects[i] } else { crate::INVALID.0 }
    }

    fn push_level_record(&mut self, s: ObjectId, r: &Record) {
        self.c_mut(s).stats.rules.level_stats.push(stored(r));
    }
    fn remove_level_record(&mut self, s: ObjectId, r: (ObjectId, u16)) {
        let list = &mut self.c_mut(s).stats.rules.level_stats;
        if (r.1 as usize) < list.len() {
            list.remove(r.1 as usize);
        }
    }
    fn set_class_count(&mut self, s: ObjectId, count: u8) {
        self.c_mut(s).stats.rules.class_count = count;
    }
    fn set_slot_class(&mut self, s: ObjectId, slot: u8, class: u8) {
        if let Some(c) = self.c_mut(s).stats.rules.classes.get_mut(slot as usize) {
            c.class = class;
        }
    }
    fn set_slot_level(&mut self, s: ObjectId, slot: u8, level: u8) {
        if let Some(c) = self.c_mut(s).stats.rules.classes.get_mut(slot as usize) {
            c.level = level;
        }
    }
    fn set_base_max_hit_points(&mut self, c: ObjectId, value: u32) {
        self.c_mut(c).object.max_hp = value;
    }
    fn set_base_max_force_points(&mut self, s: ObjectId, value: i16) {
        self.c_mut(s).stats.force_points = value as u16;
    }
    fn set_ability_base(&mut self, s: ObjectId, ability: Ability, value: u8) {
        self.c_mut(s).stats.abilities[read_order(ability)] = value;
    }
    fn set_skill_rank(&mut self, s: ObjectId, skill: u8, rank: i8) {
        let count = self.tables.skills.len() as u8;
        self.c_mut(s).stats.rules.set_skill_rank(skill, rank, count);
    }
    fn set_skill_points(&mut self, s: ObjectId, value: u16) {
        self.c_mut(s).stats.rules.skill_points = value;
    }
    fn feat_list_push(&mut self, s: ObjectId, list: FeatList, feat: u16) {
        let r = &mut self.c_mut(s).stats.rules;
        match list {
            FeatList::Feats => r.feats.push(feat),
            FeatList::BonusFeats => r.bonus_feats.push(feat),
        }
    }
    fn feat_list_remove_at(&mut self, s: ObjectId, list: FeatList, index: usize) {
        let r = &mut self.c_mut(s).stats.rules;
        let l = match list {
            FeatList::Feats => &mut r.feats,
            FeatList::BonusFeats => &mut r.bonus_feats,
        };
        if index < l.len() {
            l.remove(index);
        }
    }
    fn feat_use_push(&mut self, s: ObjectId, feat: u16) {
        self.c_mut(s).stats.rules.feat_uses.push(FeatUse { feat, used: 0 });
    }
    fn feat_use_remove_at(&mut self, s: ObjectId, index: usize) {
        let uses = &mut self.c_mut(s).stats.rules.feat_uses;
        if index < uses.len() {
            uses.remove(index);
        }
    }
    fn known_push(&mut self, s: ObjectId, slot: u8, kind: u8, spell: i32) {
        if let Some(c) = self.c_mut(s).stats.rules.classes.get_mut(slot as usize) {
            c.known[kind as usize & 1].push(spell);
        }
    }
    fn known_remove(&mut self, s: ObjectId, slot: u8, kind: u8, spell: i32) {
        if let Some(c) = self.c_mut(s).stats.rules.classes.get_mut(slot as usize) {
            let list = &mut c.known[kind as usize & 1];
            if let Some(i) = list.iter().position(|&v| v == spell) {
                list.remove(i);
            }
        }
    }

    fn achievement(&mut self, n: i32) {
        self.writes.level_calls.push(LevelCall::Achievement(n));
    }
    /// Not modelled (tsl-world keeps the combat information bytes at the constructor's values):
    /// recorded.
    fn update_combat_information(&mut self, s: ObjectId) -> Answer<()> {
        self.writes.level_calls.push(LevelCall::UpdateCombatInformation(s));
        Ok(())
    }
    fn signal_level_up(&mut self, creature: u32, module: u32) -> Answer<()> {
        self.writes.level_calls.push(LevelCall::SignalLevelUp { creature, module });
        Ok(())
    }
    fn refresh_party_npc(&mut self, npc: ObjectId) -> Answer<()> {
        self.writes.level_calls.push(LevelCall::RefreshPartyNpc(npc));
        Ok(())
    }
    /// CanEquipItem isn't standalone (tsl-items leaves it to the game too): every item is taken to
    /// still fit, and the question recorded.
    fn item_still_fits(&self, c: ObjectId, item: ItemRef, _slot: u32) -> Answer<bool> {
        let _ = (c, item);
        Ok(true)
    }
    fn unequip(&mut self, c: ObjectId, item: ItemRef) -> Answer<()> {
        let slot = self.c(c).equipment.get(item.index as usize).map_or(0, |e| e.0);
        self.writes.level_calls.push(LevelCall::Unequip { creature: c, slot });
        Ok(())
    }
    fn notify_client_level(&mut self, creature: u32, level: u8) {
        self.writes.level_calls.push(LevelCall::NotifyClient { creature, level });
    }
}
