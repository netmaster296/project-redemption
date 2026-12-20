//! tsl-rules' state handlers (`effect_state`: stuns, knockdowns, entangle, haste and slow) over
//! tsl-world: the fields they write live on the creature (`EffectFields::held`, `state_flags`,
//! `commandable`, the combat round's pause and attack marks); the calls into the rest of the
//! server go where the combat code's go (`combat_view.rs`): the cleared actions, animations,
//! scripts and feedback are recorded in `combat` for the simulation to carry out, the round's
//! functions are tsl-combat's.

use tsl_combat::{Calls, Message, Out, RoundValue, Rounds};
use tsl_rules::effect_state::{AttackMark, StateWorld};
use tsl_rules::{Answer, Left, Need};

use crate::object::ObjectId;
use crate::round::CombatRound;
use crate::rules_view::RulesView;

/// The attacks a round holds (CSWSCombatRound's array of CSWSCombatAttackData).
const ATTACKS: u8 = crate::round::ATTACKS as u8;

impl StateWorld for RulesView<'_> {
    fn set_commandable(&mut self, o: ObjectId, value: u32) {
        if let Some(c) = self.owned(o) {
            c.commandable = value;
        }
    }
    fn set_held_state(&mut self, c: ObjectId, value: u8) {
        if let Some(c) = self.owned(c) {
            c.effect_fields.held = value;
        }
    }
    fn set_state_flags(&mut self, c: ObjectId, f390: u32, f394: u32) {
        if let Some(c) = self.owned(c) {
            c.effect_fields.state_flags = [f390, f394];
        }
    }
    fn ambient_form(&self, c: ObjectId) -> u8 {
        self.creature(c).map_or(0, |c| c.ambient_animation)
    }
    /// isn't held by tsl-world (it is 0 for the creatures the game loads).
    fn visible_list_frozen(&self, _c: ObjectId) -> u32 {
        0
    }
    fn orientation(&self, c: ObjectId) -> [f32; 3] {
        self.creature(c).map_or([1.0, 0.0, 0.0], |c| c.object.orientation.map(f32::from_bits))
    }
    /// Every creature here has its round.
    fn round_attack(&self, c: ObjectId) -> Answer<Option<u8>> {
        let creature = self.creature(c).need()?;
        let index = creature.combat_round.current_attack();
        if index >= ATTACKS {
            return Err(Left);
        }
        Ok(Some(index))
    }
    fn round_paused(&self, c: ObjectId) -> Answer<u32> {
        self.creature(c).need()?;
        Ok(self.round_get(c, RoundValue::Paused))
    }
    fn set_attack_mark(&mut self, c: ObjectId, index: u8, mark: AttackMark, value: u32) -> Answer<()> {
        if index >= ATTACKS {
            return Err(Left);
        }
        let (at, width) = mark.layout();
        let round: &mut CombatRound = &mut self.owned(c).need()?.combat_round;
        round.attack_set(index, at as usize, width, value);
        Ok(())
    }
    fn game_effects_int(&self, row: i32, column: i32) -> Answer<i32> {
        let table = self.tables.combat.game_effects.as_ref().need()?;
        Ok(table.int_entry_at(row, column).0.unwrap_or(0))
    }
    /// Effects here are applied with their links split off (the link handler): none to read.
    fn effect_linked(&self, _e: (ObjectId, u32), _i: usize) -> Option<(ObjectId, u32)> {
        None
    }
    fn send_feedback_about(&mut self, c: ObjectId, message: u16, about: u32) -> Answer<()> {
        Out::send_feedback(self, c, message, Some(Message::new(0).object(0, about)));
        Ok(())
    }
    fn clear_all_actions(&mut self, c: ObjectId, flag: u32) -> Answer<()> {
        Calls::clear_all_actions(self, c, flag)
    }
    fn round_remove_all_actions(&mut self, c: ObjectId) -> Answer<()> {
        self.round_actions_clear(c)
    }
    fn round_set_paused(&mut self, c: ObjectId, paused: u32, by: u32) -> Answer<()> {
        tsl_combat::round::set_paused(self, c, paused, by);
        Ok(())
    }
    fn round_set_pause_timer(&mut self, c: ObjectId, ms: u32, fixed: u32) -> Answer<()> {
        tsl_combat::round::set_pause_timer(self, c, ms as i32, fixed);
        Ok(())
    }
    fn set_ambient_animation_state(&mut self, c: ObjectId, state: u8) -> Answer<()> {
        self.owned(c).need()?.set_ambient_animation_state(state);
        Ok(())
    }
    fn run_creature_script(&mut self, c: ObjectId, slot: u8) -> Answer<()> {
        Calls::run_script(self, c, slot)
    }
    /// The simulation's perception runs on its own every tick: nothing to record.
    fn refresh_visible_list(&mut self, _c: ObjectId) -> Answer<()> {
        Ok(())
    }

    // Force push (60).

    /// A creature's position (the view holds creatures only: another pusher is Left).
    fn pusher_position(&self, o: ObjectId) -> Answer<[f32; 3]> {
        Ok(self.creature(o).need()?.object.position.map(f32::from_bits))
    }
    /// The simulation's walker keeps its path itself (`set_push_path` is recorded for it): any
    /// creature in the view has one.
    fn push_has_path(&self, c: ObjectId) -> Answer<()> {
        self.creature(c).need().map(drop)
    }
    /// The walker's radius and height, from the simulation's facts (`HeadFacts`): Left in a
    /// view without them.
    fn push_walker(&self, c: ObjectId) -> Answer<(f32, f32)> {
        self.heads.as_ref().need()?.walkers.get(&c.0).copied().need()
    }
    /// The rooms' TestDirectLine from the simulation's facts: clear (1) and no line (0) are
    /// answered; a blocked walk needs the hit report's point, which tsl-walkmesh doesn't give
    /// here: Left (as `heads_view`'s).
    fn push_direct_line(&self, _c: ObjectId, from: [f32; 3], to: [f32; 3], radius: f32, height: f32) -> Answer<(i32, [f32; 3])> {
        // The walker's own record.
        match (self.heads.as_ref().need()?.direct_line)(from, to, radius, height, None) {
            Some(code @ (0 | 1)) => Ok((code, [0.0; 3])),
            _ => Err(Left),
        }
    }
    /// CSWSObject::SetOrientation: the orientation (and the dirty flag, which the simulation
    /// doesn't keep).
    fn push_set_orientation(&mut self, c: ObjectId, facing: [f32; 3]) -> Answer<()> {
        self.owned(c).need()?.object.orientation = facing.map(f32::to_bits);
        Ok(())
    }
    /// Recorded for the simulation, which sets the walker's path and movement state.
    fn set_push_path(&mut self, c: ObjectId, points: [f32; 4]) -> Answer<()> {
        self.combat.push_paths.push((c, points));
        Ok(())
    }
    /// Recorded for the simulation, which walks it (after the path above).
    fn push_quick_walk(&mut self, c: ObjectId, restart: u32) -> Answer<u32> {
        self.combat.quick_walks.push((c, restart));
        Ok(1)
    }
    fn push_lock_orientation(&mut self, c: ObjectId, target: u32, _flag: u32) -> Answer<()> {
        self.combat.orientation_locks.push((c, target));
        Ok(())
    }

    // Modify attacks (44), disguise (62) and the dispels (51, 52).

    /// The creature's round (every creature here has its round).
    fn round_more_extra_attacks(&self, c: ObjectId) -> Answer<i32> {
        self.creature(c).need()?;
        Ok(self.round_get(c, RoundValue::MoreExtraAttacks) as i32)
    }
    fn set_round_more_extra_attacks(&mut self, c: ObjectId, value: i32) -> Answer<()> {
        self.creature(c).need()?;
        self.round_set(c, RoundValue::MoreExtraAttacks, value as u32);
        Ok(())
    }
    /// CSWSObject (the creature's IsDestroyable).
    fn object_destroyable(&self, o: ObjectId) -> Answer<u32> {
        Ok(self.creature(o).need()?.is_destroyable)
    }
    fn disguise_ready(&self, c: ObjectId) -> Answer<()> {
        self.creature(c).need().map(drop)
    }
    fn set_disguise(&mut self, c: ObjectId, appearance: i32, loading: u32) -> Answer<u32> {
        let creature = self.owned(c).need()?;
        if creature.is_disguised != 0 {
            return Ok(0);
        }
        creature.disguise_appearance = creature.stats.appearance_type;
        creature.stats.appearance_type = appearance as u16;
        creature.appearance.appearance_type = appearance as u16;
        creature.is_disguised = 1;
        self.combat.disguises.push((c, appearance, loading));
        Ok(1)
    }
    fn remove_disguise(&mut self, c: ObjectId) -> Answer<()> {
        let creature = self.owned(c).need()?;
        if creature.is_disguised != 0 {
            creature.stats.appearance_type = creature.disguise_appearance;
            creature.appearance.appearance_type = creature.disguise_appearance;
            creature.is_disguised = 0;
            self.combat.disguise_removals.push(c);
        }
        Ok(())
    }
    /// Recorded for the viewer: the message and whose client it goes to (the simulation has the
    /// clients' side).
    fn send_dispel_message(&mut self, of: u32, about: u32, integers: &[i32]) -> Answer<()> {
        self.combat.dispel_messages.push((of, about, integers.to_vec()));
        Ok(())
    }

    // Poison (35), disease (5) and sanctuary (63).

    fn send_feedback_ints(&mut self, c: ObjectId, message: u16, about: u32, integers: &[i32]) -> Answer<()> {
        let mut data = Message::new(0).object(0, about);
        for (i, &v) in integers.iter().enumerate() {
            data = data.int(i, v as u32);
        }
        Out::send_feedback(self, c, message, Some(data));
        Ok(())
    }
    fn broadcast_floaty(&mut self, c: ObjectId, name: i32) -> Answer<()> {
        self.combat.poison_floaties.push((c, name));
        Ok(())
    }
    fn broadcast_voice_chat(&mut self, c: ObjectId, which: u32) -> Answer<()> {
        self.combat.voice_chats.push((c, which));
        Ok(())
    }
    /// The module's minutes per hour, from the world timer's day (24 hours of it, a minute 60000
    /// ms); Left for a day that is no whole number of minutes per hour.
    fn module_minutes_per_hour(&self) -> Answer<u8> {
        let hour = 24 * tsl_rules::effect_state::MS_PER_MINUTE;
        let day = self.server.timer.ms_per_day;
        if !day.is_multiple_of(hour) || day / hour > u8::MAX as u32 {
            return Err(Left);
        }
        Ok((day / hour) as u8)
    }
    fn area_objects(&self, o: ObjectId) -> Answer<Option<Vec<u32>>> {
        self.creature(o).need()?;
        Ok(Some(match &self.area_order {
            Some(order) => order.clone(),
            None => self.creatures.iter().map(|c| c.object.id.0).collect(),
        }))
    }
    fn visible_flags(&self, c: ObjectId, id: u32) -> Answer<Option<u8>> {
        Ok(self.creature(c).need()?.perception.iter().find(|p| p.id == id).map(|p| p.flags))
    }
    fn set_visible_flags(&mut self, c: ObjectId, id: u32, flags: u8) -> Answer<()> {
        if let Some(entry) = self.owned(c).need()?.perception.iter_mut().find(|p| p.id == id) {
            entry.flags = flags;
        }
        Ok(())
    }
    fn remove_from_visible_list(&mut self, c: ObjectId, id: u32) -> Answer<()> {
        self.owned(c).need()?.perception.retain(|p| p.id != id);
        Ok(())
    }
    /// Recorded for the simulation, which carries out (the creature leaves combat
    /// with the caster when it was fighting it).
    fn lose_sight_of(&mut self, caster: ObjectId, target: ObjectId) -> Answer<()> {
        self.combat.sanctuary_breaks.push((caster, target));
        Ok(())
    }
    fn sanctuary_listed(&self, id: u32) -> Answer<bool> {
        Ok(self.server.sanctuary.contains(&id))
    }
    fn sanctuary_add(&mut self, id: u32) -> Answer<()> {
        self.server.sanctuary.push(id);
        Ok(())
    }
    fn sanctuary_remove(&mut self, id: u32) -> Answer<()> {
        if let Some(i) = self.server.sanctuary.iter().position(|&x| x == id) {
            self.server.sanctuary.remove(i);
        }
        Ok(())
    }

    // Round 11 (tsl-rules' effect_rest.rs). The view holds no pause state or active timers:
    // time stop's apply stays Left (its removal's calls are recorded).

    fn set_force_resistance(&mut self, s: ObjectId, decrease: bool, value: u8) -> Answer<()> {
        let bytes = &mut self.owned(s).need()?.stats.rules.combat_info;
        let i = if decrease { 4 } else { 3 };
        *bytes.get_mut(i).need()? = value;
        Ok(())
    }
    fn set_slot_drained(&mut self, s: ObjectId, slot: u8, value: u8) -> Answer<()> {
        let class = self.owned(s).need()?.stats.rules.classes.get_mut(slot as usize).need()?;
        class.drained = value;
        Ok(())
    }
    fn rest_call(&mut self, call: tsl_rules::effect_rest::RestCall<ObjectId>) -> Answer<()> {
        self.combat.rest_calls.push(call);
        Ok(())
    }

    // Round 12 (tsl-rules' effect_last.rs). The view's objects are creatures; the faction manager
    // is the server's count of NPC factions when the simulation gives it.

    fn object_raiseable(&self, o: ObjectId) -> Answer<u32> {
        Ok(self.creature(o).need()?.is_raiseable)
    }
    fn max_hit_points(&self, c: ObjectId) -> Answer<i16> {
        tsl_rules::creature::max_hit_points_virtual(self, c, true)
    }
    fn faction_of_object(&self, id: u32) -> Answer<Option<i32>> {
        Ok(self.creature(ObjectId(id)).map(|c| c.stats.faction as i32))
    }
    fn faction_manager_present(&self) -> Answer<bool> {
        Ok(self.server.npc_factions.is_some())
    }
    fn is_npc_faction(&self, faction: i32) -> Answer<bool> {
        let last = self.server.npc_factions.need()?;
        Ok((1..=last).contains(&faction))
    }
    /// The slot global is the server's; the rest are recorded for the simulation.
    fn last_call(&mut self, o: ObjectId, call: tsl_rules::effect_last::LastCall<ObjectId>) -> Answer<()> {
        if let tsl_rules::effect_last::LastCall::SlotGlobal(slot) = call {
            self.server.damage_slot = slot;
            return Ok(());
        }
        self.combat.last_calls.push((o, call));
        Ok(())
    }
    /// appearance.2da's BLOODCOLR for the creature's appearance.
    fn blood_colour(&self, c: ObjectId) -> Answer<Option<Vec<u8>>> {
        let table = self.tables.combat.appearance.as_ref().need()?;
        let (text, found) = table.string_entry(self.creature(c).need()?.appearance.appearance_type as i32, tsl_rules::effect_last::BLOOD_COLUMN);
        Ok(found.then_some(text))
    }
    /// CopyEffect(from, 0): game_effect::copied.
    fn copy_effect_into(&mut self, to: (ObjectId, u32), from: (ObjectId, u32)) -> Answer<()> {
        let source = self.effect_of(from).data.clone();
        let target = &mut self.effect_mut(to).data;
        *target = tsl_rules::game_effect::copied(target, &source, false);
        Ok(())
    }
    /// True seeing's removal applies the effect RemoveEffect freed: the view applies what the freed
    /// block held (its data before the removal) as a new handle, as if the memory had survived.
    fn reapply_freed(&mut self, o: ObjectId, e: (ObjectId, u32)) -> Answer<()> {
        let data = self.effect_of(e).data.clone();
        tsl_rules::EffectLists::remove_effect_nested(self, o, e)?;
        let again = self.add_loose(data);
        tsl_rules::EffectTicks::apply_effect_nested(self, o, again, 0, 0)
    }
    // Round 13 (tsl-rules' effect_spawn.rs): the area's questions from the simulation's
    // `SpawnFacts` (spawn_view.rs), Left without them; the calls recorded.

    fn area_exists(&self, id: u32) -> Answer<bool> {
        Ok(self.spawn_facts()?.area == id)
    }
    fn object_area_id(&self, o: ObjectId) -> Answer<u32> {
        Ok(self.creature(o).need()?.object.area.0)
    }
    fn safe_location(&self, area: u32, point: [f32; 3], range: f32, walker: ObjectId, straight: u32) -> Answer<Option<[f32; 3]>> {
        let f = self.spawn_facts()?;
        if area != f.area {
            return Err(Left);
        }
        (f.safe_location)(point, range, walker.0, straight).need()
    }
    fn area_height(&self, area: u32, point: [f32; 3], flag: u32) -> Answer<f32> {
        let f = self.spawn_facts()?;
        if area != f.area {
            return Err(Left);
        }
        (f.height)(point, flag).need()
    }
    fn test_safe_location(&self, id: u32, point: [f32; 3]) -> Answer<bool> {
        (self.spawn_facts()?.test_safe)(id, point).need()
    }
    /// tsl-combat's lift for a creature target (the only kind the jump asks about).
    fn desired_attack_range(&self, c: ObjectId, target: u32, choreographed: u32) -> Answer<f32> {
        tsl_combat::range::desired_attack_range(self, c, target, choreographed != 0)?.need()
    }
    fn round_master_flag(&self, c: ObjectId) -> Answer<u32> {
        self.creature(c).need()?;
        Ok(self.round_get(c, RoundValue::MasterFlag))
    }
    fn slot_item_id(&self, c: ObjectId, slot: u32) -> Answer<Option<u32>> {
        if slot != tsl_rules::effect_spawn::DISARM_SLOT {
            return Err(Left);
        }
        self.spawn_facts()?.right_hands.get(&c.0).copied().need()
    }
    fn item_drop_flags(&self, item: u32) -> Answer<(bool, u32)> {
        self.spawn_facts()?.items.get(&item).copied().need()
    }
    fn disarmable(&self, c: ObjectId) -> Answer<u32> {
        Ok(self.creature(c).need()?.disarmable)
    }
    fn party_limit(&self) -> Answer<i32> {
        Ok(self.spawn_facts()?.party_limit)
    }
    fn effect_string(&self, e: (ObjectId, u32), i: usize) -> Answer<Option<Vec<u8>>> {
        Ok(self.effect_of(e).data.strings.get(i).need()?.text.clone())
    }
    fn spawn_call(&mut self, o: ObjectId, e: Option<(ObjectId, u32)>, call: tsl_rules::effect_spawn::SpawnCall) -> Answer<()> {
        let id = e.map(|e| self.effect_of(e).data.id);
        self.combat.spawn_calls.push((o, id, call));
        Ok(())
    }
    /// Recorded with the effect as it stands; a loose copy is handed over to the event.
    fn queue_effect_event_after(&mut self, delay_ms: u32, caller: u32, target: u32, kind: u32, e: (ObjectId, u32)) -> Answer<()> {
        let effect = self.effect_of(e).data.clone();
        if let Some(i) = self.loose.iter().position(|x| x.key == e.1) {
            self.loose.remove(i);
        }
        self.combat.spawn_events.push((delay_ms, caller, target, kind, effect));
        Ok(())
    }

    /// and the faction override on the creature; a creature's faction moves through
    /// AddMember (recorded), so the placeable and trigger fields never come here.
    fn set_last_field(&mut self, o: ObjectId, field: tsl_rules::effect_last::LastField, value: u32) -> Answer<()> {
        use tsl_rules::effect_last::LastField;
        let c = self.owned(o).need()?;
        match field {
            LastField::Raised => c.listening = value,
            LastField::FactionOverride => c.effect_fields.faction_override = value,
            LastField::PlaceableFaction | LastField::TriggerFaction => return Err(Left),
        }
        Ok(())
    }
}
