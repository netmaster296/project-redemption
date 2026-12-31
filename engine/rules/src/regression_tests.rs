use std::collections::HashMap;

use crate::attributes::adjust_spell_uses_per_day;
use crate::combat::{
    CANTINA_BRAWLER_DESC, CANTINA_BRAWLER_NAME, FEAT_CANTINA_BRAWLER, FEAT_TACTICAL_INSIGHT,
    PROPERTY_KEEN, STRREF_CANTINA_BRAWLER_DESC, STRREF_CANTINA_BRAWLER_NAME,
    STRREF_TACTICAL_INSIGHT_DESC, STRREF_TACTICAL_INSIGHT_NAME, TACTICAL_INSIGHT_DESC,
    TACTICAL_INSIGHT_ICON, TACTICAL_INSIGHT_NAME, cantina_brawler_strref_text, critical_multiplier,
    critical_threat, custom_feat_strref_text, int_critical_threat_bonus, melee_attack_bonus,
    melee_damage_bonus, ranged_attack_bonus, ranged_damage_bonus, tactical_insight_attack_bonus,
    tactical_insight_strref_text,
};
use crate::effect_handlers::{Apply, Remove};
use crate::stats::{can_cast_as_class, has_spell};
use crate::versus::{armor_class_versus, attack_modifier_versus, damage_bonus, invisible};
use crate::*;

#[derive(Clone, Debug)]
struct Eff {
    id: u64,
    kind: u16,
    subtype: u16,
    creator: u32,
    spell: i32,
    ints: Vec<i32>,
}

struct MockRules {
    class_id: u8,
    class_level: u8,
    spell_gain: u8,
    spell_known: u8,
    slot_uses: u8,
    slot_slots: u8,
    fp: i16,
    fp_bonus: u16,
    hp: i16,
    alignment: i16,
    effects: Vec<Eff>,
    seen_targets: HashMap<(u32, u32), bool>,
    ac_parts: HashMap<AcPart, i8>,
    dmg_imm: [i8; 15],
    move_rate: f32,
    effect_starts: HashMap<u16, u16>,
    feats: Vec<u16>,
    known: Vec<i32>,
    right_item: Option<(i32, u32, u8)>, // (base_type, wield, ranged)
    left_item: Option<(i32, u32, u8)>,
    force_body: Option<i32>,
    str_mod: i8,
    int_mod: i8,
    right_crit_threat: u8,
    right_keen: bool,
    attack_special: u16,
    attack_kind: u8,
    attack_ranged: i32,
    notes: HashMap<Note, u8>,
}

impl Default for MockRules {
    fn default() -> Self {
        Self {
            class_id: 3, // Jedi Guardian
            class_level: 10,
            spell_gain: 1,
            spell_known: 2,
            slot_uses: 1,
            slot_slots: 5,
            fp: 50,
            fp_bonus: 0,
            hp: 50,
            alignment: 50,
            effects: Vec::new(),
            seen_targets: HashMap::new(),
            ac_parts: HashMap::new(),
            dmg_imm: [0; 15],
            move_rate: 1.0,
            effect_starts: HashMap::new(),
            feats: Vec::new(),
            known: Vec::new(),
            right_item: None,
            left_item: None,
            force_body: None,
            str_mod: 0,
            int_mod: 0,
            right_crit_threat: 0,
            right_keen: false,
            attack_special: 0,
            attack_kind: 0,
            attack_ranged: 0,
            notes: HashMap::new(),
        }
    }
}

impl Handles for MockRules {
    type Creature = u32;
    type Stats = u32;
    type Object = u32;
    type Effect = usize;
    type Item = u32;
    type BaseItem = u32;
    type Inventory = u32;
    type Round = u32;
    type Attack = u32;
    type Feat = u16;
    type Class = u8;
    type Spell = i32;
    type Property = u32;
    type LevelRecord = u32;
    type Visible = bool;
    type Placeable = u32;
}

impl Tables for MockRules {
    fn rules(&self) -> Answer<()> { Ok(()) }
    fn feat_count(&self) -> Answer<u16> { Ok(300) }
    fn feat_entry(&self, id: u16) -> u16 { id }
    fn feat_defined(&self, _: u16) -> bool { true }
    fn feat_uses_per_day(&self, _: u16) -> u8 { 0xff }
    fn race_count(&self) -> Answer<u8> { Ok(10) }
    fn skill_count(&self) -> Answer<u8> { Ok(8) }
    fn class(&self, id: u8) -> Answer<Option<u8>> { Ok(Some(id)) }
    fn race_adjustment(&self, _: u16, _: Ability) -> Answer<i8> { Ok(0) }
    fn skill_key_ability(&self, _: u16) -> Answer<Option<i32>> { Ok(None) }
    fn skill_flags(&self, _: u16) -> Answer<Option<u32>> { Ok(None) }
    fn spell(&self, id: i32) -> Option<i32> { Some(id) }
    fn spell_force_cost(&self, _: i32) -> u8 { 20 }
    fn spell_side(&self, _: i32) -> i8 { 0 }
    fn spell_user_type(&self, _: i32) -> u8 { 1 }
    fn force_adjust(&self, _: i32, _: bool) -> Answer<f32> { Ok(1.0) }
    fn experience_for_level(&self, _: u8) -> Answer<u32> { Ok(0) }
    fn difficulty_option(&self, _: u32, _: u32) -> Answer<u8> { Ok(0) }
    fn autobalance(&self, _: u8, _: &[u8]) -> Answer<f32> { Ok(1.0) }
    fn class_table_byte(&self, _: u8, table: ClassTable, _: u8) -> u8 {
        match table {
            ClassTable::SpellGain => self.spell_gain,
            ClassTable::SpellKnown => self.spell_known,
            _ => 0,
        }
    }
    fn class_natural_ac(&self, _: u8, _: u8) -> Option<i8> { Some(0) }
    fn class_skill_count(&self, _: u8) -> u16 { 0 }
    fn class_skill(&self, _: u8, _: u16) -> u16 { 0 }
    fn class_skill_value(&self, _: u8, _: u16) -> u32 { 0 }
}

impl CreatureStats for MockRules {
    fn stats_creature(&self, s: u32) -> Option<u32> { Some(s) }
    fn is_pc(&self, _: u32) -> i32 { 1 }
    fn experience(&self, _: u32) -> u32 { 0 }
    fn class_count(&self, _: u32) -> u8 { 1 }
    fn slot_class(&self, _: u32, _: u8) -> u8 { self.class_id }
    fn slot_level(&self, _: u32, _: u8) -> u8 { self.class_level }
    fn slot_drained(&self, _: u32, _: u8) -> u8 { 0 }
    fn known_count(&self, _: u32, _: u8, kind: u8) -> u16 { if kind == 0 { self.known.len() as u16 } else { 0 } }
    fn known(&self, _: u32, _: u8, _: u8, i: u16) -> i32 { self.known[i as usize] }
    fn race(&self, _: u32) -> u16 { 6 }
    fn ability_base(&self, _: u32, _: Ability) -> u8 { 10 }
    fn ability_modifier(&self, _: u32, ab: Ability) -> i8 {
        match ab {
            Ability::Str => self.str_mod,
            Ability::Int => self.int_mod,
            _ => 0,
        }
    }
    fn ac_part(&self, _: u32, part: AcPart) -> i8 { self.ac_parts.get(&part).copied().unwrap_or(0) }
    fn fixed_attack_bonus(&self, _: u32) -> u8 { 0 }
    fn flat_damage_bonus(&self, _: u32) -> i8 { -1 }
    fn combat_info_byte(&self, _: u32, _: u8) -> u8 { 0 }
    fn base_max_force_points(&self, _: u32) -> i16 { 100 }
    fn force_points(&self, _: u32) -> i16 { self.fp }
    fn force_points_bonus(&self, _: u32) -> u16 { self.fp_bonus }
    fn first_effect(&self, _: u32, _: EffectGroup) -> u16 { 0 }
    fn spell_like_count(&self, _: u32) -> Option<i32> { Some(0) }
    fn spell_like(&self, _: u32, _: usize) -> SpellLike { SpellLike { spell: 0, ready: 0, uses: 0 } }
    fn has_skill_ranks(&self, _: u32) -> bool { false }
    fn skill_rank(&self, _: u32, _: u8) -> i8 { 0 }
    fn armor_check_penalty(&self, _: u32, _: u8) -> i8 { 0 }
    fn alignment(&self, _: u32) -> i16 { self.alignment }
    fn save_bonus(&self, _: u32, _: Save) -> i8 { 0 }
    fn feat_list_len(&self, _: u32, list: FeatList) -> i32 {
        if matches!(list, FeatList::Feats) { self.feats.len() as i32 } else { 0 }
    }
    fn feat_list_at(&self, _: u32, _: FeatList, i: usize) -> u16 { self.feats[i] }
    fn feat_use_count(&self, _: u32) -> i32 { 0 }
    fn feat_use_feat(&self, _: u32, _: usize) -> u16 { 0 }
    fn feat_use_used(&self, _: u32, _: usize) -> u8 { 0 }
    fn level_record_count(&self, _: u32) -> i32 { 0 }
    fn level_record(&self, _: u32, _: usize) -> Option<u32> { None }
    fn level_record_hit_points(&self, _: u32) -> u8 { 0 }
    fn level_record_force_points(&self, _: u32) -> u8 { 0 }
}

impl Creatures for MockRules {
    fn creature_stats(&self, c: u32) -> Option<u32> { Some(c) }
    fn creature_id(&self, c: u32) -> u32 { c }
    fn creature_object(&self, c: u32) -> Answer<Option<u32>> { Ok(Some(c)) }
    fn position(&self, _: u32) -> [f32; 3] { [0.0; 3] }
    fn base_max_hit_points(&self, _: u32) -> i16 { 50 }
    fn current_hit_points(&self, _: u32) -> Answer<i16> { Ok(self.hp) }
    fn dead(&self, _: u32) -> Answer<bool> { Ok(false) }
    fn own_max_hit_points(&self, _: u32) -> bool { true }
    fn effect_count(&self, _: u32) -> i32 {
        self.effects.len() as i32 + i32::from(self.force_body.is_some())
    }
    fn effect(&self, _: u32, i: usize) -> usize { i }
    fn multiplier_set(&self, _: u32) -> u8 { 0 }
    fn level_at_spawn(&self, _: u32) -> u8 { 1 }
    fn stance(&self, _: u32) -> u8 { 0 }
    fn size(&self, _: u32) -> i32 { 3 }
    fn attack_target(&self, _: u32) -> u32 { 0x7f00_0000 }
    fn attempted_attack_target(&self, _: u32) -> u32 { 0x7f00_0000 }
    fn sight_and_armor_flags(&self, _: u32) -> u8 { 0 }
    fn held_state(&self, _: u32) -> u8 { 0 }
    fn visible_entry(&self, c: u32, id: u32) -> Answer<Option<bool>> {
        Ok(self.seen_targets.get(&(c, id)).copied())
    }
    fn visible_seen(&self, v: bool) -> bool { v }
    fn combat_round(&self, c: u32) -> Option<u32> { Some(c) }
    fn dying(&self, _: u32) -> i32 { 0 }
    fn state_flag(&self, _: u32) -> u8 { 2 }
    fn active_form(&self, _: u32) -> i32 { 0 }
    fn inventory(&self, c: u32) -> Option<u32> { Some(c) }
    fn party_member(&self, _: u32) -> i32 { 1 }
    fn force_points_bonus_max(&self, _: u32) -> i32 { 0 }
    fn conversation(&self, _: u32) -> u32 { 0x7f00_0000 }
    fn area_has_alignment_zones(&self, _: u32) -> Answer<bool> { Ok(true) }
    fn object_creature(&self, o: u32) -> Answer<Option<u32>> { Ok(Some(o)) }
    fn effect_type(&self, e: usize) -> u16 {
        if e < self.effects.len() { self.effects[e].kind } else { 110 }
    }
    fn effect_creator(&self, e: usize) -> u32 {
        if e < self.effects.len() { self.effects[e].creator } else { 0 }
    }
    fn effect_spell(&self, e: usize) -> i32 {
        if e < self.effects.len() { self.effects[e].spell } else { -1 }
    }
    fn effect_int(&self, e: usize, n: usize) -> i32 {
        if e < self.effects.len() { self.effects[e].ints.get(n).copied().unwrap_or(0) } else { self.force_body.unwrap_or(-1) }
    }
}

impl Items for MockRules {
    fn item_in_slot(&self, _: u32, slot: u32) -> Answer<Option<u32>> {
        match slot {
            stats::SLOT_RIGHT => Ok(self.right_item.map(|_| 1)),
            stats::SLOT_LEFT => Ok(self.left_item.map(|_| 2)),
            _ => Ok(None),
        }
    }
    fn item_base(&self, item: u32) -> Answer<Option<u32>> { Ok(Some(item)) }
    fn item_base_type(&self, item: u32) -> i32 {
        match item {
            1 => self.right_item.map_or(0, |x| x.0),
            2 => self.left_item.map_or(0, |x| x.0),
            _ => 0,
        }
    }
    fn item_id(&self, i: u32) -> u32 { i }
    fn item_dex_bonus(&self, _: u32) -> i32 { 0 }
    fn item_special(&self, _: u32, _: u8) -> i32 { 0 }
    fn item_upgrades(&self, _: u32) -> u32 { 0 }
    fn property_count(&self, item: u32, list: u8) -> i32 {
        if item == 1 && list == 0 && self.right_keen { 1 } else { 0 }
    }
    fn property(&self, _: u32, _: u8, _: usize) -> u32 { 0 }
    fn property_type(&self, _: u32) -> u16 {
        if self.right_keen { PROPERTY_KEEN } else { 0 }
    }
    fn property_subtype(&self, _: u32) -> u16 { 0 }
    fn property_value(&self, _: u32) -> u16 { 0 }
    fn property_upgrade_slot(&self, _: u32) -> u8 { 0xff }
    fn base_field(&self, b: u32, field: BaseItemField) -> u32 {
        let info = match b {
            1 => self.right_item,
            2 => self.left_item,
            _ => None,
        };
        match (info, field) {
            (Some((_, wield, _)), BaseItemField::WieldType) => wield,
            (Some((_, _, ranged)), BaseItemField::Ranged) => u32::from(ranged),
            (Some((bt, _, _)), BaseItemField::SpecializationFeat) => if bt == 8 { 140 } else { 0xffff },
            (Some(_), BaseItemField::CriticalThreat) => u32::from(self.right_crit_threat),
            (Some(_), BaseItemField::DamageFlags) => 1,
            _ => 0,
        }
    }
}

impl CombatRounds for MockRules {
    fn round_creature(&self, r: u32) -> Option<u32> { Some(r) }
    fn round_field(&self, _: u32, _: RoundField) -> u32 { 0 }
    fn attack(&self, _: u32, _: u8) -> u32 { 0 }
    fn attack_kind(&self, _: u32) -> u8 { self.attack_kind }
    fn attack_ranged(&self, _: u32) -> i32 { self.attack_ranged }
    fn attack_special(&self, _: u32) -> u16 { self.attack_special }
    fn note(&self, _: u32, n: Note) -> u8 { self.notes.get(&n).copied().unwrap_or(0) }
    fn set_note(&mut self, _: u32, n: Note, v: u32) { self.notes.insert(n, v as u8); }
    fn set_offhand_attacks(&mut self, _: u32, _: u32) {}
}

impl Server for MockRules {
    fn creature_by_id(&self, id: u32) -> Answer<Option<u32>> { Ok(Some(id)) }
    fn item_by_id(&self, _: u32) -> Answer<Option<u32>> { Ok(None) }
    fn placeable_by_id(&self, _: u32) -> Answer<Option<u32>> { Ok(None) }
    fn placeable_skill_bonus(&self, _: u32) -> i32 { 0 }
    fn pc_level(&self) -> Answer<i32> { Ok(10) }
    fn played_npc(&self) -> Answer<i32> { Ok(-1) }
    fn party_count(&self) -> Answer<i32> { Ok(1) }
    fn party_member_npc(&self, _: usize) -> u32 { 0 }
    fn npc_available(&self, _: u32) -> u32 { 0 }
    fn npc_object(&self, _: u32) -> u32 { 0x7f00_0000 }
    fn client_party_count(&self) -> Answer<i32> { Ok(0) }
    fn client_party_id(&self, _: usize) -> u32 { 0x7f00_0000 }
    fn client_party_creature(&self, _: usize) -> Answer<u32> { Err(Left) }
    fn max_level(&self) -> Answer<i32> { Ok(50) }
    fn difficulty_level(&self) -> Answer<u32> { Ok(1) }
    fn combat_debug_log(&self) -> bool { false }
    fn skill_achievement_unlocked(&self) -> bool { false }
    fn rand_seed(&self) -> Answer<u32> { Ok(1) }
    fn set_rand_seed(&mut self, _: u32) {}
}

impl Effects for MockRules {
    fn effect_id(&self, e: usize) -> u64 { self.effects[e].id }
    fn effect_subtype(&self, e: usize) -> u16 { self.effects[e].subtype }
    fn effect_duration(&self, _: usize) -> u32 { 0 }
    fn effect_with_id(&self, _: usize) -> u32 { 1 }
    fn effect_integer(&self, e: usize, i: usize) -> Answer<i32> {
        self.effects[e].ints.get(i).copied().ok_or(Left)
    }
    fn set_effect_integer(&mut self, e: usize, i: usize, value: i32) { self.effects[e].ints[i] = value; }
    fn set_effect_flag_88(&mut self, _: usize, _: u32) {}
    fn effect_expiry(&self, _: usize) -> [u32; 2] { [0, 0] }
    fn set_effect_expiry(&mut self, _: usize, _: [u32; 2]) {}
    fn object_of(&self, c: u32) -> u32 { c }
    fn object_id(&self, o: u32) -> u32 { o }
    fn object_plot(&self, _: u32) -> i32 { 0 }
    fn object_is_creature(&self, _: u32) -> bool { true }
    fn object_effects(&self, _: u32) -> Answer<Vec<usize>> { Ok((0..self.effects.len()).collect()) }
    fn object_flag_214(&self, _: u32) -> u32 { 0 }
    fn only_visuals(&self, _: u32) -> u32 { 0 }
    fn set_only_visuals(&mut self, _: u32, _: u32) {}
    fn damage_immunities_native(&self, _: u32) -> bool { true }
    fn damage_immunity_by_flags_native(&self, _: u32) -> bool { true }
    fn damage_immunity_raw(&self, _: u32, bit: u8) -> i8 { self.dmg_imm[bit as usize] }
    fn set_damage_immunity_raw(&mut self, _: u32, bit: u8, value: u8) { self.dmg_imm[bit as usize] = value as i8; }
    fn creature_effect_field(&self, _: u32, f: CreatureEffectField) -> u32 {
        match f {
            CreatureEffectField::MovementRate => self.move_rate.to_bits(),
            _ => 0,
        }
    }
    fn set_creature_effect_field(&mut self, _: u32, f: CreatureEffectField, value: u32) {
        if matches!(f, CreatureEffectField::MovementRate) {
            self.move_rate = f32::from_bits(value);
        }
    }
    fn poison_effect(&self, _: u32) -> u64 { 0 }
    fn set_poison_effect(&mut self, _: u32, _: u64) {}
    fn send_feedback(&mut self, _: u32, _: u32) {}
    fn current_hit_points_alone(&self, _: u32) -> Answer<i16> { Ok(self.hp) }
    fn min_one_hp(&self, _: u32) -> u32 { 0 }
    fn set_current_hit_points_field(&mut self, _: u32, value: i32) { self.hp = value as i16; }
    fn set_ac_part(&mut self, _: u32, part: AcPart, value: i8) { self.ac_parts.insert(part, value); }
    fn set_ability_modifier(&mut self, _: u32, _: Ability, _: i8) {}
    fn stats_effect_field(&self, _: u32, _: StatsEffectField) -> u32 { 0 }
    fn set_stats_effect_field(&mut self, _: u32, _: StatsEffectField, _: u32) {}
    fn set_force_points(&mut self, _: u32, value: i16) { self.fp = value; }
    fn set_force_points_bonus(&mut self, _: u32, value: u16) { self.fp_bonus = value; }
    fn effect_start(&self, _: u32, kind: u16) -> u16 { self.effect_starts.get(&kind).copied().unwrap_or(0) }
    fn set_effect_start(&mut self, _: u32, kind: u16, index: u16) { self.effect_starts.insert(kind, index); }
    fn slot_spell_uses(&self, _: u32, _: u8) -> u8 { self.slot_uses }
    fn set_slot_spell_uses(&mut self, _: u32, _: u8, value: u8) { self.slot_uses = value; }
    fn slot_spell_slots(&self, _: u32, _: u8) -> u8 { self.slot_slots }
    fn set_slot_spell_slots(&mut self, _: u32, _: u8, value: u8) { self.slot_slots = value; }
    fn race_entry_missing(&self, _: u16) -> Answer<bool> { Ok(false) }
    fn float_math_exact(&self) -> bool { true }
}

impl EffectLists for MockRules {
    fn on_effect_applied(&mut self, _: u32, _: usize, _: u32) -> Answer<u32> { Ok(0) }
    fn on_effect_removed(&mut self, _: u32, _: usize) -> Answer<u32> { Ok(1) }
    fn world_time(&self) -> Answer<(u32, u32)> { Ok((0, 0)) }
    fn expiry_after(&self, _: (u32, u32), _: u32) -> Answer<[u32; 2]> { Ok([0, 0]) }
    fn list_insert(&mut self, _: u32, _: usize, _: i32) -> Answer<()> { Ok(()) }
    fn list_remove_at(&mut self, _: u32, _: i32) -> Answer<()> { Ok(()) }
    fn destroy_effect(&mut self, _: usize) -> Answer<()> { Ok(()) }
    fn update_effect_ptrs(&mut self, _: u32) -> Answer<()> { Ok(()) }
    fn update_attributes(&mut self, _: u32, _: usize) -> Answer<()> { Ok(()) }
    fn object_by_id(&self, id: u32) -> Answer<Option<u32>> { Ok(Some(id)) }
    fn as_sws_object(&self, o: u32) -> Answer<Option<u32>> { Ok(Some(o)) }
    fn add_effect_target(&mut self, _: u32, _: u32) -> Answer<()> { Ok(()) }
    fn release_effect_target(&mut self, _: u32, _: u32) -> Answer<()> { Ok(()) }
    fn remove_effect_by_id_nested(&mut self, _: u32, _: u64) -> Answer<u32> { Ok(0) }
    fn remove_effect_nested(&mut self, _: u32, _: usize) -> Answer<()> { Ok(()) }
    fn schedule_death(&mut self, _: u32, _: u32) -> Answer<()> { Ok(()) }
}

#[test]
fn adjust_spell_uses_per_day_clamps_to_zero_without_u8_underflow() {
    let mut w = MockRules::default();
    w.spell_known = 2; // new per_day = 2, old slots = 5 -> delta = -3, old uses = 1 -> clamps to 0 (not 254/255!).
    adjust_spell_uses_per_day(&mut w, 1, &[(1, 5)]).unwrap();
    assert_eq!((w.slot_slots, w.slot_uses), (2, 0));
}

#[test]
fn negative_force_points_never_wrap_and_force_body_agrees_between_has_spell_and_can_cast() {
    let mut w = MockRules::default();
    w.known = vec![42];
    w.fp = -5;
    assert_eq!(has_spell(&w, 1, 0, 42, true), Ok(false));
    assert_eq!(can_cast_as_class(&w, 1, 42, 0), Ok(false));
    // Force Body level 0 (cost 20 -> 10 FP + 10 HP): 10 FP and 11 HP -> both agree true; 10 HP -> both agree false!
    w.fp = 10;
    w.force_body = Some(0);
    w.hp = 11;
    assert_eq!(has_spell(&w, 1, 0, 42, true), Ok(true));
    assert_eq!(can_cast_as_class(&w, 1, 42, 0), Ok(true));
    w.hp = 10;
    assert_eq!(has_spell(&w, 1, 0, 42, true), Ok(false));
    assert_eq!(can_cast_as_class(&w, 1, 42, 0), Ok(false));
}

#[test]
fn versus_invisible_handles_stealth_type_63_and_alignment_group_without_left() {
    let mut w = MockRules::default();
    // EFFECT_STEALTH (63) without Err(Left): invisible when unseen, visible when spotted.
    w.effects.push(Eff { id: 1, kind: 63, subtype: 0, creator: 1, spell: -1, ints: vec![0, 0, 0] });
    assert_eq!(invisible(&w, 1, 2), Ok(true));
    w.seen_targets.insert((2, 1), true);
    assert_eq!(invisible(&w, 1, 2), Ok(false));

    // Alignment-gated invisibility (EFFECT_INVISIBILITY = 47): int(0)=kind(1), int(1)=race(10=any), int(3)=alignment_group(2=Light).
    w.effects.clear();
    w.seen_targets.clear();
    w.alignment = 85; // Light (group 2)
    w.effects.push(Eff { id: 2, kind: 47, subtype: 0, creator: 1, spell: -1, ints: vec![1, 10, 0, 2] });
    assert_eq!(invisible(&w, 1, 2), Ok(true));
    w.alignment = 15; // Dark (group 3 != 2)
    assert_eq!(invisible(&w, 1, 2), Ok(false));
}

#[test]
fn armor_class_versus_touch_ignores_armor_and_deflection_decrease_subtracts() {
    let mut w = MockRules::default();
    w.ac_parts.insert(AcPart::Armor, 6);
    w.ac_parts.insert(AcPart::Deflection, 4);
    // Conditional AC effects vs attacker race 6 (not universal any_race=10):
    // AC_INCREASE (+2 Armor, kind=2) and AC_DECREASE (-3 Deflection, kind=4).
    w.effects.push(Eff { id: 1, kind: 0x30, subtype: 0, creator: 1, spell: -1, ints: vec![2, 2, 6, 0, 0, 0x4007] });
    w.effects.push(Eff { id: 2, kind: 0x31, subtype: 0, creator: 1, spell: -1, ints: vec![4, 3, 6, 0, 0, 0x4007] });
    let normal = armor_class_versus(&mut w, 1, 2, false).unwrap();
    let touch = armor_class_versus(&mut w, 1, 2, true).unwrap();
    // Base 10 + Deflection(4) - DeflectionDecrease(3) = 11 for touch; normal adds Armor(6) + ArmorIncrease(2) = 19.
    assert_eq!(touch, 11, "touch AC must exclude armor bonuses and subtract deflection decreases");
    assert_eq!(normal, 19);
}

#[test]
fn melee_damage_bonus_grants_offhand_double_bladed_weapon_specialization() {
    let mut w = MockRules::default();
    // Double-bladed lightsaber (base 8, WIELD_DOUBLE = 3, ranged = 0) occupies SLOT_RIGHT only.
    w.right_item = Some((8, 3, 0));
    w.feats.push(140); // Weapon Specialization: Lightsaber
    let bonus = melee_damage_bonus(&w, 1, true).unwrap();
    assert_eq!(bonus, 2, "double-bladed offhand must read SLOT_RIGHT for Weapon Specialization");
    // Dual blasters (ranged = 1) must return 0 melee damage bonus.
    w.right_item = Some((12, 1, 1));
    w.left_item = Some((12, 1, 1));
    assert_eq!(melee_damage_bonus(&w, 1, true).unwrap(), 0);
}

#[test]
fn effect_handlers_immunity_clamp_movement_remove_ac_decrease_and_fp_drain() {
    // 1. Damage immunity >127% clamps to 100 (not -100i8), and type 17 removal skips removed effect.
    let mut w = MockRules::default();
    w.effects.push(Eff { id: 1, kind: 16, subtype: 0, creator: 1, spell: -1, ints: vec![1, 80] });
    w.effects.push(Eff { id: 2, kind: 16, subtype: 0, creator: 1, spell: -1, ints: vec![1, 80] });
    assert_eq!(Apply::DamageImmunityIncrease.run(&mut w, Some(1), Some(0), 0), Ok(0));
    assert_eq!(Apply::DamageImmunityIncrease.run(&mut w, Some(1), Some(1), 0), Ok(0));
    assert_eq!(w.dmg_imm[0], 100, "80 + 80 must clamp to 100, never wrap i8 to -96");
    w.effects.push(Eff { id: 3, kind: 17, subtype: 0, creator: 1, spell: -1, ints: vec![1, 30] });
    assert_eq!(Remove::DamageImmunityDecrease.run(&mut w, Some(1), Some(2)), Ok(1));
    assert_eq!(w.dmg_imm[0], 100, "removing type 17 skips itself instead of double-subtracting");

    // 2. Movement removal recomputes multiplicatively cleanly (1.5 remaining -> 1.5, not 2.5!).
    let mut w = MockRules::default();
    w.effects.push(Eff { id: 1, kind: 28, subtype: 0, creator: 1, spell: -1, ints: vec![50] }); // +50% -> 1.5x
    w.effects.push(Eff { id: 2, kind: 28, subtype: 0, creator: 1, spell: -1, ints: vec![20] }); // being removed
    assert_eq!(Remove::MovementSpeed.run(&mut w, Some(1), Some(1)), Ok(1));
    assert!((w.move_rate - 1.5).abs() < 1e-5, "remaining +50% speed should be 1.5x, got {}", w.move_rate);

    // 3. AC Decrease (0x31) scan does not stop early on AC Increase (0x30).
    let mut w = MockRules::default();
    w.effects.push(Eff { id: 1, kind: 0x30, subtype: 0, creator: 1, spell: -1, ints: vec![2, 4, 10, 0, 0, 0x7fff] });
    w.effects.push(Eff { id: 2, kind: 0x31, subtype: 0, creator: 1, spell: -1, ints: vec![2, 3, 10, 0, 0, 0x7fff] });
    w.effects.push(Eff { id: 3, kind: 0x31, subtype: 0, creator: 1, spell: -1, ints: vec![2, 1, 10, 0, 0, 0x7fff] });
    assert_eq!(Remove::AcDecrease.run(&mut w, Some(1), Some(2)), Ok(1));
    assert_eq!(w.ac_parts.get(&AcPart::ArmorPenalty), Some(&3), "remaining AC Decrease of 3 must survive");

    // 4. ForcePointLoss / DamageForcePoints drains bonus FP first without folding bonus into base FP.
    let mut w = MockRules::default();
    w.fp = 40;
    w.fp_bonus = 20;
    w.effects.push(Eff { id: 1, kind: 90, subtype: 0, creator: 1, spell: -1, ints: vec![15] });
    assert_eq!(Apply::ForcePointLoss.run(&mut w, Some(1), Some(0), 0), Ok(1));
    assert_eq!((w.fp, w.fp_bonus), (40, 5));
    w.effects.push(Eff { id: 2, kind: 95, subtype: 0, creator: 1, spell: -1, ints: vec![15] });
    assert_eq!(Apply::DamageForcePoints.run(&mut w, Some(1), Some(1), 0), Ok(1));
    assert_eq!((w.fp, w.fp_bonus), (30, 0));
}

#[test]
fn cantina_brawler_adds_positive_str_twice_to_unarmed_only_with_zero_other_effects() {
    // 0. Pure ASCII feat card metadata and StrRef resolution.
    assert!(CANTINA_BRAWLER_NAME.is_ascii());
    assert!(CANTINA_BRAWLER_DESC.is_ascii());
    assert_eq!(cantina_brawler_strref_text(STRREF_CANTINA_BRAWLER_NAME), Some(CANTINA_BRAWLER_NAME));
    assert_eq!(cantina_brawler_strref_text(STRREF_CANTINA_BRAWLER_DESC), Some(CANTINA_BRAWLER_DESC));
    assert_eq!(cantina_brawler_strref_text(0x0000_0001), None);

    // 1. Unarmed with positive STR (+4): melee_damage_bonus and versus::damage_bonus (Note::DamageStrength)
    //    both add +4 a second time -> +8 total on main unarmed (kind 7) and extra unarmed (kind 8).
    let mut base = MockRules { str_mod: 4, attack_kind: 7, ..MockRules::default() };
    let mut brawler = MockRules { str_mod: 4, attack_kind: 7, feats: vec![FEAT_CANTINA_BRAWLER], ..MockRules::default() };
    assert_eq!(melee_damage_bonus(&base, 1, false).unwrap(), 4);
    assert_eq!(melee_damage_bonus(&brawler, 1, false).unwrap(), 8);
    let base_dmg_bonus = damage_bonus(&mut base, 1, false).unwrap();
    let brawler_dmg_bonus = damage_bonus(&mut brawler, 1, false).unwrap();
    assert_eq!(base_dmg_bonus, brawler_dmg_bonus, "damage_bonus flat byte must stay unchanged");
    assert_eq!(base.notes.get(&Note::DamageStrength).copied().map(|b| b as i8), Some(4));
    assert_eq!(brawler.notes.get(&Note::DamageStrength).copied().map(|b| b as i8), Some(8));

    // Extra unarmed attack (kind 8, e.g. Flurry / Force Speed): also adds STR twice.
    brawler.attack_kind = 8;
    brawler.notes.clear();
    damage_bonus(&mut brawler, 1, false).unwrap();
    assert_eq!(brawler.notes.get(&Note::DamageStrength).copied().map(|b| b as i8), Some(8));

    // 2. Zero or negative STR modifier MUST NOT subtract twice!
    for s_mod in [0i8, -1, -2, -4] {
        let mut w = MockRules { str_mod: s_mod, attack_kind: 7, feats: vec![FEAT_CANTINA_BRAWLER], ..MockRules::default() };
        assert_eq!(melee_damage_bonus(&w, 1, false).unwrap(), i32::from(s_mod), "str_mod={s_mod}");
        damage_bonus(&mut w, 1, false).unwrap();
        assert_eq!(w.notes.get(&Note::DamageStrength).copied().map(|b| b as i8), Some(s_mod), "str_mod={s_mod}");
    }

    // 3. Armed melee (1H vibroblade, 2H sword, double-bladed saber) gets ZERO bonus!
    for (label, right, left, offhand, kind) in [
        ("1H vibroblade", Some((0, 1, 0)), None, false, 1u8),
        ("2H sword", Some((2, 2, 0)), None, false, 1u8),
        ("double-bladed saber main", Some((9, 3, 0)), None, false, 1u8),
        ("double-bladed saber offhand", Some((9, 3, 0)), None, true, 2u8),
        ("dual melee offhand", Some((0, 1, 0)), Some((0, 1, 0)), true, 2u8),
    ] {
        let mut without = MockRules { str_mod: 4, right_item: right, left_item: left, attack_kind: kind, ..MockRules::default() };
        let mut with = MockRules { str_mod: 4, right_item: right, left_item: left, attack_kind: kind, feats: vec![FEAT_CANTINA_BRAWLER], ..MockRules::default() };
        assert_eq!(
            melee_damage_bonus(&with, 1, offhand).unwrap(),
            melee_damage_bonus(&without, 1, offhand).unwrap(),
            "{label}: armed melee_damage_bonus must be unchanged"
        );
        damage_bonus(&mut without, 1, offhand).unwrap();
        damage_bonus(&mut with, 1, offhand).unwrap();
        assert_eq!(with.notes.get(&Note::DamageStrength), without.notes.get(&Note::DamageStrength), "{label}: armed Note::DamageStrength must be unchanged");
    }

    // 4. Ranged weapon gets ZERO bonus!
    let mut r_without = MockRules { str_mod: 4, right_item: Some((12, 1, 1)), attack_kind: 1, attack_ranged: 1, ..MockRules::default() };
    let mut r_with = MockRules { str_mod: 4, right_item: Some((12, 1, 1)), attack_kind: 1, attack_ranged: 1, feats: vec![FEAT_CANTINA_BRAWLER], ..MockRules::default() };
    assert_eq!(ranged_damage_bonus(&r_with, 1).unwrap(), ranged_damage_bonus(&r_without, 1).unwrap());
    assert_eq!(melee_damage_bonus(&r_with, 1, false).unwrap(), 0);
    damage_bonus(&mut r_without, 1, false).unwrap();
    damage_bonus(&mut r_with, 1, false).unwrap();
    assert_eq!(r_with.notes.get(&Note::DamageStrength), r_without.notes.get(&Note::DamageStrength));

    // 5. ZERO side effects on Attack Bonus, Armor Class, Critical Threat, Critical Multiplier, or Ranged Attack!
    let mut s_without = MockRules { str_mod: 4, attack_kind: 7, ..MockRules::default() };
    let mut s_with = MockRules { str_mod: 4, attack_kind: 7, feats: vec![FEAT_CANTINA_BRAWLER], ..MockRules::default() };
    assert_eq!(melee_attack_bonus(&s_with, 1, false, true, false, false).unwrap(), melee_attack_bonus(&s_without, 1, false, true, false, false).unwrap());
    assert_eq!(attack_modifier_versus(&mut s_with, 1, Some(2)).unwrap(), attack_modifier_versus(&mut s_without, 1, Some(2)).unwrap());
    assert_eq!(armor_class_versus(&mut s_with, 1, 2, false).unwrap(), armor_class_versus(&mut s_without, 1, 2, false).unwrap());
    assert_eq!(critical_threat(&s_with, 1, false).unwrap(), critical_threat(&s_without, 1, false).unwrap());
    assert_eq!(critical_multiplier(&s_with, 1, false).unwrap(), critical_multiplier(&s_without, 1, false).unwrap());
    assert_eq!(ranged_attack_bonus(&s_with, 1, false, true).unwrap(), ranged_attack_bonus(&s_without, 1, false, true).unwrap());
}

#[test]
fn int_critical_threat_bonus_scales_additively_after_keen_and_crit_strike_and_clamps_to_two() {
    // Exact pure formula curve across INT 6..=30 (mod -2..=+10).
    for (int_mod, want) in [
        (-3, 0),
        (-1, 0),
        (0, 0),  // INT 10-11: vanilla parity
        (1, 1),  // INT 12-13: +1 (+5%)
        (2, 1),  // INT 14-15: +1 (+5%)
        (3, 2),  // INT 16-17: +2 (+10%)
        (4, 2),  // INT 18-19: +2 (+10%)
        (5, 3),  // INT 20-21: +3 (+15%)
        (6, 3),  // INT 22-23: +3 (+15%)
        (7, 4),  // INT 24-25: +4 (+20% cap)
        (10, 4), // INT 30: still capped at +4
    ] {
        assert_eq!(int_critical_threat_bonus(int_mod), want, "int_mod={int_mod}");
    }

    // Standard lightsaber (19-20, base threat 2):
    // INT 10 (mod 0) -> 19; INT 12 (mod +1) -> 18; INT 16 (mod +3) -> 17; INT 24 (mod +7) -> 15.
    let mk_saber = |int_mod: i8, keen: bool, special: u16| MockRules {
        int_mod,
        right_item: Some((8, 1, 0)),
        right_crit_threat: 2,
        right_keen: keen,
        attack_special: special,
        ..MockRules::default()
    };
    assert_eq!(critical_threat(&mk_saber(0, false, 0), 1, false).unwrap(), 19);
    assert_eq!(critical_threat(&mk_saber(-2, false, 0), 1, false).unwrap(), 19);
    assert_eq!(critical_threat(&mk_saber(1, false, 0), 1, false).unwrap(), 18);
    assert_eq!(critical_threat(&mk_saber(3, false, 0), 1, false).unwrap(), 17);
    assert_eq!(critical_threat(&mk_saber(7, false, 0), 1, false).unwrap(), 15);

    // BALANCE RULE: Keen (2 -> 4) + Master Critical Strike (special 81 -> +6 = 10 -> 11-20),
    // THEN +INT bonus ADDITIVELY (mod +4 -> +2 -> total range 12 -> 9-20), NOT multiplied 4x!
    assert_eq!(critical_threat(&mk_saber(0, true, 81), 1, false).unwrap(), 11);
    assert_eq!(critical_threat(&mk_saber(4, true, 81), 1, false).unwrap(), 9);
    assert_eq!(critical_threat(&mk_saber(8, true, 81), 1, false).unwrap(), 7);

    // Extreme threat weapon + Keen + Master Crit Strike + INT 24+ clamps cleanly at 2 (natural 1 always misses!).
    let extreme = MockRules {
        int_mod: 10,
        right_item: Some((8, 1, 0)),
        right_crit_threat: 4, // 4 * 5 = 20 + 4 = 24 -> 21 - 24 = -3 -> clamped to 2!
        right_keen: true,
        attack_special: 81,
        ..MockRules::default()
    };
    assert_eq!(critical_threat(&extreme, 1, false).unwrap(), 2);

    // Unarmed (base threat 1): INT 10 -> 20, INT 16 (+2) -> 18.
    let unarmed_10 = MockRules { int_mod: 0, ..MockRules::default() };
    let unarmed_16 = MockRules { int_mod: 3, ..MockRules::default() };
    assert_eq!(critical_threat(&unarmed_10, 1, false).unwrap(), 20);
    assert_eq!(critical_threat(&unarmed_16, 1, false).unwrap(), 18);
}

#[test]
fn tactical_precognition_adds_positive_int_mod_to_melee_and_ranged_attack_only() {
    // Pure ASCII metadata, locked constants, and StrRef resolution.
    assert_eq!(FEAT_TACTICAL_INSIGHT, 0x10f);
    assert_eq!(STRREF_TACTICAL_INSIGHT_NAME, 0x00F0_0110);
    assert_eq!(STRREF_TACTICAL_INSIGHT_DESC, 0x00F0_0111);
    assert!(TACTICAL_INSIGHT_NAME.is_ascii());
    assert!(TACTICAL_INSIGHT_DESC.is_ascii());
    assert!(TACTICAL_INSIGHT_ICON.is_ascii() && TACTICAL_INSIGHT_ICON.len() <= 16);
    assert_eq!(TACTICAL_INSIGHT_NAME, "Tactical Precognition");
    assert_eq!(tactical_insight_strref_text(STRREF_TACTICAL_INSIGHT_NAME), Some(TACTICAL_INSIGHT_NAME));
    assert_eq!(tactical_insight_strref_text(STRREF_TACTICAL_INSIGHT_DESC), Some(TACTICAL_INSIGHT_DESC));
    assert_eq!(custom_feat_strref_text(STRREF_TACTICAL_INSIGHT_NAME), Some(TACTICAL_INSIGHT_NAME));
    assert_eq!(custom_feat_strref_text(STRREF_CANTINA_BRAWLER_NAME), Some(CANTINA_BRAWLER_NAME));
    assert_eq!(custom_feat_strref_text(0x0000_0001), None);

    // Helper boundary values.
    assert_eq!(tactical_insight_attack_bonus(false, 5), 0);
    assert_eq!(tactical_insight_attack_bonus(true, -2), 0);
    assert_eq!(tactical_insight_attack_bonus(true, 0), 0);
    assert_eq!(tactical_insight_attack_bonus(true, 4), 4);

    // Melee with_base=true gains +INT_mod; with_base=false stays unchanged (combat_info parity).
    let base_melee = MockRules {
        str_mod: 2,
        int_mod: 4,
        right_item: Some((8, 1, 0)),
        attack_kind: 1,
        ..MockRules::default()
    };
    let mut feat_melee = MockRules {
        feats: vec![FEAT_TACTICAL_INSIGHT],
        ..base_melee
    };
    let mut base_melee_mut = MockRules {
        str_mod: 2,
        int_mod: 4,
        right_item: Some((8, 1, 0)),
        attack_kind: 1,
        ..MockRules::default()
    };
    assert_eq!(
        melee_attack_bonus(&feat_melee, 1, false, true, false, false).unwrap()
            - melee_attack_bonus(&base_melee_mut, 1, false, true, false, false).unwrap(),
        4
    );
    assert_eq!(
        melee_attack_bonus(&feat_melee, 1, false, false, false, false).unwrap(),
        melee_attack_bonus(&base_melee_mut, 1, false, false, false, false).unwrap(),
        "with_base=false must remain unchanged"
    );
    assert_eq!(
        attack_modifier_versus(&mut feat_melee, 1, Some(2)).unwrap()
            - attack_modifier_versus(&mut base_melee_mut, 1, Some(2)).unwrap(),
        4,
        "live d20 attack_modifier_versus must include Tactical Precognition"
    );

    // Ranged with_base=true gains +INT_mod; with_base=false stays unchanged.
    let mut base_ranged = MockRules {
        int_mod: 3,
        right_item: Some((12, 1, 1)),
        attack_kind: 1,
        attack_ranged: 1,
        ..MockRules::default()
    };
    let mut feat_ranged = MockRules {
        int_mod: 3,
        right_item: Some((12, 1, 1)),
        attack_kind: 1,
        attack_ranged: 1,
        feats: vec![FEAT_TACTICAL_INSIGHT],
        ..MockRules::default()
    };
    assert_eq!(
        ranged_attack_bonus(&feat_ranged, 1, false, true).unwrap()
            - ranged_attack_bonus(&base_ranged, 1, false, true).unwrap(),
        3
    );
    assert_eq!(
        ranged_attack_bonus(&feat_ranged, 1, false, false).unwrap(),
        ranged_attack_bonus(&base_ranged, 1, false, false).unwrap()
    );
    assert_eq!(
        attack_modifier_versus(&mut feat_ranged, 1, Some(2)).unwrap()
            - attack_modifier_versus(&mut base_ranged, 1, Some(2)).unwrap(),
        3
    );

    // Negative INT never penalizes Attack; zero side effects on damage or AC.
    let mut neg_int = MockRules {
        str_mod: 2,
        int_mod: -2,
        right_item: Some((8, 1, 0)),
        attack_kind: 1,
        feats: vec![FEAT_TACTICAL_INSIGHT],
        ..MockRules::default()
    };
    let mut neg_base = MockRules {
        str_mod: 2,
        int_mod: -2,
        right_item: Some((8, 1, 0)),
        attack_kind: 1,
        ..MockRules::default()
    };
    assert_eq!(
        melee_attack_bonus(&neg_int, 1, false, true, false, false).unwrap(),
        melee_attack_bonus(&neg_base, 1, false, true, false, false).unwrap()
    );
    assert_eq!(
        attack_modifier_versus(&mut neg_int, 1, Some(2)).unwrap(),
        attack_modifier_versus(&mut neg_base, 1, Some(2)).unwrap()
    );
    assert_eq!(melee_damage_bonus(&feat_melee, 1, false).unwrap(), melee_damage_bonus(&base_melee_mut, 1, false).unwrap());
    assert_eq!(ranged_damage_bonus(&feat_ranged, 1).unwrap(), ranged_damage_bonus(&base_ranged, 1).unwrap());
    assert_eq!(armor_class_versus(&mut feat_melee, 1, 2, false).unwrap(), armor_class_versus(&mut base_melee_mut, 1, 2, false).unwrap());
}
