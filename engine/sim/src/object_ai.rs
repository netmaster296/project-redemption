//! tsl-actions' object handlers, door actions, equip actions, creature handlers and adders
//! (object_ai.rs, door_actions.rs, equip_actions.rs, creature_ai.rs, adders.rs
//! "The objects' own handlers") over the simulation: the worlds `SimInteract` implements for them
//! and the calls they make that the other handlers don't.

use tsl_actions::adders::{AdderWorld, QueuedNode, RoundAction};
use tsl_actions::creature_ai::CreatureAiWorld;
use tsl_actions::door_actions::DoorWorld;
use tsl_actions::equip_actions::EquipWorld;
use tsl_actions::field::{Base, Field};
use tsl_actions::interact::{self as ix, Call, Checked, Decline};
use tsl_actions::item_cast::CastWorld as _;
use tsl_actions::object_ai::ObjectAiWorld;
use tsl_combat::CreatureField;
use tsl_walkmesh::Vec3;

use crate::actions::Param;
use crate::area::Thing;
use crate::interact::SimInteract;

/// The lock orientation's default.
const LOCK_FIELD: u16 = 0x104c;

/// The object the creature's orientation is locked on: OBJECT_INVALID until
/// something locks on.
pub(crate) fn locked_on(r: &crate::script::Runner, id: u32) -> u32 {
    object_field(r, id, Field::creature(LOCK_FIELD))
}

impl crate::script::Runner {
    /// The object the creature's orientation is locked on (SetLockOrientationToObject's, which the combat
    /// code writes) and where it stands; none when it is locked on nothing or the object is gone.
    pub fn orientation_lock(&self, id: u32) -> Option<(u32, [f32; 3])> {
        let object = locked_on(self, id);
        if object == ix::INVALID || object == id {
            return None;
        }
        self.thing(object).map(|t| (object, t.object().position()))
    }
}

/// A field of the object `id` as the simulation keeps it.
pub(crate) fn object_field(r: &crate::script::Runner, id: u32, field: Field) -> u32 {
    if field.base != Base::Creature {
        return 0;
    }
    let value = match field.offset {
        0x50 => r.server.dialogue.object(id).paused,
        0xec => r.commandable(id) as u32,
        0x218 => r.server.state(id).is_some_and(|s| s.actions.door_pending) as u32,
        0x10ac => r.server.state(id).is_some_and(|s| s.actions.lock_faced) as u32,
        LOCK_FIELD => match crate::combat::field(r, id, CreatureField(LOCK_FIELD, 4)) {
            0 => ix::INVALID,
            v => v,
        },
        o => crate::combat::field(r, id, CreatureField(o, field.width)),
    };
    field.fit(value)
}

/// A field of the object `id` written where the simulation keeps it.
pub(crate) fn set_object_field(r: &mut crate::script::Runner, id: u32, field: Field, value: u32) {
    if field.base != Base::Creature {
        return;
    }
    let value = field.fit(value);
    match field.offset {
        0x50 => r.server.dialogue.object_mut(id).paused = value,
        0xec => r.server.state_mut(id).commandable = value != 0,
        0x218 => r.server.state_mut(id).actions.door_pending = value != 0,
        0x10ac => r.server.state_mut(id).actions.lock_faced = value != 0,
        o => crate::combat::set_field(r, id, CreatureField(o, field.width), value),
    }
}

/// The calls of the object handlers and adders (`Call::Store` and those after it in
/// tsl-actions' `Call`), made on the simulation.
pub(crate) fn call(w: &mut SimInteract<'_>, call: Call) -> Checked<()> {
    let r = &mut *w.runner;
    match call {
        Call::Store { id, field, value } => set_object_field(r, id, field, value),
        Call::Bits { id, field, mask, on } => {
            let old = object_field(r, id, field);
            set_object_field(r, id, field, if on { old | mask } else { old & !mask });
        }
        // AIActionSpeak's chat: what BroadcastDialog's listeners hear (listen.rs).
        Call::ChatMessage { volume, id, text } => crate::listen::speak(r, id, &text, volume as i32),
        // A node whose first word holds no situation (the VM's RunScriptSituation of a null
        // pointer) runs nothing.
        Call::RunSituation { id } => {
            if let Some(situation) = w.situation.take() {
                if r.object_kind(id) == Some(tsl_nwscript::commands::kind::CREATURE) {
                    r.ensure_spawned(id, w.observer);
                }
                r.run_situation(&situation, id, w.observer);
            }
        }
        Call::EncounterRemove { encounter, .. } => {
            r.encounter_creature_leaves(encounter, w.observer);
        }
        Call::AddAction { object, kind, group, params } => {
            r.queue_mut(object).add(kind, group, params.iter().map(crate::interact::param).collect());
        }
        Call::QueueWord { object, index, word, value } => {
            let q = r.queue_mut(object);
            let node = q.nodes.get_mut(index).ok_or(Decline)?;
            if node.params.len() <= word {
                node.params.resize(word + 1, Param::Int(0));
            }
            node.params[word] = match node.params[word] {
                Param::Float(_) => Param::Float(f32::from_bits(value)),
                Param::Object(_) => Param::Object(value),
                _ => Param::Int(value as i32),
            };
        }
        Call::RemoveQueued { object, index } => {
            let q = r.queue_mut(object);
            if index >= q.nodes.len() {
                return Err(Decline);
            }
            q.nodes.remove(index);
        }
        Call::AddPathfindingWait { object, group, seconds } => r.add_pathfinding_wait(object, group, seconds),
        Call::SetCombatMode { .. } | Call::SetLockOrientation { .. } => {}
        Call::SetLastAttackTarget { id, target } => crate::combat::set_field(r, id, tsl_combat::creature_field::LAST_ATTACK_TARGET, target),
        Call::RoundActionWord { .. } | Call::RoundEquip { .. } | Call::RoundUnequip { .. } | Call::RoundAttack { .. } | Call::RoundAction590930 { .. } | Call::RoundAction5919b0 { .. } => {
            return Err(Decline);
        }
        // The play-sound action's 9/7 message: kept for the viewer's client (presentation.rs `take_sounds`).
        Call::SoundMessage { player, id, sound } => crate::presentation::sound_message(r, player, id, sound),
        // CSWSCreature::ActionManager(n): matches `sim/src/inputs.rs` so
        // adders such as `add_mine_actions` clear idle/follow/combat queues before queuing
        // `DisarmMine`/`RecoverMine` instead of stacking behind stale nodes.
        Call::ActionManager { id, n } => {
            r.compute_ai_state(id);
            let state = crate::combat::field(r, id, crate::heartbeat::AI_STATE) as u8;
            if matches!(n, 4 | 8) || (matches!(n, 1 | 2) && tsl_ai::state::below_ten(state)) {
                r.clear_all_actions(id, true);
            }
        }
        // The client's side and what the simulation holds no model of (the module header).
        Call::ChatStrRef { .. }
        | Call::ResetAmbient { .. }
        | Call::PowerItem { .. }
        | Call::EquipCancel { .. }
        | Call::UnequipCancel { .. }
        | Call::AddUnlockObjectAction { .. }
        | Call::Combat57ac30 { .. }
        | Call::Combat57a960 { .. }
        | Call::StopAttacking { .. } => {}
        _ => return Err(Decline),
    }
    Ok(())
}

impl ObjectAiWorld for SimInteract<'_> {
    fn action_started(&mut self) -> Checked<(u32, u32)> {
        Ok(self.runner.server.state(self.me).map_or((0, 0), |s| s.actions.started))
    }

    fn has_message(&mut self) -> Checked<bool> {
        Ok(true)
    }

    /// The player's creature is the one player's game object.
    fn players(&mut self) -> Checked<Vec<(u32, Option<u32>)>> {
        let pc = self.runner.server.party.controlled_creature();
        Ok(vec![(1, self.runner.creature_of(pc).map(|_| pc))])
    }

    fn round_active(&mut self, id: u32) -> Checked<u32> {
        Ok(crate::interact::cast_field(self.runner, id, 0xa84, true).unwrap_or(0))
    }

    fn spell_pending(&mut self, id: u32) -> Checked<u32> {
        Ok(self.spell_action_pending(id)? as u32)
    }

    fn encounter_of(&mut self, id: u32) -> Checked<Option<u32>> {
        let e = crate::combat::field(self.runner, id, tsl_combat::creature_field::ENCOUNTER);
        Ok(self.runner.is_encounter(e).then_some(e))
    }

    fn stats_88(&mut self, id: u32) -> Checked<f32> {
        // The stats' : the challenge rating as the loader read it (a float's bits).
        let c = self.runner.creature_of(id).ok_or(Decline)?;
        Ok(f32::from_bits(c.data.stats.challenge_rating))
    }

    fn object_field(&mut self, id: u32, field: Field) -> Checked<u32> {
        Ok(object_field(self.runner, id, field))
    }

    fn queue_length(&mut self, id: u32) -> Checked<u32> {
        Ok(self.runner.server.state(id).map_or(0, |s| s.actions.nodes.len() as u32))
    }
}

/// A door's GetUseRange with its last flag set: 1.0 (the near door range).
const NEAR_DOOR_RANGE: f32 = 1.0;

impl DoorWorld for SimInteract<'_> {
    fn door_state(&mut self, id: u32) -> Checked<Option<(u32, u32)>> {
        Ok(match self.runner.thing(id) {
            Some(Thing::Door(d)) => Some((d.object.animation, d.precise_use)),
            _ => None,
        })
    }

    /// The flag makes a door's range 1.0: the sim's GetIsInUseRange asked with the range's
    /// difference added to the extra (not bit for bit: the extra's float steps differ).
    fn in_use_range_flag(&mut self, id: u32, target: u32, range: f32, flag: u32) -> Checked<bool> {
        let mut extra = range;
        if flag != 0
            && let Some(Thing::Door(_)) = self.runner.thing(target)
            && let Some((_, normal)) = self.runner.use_range(id, target)
        {
            extra = range + (NEAR_DOOR_RANGE - normal);
        }
        Ok(self.runner.in_use_range(id, target, extra))
    }

    fn use_range_flag(&mut self, id: u32, target: u32, flag: u32) -> Checked<(Vec3, f32)> {
        let (point, range) = ix::InteractWorld::use_range(self, id, target)?;
        let door = matches!(self.runner.thing(target), Some(Thing::Door(_)));
        Ok((point, if flag != 0 && door { NEAR_DOOR_RANGE } else { range }))
    }

    /// The client items PowerItem lights aren't the simulation's.
    fn powered_weapon(&mut self, _id: u32, _slot: u32) -> Checked<Option<u32>> {
        Ok(None)
    }

    fn is_plot(&mut self, id: u32) -> Checked<bool> {
        Ok(self.runner.thing(id).is_some_and(|t| t.object().plot != 0))
    }
}

impl AdderWorld for SimInteract<'_> {
    fn queue(&mut self, id: u32) -> Checked<Vec<QueuedNode>> {
        Ok(self.runner.server.state(id).map_or_else(Vec::new, |s| {
            s.actions
                .nodes
                .iter()
                .enumerate()
                .map(|(i, n)| QueuedNode { kind: n.kind, group: n.group, words: std::array::from_fn(|k| n.word(k)), handle: i as u64 })
                .collect()
        }))
    }

    /// The simulation's rounds hold no equip or unequip actions: their list is empty.
    fn round_actions(&mut self, id: u32) -> Checked<Option<Vec<RoundAction>>> {
        let Some(c) = self.runner.creature_of(id) else { return Ok(None) };
        Ok(Some(c.data.combat_round.actions.iter().map(|a| RoundAction { kind: a.kind, item: a.target, slot: a.spell }).collect()))
    }

    fn clear_queued(&mut self, id: u32, index: usize, _node: &QueuedNode, head: bool) -> Checked<u32> {
        let node = self.runner.server.state(id).and_then(|s| s.actions.nodes.get(index).cloned()).ok_or(Decline)?;
        Ok(self.runner.clear_action(id, &node, head as u32))
    }

    fn client_player(&mut self, id: u32) -> Checked<Option<u32>> {
        Ok((id == self.runner.server.party.controlled_creature()).then_some(1))
    }

    fn message(&mut self) -> Checked<bool> {
        Ok(true)
    }

    fn creature_field(&mut self, id: u32, field: Field) -> Checked<u32> {
        Ok(object_field(self.runner, id, field))
    }

    fn has_inventory(&mut self, id: u32) -> Checked<bool> {
        Ok(self.runner.creature_of(id).is_some())
    }

    fn item_in_inventory(&mut self, id: u32, item: u32) -> Checked<bool> {
        Ok(self.runner.creature_of(id).is_some_and(|c| c.data.equipment.iter().any(|(_, i)| i.object.id.0 == item)))
    }

    fn item_in_slot(&mut self, id: u32, slot: u32) -> Checked<Option<u32>> {
        Ok(self.runner.creature_of(id).and_then(|c| c.data.equipment.iter().find(|(s, _)| *s == slot).map(|(_, i)| i.object.id.0)))
    }

    fn item_exists(&mut self, id: u32) -> Checked<bool> {
        Ok(crate::host::find_item(&self.runner.server, id).is_some() || self.runner.object_kind(id) == Some(ix::object_kind::ITEM))
    }

    fn creature_exists(&mut self, id: u32) -> Checked<bool> {
        Ok(self.runner.creature_of(id).is_some())
    }

    fn area_of(&mut self, id: u32) -> Checked<Option<u32>> {
        Ok(self.runner.thing(id).map(|t| t.object().area.0).filter(|&a| a != ix::INVALID))
    }

    /// : tsl-rules' `creature::can_use_skill` (base rank > 0 for trained-only skills
    /// like Demolitions and Security, class eligibility for untrained skills, aliases 100-102 -> 1)
    /// falling back to raw base rank >= 1 when rule tables aren't loaded.
    fn can_use_skill(&mut self, id: u32, skill: u8) -> Checked<bool> {
        let c = self.runner.creature_of(id).ok_or(Decline)?;
        Ok(crate::interact::can_use_skill_with(&c.data, self.runner.server.rules.rule_tables.as_ref(), crate::creature_stats::rules_server(self.runner), id, skill))
    }

    fn has_feat(&mut self, _id: u32, _feat: u16) -> Checked<bool> {
        Err(Decline)
    }

    fn feat_successor(&mut self, _feat: u16) -> Checked<i32> {
        Err(Decline)
    }

    fn skill_flag(&mut self, _skill: u8) -> Checked<bool> {
        Err(Decline)
    }

    fn ai_state_reputation(&mut self, _id: u32, _target: u32) -> Checked<u8> {
        Err(Decline)
    }

    fn counterspell_range(&mut self) -> Checked<f32> {
        Err(Decline)
    }

    /// CSWSArea::GetPlayerCanSetMines on the creature's area: the area's list of mines (made from its trap
    /// triggers the first time), the party's traps counted in a byte, below 15 (`mines::can_set_mines`); an area with
    /// no list takes a mine, as AIActionSetMine's own test does.
    fn player_can_set_mines(&mut self, _id: u32) -> Checked<bool> {
        match tsl_actions::mines::MineWorld::area_mines(self)? {
            Some(list) => tsl_actions::mines::can_set_mines(self, &list),
            None => Ok(true),
        }
    }

    fn disarm_fields(&mut self, id: u32) -> Checked<Option<(u32, u32)>> {
        Ok(match self.runner.thing(id) {
            Some(Thing::Trigger(t)) => Some((u32::from(t.trap_disarmable), u32::from(t.is_trap))),
            Some(Thing::Door(d)) => Some((u32::from(d.trap_disarmable), u32::from(d.trap_flag))),
            Some(Thing::Placeable(p)) => Some((u32::from(p.trap_disarmable), u32::from(p.trap_flag))),
            _ => None,
        })
    }
}

impl EquipWorld for SimInteract<'_> {
    fn run_equip(&mut self, id: u32, item: u32, slot: u32, flag: u32) -> Checked<u32> {
        Ok(self.runner.run_equip(id, item, slot, flag != 0) as u32)
    }

    fn run_unequip(&mut self, id: u32, item: u32, container: u32, search: u32, flag: u32, last: u32) -> Checked<u32> {
        let worn = |r: &crate::script::Runner| r.creature_of(id).is_some_and(|c| c.data.equipment.iter().any(|(_, i)| i.object.id.0 == item));
        let exists = crate::host::find_item(&self.runner.server, item).is_some();
        let before = worn(self.runner);
        let answer = self.runner.run_unequip(id, item, container, search, flag, last);
        if !answer {
            let why = if !exists {
                "internal"
            } else if !before {
                "internal"
            } else if !worn(self.runner) {
                " after the item came off: the creature has no client object, the unequip done"
            } else {
                " (the item stayed on: no repository, or CanUnequipWeapon refused)"
            };
            self.runner.stats.action_detail = Some(why.into());
        }
        Ok(answer as u32)
    }
}

impl CreatureAiWorld for SimInteract<'_> {
    fn creature_exists(&mut self, id: u32) -> Checked<bool> {
        Ok(self.runner.creature_of(id).is_some())
    }

    fn area_id(&mut self, id: u32) -> Checked<Option<u32>> {
        AdderWorld::area_of(self, id)
    }

    fn counterspell_reach(&mut self) -> Checked<f32> {
        Err(Decline)
    }

    fn party_slot(&mut self, id: u32) -> Checked<Option<u32>> {
        Ok(self.runner.server.party.client_slots.iter().position(|&c| c == id).map(|i| i as u32))
    }

    fn has_round(&mut self, id: u32) -> Checked<bool> {
        Ok(self.runner.creature_of(id).is_some())
    }

    fn pause_state(&mut self, _n: u32) -> Checked<u32> {
        Ok(0)
    }

    fn round_paused(&mut self, id: u32) -> Checked<u32> {
        Ok(crate::interact::cast_field(self.runner, id, 0xaa8, true).unwrap_or(0))
    }

    fn resolve_engaged(&mut self, id: u32, target: u32) -> Checked<u32> {
        self.engaged_state(id, target)
    }

    fn resolve_master(&mut self, id: u32, target: u32, engaged: u32) -> Checked<(u32, u32)> {
        self.master_state(id, target, engaged)
    }
}

impl crate::script::Runner {
    /// Runs one of tsl-actions' adders for `id` over the simulation (no observer: the adders run
    /// no scripts). A lift that reaches what the simulation doesn't hold is counted not modelled.
    pub(crate) fn with_adders<R>(&mut self, id: u32, f: impl FnOnce(&mut SimInteract<'_>) -> Checked<R>) -> Option<R> {
        let mut quiet = crate::script::Quiet;
        let mut world = SimInteract { runner: self, observer: &mut quiet, me: id, removed: Vec::new(), node_writes: Vec::new(), made: crate::mines::Made::default(), animating: false, preserve_ready: false, situation: None };
        let answer = f(&mut world).ok();
        if answer.is_none() {
            self.not_modelled("an action adder reached what the simulation doesn't hold");
        }
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_nwscript::vm::Value;

    #[test]
    fn orientation_lock_ignores_self_and_returns_other_target() {
        let Some((mut r, _)) = crate::test_world::new_game() else { return };
        let pc = r.server.party.creatures[0];
        let other = crate::test_world::outsider(&r);
        crate::combat::set_field(&mut r, pc, CreatureField(LOCK_FIELD, 4), pc);
        assert_eq!(r.orientation_lock(pc), None, "self-targeted buff must not lock orientation to self");
        crate::combat::set_field(&mut r, pc, CreatureField(LOCK_FIELD, 4), other);
        assert_eq!(r.orientation_lock(pc).map(|(id, _)| id), Some(other));
    }

    #[test]
    fn saving_throw_routines_accept_optional_2_and_3_arg_forms() {
        let Some((mut r, _)) = crate::test_world::new_game() else { return };
        let pc = r.server.party.creatures[0];
        let other = crate::test_world::outsider(&r);
        // DC 1 succeeds on any d20 >= 1 (or DC 99 fails on any d20 < 20): confirm 2- and 3-arg calls
        // execute instead of being rejected for argc < 4.
        let r2 = r.engine_call("WillSave", &[Value::Object(other), Value::Int(1)], pc);
        let r3 = r.engine_call("ReflexSave", &[Value::Object(other), Value::Int(1), Value::Int(0)], pc);
        assert!(matches!(&r2, crate::script::Answer::Push(v) if matches!(v.as_slice(), [Value::Int(0 | 1 | 2)])), "2-arg WillSave should run: {r2:?}");
        assert!(matches!(&r3, crate::script::Answer::Push(v) if matches!(v.as_slice(), [Value::Int(0 | 1 | 2)])), "3-arg ReflexSave should run: {r3:?}");
    }

    #[test]
    fn dialog_lock_arrives_fifo_after_entry_and_stealth_render_state_syncs() {
        let Some((mut r, _)) = crate::test_world::new_game() else { return };
        let other = crate::test_world::outsider(&r);
        r.server.dialogue.gui_feed = Some(Default::default());
        r.server.dialogue.gui_feed.as_mut().unwrap().push_back(crate::dialogue::GuiArrival::Entry {
            owner: other,
            handle: 1,
            entry: 2,
            gui: Box::default(),
        });
        let _ = r.engine_call("SetLockOrientationInDialog", &[Value::Object(other), Value::Int(1)], other);
        let arrivals = r.server.dialogue.take_gui_arrivals();
        assert_eq!(arrivals.len(), 2);
        assert!(matches!(arrivals[0], crate::dialogue::GuiArrival::Entry { entry: 2, .. }));
        assert_eq!(arrivals[1], crate::dialogue::GuiArrival::LockDialog { head: false, object: other, lock: 1 });

        // Stealth mode activation immediately clears rolled_at so detection rolls fire right away.
        r.server.state_mut(other).perception.rolled_at = (1, 123_456);
        r.set_stealth_mode(other, true, 0);
        assert_eq!(r.server.state(other).unwrap().perception.stealth_mode, 1);
        assert_eq!(r.server.state(other).unwrap().perception.rolled_at, (0, 0));

        // register_creature propagates StealthMode & WillNotRender, and EnableRendering(TRUE) clears both.
        let mut assassin = tsl_world::Creature::new(tsl_world::ObjectId(0x9999));
        assassin.stealth_mode = 1;
        assassin.will_not_render = 1;
        r.server.register_creature(assassin, None);
        assert!(r.server.presentation.hidden.contains(&0x9999));
        assert_eq!(r.server.state(0x9999).unwrap().perception.stealth_mode, 1);
        assert_eq!(r.creature_of(0x9999).unwrap().data.will_not_render, 1);
        let _ = r.engine_call("EnableRendering", &[Value::Object(0x9999), Value::Int(1)], 0x9999);
        assert!(!r.server.presentation.hidden.contains(&0x9999));
        assert_eq!(r.creature_of(0x9999).unwrap().data.will_not_render, 0);
    }
}
