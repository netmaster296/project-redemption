//! tsl-combat's `cast::Casts` over the rules view: spells.2da's cast columns and
//! ranges.2da from the rule tables, the creatures' stats and rounds the view holds, what the
//! simulation supplies about the area (`CastFacts`: personal spaces, the visible lists, the
//! objects), and what the cast hands on recorded in `CombatRecord` (`CastRecord`).

use std::collections::HashMap;

use tsl_combat::cast::{CastParams, Casts, Impact, QueuedNode, ROUND_SPELL, SpellInfo};
use tsl_combat::{Answer, Left, Message, Need, RoundActionData};

use crate::object::ObjectId;
use crate::rules_view::RulesView;

/// What the simulation supplies for a cast: the area's creatures' personal spaces, the visible
/// lists' flags ((perceiver, target) -> flags byte), and every object of the area (its type
/// byte, area and position).
#[derive(Clone, Debug, Default)]
pub struct CastFacts {
    pub personal_spaces: HashMap<u32, f32>,
    pub visible: HashMap<(u32, u32), u8>,
    pub objects: HashMap<u32, (u8, u32, [f32; 3])>,
    /// The item casts' (`item_cast_view.rs`): items the view's creatures don't hold (the
    /// party's), by id, with `items_complete` set when every item the simulation has is here or
    /// held (an id found nowhere is then no item); the creatures' queues as action kinds, head
    /// first; by (creature, item); the party table's (None: no
    /// party table).
    pub items: HashMap<u32, (tsl_combat::item_cast::ItemFacts, Vec<tsl_combat::item_cast::PropertyFacts>)>,
    pub items_complete: bool,
    pub queues: HashMap<u32, Vec<u32>>,
    pub usable: HashMap<(u32, u32), bool>,
    pub party_table_flags: Option<u32>,
}

/// What a cast handed to the rest of the server.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CastRecord {
    /// The nodes queued, in order (the creature, to the front, the node).
    pub nodes: Vec<(ObjectId, bool, QueuedNode)>,
    /// The combat action (0x3f) wanted at the queue's end when none is there.
    pub combat_nodes: Vec<ObjectId>,
    /// AI event 8 (the creature, the delay in ms, the data).
    pub impacts: Vec<(ObjectId, u32, Impact)>,
    pub orientations: Vec<(ObjectId, [f32; 3])>,
    /// The clients' messages (the cast message, the casting broadcast, the cast visual,
    /// ResistForce's): what the server keeps nothing of, counted.
    pub client_messages: u32,
    /// The cast visuals sent, for a viewer.
    pub cast_visuals: Vec<(ObjectId, u32, u32, [f32; 3], u32)>,
    /// The party bar's messages (CSWPartyMemberData::SetCombatMessage: 0x1b2c7 casting, 0xa5ed
    /// moving into range), the client's: counted.
    pub party_messages: u32,
}

/// ItemType's bit in mask.
fn item_type_bit(item_type: u8) -> u32 {
    match item_type {
        0x1f => 1,
        0x20 => 2,
        0x21 => 4,
        0x22 => 8,
        0x23 => 0x10,
        0x24 => 0x20,
        0x27..=0x29 => 0x40,
        _ => 0,
    }
}

impl Casts for RulesView<'_> {
    fn spell_info(&self, id: u32) -> Answer<Option<SpellInfo>> {
        Ok(self.tables.spells.get(id as usize).map(|s| SpellInfo {
            range: s.range,
            impact_script: s.impact_script,
            class_levels: s.class_levels,
            conj_time: s.conj_time,
            cast_anim: s.cast_anim,
            cast_time: s.cast_time,
            catch_time: s.catch_time,
            proj: s.proj,
            proj_type: s.proj_type,
            user_type: s.user_type,
            force_points: s.force_cost,
            require_mask: s.require_mask,
            forbid_mask: s.forbid_mask,
        }))
    }
    fn spell_ranges(&self) -> Answer<[f32; 6]> {
        Ok(self.tables.spell_ranges)
    }
    fn personal_space(&self, c: ObjectId) -> Answer<f32> {
        self.casts.as_ref().and_then(|f| f.personal_spaces.get(&c.0).copied()).ok_or(Left)
    }
    fn visible_flags_of(&self, c: ObjectId, id: u32) -> Answer<Option<u8>> {
        Ok(self.casts.as_ref().ok_or(Left)?.visible.get(&(c.0, id)).copied())
    }
    fn game_object(&self, id: u32) -> Answer<Option<(u8, u32, [f32; 3])>> {
        if let Some(c) = self.creature(ObjectId(id)) {
            return Ok(Some((5, c.object.area.0, c.object.position.map(f32::from_bits))));
        }
        if let Some(b) = self.breakable(id) {
            return Ok(Some((b.kind, b.area, b.position)));
        }
        Ok(self.casts.as_ref().ok_or(Left)?.objects.get(&id).copied())
    }
    /// The equipped items' base item types (the equipment list's last item in each of the
    /// slots 0-19).
    fn equipped_item_types(&self, c: ObjectId) -> Answer<u32> {
        let creature = self.c(c);
        let mut mask = 0;
        for slot in 0..20u32 {
            if let Some((_, item)) = creature.equipment.iter().rev().find(|(bit, _)| *bit == 1 << slot) {
                let base = self.tables.base_items.get(item.base_item as usize).need()?;
                mask |= item_type_bit(base.item_type);
            }
        }
        Ok(mask)
    }
    fn take_feat_use(&mut self, c: ObjectId, feat: u16) -> Answer<()> {
        let creature = self.owned(c).ok_or(Left)?;
        for u in creature.stats.rules.feat_uses.iter_mut().filter(|u| u.feat == feat) {
            u.used = u.used.wrapping_add(1);
        }
        Ok(())
    }
    /// The equipped items' cast-spell properties, then the inventory's (the party's for a party
    /// member), as the talent choice walks them.
    fn item_casting(&self, c: ObjectId, spell: u32) -> Answer<Option<(u32, i32)>> {
        use tsl_ai::talent::TalentFacts;
        let found = self.equipped_casts(c)?.into_iter().chain(self.repository_casts(c)?).find(|p| p.spell as u32 == spell);
        Ok(found.map(|p| (p.item, p.property)))
    }
    fn queue_node(&mut self, c: ObjectId, front: bool, node: QueuedNode) -> Answer<()> {
        self.combat.casts.nodes.push((c, front, node));
        Ok(())
    }
    fn queue_combat_node_if_none(&mut self, c: ObjectId) -> Answer<()> {
        self.combat.casts.combat_nodes.push(c);
        Ok(())
    }
    fn add_round_spell_action(&mut self, c: ObjectId, params: CastParams) -> Answer<()> {
        let action = RoundActionData { kind: ROUND_SPELL, animation: 0x2721, duration: 500, spell: params.spell, target: params.target, param_84: params.arg9, cast: Some(params), ..RoundActionData::default() };
        self.owned(c).ok_or(Left)?.combat_round.add_action(action);
        Ok(())
    }
    fn set_orientation(&mut self, c: ObjectId, direction: [f32; 3]) -> Answer<()> {
        self.combat.casts.orientations.push((c, direction));
        Ok(())
    }
    // The Force rating under the caster is tsl-rules' `alignment_zone`: the
    // simulation's areas model no room ratings (`area_has_alignment_zones` false), so it is 0.
    /// The party bar is the client's: counted.
    fn party_bar_message(&mut self, _c: ObjectId, _strref: u32) -> Answer<()> {
        self.combat.casts.party_messages += 1;
        Ok(())
    }
    /// The simulation's rounds hold no kind-2 actions (what RemoveSpellActionFromRound removes).
    fn remove_spell_action_from_round(&mut self, _c: ObjectId) -> Answer<()> {
        Ok(())
    }
    /// ProcessPendingCombatActions' due equips are not modelled at the cast's exits (as before
    /// the call was named here).
    fn process_pending_combat_actions(&mut self, _c: ObjectId) -> Answer<()> {
        Ok(())
    }
    fn set_force_points_bonus(&mut self, s: ObjectId, value: i16) -> Answer<()> {
        self.owned(s).ok_or(Left)?.stats.rules.force_points_bonus = value as u16;
        Ok(())
    }
    /// The first ready entry of the spell at the level becomes not ready (its +4 = 0).
    fn use_spell_like(&mut self, s: ObjectId, spell: u32, level: u8) -> Answer<()> {
        let creature = self.owned(s).ok_or(Left)?;
        if let Some(e) = creature.stats.rules.spell_like.iter_mut().find(|e| e.spell as u32 == spell && e.ready != 0 && e.uses == level) {
            e.ready = 0;
        }
        Ok(())
    }
    fn schedule_impact(&mut self, c: ObjectId, ms: u32, impact: Impact) -> Answer<()> {
        self.combat.casts.impacts.push((c, ms, impact));
        Ok(())
    }
    fn cast_message(&mut self, _c: ObjectId, _spell: u32, _message: Message) -> Answer<()> {
        self.combat.casts.client_messages += 1;
        Ok(())
    }
    fn casting_broadcast(&mut self, _c: ObjectId, _spell: u32, _target: u32) -> Answer<()> {
        self.combat.casts.client_messages += 1;
        Ok(())
    }
    fn cast_visual(&mut self, c: ObjectId, spell: u32, target: u32) -> Answer<()> {
        self.cast_visual_at(c, spell, target, [0.0; 3], 0)
    }
    fn cast_visual_at(&mut self, c: ObjectId, spell: u32, target: u32, point: [f32; 3], travel_ms: u32) -> Answer<()> {
        self.combat.casts.client_messages += 1;
        self.combat.casts.cast_visuals.push((c, spell, target, point, travel_ms));
        Ok(())
    }
    fn resist_messages(&mut self, _source: u32, _target: u32, _roll: u32, _level: u32, _resistance: i32) -> Answer<()> {
        self.combat.casts.client_messages += 1;
        Ok(())
    }
}
