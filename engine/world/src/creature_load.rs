//! What the game's creature loaders do with equipment and effects, beyond the fields they read
//! (creature.rs): the creature stats a load leaves as the game do.
//!
//! - LoadObjectState's effects: each EffectList entry not to be skipped on load
//! and not equipped (SubType & 7 == 3: the equipping makes those again)
//! through `ApplyEffect(effect, 1, 0)` with its handler.
//! - PostProcess's racial type effect: a `CGameEffect(1)` of type 0x44 applied with
//! `ApplyEffect(effect, 0, 0)` while the creature's is set (so the effect is skipped on
//! the next load).
//!
//! Not modelled here (EquipItem's rest): UpdateCombatInformation, the worn weight, the
//! module's equip event (0x26), a party member's tutorial hint, the armour's appearance switch
//! (an equipped item that didn't fit); a death UpdateAttributesOnEffect
//! would schedule at load; PostProcess's faction, the death state and its appearance-dependent
//! information.

use std::sync::atomic::Ordering;

use tsl_items::can_equip::{EquipBase, EquipRules};
use tsl_items::properties::{self, ItemFlag, Property, PropertyWorld};
use tsl_rules::effect_list;
use tsl_rules::game_effect::{self, GameEffect};
use tsl_rules::{Answer, EffectLists, EffectTicks, Effects, Left, Need};

use crate::creature::Creature;
use crate::effects::{Effect, RACE_EFFECT};
use crate::gff::Reader;
use crate::item::Item;
use crate::object::{INVALID, ObjectId};
use crate::rules::Rules;
use crate::rules_view::{RulesServer, RulesView};
use crate::tables::RuleTables;

/// The body slot (CSWInventory's bit 1).
const SLOT_BODY: u32 = 2;
/// The second weapon set's slots: no properties applied (EquipItem's `apply` skips them).
const SECOND_SET: [u32; 2] = [0x4_0000, 0x8_0000];

/// The server a load's effects see: G_PC_LEVEL, the party table's NPC played in the player's
/// place, the effect id counter, and the player's
/// creature when the creature loading is it (CSWSPlayer::LoadCharacterFromIFO sets the
/// player's before anything is read).
fn load_server(rules: &dyn Rules, player: Option<ObjectId>) -> RulesServer {
    let effect_counter = rules.effect_counter().map_or(1, |c| c.load(Ordering::Relaxed));
    RulesServer { pc_level: rules.pc_level(), played_npc: rules.played_npc(), effect_counter, player: player.map_or(INVALID.0, |p| p.0), ..RulesServer::default() }
}

/// The counter as the view left it.
fn store_counter(rules: &dyn Rules, server: &RulesServer) {
    if let Some(c) = rules.effect_counter() {
        c.store(server.effect_counter, Ordering::Relaxed);
    }
}

/// A view of the creature alone, held to change, answering the game's unlifted handlers as their
/// kind suggests.
fn loading_view<'a>(tables: &'a RuleTables, c: &'a mut Creature, server: RulesServer) -> RulesView<'a> {
    let mut v = RulesView::new_mut(tables, vec![c], server);
    v.answer_unmodelled = true;
    v
}

impl Creature {
    /// CSWSObject::ApplyEffect(effect, loading, 0) on this creature as a loader calls it: tsl-rules'
    /// ApplyEffect with the effect handlers (`player`: the creature is the player's, as
    /// LoadCharacterFromIFO has it). A refused effect isn't kept. Without the rules' tables the
    /// creature is flagged (`rules_pending`) and the effect kept without its handler.
    pub fn apply_effect_handled(&mut self, effect: GameEffect, loading: u32, rules: &dyn Rules, player: bool) {
        let Some(tables) = rules.rule_tables() else {
            self.rules_pending = true;
            crate::effects::apply(&mut self.effects, &mut self.stats.rules.effect_ptrs, Effect::of(effect));
            return;
        };
        let id = self.object.id;
        let mut v = loading_view(tables, self, load_server(rules, player.then_some(id)));
        let e = v.add_loose(effect);
        let done = effect_list::apply_effect(&mut v, id, e, loading, 0);
        let server = v.server.clone();
        drop(v);
        store_counter(rules, &server);
        if done.is_err() {
            self.rules_pending = true;
        }
    }

    /// LoadObjectState's effects with their handlers: each entry not skipped on
    /// load and not equipped, `ApplyEffect(effect, 1, 0)`, in the list's order.
    pub fn load_effects_handled<R: Reader + ?Sized>(&mut self, r: &R, s: u32, rules: &dyn Rules, player: bool) {
        for effect in crate::effects::loaded_effects(r, s) {
            self.apply_effect_handled(effect.data, 1, rules, player);
        }
    }

    /// PostProcess's racial type effect: CGameEffect(1) (an id from the counter), type 0x44
    /// the innate duration (4), the creature as creator, its race as integer 0, applied with
    /// `ApplyEffect(effect, 0, 0)` while is 1.
    pub fn apply_race_effect_handled(&mut self, rules: &dyn Rules, player: bool) {
        let mut counter = rules.effect_counter().map_or(1, |c| c.load(Ordering::Relaxed));
        let mut e = GameEffect::constructed(1, &mut counter);
        if let Some(c) = rules.effect_counter() {
            c.store(counter, Ordering::Relaxed);
        }
        e.kind = RACE_EFFECT;
        e.subtype = e.subtype & 0xfff8 | 4;
        e.creator = self.object.id.0;
        e.set_int(0, self.stats.race as i32);
        let flag = self.effect_fields.flag_214;
        self.effect_fields.flag_214 = 1;
        self.apply_effect_handled(e, 0, rules, player);
        self.effect_fields.flag_214 = flag;
    }

    /// One Equip_ItemList item as ReadItemsFromGff equips it: CanEquipItem(item, &slot, 1, 1,
    /// 1), then EquipItem(slot, item, 1, 1, 0). Returns the item when CanEquipItem refused it (the
    /// loader puts it in the inventory instead). A check the lift can't answer (the gender
    /// limitation's address compare) equips it where the struct put it.
    pub fn equip_at_load(&mut self, slot: u32, mut item: Item, rules: &dyn Rules, player: bool) -> Option<Item> {
        let mut slot = slot;
        if !self.can_equip_at_load(&item, &mut slot, rules) {
            return Some(item);
        }
        self.equip_checked_at_load(slot, &mut item, rules, player);
        self.equipment.push((slot, item));
        if let Some(tables) = rules.rule_tables() {
            update_armor_ac(self, tables);
        }
        None
    }

    /// ReadItemsFromGff's CanEquipItem(item, &slot, 1, 1, 1):
    /// false when refused. Without the rules' tables, or where the standalone flow can't answer, the item
    /// stays where the struct put it (the creature flagged `rules_pending`).
    pub fn can_equip_at_load(&mut self, item: &Item, slot: &mut u32, rules: &dyn Rules) -> bool {
        let Some(tables) = rules.rule_tables() else {
            self.rules_pending = true;
            return true;
        };
        let mut check = LoadEquip { creature: self, item, tables, sent: Vec::new() };
        let (c, i) = (self.object.id.0, item.object.id.0);
        match tsl_items::can_equip::can_equip_item(&mut check, c, i, slot, true, true, true) {
            Ok(0) => false,
            Ok(_) => true,
            Err(Left) => {
                self.rules_pending = true;
                true
            }
        }
    }

    /// EquipItem(slot, item, 1, 1, 0)'s part tsl-world models before the item goes into the slot:
    /// its properties (nothing without the rules' tables).
    pub fn equip_checked_at_load(&mut self, slot: u32, item: &mut Item, rules: &dyn Rules, player: bool) {
        if rules.rule_tables().is_some() {
            self.equip_item_at_load(slot, item, rules, player);
        }
    }

    /// EquipItem's ApplyItemProperties for an item about to go
    /// into the slot: nothing for the second weapon set.
    fn equip_item_at_load(&mut self, slot: u32, item: &mut Item, rules: &dyn Rules, player: bool) {
        if SECOND_SET.contains(&slot) {
            return;
        }
        let Some(tables) = rules.rule_tables() else { return };
        let id = self.object.id;
        let mut v = loading_view(tables, self, load_server(rules, player.then_some(id)));
        let mut p = PropertyView { view: &mut v, item };
        let done = properties::apply_item_properties(&mut p, (), id, slot, 1);
        let server = v.server.clone();
        drop(v);
        store_counter(rules, &server);
        if done.is_err() {
            self.rules_pending = true;
        }
    }
}

/// : the stats' is the BaseAC of what the body slot holds (the last item
/// equipped there), 0 for nothing or a base item the table lacks.
pub fn update_armor_ac(c: &mut Creature, tables: &RuleTables) {
    let ac = c.equipment.iter().rev().find(|(s, _)| *s == SLOT_BODY).and_then(|(_, item)| tables.base_items.get(item.base_item as usize)).map_or(0, |b| b.base_ac);
    c.stats.rules.ac_parts[0] = ac as i8;
}

// --- the item property handlers' world ------------------------------------------------------

/// tsl-items' item property handlers over tsl-world: the creature through a rules view held to
/// change, the item beside it (EquipItem applies the properties before the item goes into its
/// slot). The item is ``: one per call.
pub struct PropertyView<'v, 'a> {
    pub view: &'v mut RulesView<'a>,
    pub item: &'v mut Item,
}

impl PropertyView<'_, '_> {
    fn base(&self) -> Option<&crate::tables::BaseItemDef> {
        self.view.tables.base_items.get(self.item.base_item as usize)
    }
}

fn property_of(p: &crate::properties::ItemProperty) -> Property {
    Property { kind: p.kind, subtype: p.subtype, cost_table: p.cost_table, cost_value: p.cost_value, param1_value: p.param1_value, upgrade_type: p.upgrade_type }
}

impl PropertyWorld for PropertyView<'_, '_> {
    type Creature = ObjectId;
    type Item = ();
    type Effect = (ObjectId, u32);

    fn item_id(&self, _: ()) -> u32 {
        self.item.object.id.0
    }
    fn passive_properties(&self, _: ()) -> Vec<Property> {
        self.item.properties[1].iter().map(property_of).collect()
    }
    fn active_properties(&self, _: ()) -> Vec<Property> {
        self.item.properties[0].iter().map(property_of).collect()
    }
    fn item_upgrades(&self, _: ()) -> u32 {
        self.item.upgrades
    }
    fn base_wield(&self, _: ()) -> Answer<u8> {
        Ok(self.base().need()?.wield)
    }
    fn base_ac_enchant(&self, _: ()) -> Answer<u8> {
        Ok(self.base().need()?.ac_enchant)
    }
    fn base_damage_flags(&self, _: ()) -> Answer<i32> {
        Ok(self.base().map_or(0, |b| b.damage_flags as i32))
    }
    fn set_item_flag(&mut self, _: (), flag: ItemFlag) {
        let f = &mut self.item.equipped_fields;
        match flag {
            ItemFlag::DoorCutting => f.door_cutting = 1,
            ItemFlag::DoorSabering => f.door_sabering = 1,
            ItemFlag::RapidShot => f.rapid_shot = 1,
            ItemFlag::Sniper => f.sniper = 1,
        }
    }
    fn item_dex_bonus(&self, _: ()) -> i32 {
        self.item.equipped_fields.dex_bonus
    }
    fn set_item_dex_bonus(&mut self, _: (), value: i32) {
        self.item.equipped_fields.dex_bonus = value;
    }
    fn cost_table_present(&self, table: u8) -> Answer<bool> {
        Ok(self.view.tables.combat.cost_tables.get(table as usize).is_some_and(Option::is_some))
    }
    fn cost_table_int(&self, table: u8, row: i32, column: &[u8]) -> Answer<(Option<i32>, bool)> {
        let t = self.view.tables.combat.cost_tables.get(table as usize).and_then(Option::as_ref).need()?;
        Ok(t.int_entry(row, column))
    }
    fn melee_cost_int(&self, row: i32, column: &[u8]) -> Answer<(Option<i32>, bool)> {
        Ok(self.view.tables.combat.melee_cost.as_ref().need()?.int_entry(row, column))
    }
    fn any_race(&self) -> Answer<u8> {
        Ok(self.view.tables.races.len() as u8)
    }
    /// A tsl-world creature always has stats.
    fn has_stats(&self, _c: ObjectId) -> bool {
        true
    }
    fn dampen_counter(&self, c: ObjectId) -> u8 {
        self.view.creature(c).map_or(0, |c| c.effect_fields.dampen_sound)
    }
    fn set_dampen_counter(&mut self, c: ObjectId, value: u8) {
        if let Some(c) = self.view.owned(c) {
            c.effect_fields.dampen_sound = value;
        }
    }
    fn new_effect(&mut self, with_id: bool) -> Answer<(ObjectId, u32)> {
        let e = GameEffect::constructed(with_id as u32, &mut self.view.server.effect_counter);
        Ok(self.view.add_loose(e))
    }
    fn set_effect_type(&mut self, e: (ObjectId, u32), kind: u16) {
        self.view.effect_mut(e).kind = kind;
    }
    fn set_effect_subtype(&mut self, e: (ObjectId, u32), subtype: u16) {
        self.view.effect_mut(e).subtype = subtype;
    }
    /// SetCreator(the item's id): an item isn't one of the view's creatures, so the effect keeps
    /// its spell (-1).
    fn set_effect_creator(&mut self, e: (ObjectId, u32), id: u32) -> Answer<()> {
        EffectTicks::set_effect_creator(self.view, e, id)
    }
    fn set_effect_integer(&mut self, e: (ObjectId, u32), index: usize, value: i32) {
        self.view.effect_mut(e).data.set_int(index, value);
    }
    /// `new CGameEffect(0)` (no id), then CopyEffect(from, 0): the id it lacks, everything else.
    fn copy_effect(&mut self, from: (ObjectId, u32)) -> Answer<(ObjectId, u32)> {
        let source = self.view.effect_of(from).data.clone();
        let copy = game_effect::copied(&GameEffect::new(0, 0), &source, false);
        Ok(self.view.add_loose(copy))
    }
    fn apply_effect(&mut self, c: ObjectId, e: (ObjectId, u32), loading: u32, siblings: u32) -> Answer<()> {
        effect_list::apply_effect(self.view, c, e, loading, siblings)
    }
    fn discard_effect(&mut self, e: (ObjectId, u32)) {
        let _ = self.view.destroy_effect(e);
    }
    /// The game leaks it; here it's simply gone.
    fn leak_effect(&mut self, e: (ObjectId, u32)) {
        let _ = self.view.destroy_effect(e);
    }
    fn effects(&self, c: ObjectId) -> Answer<Vec<(ObjectId, u32)>> {
        self.view.object_effects(c)
    }
    fn first_index(&self, c: ObjectId, kind: u16) -> Answer<u16> {
        Ok(self.view.effect_start(c, kind))
    }
    fn effect_type(&self, e: (ObjectId, u32)) -> u16 {
        tsl_rules::Creatures::effect_type(self.view, e)
    }
    fn effect_subtype(&self, e: (ObjectId, u32)) -> u16 {
        Effects::effect_subtype(self.view, e)
    }
    fn effect_creator(&self, e: (ObjectId, u32)) -> u32 {
        tsl_rules::Creatures::effect_creator(self.view, e)
    }
    fn effect_id(&self, e: (ObjectId, u32)) -> u64 {
        Effects::effect_id(self.view, e)
    }
    fn effect_integer(&self, e: (ObjectId, u32), i: usize) -> Answer<i32> {
        Effects::effect_integer(self.view, e, i)
    }
    fn remove_effect_by_id(&mut self, c: ObjectId, id: u64) -> Answer<()> {
        effect_list::remove_effect_by_id(self.view, c, id).map(|_| ())
    }
    fn remove_effect(&mut self, c: ObjectId, e: (ObjectId, u32)) -> Answer<()> {
        EffectLists::remove_effect_nested(self.view, c, e)
    }
}

// --- CanEquipItem's world ---------------------------------------------------------------------

/// tsl-items' CanEquipItem over a creature loading: the creature as read so far (its stats, the
/// items equipped before), the item being equipped (not yet in it), the rules' tables. `sent`:
/// the feedback the check would send.
pub struct LoadEquip<'a> {
    pub creature: &'a Creature,
    pub item: &'a Item,
    pub tables: &'a RuleTables,
    pub sent: Vec<(u32, u32)>,
}

impl LoadEquip<'_> {
    fn item_of(&self, id: u32) -> Option<&Item> {
        if self.item.object.id.0 == id {
            return Some(self.item);
        }
        self.creature.equipment.iter().map(|(_, i)| i).find(|i| i.object.id.0 == id)
    }
}

/// A property needs no upgrade slot, or the slot's upgrade is fitted.
fn live(item: &Item, p: &crate::properties::ItemProperty) -> bool {
    p.upgrade_type == 0xff || (1u32.wrapping_shl(p.upgrade_type as u32) & item.upgrades) != 0
}

impl EquipRules for LoadEquip<'_> {
    fn has_stats(&self, _creature: u32) -> Answer<()> {
        Ok(())
    }
    fn is_pc(&self, _creature: u32) -> Answer<bool> {
        Ok(self.creature.stats.is_pc == 1)
    }
    fn level(&self, _creature: u32) -> Answer<u8> {
        let r = &self.creature.stats.rules;
        Ok((0..r.class_count.min(2)).map(|i| r.classes[i as usize].level as i32).sum::<i32>() as u8)
    }
    fn alignment(&self, _creature: u32) -> Answer<i16> {
        Ok(self.creature.stats.good_evil as i16)
    }
    fn class_ids(&self, _creature: u32) -> Answer<Vec<u16>> {
        let r = &self.creature.stats.rules;
        Ok((0..r.class_count.min(2)).map(|i| r.classes[i as usize].class as u16).collect())
    }
    fn race(&self, _creature: u32) -> Answer<u16> {
        Ok(self.creature.stats.race)
    }
    fn subrace(&self, _creature: u32) -> Answer<u8> {
        Ok(self.creature.stats.subrace_index)
    }
    /// STR, DEX, CON, INT, WIS, CHA by subtype; the game reads CON for INT (tsl-world keeps the
    /// scores in read order: Str, Dex, Int, Wis, Con, Cha).
    fn base_score(&self, _creature: u32, subtype: usize) -> Answer<u8> {
        const AT: [usize; 6] = [0, 1, 4, 4, 3, 5];
        Ok(self.creature.stats.abilities[*AT.get(subtype).ok_or(Left)?])
    }
    fn has_feat(&self, _creature: u32, feat: u16) -> Answer<bool> {
        Ok(self.creature.stats.rules.has_feat(feat))
    }
    fn feat_uses_remaining(&self, _creature: u32, feat: u16) -> Answer<u8> {
        let stats = &self.creature.stats.rules;
        let Some(def) = self.tables.feats.get(feat as usize).filter(|f| f.defined) else { return Ok(0) };
        if !stats.has_feat(feat) {
            return Ok(0);
        }
        Ok(match stats.feat_uses.iter().find(|u| u.feat == feat) {
            None => 100,
            Some(u) => def.uses_per_day.wrapping_sub(u.used).min(100),
        })
    }
    /// The game compares the low byte of the first name's address (its bug): not a value the
    /// world has.
    fn gender_byte(&self, _creature: u32) -> Answer<u32> {
        Err(Left)
    }
    fn creature_tag(&self, _creature: u32) -> Answer<Vec<u8>> {
        Ok(self.creature.object.tag.clone())
    }
    fn is_players_own(&self, _creature: u32) -> bool {
        self.creature.player_created != 0
    }
    fn iprp_pc_tag(&self, subtype: u16) -> Answer<Vec<u8>> {
        Ok(self.tables.iprp_pc.as_ref().need()?.string_entry(subtype as i32, b"ExpectedTag").0)
    }
    fn attribute_cost(&self, cost: u16) -> Answer<Option<i32>> {
        let table = self.tables.combat.cost_tables.get(0x1a).and_then(Option::as_ref).need()?;
        Ok(table.int_entry(cost as i32, b"Value").0)
    }
    fn items_have_levels(&self) -> Answer<bool> {
        Ok(true)
    }
    fn item_base_id(&self, item: u32) -> Answer<i32> {
        Ok(self.item_of(item).need()?.base_item as i32)
    }
    fn base(&self, id: i32) -> Answer<Option<EquipBase>> {
        let Some(def) = usize::try_from(id).ok().and_then(|i| self.tables.base_items.get(i)) else { return Ok(None) };
        Ok(Some(EquipBase {
            slots: def.equipable_slots as u32,
            wield: def.wield,
            weapon_type: def.weapon_type,
            ranged: def.ranged,
            weapon_size: def.size,
            item_type: def.item_type,
            required_feats: def.required_feats[..def.required_feat_count as usize].to_vec(),
            droid_or_human: def.droid_or_human,
            deny_subrace: def.deny_subrace,
        }))
    }
    fn item_flags(&self, item: u32) -> u32 {
        self.item_of(item).map_or(0, |i| i.flags)
    }
    /// Asked only below the "any level" the load passes: never at load.
    fn min_equip_level(&self, _item: u32) -> Answer<u8> {
        Err(Left)
    }
    fn has_property(&self, item: u32, kind: u16, subtype: u16) -> bool {
        let Some(item) = self.item_of(item) else { return false };
        item.properties.iter().flatten().any(|p| live(item, p) && p.kind == kind && (subtype == 0 || p.subtype == subtype))
    }
    fn passive(&self, item: u32, kind: u16) -> Vec<(u16, u16)> {
        let Some(item) = self.item_of(item) else { return Vec::new() };
        item.properties[1].iter().filter(|p| live(item, p) && p.kind == kind).map(|p| (p.subtype, p.cost_value)).collect()
    }
    fn slot_item(&self, _creature: u32, mask: u32) -> Answer<Option<u32>> {
        if tsl_items::slot::index(mask).is_none() {
            return Ok(None);
        }
        Ok(self.creature.equipment.iter().rev().find(|(m, _)| *m == mask).map(|(_, i)| i.object.id.0))
    }
    fn feedback(&mut self, creature: u32, message: u32) {
        self.sent.push((creature, message));
    }
}
