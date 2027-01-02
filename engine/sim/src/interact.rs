//! The objects' interaction handlers, tsl-actions' lifts, over the
//! simulation's objects: AIActionDialogObject (`dialog_object`), AIActionUnlockObject and
//! AIActionLockObject (`lock`), AIActionUseObject (`use_object`), AIActionHeal (`heal`: the heal
//! and visual effects through tsl-rules' ApplyEffect, the cure through RemoveEffectById)
//! AIActionDropItem (`drop_item`: the item out of the repository into the area) and
//! AIActionItemCastSpell (`item_cast`: the round's functions, the travel time and the impact
//! through tsl-combat over the area's creatures; a single-use property's charge taken off the
//! stack; the other uses, the combat state and the launcher's spell aren't modelled).
//!
//! `SimInteract` is the handlers' world: the reads come from tsl-world's objects and tsl-sim's
//! state, and each `Call` is made on them. What the simulation has no model of is left out (each
//! `Call` arm says): the client's side (the GUI's dialog state, the timing bar, the feedback and
//! skill broadcasts, voice chats, sounds, the client objects' positions, the character change
//! fades and input), the activity bits, the XP, animations on creatures (the walk reads its own)
//! and a cutscene's client party (its followers' places).

use tsl_actions::dialog_object::{DialogWorld, PartyCharacter};
use tsl_actions::drop_item::DropWorld;
use tsl_actions::heal::{Effect, HealWorld};
use tsl_actions::item_cast::{CastWorld, Property, PropertyUses, Spell};
use tsl_combat::cast::Casts as _;
use tsl_combat::{Fields as _, Rounds as _};
use tsl_actions::interact::{self as ix, Call, Checked, Creature, Decline, Flag, InteractWorld, Lock, Object, Placeable};
use tsl_actions::lock::LockWorld;
use tsl_actions::use_object::UseWorld;
use tsl_nwscript::commands::actions::{Outcome, move_flags};
use tsl_walkmesh::Vec3;
use tsl_world::ObjectId;

use crate::actions::{Node, Param, move_params};
use crate::area::Thing;
use crate::events::{self, Data};
use crate::script::{Observer, Runner};

/// Which standalone handler to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handler {
    DialogObject,
    UnlockObject,
    LockObject,
    UseObject,
    Heal,
    DropItem,
    PickUpItem,
    GiveItem,
    TakeItem,
    ItemCastSpell,
    FlagMine,
    ExamineMine,
    DisarmMine,
    RecoverMine,
    SetMine,
    JumpToPoint,
    JumpToObject,
    PlayAnimation,
    // The objects' own handlers, the door actions, the equip actions and the creature handlers
    // (object_ai.rs).
    PauseDialog,
    ResumeDialog,
    SpeakStrRef,
    Speak,
    DoCommand,
    Wait,
    PlaySound,
    WaitForEndOfRound,
    Appear,
    Disappear,
    EncounterDestroySelf,
    Action45,
    OpenDoor,
    CloseDoor,
    DoorSaber,
    EquipItem,
    UnequipItem,
    CounterSpell,
    Action44,
}

/// The handlers' world over the simulation: the running object `me`.
pub struct SimInteract<'a> {
    pub runner: &'a mut Runner,
    pub observer: &'a mut dyn Observer,
    pub me: u32,
    /// Items RemoveItem (or the gold drop) took out, for AddToArea to put down.
    pub removed: Vec<tsl_world::Item>,
    /// The node writes (offset, value, bytes), applied to the queue's node afterwards.
    pub node_writes: Vec<(usize, u32, u8)>,
    /// The items and triggers the mine handlers made, before they are placed (mines.rs).
    pub made: crate::mines::Made,
    /// The play-animation action runs: its SetAnimation is the creature's animation (the other
    /// handlers' are the client's, not modelled).
    pub animating: bool,
    /// Preserve combat READY (`0x2711`) on `Call::SetAnimation` while in combat (ItemCastSpell).
    pub preserve_ready: bool,
    /// DoCommand's script situation, taken off its node for `Call::RunSituation`.
    pub situation: Option<Box<crate::events::Situation>>,
}

/// A node of the simulation's queue as the handlers read it (a situation is a pointer: 0).
pub fn params_of(node: &Node) -> Vec<ix::Param> {
    node.params
        .iter()
        .map(|p| match p {
            Param::Int(v) => ix::Param::Int(*v),
            Param::Float(f) => ix::Param::Float(*f),
            Param::Object(o) => ix::Param::Object(*o),
            Param::String(s) => ix::Param::String(s.clone()),
            Param::Situation(_) => ix::Param::Int(0),
        })
        .collect()
}

/// A handler's parameter as the simulation's queue keeps it.
pub(crate) fn param(p: &ix::Param) -> Param {
    match p {
        ix::Param::Int(v) => Param::Int(*v),
        ix::Param::Float(f) => Param::Float(*f),
        ix::Param::Object(o) => Param::Object(*o),
        ix::Param::String(s) => Param::String(s.clone()),
    }
}

/// An object as a log line names it: its id and tag.
fn describe(runner: &Runner, id: u32) -> String {
    let tag = crate::dialogue::tag_of(runner, id).map(|t| String::from_utf8_lossy(&t).into_owned()).unwrap_or_default();
    format!("{id:#x} ({tag})")
}

/// A line for a viewer's log (the presentation log redemption prints as `scripts: use:...`).
fn use_log(runner: &mut Runner, line: String) {
    let log = &mut runner.server.presentation.log;
    if log.len() >= crate::module_change::KEEP {
        log.remove(0);
    }
    log.push(format!("use: {line}"));
}

impl Runner {
    /// AIActionUseObject for `id`, and a failure said in the viewer's log with its reason, read in the
    /// handler's order from the same answers it had.
    pub fn use_object(&mut self, id: u32, node: &Node, observer: &mut dyn Observer) -> Outcome {
        let outcome = self.interact(id, node, Handler::UseObject, observer);
        if outcome == Outcome::Failed {
            let params = params_of(node);
            let target = ix::Node { group: node.group, params: &params }.object(0);
            let why = self.use_failure(id, target);
            let line = format!("{} using {} fails: {why}", describe(self, id), describe(self, target));
            use_log(self, line);
        }
        outcome
    }

    /// The test of AIActionUseObject that failed, in its order.
    fn use_failure(&mut self, id: u32, target: u32) -> String {
        let mut quiet = crate::script::Quiet;
        let mut w = SimInteract { runner: self, observer: &mut quiet, me: id, removed: Vec::new(), node_writes: Vec::new(), made: crate::mines::Made::default(), animating: false, preserve_ready: false, situation: None };
        let creature = w.creature(id).ok().flatten();
        let down = |w: &mut SimInteract, who: u32| w.dead(who).unwrap_or(false) || (w.creature(who).ok().flatten().is_some() && ix::dying(w, who).unwrap_or(false));
        if down(&mut w, id) {
            return "the user is dead or a party member below 1 hit point".into();
        }
        if creature.is_some_and(|c| c.party) && w.gui_panel().unwrap_or(0) != 0 {
            return format!("a party member's use while the in-game GUI's dialog state is {} (a conversation is starting or up)", w.runner.server.dialogue.gui_state);
        }
        if w.object(target).ok().flatten().is_none() {
            return "the target is not there".into();
        }
        if down(&mut w, target) {
            return "the target is dead".into();
        }
        match w.placeable(target).ok().flatten() {
            Some(p) if p.useable == 0 => "the placeable is not useable".into(),
            // The handler's own test: a trap, a creature user, a reputation of the user
            // below friendly (90) and another faction.
            Some(p) if p.trap != 0 && creature.is_some_and(|c| p.faction != c.faction) && w.reputation(target, id).is_ok_and(|r| r < 90) => "its trap went off (OnTrapTriggered)".into(),
            _ => "a question the simulation has no answer for (counted in its stats as not modelled)".into(),
        }
    }

    /// Runs one of tsl-actions' interaction handlers for `id` on the node at the head of its
    /// queue. A handler the simulation can't follow (it reads something the simulation doesn't
    /// hold) fails, counted as not modelled.
    pub fn interact(&mut self, id: u32, node: &Node, handler: Handler, observer: &mut dyn Observer) -> Outcome {
        self.interact_writes(id, node, handler, observer).0
    }

    /// `interact`, with the node's writes (the item cast's start time and wait) made on it.
    pub fn interact_mut(&mut self, id: u32, node: &mut Node, handler: Handler, observer: &mut dyn Observer) -> Outcome {
        let (outcome, writes) = self.interact_writes(id, node, handler, observer);
        for (offset, value, bytes) in writes {
            write_node(node, offset, value, bytes);
        }
        outcome
    }

    /// DoCommand: tsl-actions' lift, its RunSituation made with the node's script
    /// situation (taken off the node).
    pub fn interact_do_command(&mut self, id: u32, node: &mut Node, observer: &mut dyn Observer) -> Outcome {
        let situation = match node.params.first_mut().map(|p| std::mem::replace(p, Param::Int(0))) {
            Some(Param::Situation(s)) => Some(s),
            Some(other) => {
                node.params[0] = other;
                None
            }
            None => None,
        };
        let (outcome, writes) = self.interact_with(id, node, Handler::DoCommand, observer, situation);
        for (offset, value, bytes) in writes {
            write_node(node, offset, value, bytes);
        }
        outcome
    }

    fn interact_writes(&mut self, id: u32, node: &Node, handler: Handler, observer: &mut dyn Observer) -> (Outcome, Vec<(usize, u32, u8)>) {
        self.interact_with(id, node, handler, observer, None)
    }

    fn interact_with(&mut self, id: u32, node: &Node, handler: Handler, observer: &mut dyn Observer, situation: Option<Box<crate::events::Situation>>) -> (Outcome, Vec<(usize, u32, u8)>) {
        let params = params_of(node);
        let n = ix::Node { group: node.group, params: &params };
        let animating = matches!(handler, Handler::PlayAnimation | Handler::Appear | Handler::Disappear | Handler::Action44 | Handler::ItemCastSpell);
        let preserve_ready = matches!(handler, Handler::ItemCastSpell);
        let mut world = SimInteract { runner: self, observer, me: id, removed: Vec::new(), node_writes: Vec::new(), made: crate::mines::Made::default(), animating, preserve_ready, situation };
        let outcome = match handler {
            Handler::DialogObject => tsl_actions::dialog_object::ai_action_dialog_object(&mut world, &n),
            Handler::UnlockObject => tsl_actions::lock::ai_action_unlock_object(&mut world, &n),
            Handler::LockObject => tsl_actions::lock::ai_action_lock_object(&mut world, &n),
            Handler::UseObject => tsl_actions::use_object::ai_action_use_object(&mut world, &n),
            Handler::Heal => tsl_actions::heal::ai_action_heal(&mut world, &n),
            Handler::DropItem => tsl_actions::drop_item::ai_action_drop_item(&mut world, &n),
            Handler::PickUpItem => tsl_actions::item_actions::ai_action_pick_up_item(&mut world, &n),
            Handler::GiveItem => tsl_actions::item_actions::ai_action_give_item(&mut world, &n),
            Handler::TakeItem => tsl_actions::item_actions::ai_action_take_item(&mut world, &n),
            Handler::ItemCastSpell => tsl_actions::item_cast::ai_action_item_cast_spell(&mut world, &n),
            Handler::FlagMine => tsl_actions::mines::ai_action_flag_mine(&mut world, &n),
            Handler::ExamineMine => tsl_actions::mines::ai_action_examine_mine(&mut world, &n),
            Handler::DisarmMine => tsl_actions::mines::ai_action_disarm_mine(&mut world, &n),
            Handler::RecoverMine => tsl_actions::mines::ai_action_recover_mine(&mut world, &n),
            Handler::SetMine => tsl_actions::mines::ai_action_set_mine(&mut world, &n),
            Handler::JumpToPoint => tsl_actions::jump::ai_action_jump_to_point(&mut world, &n),
            Handler::JumpToObject => tsl_actions::jump::ai_action_jump_to_object(&mut world, &n),
            Handler::PlayAnimation => tsl_actions::animation::ai_action_play_animation(&mut world, &n),
            Handler::PauseDialog => tsl_actions::object_ai::ai_action_pause_dialog(&mut world),
            Handler::ResumeDialog => tsl_actions::object_ai::ai_action_resume_dialog(&mut world),
            Handler::SpeakStrRef => tsl_actions::object_ai::ai_action_speak_strref(&mut world, &n),
            Handler::Speak => tsl_actions::object_ai::ai_action_speak(&mut world, &n),
            Handler::DoCommand => tsl_actions::object_ai::ai_action_do_command(&mut world),
            Handler::Wait => tsl_actions::object_ai::ai_action_wait(&mut world, &n),
            Handler::PlaySound => tsl_actions::object_ai::ai_action_play_sound(&mut world, &n),
            Handler::WaitForEndOfRound => tsl_actions::object_ai::ai_action_wait_for_end_of_round(&mut world),
            Handler::Appear => tsl_actions::object_ai::ai_action_appear(&mut world, false),
            Handler::Disappear => tsl_actions::object_ai::ai_action_appear(&mut world, true),
            Handler::EncounterDestroySelf => tsl_actions::object_ai::ai_action_encounter_destroy_self(&mut world),
            Handler::Action45 => tsl_actions::object_ai::ai_action_45(&mut world),
            Handler::OpenDoor => tsl_actions::door_actions::ai_action_open_door(&mut world, &n),
            Handler::CloseDoor => tsl_actions::door_actions::ai_action_close_door(&mut world, &n),
            Handler::DoorSaber => tsl_actions::door_actions::ai_action_door_saber(&mut world, &n),
            Handler::EquipItem => tsl_actions::equip_actions::ai_action_equip_item(&mut world, &n),
            Handler::UnequipItem => tsl_actions::equip_actions::ai_action_unequip_item(&mut world, &n),
            Handler::CounterSpell => tsl_actions::creature_ai::ai_action_counter_spell(&mut world, &n),
            Handler::Action44 => tsl_actions::creature_ai::ai_action_44(&mut world, &n),
        };
        let writes = std::mem::take(&mut world.node_writes);
        // AIActionOpenDoor on a door that is not closed is done at
        // once and changes nothing: for an open linked door too, whose module change is the leader's step into
        // its outline, not this action. Said, so that "nothing happened" has its reason.
        if matches!(handler, Handler::OpenDoor)
            && matches!(outcome, Ok(Outcome::Complete))
            && let Some(Thing::Door(d)) = self.thing(node.object(0))
            && d.object.animation != tsl_actions::door_actions::DOOR_CLOSED
        {
            let line = format!(
                "action 0x14 CSWSObject open door of {} on {} ends at once: the door is not closed (animation {}){}",
                crate::action_log::who(self, id),
                crate::action_log::who(self, node.object(0)),
                d.object.animation,
                if d.linked_to_flags != 0 { "; an open linked door's module change is the party leader's step into its outline, not this action" } else { "" }
            );
            crate::action_log::note_keyed(self, (id, node.kind, "open door: not closed"), line);
        }
        let outcome = outcome.unwrap_or_else(|Decline| {
            crate::action_log::not_modelled(self, node.kind);
            Outcome::Failed
        });
        (outcome, writes)
    }

    /// GetCurrentHitPoints(0): current plus bonus, as a short.
    pub(crate) fn current_hp(&self, id: u32) -> Option<i16> {
        let o = self.thing(id)?.object();
        Some((o.current_hp as u16).wrapping_add(o.bonus_hp as u16) as i16)
    }

    pub fn get_dead(&self, id: u32) -> bool {
        match self.thing(id) {
            Some(Thing::Creature(c)) => {
                !self.party_member(id) && self.current_hp(id).is_some_and(|hp| crate::area::object_get_dead(hp, c.data.stats.is_pc != 0))
            }
            Some(t @ (Thing::Door(_) | Thing::Placeable(_))) => t.object().plot == 0 && self.current_hp(id).is_some_and(|hp| hp <= 0),
            _ => false,
        }
    }

    /// The creature's level (GetLevel(0) for a PC: its classes' levels).
    fn class_level(&self, id: u32) -> Option<u8> {
        let r = &self.creature_of(id)?.data.stats.rules;
        Some(r.classes.iter().take(r.class_count as usize).map(|c| c.level as u32).sum::<u32>() as u8)
    }

    /// The items gives the creature: a party member's are the party's, anyone
    /// else's its own inventory.
    fn repository(&mut self, id: u32) -> Option<&mut Vec<tsl_world::Item>> {
        if self.party_member(id) {
            return Some(&mut self.server.party.items);
        }
        match self.server.area.as_mut()?.objects.get_mut(&ObjectId(id))? {
            Thing::Creature(c) => Some(&mut c.data.inventory),
            _ => None,
        }
    }

    /// GetItemInRepository(item, 1): where the item is in the creature's repository.
    fn repository_item(&mut self, id: u32, item: u32) -> Option<usize> {
        self.repository(id)?.iter().position(|i| i.object.id.0 == item)
    }

    /// CSWSCreature::RemoveItem(item, 1, 1, 0) as far as the simulation goes: the item out of
    /// the creature's repository.
    fn remove_repository_item(&mut self, id: u32, item: u32) -> Option<tsl_world::Item> {
        let at = self.repository_item(id, item)?;
        self.repository(id).map(|items| items.remove(at))
    }

    /// An item's stack size written, wherever it is (party, creature inventory/equipment,
    /// placeable, store, floor item, or nested inside a container item).
    pub(crate) fn set_stack_size(&mut self, item: u32, size: u32) {
        fn find_mut(items: &mut [tsl_world::Item], id: u32) -> Option<&mut tsl_world::Item> {
            for it in items {
                if it.object.id.0 == id {
                    return Some(it);
                }
                if let Some(found) = find_mut(&mut it.contents, id) {
                    return Some(found);
                }
            }
            None
        }
        let s = &mut self.server;
        if let Some(i) = find_mut(&mut s.party.items, item) {
            i.stack_size = size as _;
            return;
        }
        if let Some(area) = s.area.as_mut() {
            for t in area.objects.values_mut() {
                let found = match t {
                    Thing::Creature(c) => find_mut(&mut c.data.inventory, item)
                        .or_else(|| c.data.equipment.iter_mut().find_map(|(_, i)| find_mut(std::slice::from_mut(i), item))),
                    Thing::Placeable(p) => find_mut(&mut p.inventory, item),
                    Thing::Store(st) => find_mut(&mut st.inventory, item),
                    Thing::Item(i) => find_mut(std::slice::from_mut(i), item),
                    _ => None,
                };
                if let Some(i) = found {
                    i.stack_size = size as _;
                    return;
                }
            }
        }
    }

    /// A handler flag of the creature's queue.
    fn handler_flag(&mut self, id: u32, flag: Flag) -> &mut bool {
        let q = &mut self.server.state_mut(id).actions;
        match flag {
            Flag::UnlockAnimated => &mut q.unlock_animated,
            Flag::Faced => &mut q.lock_faced,
            Flag::LockAnimated => &mut q.lock_animated,
            Flag::Healing => &mut q.healing,
            Flag::Mine => &mut q.mine,
            Flag::PickingUp => &mut q.picking_up,
            Flag::Jumped => &mut q.jumped,
        }
    }
}

impl InteractWorld for SimInteract<'_> {
    fn actor(&self) -> u32 {
        self.me
    }

    fn object(&mut self, id: u32) -> Checked<Option<Object>> {
        let r = &*self.runner;
        let Some(kind) = r.object_kind(id) else { return Ok(None) };
        let Some(t) = r.thing(id) else {
            // An item in a repository (an inventory, the party's) is a game object too.
            let Some(i) = crate::host::find_item(&r.server, id) else { return Ok(None) };
            let o = &i.object;
            return Ok(Some(Object {
                id,
                kind,
                area: o.area.0,
                position: o.position(),
                facing: o.orientation(),
                creature: false,
                door: false,
                placeable: false,
                item: true,
                commandable: r.commandable(id),
            }));
        };
        let o = t.object();
        Ok(Some(Object {
            id,
            kind,
            area: o.area.0,
            position: o.position(),
            facing: o.orientation(),
            creature: matches!(t, Thing::Creature(_)),
            door: matches!(t, Thing::Door(_)),
            placeable: matches!(t, Thing::Placeable(_)),
            item: kind == ix::object_kind::ITEM,
            commandable: r.commandable(id),
        }))
    }

    fn dead(&mut self, id: u32) -> Checked<bool> {
        Ok(self.runner.get_dead(id))
    }

    fn creature(&mut self, id: u32) -> Checked<Option<Creature>> {
        let r = &*self.runner;
        let Some(c) = r.creature_of(id) else { return Ok(None) };
        let in_combat = crate::combat::field(r, id, tsl_combat::creature_field::IN_COMBAT) != 0;
        Ok(Some(Creature { party: r.party_member(id), in_combat, faction: c.data.stats.faction, pc: c.data.stats.is_pc != 0 }))
    }

    fn current_hit_points(&mut self, id: u32) -> Checked<i16> {
        self.runner.current_hp(id).ok_or(Decline)
    }

    fn flag(&mut self, id: u32, flag: Flag) -> Checked<u32> {
        Ok(*self.runner.handler_flag(id, flag) as u32)
    }

    fn in_use_range(&mut self, id: u32, target: u32, range: f32) -> Checked<bool> {
        Ok(self.runner.in_use_range(id, target, range))
    }

    fn use_range(&mut self, id: u32, target: u32) -> Checked<(Vec3, f32)> {
        // GetUseRange writes the range always (the creature's radius when the target isn't
        // there) and the point only for a target.
        let radius = self.runner.server.state(id).map_or(0.0, |s| s.motion.radius());
        Ok(self.runner.use_range(id, target).unwrap_or(([0.0; 3], radius)))
    }

    fn rand(&mut self) -> Checked<i32> {
        Ok(self.runner.rand())
    }

    fn player_creature(&mut self) -> Checked<Option<u32>> {
        let pc = self.runner.server.party.controlled_creature();
        Ok(self.runner.creature_of(pc).map(|_| pc))
    }

    fn has_client_object(&mut self, id: u32) -> Checked<bool> {
        // The creature controlled by the client.
        Ok(id == self.runner.server.party.controlled_creature())
    }

    fn noted(&mut self, address: u32, what: &'static str) {
        let me = self.me;
        let line = format!("{} of {}: {what}", crate::action_log::action_name(tsl_nwscript::commands::actions::kind::USE_OBJECT), crate::action_log::who(self.runner, me));
        crate::action_log::note_keyed(self.runner, (me, 0x28, what), line);
    }

    fn refused(&mut self, address: u32, test: &'static str) {
        let detail = self.runner.stats.action_detail.take().unwrap_or_default();
        self.runner.stats.action_why = Some(format!("{test}{detail}"));
    }

    /// The Security roll of an unlock (AIActionUnlockObject's `d20 + rank >= DC` test): one line each, the
    /// party's only, so an unlock that fails says by how much.
    fn unlock_roll(&mut self, target: u32, d20: i32, taken: bool, rank: i32, dc: i32) {
        let me = self.me;
        if !self.runner.party_member(me) {
            return;
        }
        let total = d20 + rank;
        let line = format!(
            "{} of {} on {}: the Security roll is {d20}{} + rank {rank} = {total} against DC {dc}: {}",
            crate::action_log::action_name(tsl_nwscript::commands::actions::kind::UNLOCK_OBJECT),
            crate::action_log::who(self.runner, me),
            crate::action_log::who(self.runner, target),
            if taken { " (taken out of combat)" } else { "" },
            if dc <= total { "the lock opens" } else { "the lock holds" },
        );
        crate::action_log::note(self.runner, line);
    }

    /// An open or a close that goes round again behind a walk: the party's say so (a walk that never
    /// brings the creature into range loops, each pass in a new group, and no other line would tell),
    /// the first time and at the 10th, 100th and 1000th, with where the creature stands and the
    /// use point it is sent to.
    fn requeued(&mut self, address: u32, kind: u32, target: u32, why: &'static str) {
        let me = self.me;
        if !self.runner.party_member(me) {
            return;
        }
        let at = self.runner.thing(me).map_or([0.0; 3], |t| t.object().position());
        let (point, range) = self.use_range(me, target).unwrap_or_default();
        let line = format!(
            "{} of {} on {}: {why}; it stands at ({:.2}, {:.2}, {:.2}), the use point is ({:.2}, {:.2}, {:.2}) within {range:.2} m",
            crate::action_log::action_name(kind),
            crate::action_log::who(self.runner, me),
            crate::action_log::who(self.runner, target),
            at[0],
            at[1],
            at[2],
            point[0],
            point[1],
            point[2],
        );
        crate::action_log::note_keyed(self.runner, (me, kind, why), line);
    }

    fn call(&mut self, call: Call) -> Checked<()> {
        let r = &mut *self.runner;
        match call {
            Call::AddActionToFront { object, kind, group, params } => {
                r.queue_mut(object).add_to_front(kind, group, params.iter().map(param).collect());
            }
            Call::AddMoveToFront { object, mv } => {
                let flags = move_flags(mv.run, mv.client_path, mv.timeout, mv.shorten, mv.formation, mv.bits_7, mv.bit_9, mv.bit_10);
                let params = move_params(mv.point, mv.area, mv.target, flags, mv.range, mv.client_path_id, mv.timeout, mv.offset, mv.timer);
                r.add_move_to_front(object, mv.group, params);
            }
            Call::Event { caller, object, kind, script, absolute } => match script {
                Some(e) if kind == ix::event_kind::SCRIPT && e.kind == ix::script_event::DIALOGUE && !absolute => {
                    // The dialogue event: tsl-dialogue's fields noted as it is posted.
                    let resref = String::from_utf8_lossy(e.strings.first().map_or(&[][..], |s| &s[..])).into_owned();
                    let private = e.integers.get(2).copied().unwrap_or(0);
                    let ignore = e.integers.get(3).copied().unwrap_or(0);
                    crate::dialogue::dialogue_event(r, caller, object, &resref, private, ignore);
                }
                script => {
                    let data = match script {
                        Some(e) => Data::Script(events::ScriptEvent { kind: e.kind, integers: e.integers, strings: e.strings, objects: e.objects, ..events::ScriptEvent::default() }),
                        None => Data::None,
                    };
                    let s = &mut r.server;
                    if absolute {
                        s.events.add_absolute(&s.clock, events::Event { day: 0, time: 0, caller, object, kind, data });
                    } else {
                        s.events.add_delta(&s.clock, 0, 0, caller, object, kind, data);
                    }
                }
            },
            Call::SetFlag { id, flag, value } => *r.handler_flag(id, flag) = value != 0,
            Call::SetAnimation { id, animation } => {
                if self.animating && r.creature_of(id).is_some() {
                    // The ready stance (0x2711) is stored as 10000 for non-combat PlayAnimation,
                    // while ItemCastSpell preserves combat READY (0x2711) when in combat.
                    let stored = if animation == tsl_actions::animation::READY && !(self.preserve_ready && crate::combat::in_combat(r, id)) {
                        tsl_nwscript::commands::actions::ANIMATION_READY as u32
                    } else {
                        animation
                    };
                    r.server.state_mut(id).motion.animation = stored;
                } else if let Some(t) = r.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
                    match t {
                        Thing::Placeable(p) => {
                            p.object.animation = animation;
                            match animation {
                                0x275b | 0x2759 => p.open = 1,
                                0x275c | 0x275a => p.open = 0,
                                _ => {}
                            }
                        }
                        Thing::Door(d) => {
                            d.object.animation = animation;
                        }
                        _ => {}
                    }
                }
            }
            Call::OpenDoor { door, opener } => r.door_event(door, opener, true, self.observer),
            Call::SetLocked { target, locked, .. } => r.set_locked(target, locked != 0),
            Call::SetStackSize { item, size } => r.set_stack_size(item, size),
            Call::SetOpening { placeable, opening } => r.server.state_mut(placeable).placeable_opening = opening != 0,
            Call::SetPosition { id, position } => r.set_position(id, position),
            // The jumps (jump.rs): the search data and the client's panels and path are not
            // modelled; the party's follow data is reset below (ResetFollow); the subareas are
            // updated as a jump.
            Call::AutoClosePanels { .. }
            | Call::CutWaypointPath { .. }
            | Call::ResetInterTileSearch { .. }
            | Call::ResetGridSearch { .. }
            | Call::ResetInterAreaSearch { .. }
            | Call::SetPathingOwner { .. }
            | Call::LeaveLimbo { .. } => {}
            Call::PlayOneShot { name } => {
                crate::use_client::play_sound_2d(r, &name);
            }
            // AIActionPlayAnimation's, kept with the creature's animation for the
            // client update's 0x4 block (client_update/creature_now.rs).
            Call::SetAnimationSpeed { id, speed } => {
                if self.animating && r.creature_of(id).is_some() {
                    crate::combat::set_field(r, id, tsl_combat::CreatureField(0xdc, 4), speed.to_bits());
                }
            }
            Call::ResetFollow { position, yaw } => {
                let who = crate::action_log::who(r, self.me);
                let line = match crate::party_world::reset_follow_movement(r, position, yaw, true) {
                    Ok(crate::party_world::FollowReset::Done) => format!("{who} jumped to ({:.2}, {:.2}, {:.2}): CSWParty::ResetAllFollowData reset the party's follow data there, the followers' follow modes are -1 (they stand until the trail has five points)", position[0], position[1], position[2]),
                    Ok(crate::party_world::FollowReset::NoImageYet) => format!("{who} jumped to ({:.2}, {:.2}, {:.2}): the party's follow data is not made yet (its first frame resets it at the leader), so ResetAllFollowData has nothing to reset", position[0], position[1], position[2]),
                    Ok(crate::party_world::FollowReset::Off) => format!("{who} jumped to ({:.2}, {:.2}, {:.2}): the party's follow movement is off in this run, so ResetAllFollowData has no trail to reset", position[0], position[1], position[2]),
                    Err(_) => format!("{who} jumped to ({:.2}, {:.2}, {:.2}): ResetAllFollowData declined (a slot character the sim cannot place), the followers keep their trail", position[0], position[1], position[2]),
                };
                crate::action_log::note(r, line);
            }
            Call::UpdateSubareas { id, position, area, events } => {
                // Another area (OBJECT_INVALID first) is not one the simulation holds.
                if area == ix::INVALID {
                    return Err(Decline);
                }
                r.update_subareas_on_jump(id, position, events != 0);
            }
            Call::CreatureAddToArea { .. } => return Err(Decline),
            Call::SetAnimationStart { id, day, time } => r.server.state_mut(id).actions.animation_started = (day, time),
            Call::DeleteQueuedNode { id } => {
                r.server.state_mut(id).actions.nodes.pop_front();
            }
            Call::SetOrientation { id, facing } => {
                if let Some(t) = r.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
                    let bits = facing.map(f32::to_bits);
                    t.object_mut().set_orientation(bits);
                    if let Some(q) = r.server.dialogue.gui_feed.as_mut() {
                        q.push_back(crate::dialogue::GuiArrival::SetFacing { object: id, orientation: bits });
                    }
                }
            }
            Call::OpenPlaceableInventory { placeable, opener } => {
                crate::items::open_container(r, placeable, opener);
            }
            Call::ClearAllActions { id, flag } => r.clear_all_actions(id, flag != 0),
            // CGuiInGame::SetGlobalDialogState: the state ActionStartConversation checks.
            // (AIActionDialogObject's SetGlobalDialogState(1) at once the start is going ahead, and 0 where it fails.)
            Call::DialogState(state) => {
                let who = format!("AIActionDialogObject of {}", crate::dialogue_start::describe(r, self.me));
                crate::dialogue::set_gui_state(r, state, who);
            }
            // The in-game GUI's fade and the input (cutscene.rs): AIActionDialogObject's cutscene start.
            Call::GuiF78(v) => r.server.cutscene.hold_world_fade = v != 0,
            Call::InputActive(v) => r.server.cutscene.input_active = v != 0,
            Call::StartGlobalFade => {
                let crate::server::Server { cutscene, clock, .. } = &mut r.server;
                cutscene.start_global_fade(clock, 0, 0.0, 0.75, [0.0; 3]);
            }
            // SendFeedbackMessage: the client's AddFeedbackMessage shows it (redemption feedback_play.rs); AIActionUseObject's
            // 0xd is said in the
            // log too.
            Call::Feedback { id, message, object } => {
                if message == 0xd
                    && let Some(target) = object
                {
                    let line = format!("{} is locked and {} has no key for it (feedback 0xd); its OnUsed follows, no window", describe(r, target), describe(r, id));
                    use_log(r, line);
                }
                // SendFeedbackMessage sends only to a creature with a client object (the player's).
                if id == r.server.party.controlled_creature() || id == crate::dialogue::player_creature(r) {
                    r.server.party.calls.push(crate::party_world::Call::ObjectFeedback { creature: id, message, object });
                }
            }
            Call::VoiceChat { id, chat } => {
                crate::use_client::voice_chat(r, id, chat);
            }
            Call::SetActivity { id, flags, on, extra } => {
                r.set_activity(id, flags, on != 0, extra);
            }
            Call::ResetActivity { id, n } => {
                // : n!= 4 clears combat-mode group 0x3f00; n == 4 clears 0xf
                // (breaks stealth on attack); n == 1 clears 0xff (breaks stealth on hostile item).
                let flags = match n {
                    1 => 0x3fff,
                    4 => 0xf,
                    _ => 0x3f00,
                };
                r.set_activity(id, flags, false, 0);
            }
            Call::SkillData { id, objects, integers } => {
                if id == r.server.party.controlled_creature() || r.party_member(id) {
                    r.server.party.calls.push(crate::party_world::Call::SkillData { id, objects, integers });
                }
            }
            Call::GiveXp { xp } => {
                if xp > 0 {
                    let _ = crate::party_world::give_xp(r, xp as i32, 1);
                }
            }
            // The client's side, presentation and what the simulation holds no model of.
            Call::FacingHook(_)
            | Call::StartTimingBar { .. }
            | Call::StopTimingBar { .. }
            | Call::DestroyItemMessage { .. }
            | Call::SetPlaceableSpeed { .. }
            | Call::OpenItemInventory { .. }
            | Call::CloseItemInventory { .. }
            | Call::ClientSetPosition { .. }
            | Call::ClientSetOrientation { .. }
            | Call::ClientCreatureSetPosition { .. }
            | Call::ChangeCharacter
            | Call::GuiDialogMember(_)
            | Call::ClientClearAllActions { .. }
            | Call::PlaceFollower { .. }
            | Call::Revive { .. }
            | Call::SavePartyPlace { .. } => {}
            // The client's side; the round's spell action and the pending combat actions touch
            // nothing an item cast queues (as tsl-combat's cast takes them); the combat state
            // isn't modelled.
            Call::DropCancel { .. }
            | Call::ItemDroppedMessage { .. }
            | Call::PickupCancel { .. }
            | Call::PickedUpMessage { .. }
            | Call::GuiItemName
            | Call::GuiInventory { .. }
            | Call::PartyCombatMessage { .. }
            | Call::RemoveSpellFromRound { .. }
            | Call::ProcessPendingCombat { .. } => {}
            Call::SetCombatState { id, a, .. } => {
                if a != 0 {
                    crate::combat::enter_combat(r, id, &mut *self.observer);
                } else {
                    crate::combat::set_field(r, id, tsl_combat::creature_field::IN_COMBAT, 0);
                }
            }
            Call::NodeWrite { offset, value, bytes } => self.node_writes.push((offset, value, bytes)),
            Call::ApplyEffect { id, kind, creator, value } => {
                if self.runner.creature_of(id).is_none() {
                    return Err(Decline);
                }
                let applied = crate::combat::with_view(&mut *self.runner, &mut *self.observer, |v| -> tsl_rules::Answer<()> {
                    let effect = v.build_effect(tsl_combat::NewEffect::new(kind, creator).int(0, value))?;
                    let handle = v.add_loose(effect);
                    tsl_rules::effect_list::apply_effect(v, ObjectId(id), handle, 0, 0).map(|_| ())
                });
                if applied.is_none() {
                    return Err(Decline);
                }
            }
            Call::RemoveEffect { id, effect } => {
                if self.runner.creature_of(id).is_none() {
                    return Err(Decline);
                }
                let key = (effect.1 as u64) << 32 | effect.0 as u64;
                let removed = crate::combat::with_view(&mut *self.runner, &mut *self.observer, |v| tsl_rules::effect_list::remove_effect_by_id(v, ObjectId(id), key).map(|_| ()));
                if removed.is_none() {
                    return Err(Decline);
                }
            }
            Call::AddItemToArea { item, position } => {
                let at = self.removed.iter().position(|i| i.object.id.0 == item).ok_or(Decline)?;
                let mut put = self.removed.remove(at);
                let r = &mut *self.runner;
                let area = r.server.area.as_mut().ok_or(Decline)?;
                put.object.set_position(position.map(f32::to_bits), false);
                put.object.area = area.header.id;
                put.possessor = ObjectId(ix::INVALID);
                area.objects.insert(ObjectId(item), Thing::Item(Box::new(put)));
                area.add_to_list(ObjectId(item));
            }
            Call::TakeGold { id, amount } => {
                let r = &mut *self.runner;
                if r.party_member(id) {
                    if let Some(table) = r.server.party.table.as_mut() {
                        table.credits = (table.credits - amount as i64).max(0);
                    }
                } else if let Some(Thing::Creature(c)) = r.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
                    c.data.gold = c.data.gold.saturating_sub(amount);
                }
            }
            // : a Pazaak card's stack off the party's count (its variation less one).
            Call::TakeCard { item } => {
                let (variation, stack) = crate::host::find_item(&self.runner.server, item).map(|i| (i.model_variation, i.stack_size as i32)).ok_or(Decline)?;
                let slot = (variation as usize).wrapping_sub(1);
                if let Some(count) = self.runner.server.party.table.as_mut().and_then(|t| t.pazaak_cards.get_mut(slot)) {
                    let taken = stack.min(*count as i32);
                    *count = i64::from((*count as i32) - taken);
                }
            }
            Call::ReleaseItem { item } => {
                let me = self.me;
                let mut taken = self.runner.remove_repository_item(me, item).ok_or(Decline)?;
                taken.possessor = ObjectId(ix::INVALID);
                self.removed.push(taken);
            }
            Call::SetField { id, offset, value, round } => set_cast_field(self.runner, id, offset, value, round),
            Call::Round { id, call } => {
                if self.runner.creature_of(id).is_none() {
                    return Err(Decline);
                }
                use tsl_actions::interact::RoundCall;
                use tsl_combat::round;
                let c = ObjectId(id);
                let done = crate::combat::with_view(&mut *self.runner, &mut *self.observer, |v| -> tsl_rules::Answer<()> {
                    let r = round::round_of(v, c)?;
                    match call {
                        RoundCall::Start { target, engaged, master } => round::start_combat_round(v, c, target, engaged, master, 0, 0)?,
                        RoundCall::SpellRound => {
                            v.round_set(r, tsl_combat::RoundValue::SpellRound, 1);
                            v.round_set(r, tsl_combat::RoundValue::FlagA8c, 0);
                            v.set_creature_field(c, tsl_combat::creature_field::ROUND_KIND, 4);
                            v.set_creature_field(c, tsl_combat::creature_field::SPELL_ROUND_FIELD, 0);
                        }
                        RoundCall::Paused { by } => round::set_paused(v, r, 1, by),
                        RoundCall::SetPauseTimer(ms) => round::set_pause_timer(v, r, ms as i32, 0),
                        RoundCall::DecrementRoundLength(ms) => round::decrement_round_length(v, c, ms as i32, 0)?,
                        RoundCall::RemoveSpellAction => v.round_actions_remove_kind(r, 2)?,
                    }
                    Ok(())
                });
                if !matches!(done, Some(Ok(()))) {
                    return Err(Decline);
                }
            }
            Call::CastTravelTime { id } => {
                if self.runner.creature_of(id).is_none() {
                    return Err(Decline);
                }
                use tsl_combat::cast::field;
                let c = ObjectId(id);
                let done = crate::combat::with_view(&mut *self.runner, &mut *self.observer, |v| -> tsl_rules::Answer<()> {
                    let spell = v.creature_field(c, field::SPELL);
                    if let Some(info) = v.spell_info(spell)? {
                        let ms = tsl_combat::cast::travel_time(v, c, &info, 0)?;
                        v.set_creature_field(c, field::TRAVEL_MS, ms);
                    }
                    Ok(())
                });
                if !matches!(done, Some(Ok(()))) {
                    return Err(Decline);
                }
            }
            Call::ItemCast { id, spell, point, target, item } => {
                if self.runner.creature_of(id).is_none() {
                    return Err(Decline);
                }
                let done = crate::combat::with_view_for(&mut *self.runner, &mut *self.observer, Some(id), |v| tsl_combat::cast::impact(v, ObjectId(id), spell, point, target, 0xff, item, 0));
                if !matches!(done, Some(Ok(()))) {
                    return Err(Decline);
                }
            }
            Call::UseCharge { item, property, user } => use_charge(self, item, property, user)?,
            // The mine handlers' (mines.rs).
            c @ (Call::EventAfter { .. }
            | Call::SetTrapFlagged { .. }
            | Call::ExamineMineMessage { .. }
            | Call::PlaySoundSet { .. }
            | Call::SetFadeOutTime { .. }
            | Call::AreaMineRemoved { .. }
            | Call::AreaMineAdded { .. }
            | Call::LoadItemTemplate { .. }
            | Call::SetPossessor { .. }
            | Call::GiveXpOneOf { .. }
            | Call::TriggerCreator { .. }
            | Call::TriggerFields { .. }
            | Call::PlaceTrigger { .. }
            | Call::TriggerGeometry { .. }
            | Call::TriggerAddToArea { .. }
            | Call::ArmTrap { .. }
            | Call::SetTrapTrigger { .. }
            | Call::ClearActivities { .. }
            | Call::BreakConcealment { .. }) => crate::mines::call(self, c)?,
            // The object handlers' and the adders' (object_ai.rs).
            c => crate::object_ai::call(self, c)?,
        }
        Ok(())
    }
}

impl DialogWorld for SimInteract<'_> {
    fn party_count(&mut self) -> Checked<i32> {
        Ok(self.runner.server.party.client_slots.len() as i32)
    }

    fn party_server_creature(&mut self, i: i32) -> Checked<Option<u32>> {
        let id = self.runner.server.party.client_slots.get(i as usize).copied();
        Ok(id.filter(|&c| self.runner.creature_of(c).is_some()))
    }

    fn party_character(&mut self, slot: u32) -> Checked<Option<PartyCharacter>> {
        let Some(&id) = self.runner.server.party.client_slots.get(slot as usize) else { return Ok(None) };
        let position = self.runner.thing(id).map(|t| t.object().position()).ok_or(Decline)?;
        Ok(Some(PartyCharacter { server_id: id, position }))
    }

    fn global_fading(&mut self) -> Checked<bool> {
        Ok(false)
    }

    fn client_player_ready(&mut self, _player: u32) -> Checked<bool> {
        Ok(true)
    }

    fn client_paused(&mut self) -> Checked<bool> {
        Ok(false)
    }

    fn player_object(&mut self) -> Checked<Option<u32>> {
        let pc = crate::dialogue::player_creature(self.runner);
        Ok(self.runner.creature_of(pc).map(|_| self.runner.server.party.controlled.unwrap_or(pc)))
    }

    fn client_creature_3bc(&mut self, id: u32) -> Checked<Option<u32>> {
        // A client creature for each of the client party's characters; its (set for the
        // party's characters) is taken as set.
        let party = self.runner.server.party.client_slots.contains(&id) || self.runner.party_member(id);
        Ok(party.then_some(1))
    }

    fn has_client_creature(&mut self, id: u32) -> Checked<bool> {
        Ok(self.runner.creature_of(id).is_some())
    }

    fn conversation(&mut self, id: u32) -> Checked<(u32, bool)> {
        let busy = self.runner.server.dialogue.object(id).dialog;
        let own = crate::dialogue::own_conversation(self.runner, id).is_some_and(|c| !c.is_empty());
        Ok((busy, own))
    }

    /// The byte CSWSCreature::SetCombatState writes : the kind the combat state was entered with
    /// (kept once it is 1, 0 out of combat), as tsl-combat's `state::set_combat_state` keeps it (combat.rs COMBAT_STATE_BYTE).
    fn creature_11e8(&mut self, id: u32) -> Checked<u8> {
        Ok(crate::combat::field(self.runner, id, crate::combat::COMBAT_STATE_BYTE) as u8)
    }
}

impl LockWorld for SimInteract<'_> {
    fn lock(&mut self, id: u32) -> Checked<Option<Lock>> {
        Ok(self.runner.lock_of(id).map(|l| Lock {
            door: l.door,
            locked: l.locked as u32,
            key_required: l.key_required as u32,
            trap: l.trap_flag as u32,
            faction: l.faction,
            close_dc: l.close_dc,
        }))
    }

    fn reputation(&mut self, of: u32, towards: u32) -> Checked<i32> {
        self.runner.reputation(of, towards).ok_or(Decline)
    }

    fn try_key(&mut self, id: u32, target: u32, want: u32) -> Checked<bool> {
        Ok(self.runner.unlock_with_key(id, target, want != 0))
    }

    fn skill_rank(&mut self, id: u32, skill: u8) -> Checked<i32> {
        // The same view the Character Sheet reads (`menu_data::skill_ranks`: the controlled player and the
        // Redeemed INT unlock in the server, unmodelled effects answered), so a set/disarm/unlock rolls
        // exactly the rank the player is shown (106per: T3-M4's Demolitions 10 vs Deadly Sonic SetDC 30).
        let shown = crate::combat::with_creature_view(self.runner, id, |v| tsl_rules::stats::skill_rank(v, ObjectId(id), skill, None, false).ok()).flatten();
        if let Some(rank) = shown {
            return Ok(rank as i8 as i32);
        }
        let c = self.runner.creature_of(id).ok_or(Decline)?;
        Ok(effective_skill_rank(&c.data, self.runner.server.rules.rule_tables.as_ref(), crate::creature_stats::rules_server(self.runner), id, skill))
    }

    fn security_item(&mut self, item: u32, property: u32) -> Checked<(bool, u32)> {
        let Some(found) = crate::host::find_item(&self.runner.server, item) else {
            return Ok((false, 0));
        };
        let usable = |slot: u8| slot == 0xff || (1u32 << (slot & 0x1f)) & found.upgrades != 0;
        // CSWSItem::GetActiveProperty: active property type 0x25 (Security spike / tunneler)
        // stores its bonus in cost_value (+6). Prefer the requested index when it matches 0x25,
        // else scan active properties for the first usable 0x25 property.
        let bonus = found.properties[0]
            .get(property as usize)
            .filter(|p| p.kind == 0x25 && usable(p.upgrade_type))
            .or_else(|| found.properties[0].iter().find(|p| p.kind == 0x25 && usable(p.upgrade_type)))
            .map_or(0, |p| p.cost_value as u32);
        Ok((true, bonus))
    }

    fn unlock_dc(&mut self, id: u32, _door: bool) -> Checked<u8> {
        let lock = self.runner.lock_of(id).ok_or(Decline)?;
        let adjust = tsl_actions::mines::difficulty_mod(tsl_world::rules::Rules::difficulty(&self.runner.server.rules));
        Ok(crate::lock::unlock_dc(&lock, adjust))
    }

    fn is_leader(&mut self, id: u32) -> Checked<bool> {
        let p = &self.runner.server.party;
        Ok(p.controlled_creature() == id || p.leader_creature() == id)
    }

    fn level(&mut self, id: u32) -> Checked<u8> {
        self.runner.class_level(id).ok_or(Decline)
    }

    fn item_in_repository(&mut self, id: u32, item: u32) -> Checked<bool> {
        Ok(self.runner.repository_item(id, item).is_some())
    }

    fn stack_size(&mut self, item: u32) -> Checked<i32> {
        crate::host::find_item(&self.runner.server, item).map(|i| i.stack_size as i32).ok_or(Decline)
    }

    fn remove_item(&mut self, id: u32, item: u32) -> Checked<bool> {
        match self.runner.remove_repository_item(id, item) {
            Some(i) => {
                self.removed.push(i);
                Ok(true)
            }
            None => Ok(false),
        }
    }
}

impl UseWorld for SimInteract<'_> {
    /// CClientExoApp::GetInGameGui's, read by AIActionUseObject at for a party
    /// member: CGuiInGame's dialog state (the simulation's `dialogue.gui_state`, which
    /// ActionStartConversation's handler tests at the same offset).
    fn gui_panel(&mut self) -> Checked<u32> {
        Ok(self.runner.server.dialogue.gui_state)
    }

    fn in_area(&mut self, id: u32) -> Checked<bool> {
        Ok(self.runner.thing(id).is_some())
    }

    fn placeable(&mut self, id: u32) -> Checked<Option<Placeable>> {
        let opening = self.runner.server.state(id).is_some_and(|s| s.placeable_opening) as u32;
        Ok(match self.runner.thing(id) {
            Some(Thing::Placeable(p)) => Some(Placeable {
                useable: p.useable,
                has_inventory: p.has_inventory,
                // set by OpenInventory and cleared by CloseInventory (tsl-items container.rs):
                // AIActionUseObject on a container whose window is up is done there
                // with no OnUsed.
                inventory_open: u32::from(self.runner.server.open_containers.contains(&id)),
                opening,
                appearance: p.appearance,
                trap: p.trap_flag,
                faction: p.faction,
            }),
            _ => None,
        })
    }

    fn opened_sound(&mut self, appearance: u32) -> Checked<Vec<u8>> {
        Ok(crate::use_client::opened_sound(self.runner, appearance))
    }

    fn animation_length(&mut self, placeable: u32) -> Checked<Option<f64>> {
        // The viewer's client placeable (use_client.rs); the simulation alone has none: the code's 0.5 s.
        let length = crate::use_client::animation_length(self.runner, placeable);
        let line = match length {
            Some(ms) => format!("{}'s opening: the client placeable's close2open (GetAnimationLength 0x138) is {ms} ms", describe(self.runner, placeable)),
            None => format!("{}'s opening: no client placeable (GetClientPlaceable), the wait is 0.5 s and no sound plays", describe(self.runner, placeable)),
        };
        use_log(self.runner, line);
        Ok(length)
    }

    fn play_sound(&mut self, sound: &[u8], position: Vec3) -> Checked<u32> {
        let ms = crate::use_client::play_sound(self.runner, sound, position);
        use_log(self.runner, format!("the opening's sound {:?} (Play3DOneShotSound, group 0x16): {ms} ms", String::from_utf8_lossy(sound)));
        Ok(ms)
    }

    fn item_container(&mut self, _item: u32) -> Checked<bool> {
        Ok(false)
    }

    fn client_open_item(&mut self, _id: u32) -> Checked<Option<u32>> {
        Ok(None)
    }
}

// --- the heal, the drop and the item cast ---------------------------------------------------------------

/// A write into the queue's node: a parameter's value (0x38 + 4i; `bytes` 2 keeps the word's
/// top half), the count (0x6e: the parameters cut or padded with zeros) or (the clearable
/// flag).
fn write_node(node: &mut Node, offset: usize, value: u32, bytes: u8) {
    match offset {
        0x6e => node.params.resize(value as usize & 0xffff, Param::Int(0)),
        0x70 => node.clearable = value != 0,
        o if (0x38..0x38 + 4 * 13).contains(&o) && (o - 0x38) % 4 == 0 => {
            let i = (o - 0x38) / 4;
            if node.params.len() <= i {
                node.params.resize(i + 1, Param::Int(0));
            }
            let old = node.params[i].word();
            let word = if bytes == 2 { (old & 0xffff_0000) | (value & 0xffff) } else { value };
            node.params[i] = Param::Int(word as i32);
        }
        _ => {}
    }
}

/// A creature's word at `offset` (tsl-combat's creature fields), or its round's (the round's
/// bytes).
pub(crate) fn cast_field(runner: &Runner, id: u32, offset: usize, round: bool) -> Option<u32> {
    let c = runner.creature_of(id)?;
    let r = &c.data.combat_round;
    if round {
        let b = r.bytes.get(offset..offset + 4)?;
        return Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    }
    Some(r.creature_fields.iter().find(|f| f.0 as usize == offset).map_or(0, |f| f.1))
}

fn set_cast_field(runner: &mut Runner, id: u32, offset: usize, value: u32, round: bool) {
    let Some(Thing::Creature(c)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) else { return };
    let r = &mut c.data.combat_round;
    if round {
        if let Some(b) = r.bytes.get_mut(offset..offset + 4) {
            b.copy_from_slice(&value.to_le_bytes());
        }
        return;
    }
    match r.creature_fields.iter_mut().find(|f| f.0 as usize == offset) {
        Some(f) => f.1 = value,
        None => r.creature_fields.push((offset as u16, value)),
    }
}

/// as called from `AIActionItemCastSpell` (at `elapsed >= window`
/// while the animation still runs until `length`, up to ~800 ms later): spends the charge / marks
/// `DELETING` immediately so neither AI nor HUD can pick the item again, and schedules
/// `DESTROY_OBJECT` after 1000 ms so `AIActionItemCastSpell` finishes its full animation cleanly
/// and `GetSpellCastItem` stays valid through grenade flight.
fn use_charge(w: &mut SimInteract<'_>, item: u32, property: u32, user: u32) -> Checked<()> {
    charge_item_after(w.runner, item, property, user, 1000);
    Ok(())
}

/// Immediate-use entry point (`use_item_from_inventory`): deletes depleted consumables at 0 ms.
pub(crate) fn charge_item(runner: &mut Runner, item: u32, property: u32, user: u32) {
    charge_item_after(runner, item, property, user, 0);
}

/// The charge on a runner: single-use
/// properties (cost 1) decrement stack or deplete; charged properties (2..=6) consume 5..=1
/// charges; per-day properties (8..=12) decrement `uses_per_day`; timed properties (14..=18)
/// disable the property. Depleted consumable/charged items (including grenades, medpacs, and
/// equipped energy shields) are marked `DELETING` immediately and scheduled for `DESTROY_OBJECT`
/// (`0xb`) after `destroy_delay_ms`.
pub(crate) fn charge_item_after(runner: &mut Runner, item: u32, property: u32, user: u32, destroy_delay_ms: u32) {
    use tsl_world::rules::Rules as _;
    let Some(base_item) = crate::host::find_item(&runner.server, item).map(|i| i.base_item) else {
        return;
    };
    let item_type = runner.server.rules.base_item(base_item).map(|b| b.item_type);
    let mut goes = false;
    let mut timed = false;
    {
        let s = &mut runner.server;
        let Some(it) = crate::items::locate(&mut s.party.items, s.area.as_mut(), item) else {
            return;
        };
        let index = property as usize;
        let Some(&p0) = it.properties[0].get(index) else {
            return;
        };
        let cost = p0.cost_value;
        let mut charged = false;
        let mut take = 0u32;
        let mut last = index;
        match cost {
            1 => {
                let used_up = (it.stack_size as i32) < 2;
                if used_up {
                    it.properties[0][index].useable = 0;
                } else {
                    it.stack_size = it.stack_size.wrapping_sub(1);
                }
                goes = used_up;
            }
            2..=6 => {
                charged = true;
                take = 7 - u32::from(cost);
            }
            8..=0xc => {
                timed = true;
                let p = &mut it.properties[0][index];
                if p.uses_per_day != 0 {
                    p.uses_per_day -= 1;
                }
                if p.uses_per_day == 0 {
                    p.useable = 0;
                }
            }
            0xe..=0x12 => {
                timed = true;
                it.properties[0][index].useable = 0;
            }
            _ => {}
        }
        if charged {
            let charges = it.charges as i32;
            if take as i32 <= charges {
                it.charges = (charges - take as i32) as u32;
            }
            for i in 0..it.properties[0].len() {
                last = i;
                let p = it.properties[0][i];
                if p.kind != 10 {
                    continue;
                }
                let need = match p.cost_value {
                    2 => 5,
                    3 => 4,
                    4 => 3,
                    5 => 2,
                    6 => 1,
                    _ => continue,
                };
                if (it.charges as i32) < need {
                    it.properties[0][i].useable = 0;
                }
            }
        }
        if it.properties[0].get(last).is_some_and(|p| p.useable == 0) {
            if matches!(item_type, Some(0x19 | 0x2d | 0x2f)) {
                goes = true;
            } else if charged {
                let any = it.properties[0].iter().any(|p| p.kind == 10 && matches!(p.cost_value, 2..=6) && p.useable != 0);
                if !any {
                    goes = true;
                }
            }
        }
        if goes && !timed {
            it.flags |= tsl_world::item::flags::DELETING;
        }
    }
    if goes && !timed {
        let s = &mut runner.server;
        s.events.add_delta(&s.clock, 0, destroy_delay_ms, user, item, events::kind::DESTROY_OBJECT, Data::None);
    }
}

impl HealWorld for SimInteract<'_> {
    fn skill_rank_versus(&mut self, id: u32, skill: u8, _versus: u32) -> Checked<i32> {
        // The ranks as held; GetSkillRank's modifiers against the target aren't.
        self.skill_rank(id, skill)
    }

    fn roll_dice(&mut self, count: u8, sides: u8) -> Checked<u16> {
        if sides == 0 {
            return Err(Decline);
        }
        let mut total = 0u16;
        for _ in 0..count {
            total = total.wrapping_add((self.runner.rand() % sides as i32 + 1) as u16);
        }
        Ok(total)
    }

    fn effects(&mut self, id: u32) -> Checked<Vec<Effect>> {
        let c = self.runner.creature_of(id).ok_or(Decline)?;
        Ok(c.data
            .effects
            .iter()
            .map(|e| Effect { kind: e.data.kind, id: (e.data.id as u32, (e.data.id >> 32) as u32), integer: e.data.ints.as_ref().and_then(|v| v.first().copied()).unwrap_or(0) })
            .collect())
    }

    fn max_hit_points(&mut self, id: u32) -> Checked<i16> {
        if self.runner.creature_of(id).is_none() {
            return Err(Decline);
        }
        match crate::combat::with_view(&mut *self.runner, &mut *self.observer, |v| tsl_rules::creature::max_hit_points_virtual(v, ObjectId(id), true)) {
            Some(Ok(max)) => Ok(max),
            _ => Err(Decline),
        }
    }

    fn ailment_dc(&mut self, disease: bool, row: i32) -> Checked<i32> {
        let tables = self.runner.server.rules.rule_tables.as_ref().ok_or(Decline)?;
        let table = if disease { tables.disease.as_ref() } else { tables.poison.as_ref() }.ok_or(Decline)?;
        Ok(table.int_entry(row, if disease { b"Subs_Save" } else { b"Save_DC" }).0.unwrap_or(0))
    }
}

impl DropWorld for SimInteract<'_> {
    fn drop_client(&mut self, id: u32) -> Checked<Option<u32>> {
        // The player's creature is the one a client controls (its player's id isn't held).
        Ok((id == self.runner.server.party.controlled_creature()).then_some(0))
    }

    fn item_possessor(&mut self, item: u32) -> Checked<Option<u32>> {
        // The party's items are held by the member that asks (the possessor the game gives the
        // party's repository isn't held).
        let me = self.me;
        let in_party = self.runner.server.party.items.iter().any(|i| i.object.id.0 == item);
        if in_party && self.runner.party_member(me) {
            return Ok(Some(me));
        }
        Ok(crate::host::find_item(&self.runner.server, item).map(|i| i.possessor.0))
    }

    fn has_repository(&mut self, id: u32) -> Checked<bool> {
        Ok(self.runner.creature_of(id).is_some())
    }

    fn item_has_repository(&mut self, item: u32) -> Checked<bool> {
        let i = crate::host::find_item(&self.runner.server, item).ok_or(Decline)?;
        Ok(!i.contents.is_empty())
    }

    fn open_container(&mut self, _id: u32) -> Checked<Option<u32>> {
        Ok(None)
    }
}

impl tsl_actions::item_actions::ItemWorld for SimInteract<'_> {
    fn item_position(&mut self, item: u32) -> Checked<Vec3> {
        let i = crate::host::find_item(&self.runner.server, item).ok_or(Decline)?;
        Ok(i.object.position())
    }

    fn safe_location(&mut self, point: Vec3, range: f32, straight: bool) -> Checked<Option<Vec3>> {
        let walker = self.runner.creature_of(self.me).map(|c| c.pathfind).ok_or(Decline)?;
        let area = self.runner.server.area.as_ref().ok_or(Decline)?;
        Ok(area.compute_safe_location(point, range, &walker, straight).ok().flatten())
    }

    fn acquire(&mut self, by: u32, how: tsl_actions::item_actions::Acquire, item: u32, from: u32) -> Checked<u32> {
        use tsl_actions::item_actions::Acquire;
        use tsl_items::World as _;
        let mut world = crate::items::SimItems::new(&mut *self.runner);
        // Looting credits from a placeable/container/bag/ground drop does not pop up a credits modal.
        if matches!(
            world.kind(from),
            Some(tsl_items::Kind::Placeable | tsl_items::Kind::Item) | None
        ) {
            world.suppress_credits_summary = true;
        }
        world.pin_possessor(item);
        let mut held = Some(item);
        let done = match how {
            Acquire::Creature { container, flag } => tsl_items::acquire::creature_acquire_item(&mut world, by, &mut held, from, container, flag),
            Acquire::Placeable { flag } => tsl_items::acquire::placeable_acquire_item(&mut world, by, &mut held, from, flag),
            Acquire::Item { flag } => tsl_items::acquire::bag_acquire_item(&mut world, by, &mut held, from, flag),
        };
        done.map_err(|_| Decline)
    }

    fn base_item_type(&mut self, item: u32) -> Checked<u8> {
        use tsl_world::rules::Rules;
        let i = crate::host::find_item(&self.runner.server, item).ok_or(Decline)?;
        self.runner.server.rules.base_item(i.base_item).map(|b| b.item_type).ok_or(Decline)
    }

    fn base_item_container(&mut self, item: u32) -> Checked<bool> {
        use tsl_items::World as _;
        let world = crate::items::SimItems::new(&mut *self.runner);
        let base = world.item_base(item).map_err(|_| Decline)?;
        Ok(world.base_facts(base).map_err(|_| Decline)?.is_some_and(|f| f.container == 1))
    }

    fn split_item(&mut self, item: u32, count: i32) -> Checked<Option<(u32, u32)>> {
        use tsl_items::World as _;
        let mut world = crate::items::SimItems::new(&mut *self.runner);
        let split = tsl_items::store::split_item(&mut world, item, count).map_err(|_| Decline)?;
        Ok(split.map(|id| (id, world.item_possessor(id))))
    }
}

impl CastWorld for SimInteract<'_> {
    fn world_time(&mut self, _id: u32) -> Checked<(u32, u32)> {
        Ok(self.runner.now())
    }

    fn subtract_world_times(&mut self, a: (u32, u32), b: (u32, u32)) -> Checked<Option<(u32, u32)>> {
        Ok(self.runner.server.clock.subtract(a, b))
    }

    fn client_party_index(&mut self, id: u32) -> Checked<Option<i32>> {
        Ok(self.runner.server.party.client_slots.iter().position(|&c| c == id).map(|i| i as i32))
    }

    fn field(&mut self, id: u32, offset: usize, round: bool) -> Checked<u32> {
        cast_field(self.runner, id, offset, round).ok_or(Decline)
    }

    fn property(&mut self, item: u32, index: u32) -> Checked<Option<Property>> {
        let i = crate::host::find_item(&self.runner.server, item).ok_or(Decline)?;
        Ok(i.properties[0].get(index as usize).map(|p| Property { subtype: p.subtype, cost_value: p.cost_value }))
    }

    fn launcher_spell(&mut self, id: u32, row: u32) -> Checked<u32> {
        // (tsl-combat's item_cast.rs).
        Ok(tsl_combat::item_cast::launcher_spell(row, self.launcher_equipped(id)?))
    }

    fn spell(&mut self, id: u32) -> Checked<Option<Spell>> {
        let tables = self.runner.server.rules.rule_tables.as_ref().ok_or(Decline)?;
        Ok(tables.spells.get(id as usize).map(|s| Spell { hostile: s.hostile as u32, cast_time: s.cast_time as u32 }))
    }

    fn model_type(&mut self, id: u32) -> Checked<Vec<u8>> {
        use tsl_world::rules::{Rules, Table};
        let c = self.runner.creature_of(id).ok_or(Decline)?;
        let row = c.data.appearance.appearance_type as i32;
        Ok(self.runner.server.rules.string(Table::Appearance, row, "MODELTYPE").map(|s| s.0).unwrap_or_default())
    }

    fn item_type(&mut self, item: u32) -> Checked<u8> {
        use tsl_world::rules::Rules;
        let i = crate::host::find_item(&self.runner.server, item).ok_or(Decline)?;
        self.runner.server.rules.base_item(i.base_item).map(|b| b.item_type).ok_or(Decline)
    }

    fn launcher_equipped(&mut self, id: u32) -> Checked<bool> {
        use tsl_world::rules::Rules;
        let c = self.runner.creature_of(id).ok_or(Decline)?;
        let rules = &self.runner.server.rules;
        let launcher = |slot: u32| c.data.equipment.iter().find(|(s, _)| *s == slot).and_then(|(_, i)| rules.base_item(i.base_item)).is_some_and(|b| b.item_type == 0x30);
        Ok(launcher(0x100) || launcher(0x80))
    }

    fn creature_animation_length(&mut self, _id: u32, _animation: u32) -> Checked<Option<f64>> {
        // No client creature.
        Ok(None)
    }

    fn engaged_state(&mut self, id: u32, target: u32) -> Checked<u32> {
        if self.runner.creature_of(id).is_none() {
            return Err(Decline);
        }
        match crate::combat::with_view(&mut *self.runner, &mut *self.observer, |v| tsl_combat::round::resolve_engaged_state(v, ObjectId(id), target)) {
            Some(Ok(e)) => Ok(e),
            _ => Err(Decline),
        }
    }

    fn master_state(&mut self, id: u32, target: u32, engaged: u32) -> Checked<(u32, u32)> {
        if self.runner.creature_of(id).is_none() {
            return Err(Decline);
        }
        match crate::combat::with_view(&mut *self.runner, &mut *self.observer, |v| tsl_combat::round::resolve_master_state(v, ObjectId(id), target, engaged)) {
            Some(Ok(master)) => Ok((master as u32, engaged)),
            _ => Err(Decline),
        }
    }

    fn uses_left(&mut self, item: u32, index: u8) -> Checked<u16> {
        let i = crate::host::find_item(&self.runner.server, item).ok_or(Decline)?;
        let p = i.properties[0].get(index as usize).map(|p| PropertyUses { kind: p.kind, cost_value: p.cost_value, useable: p.useable as u8, uses_per_day: p.uses_per_day });
        Ok(tsl_actions::item_cast::uses_left(p, i.stack_size, i.charges as i32))
    }

    fn pause_ready_animation(&mut self, id: u32) -> Checked<u32> {
        // GetPauseReadyAnimation without a client creature: 0x2711 in combat, 10000 out of it.
        let in_combat = crate::combat::field(self.runner, id, tsl_combat::creature_field::IN_COMBAT) != 0;
        Ok(if in_combat { 0x2711 } else { 10000 })
    }

    fn last_class_level(&mut self, id: u32) -> Checked<u8> {
        let r = &self.runner.creature_of(id).ok_or(Decline)?.data.stats.rules;
        let n = r.class_count as usize;
        Ok(if n == 0 { 0 } else { r.classes.get(n - 1).map_or(0, |c| c.level) })
    }

    fn spell_action_pending(&mut self, id: u32) -> Checked<bool> {
        // GetSpellActionPending: a kind-2 action due by the round's timer.
        let c = self.runner.creature_of(id).ok_or(Decline)?;
        let timer = cast_field(self.runner, id, 0xa94, true).unwrap_or(0) as i32;
        Ok(c.data.combat_round.actions.iter().any(|a| a.due <= timer && a.kind == 2))
    }

    fn client_option_94(&mut self) -> Checked<u32> {
        Ok(0)
    }
}

impl tsl_actions::jump::JumpWorld for SimInteract<'_> {
    fn has_pathing(&mut self) -> Checked<bool> {
        Ok(self.runner.creature_of(self.me).is_some())
    }

    fn personal_space(&mut self) -> Checked<f32> {
        let space = self.runner.server.state(self.me).and_then(|s| s.motion.path.as_ref()).map_or(0.0, |p| p.info.f(tsl_walkmesh::pathfind::field::PERSONAL_SPACE));
        Ok(space)
    }

    fn area_of(&mut self, id: u32) -> Checked<u32> {
        Ok(self.runner.thing(id).map_or(0, |t| t.object().area.0))
    }

    fn area_object(&mut self, id: u32) -> Checked<Option<u32>> {
        // The simulation holds one area; its handle is its id.
        Ok((id == self.runner.server.area_id()).then_some(id))
    }

    fn area_object_id(&mut self, area: u32) -> Checked<u32> {
        Ok(area)
    }

    fn in_limbo(&mut self, _id: u32) -> Checked<bool> {
        Ok(false)
    }

    fn game_object_position(&mut self, id: u32) -> Checked<Vec3> {
        InteractWorld::object(self, id)?.map(|o| o.position).ok_or(Decline)
    }

    fn door_use_point(&mut self, door: u32, from: Vec3) -> Checked<Vec3> {
        let Some(Thing::Door(d)) = self.runner.thing(door) else { return Err(Decline) };
        Ok(self.runner.door_closed_use_point(d, from).unwrap_or_else(|| d.object.position()))
    }

    fn last_place(&mut self, _id: u32) -> Checked<Option<(u32, Vec3)>> {
        // A creature's last area isn't kept.
        Ok(None)
    }

    fn compute_safe_location(&mut self, area: u32, point: Vec3, range: f32, straight: u32) -> Checked<Option<Vec3>> {
        let r = &*self.runner;
        if area != r.server.area_id() {
            return Err(Decline);
        }
        let walker = r.creature_of(self.me).map(|c| c.pathfind).ok_or(Decline)?;
        Ok(r.server.area.as_ref().and_then(|a| a.compute_safe_location(point, range, &walker, straight != 0).ok().flatten()))
    }

    fn leads_client_party(&mut self) -> Checked<bool> {
        Ok(self.runner.server.party.client_slots.first() == Some(&self.me))
    }
}

impl tsl_actions::animation::AnimWorld for SimInteract<'_> {
    fn timer_time(&mut self) -> Checked<(u32, u32)> {
        Ok(self.runner.now())
    }

    fn subtract_times(&mut self, a: (u32, u32), b: (u32, u32)) -> Checked<Option<(u32, u32)>> {
        Ok(self.runner.server.clock.subtract(a, b))
    }

    fn animation_start(&mut self) -> Checked<(u32, u32)> {
        Ok(self.runner.server.state(self.me).map_or((0, 0), |s| s.actions.animation_started))
    }

    fn client_animation(&mut self, animation: u16) -> Checked<Option<(f32, i32)>> {
        Ok(crate::use_client::client_animation(self.runner, self.me, animation))
    }

    fn queued(&mut self) -> Checked<Vec<(u32, u32, u32)>> {
        Ok(self.runner.server.state(self.me).map_or_else(Vec::new, |s| s.actions.nodes.iter().map(|n| (n.kind, n.word(0), n.word(1))).collect()))
    }

    fn is_creature(&mut self) -> Checked<bool> {
        Ok(self.runner.creature_of(self.me).is_some())
    }
}

/// Effective `GetSkillRank(skill, NULL, 0)` (base rank + ability modifier + feats/effects),
/// falling back to the raw stored skill rank when rule tables aren't loaded.
pub(crate) fn effective_skill_rank(
    creature: &tsl_world::Creature,
    tables: Option<&tsl_world::tables::RuleTables>,
    server: tsl_world::rules_view::RulesServer,
    id: u32,
    skill: u8,
) -> i32 {
    let effective = tables.and_then(|t| {
        let mut view = tsl_world::rules_view::RulesView::new(t, vec![creature], server);
        // As `menu_data::skill_ranks` (the Character Sheet): an effect whose game handler isn't modelled is
        // answered, not `Left`; left, the whole query fell back to the raw stored rank (no ability modifier).
        view.answer_unmodelled = true;
        tsl_rules::stats::skill_rank(&view, ObjectId(id), skill, None, false).ok()
    });
    let rank = effective.unwrap_or_else(|| creature.stats.rules.skill_ranks.get(skill as usize).copied().unwrap_or(0) as u8);
    rank as i8 as i32
}

/// via `tsl_rules::creature::can_use_skill` (base rank > 0 for trained-only
/// skills such as Demolitions and Security, class eligibility for untrained skills, aliases
/// 100-102 -> 1), falling back to raw base rank >= 1 when rule tables aren't loaded.
pub(crate) fn can_use_skill_with(
    creature: &tsl_world::Creature,
    tables: Option<&tsl_world::tables::RuleTables>,
    server: tsl_world::rules_view::RulesServer,
    id: u32,
    skill: u8,
) -> bool {
    if let Some(t) = tables {
        let view = tsl_world::rules_view::RulesView::new(t, vec![creature], server);
        if let Ok(can) = tsl_rules::creature::can_use_skill(&view, ObjectId(id), skill) {
            return can;
        }
    }
    let skill = if matches!(skill, 100..=102) { 1 } else { skill };
    creature.stats.rules.skill_ranks.get(skill as usize).copied().unwrap_or(0) >= 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_world::rules_view::RulesServer;
    use tsl_world::tables::{RuleTables, SkillDef};

    fn demolitions_tables() -> RuleTables {
        let mut tables = RuleTables::load(|_| None);
        // Row 0 Computer Use, Row 1 Demolitions (INT = ability 3, trained-only: flags bit 1 clear).
        tables.skills = vec![
            SkillDef { key_ability: 3, flags: 0 },
            SkillDef { key_ability: 3, flags: 0 },
        ];
        tables
    }

    fn droid_with_demolitions(id: u32, int_mod: i8, raw_demolitions: i8) -> tsl_world::Creature {
        let mut c = tsl_world::Creature::new(ObjectId(id));
        c.stats.rules.ability_modifiers = [0, 0, 0, int_mod, 0, 0];
        c.stats.rules.skill_ranks = vec![0, raw_demolitions];
        c
    }

    #[test]
    fn effective_skill_rank_includes_ability_mod_for_mine_set_dc() {
        // Mirrors T3-M4 in 106per: INT 16 (+3 modifier), raw Demolitions 2 -> effective 5,
        // meeting Deadly Sonic Mine SetDC 25 on take-20 (20 + 5 >= 25; raw 20 + 2 = 22 failed).
        let tables = demolitions_tables();
        let t3 = droid_with_demolitions(0x7fff_fffe, 3, 2);
        let rank = effective_skill_rank(&t3, Some(&tables), RulesServer::default(), 0x7fff_fffe, 1);
        assert_eq!(rank, 5);
        assert!(20 + rank >= 25, "take-20 + effective Demolitions meets Deadly Sonic Mine SetDC 25");
        assert!(can_use_skill_with(&t3, Some(&tables), RulesServer::default(), 0x7fff_fffe, 1));
        assert!(can_use_skill_with(&t3, Some(&tables), RulesServer::default(), 0x7fff_fffe, 100));
    }

    /// 106per: the mine set's `skill_rank` (AIActionSetMine) reads the rank the Character Sheet shows
    /// (`with_creature_view`, the same server fields, INT modifier included): T3-M4 raw Demolitions 7 +
    /// INT +3 = 10 meets the Deadly Sonic Mine's SetDC 25 + 5 (Difficult) on a taken 20.
    #[test]
    fn mine_set_skill_rank_matches_character_sheet_for_t3m4_on_difficult() {
        let mut runner = Runner::new(
            crate::server::Server::blank_for_test(),
            tsl_nwscript::nss::Definitions { functions: Vec::new(), constants: Vec::new(), engine_types: Vec::new() },
        );
        runner.server.rules.rule_tables = Some(demolitions_tables());
        runner.server.rules.difficulty = 2;
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(&tsl_formats::lyt::Layout::default(), tsl_walkmesh::SurfaceMaterials::from_masks(masks), |_| Ok(None)).unwrap();
        let mut area = crate::area::Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);
        let t3_id = 0x70u32;
        let mut t3 = droid_with_demolitions(t3_id, 3, 7);
        t3.party_member = 1;
        area.list.push(ObjectId(t3_id));
        area.objects.insert(ObjectId(t3_id), crate::area::Thing::Creature(Box::new(crate::area::Creature { data: t3, pathfind: tsl_walkmesh::Walker::new(t3_id, 0.4, 0.4, 1.8) })));
        runner.server.area = Some(area);
        runner.server.party.creatures = vec![t3_id];
        runner.server.party.controlled = Some(t3_id);

        let sheet = crate::combat::with_creature_view(&mut runner, t3_id, |v| tsl_rules::stats::skill_rank(v, ObjectId(t3_id), 1, None, false).ok()).flatten();
        assert_eq!(sheet, Some(10), "the Character Sheet's Demolitions total");
        let dc = 25 + tsl_actions::mines::difficulty_mod(runner.server.rules.difficulty);
        let mut sim = SimInteract {
            runner: &mut runner,
            observer: &mut crate::script::Quiet,
            me: t3_id,
            removed: Vec::new(),
            node_writes: Vec::new(),
            made: Default::default(),
            animating: false,
            preserve_ready: false,
            situation: None,
        };
        let rank = sim.skill_rank(t3_id, 1).unwrap();
        assert_eq!(rank, 10, "the mine set rolls the rank the sheet shows");
        assert_eq!(dc, 30, "Deadly Sonic SetDC 25 + Difficult 5");
        assert!(20 + rank >= dc, "a taken 20 on the BlastDoor target arms it on Difficult");
    }

    #[test]
    fn untrained_creature_cannot_use_demolitions_even_with_high_int() {
        let tables = demolitions_tables();
        let untrained = droid_with_demolitions(0x42, 3, 0);
        assert_eq!(effective_skill_rank(&untrained, Some(&tables), RulesServer::default(), 0x42, 1), 0);
        assert!(!can_use_skill_with(&untrained, Some(&tables), RulesServer::default(), 0x42, 1));
    }

    #[test]
    fn skill_helpers_fall_back_to_raw_ranks_without_rule_tables() {
        let t3 = droid_with_demolitions(0x42, 3, 2);
        assert_eq!(effective_skill_rank(&t3, None, RulesServer::default(), 0x42, 1), 2);
        assert!(can_use_skill_with(&t3, None, RulesServer::default(), 0x42, 1));
        let untrained = droid_with_demolitions(0x43, 3, 0);
        assert!(!can_use_skill_with(&untrained, None, RulesServer::default(), 0x43, 1));
    }

    #[test]
    fn controlled_companion_has_client_object_and_security_bonus_and_difficulty_mod() {
        use tsl_actions::interact::InteractWorld;
        use tsl_actions::lock::LockWorld;
        use tsl_world::item::Item;
        use tsl_world::properties::ItemProperty;

        let mut runner = Runner::new(
            crate::server::Server::blank_for_test(),
            tsl_nwscript::nss::Definitions { functions: Vec::new(), constants: Vec::new(), engine_types: Vec::new() },
        );
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(&tsl_formats::lyt::Layout::default(), tsl_walkmesh::SurfaceMaterials::from_masks(masks), |_| Ok(None)).unwrap();
        let mut area = crate::area::Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);
        let exile_id = 0x10;
        let atton_id = 0x20;
        let door_id = 0x30;
        let spike_id = 0x40;

        let mut exile = tsl_world::Creature::new(ObjectId(exile_id));
        exile.party_member = 1;
        let mut atton = tsl_world::Creature::new(ObjectId(atton_id));
        atton.party_member = 1;
        let mut spike = Item::new(ObjectId(spike_id));
        spike.properties[0].push(ItemProperty {
            kind: 0x25,
            cost_value: 8,
            useable: 1,
            upgrade_type: 0xff,
            ..Default::default()
        });
        atton.inventory.push(spike);
        let mut door = tsl_world::Door::new(ObjectId(door_id));
        door.locked = 1;
        door.open_lock_dc = 25;
        door.open_lock_diff = 4; // Fixed DC band -> open_lock_dc + difficulty_mod

        for (oid, thing) in [
            (ObjectId(exile_id), crate::area::Thing::Creature(Box::new(crate::area::Creature { data: exile, pathfind: tsl_walkmesh::Walker::new(exile_id, 0.4, 0.4, 1.8) }))),
            (ObjectId(atton_id), crate::area::Thing::Creature(Box::new(crate::area::Creature { data: atton, pathfind: tsl_walkmesh::Walker::new(atton_id, 0.4, 0.4, 1.8) }))),
            (ObjectId(door_id), crate::area::Thing::Door(Box::new(door))),
        ] {
            area.list.push(oid);
            area.objects.insert(oid, thing);
        }
        runner.server.area = Some(area);
        runner.server.party.creatures = vec![exile_id, atton_id];
        runner.server.party.controlled = Some(atton_id);
        runner.server.rules.difficulty = 0; // Easy -> -5 unlock DC mod

        let mut sim = SimInteract {
            runner: &mut runner,
            observer: &mut crate::script::Quiet,
            me: atton_id,
            removed: Vec::new(),
            node_writes: Vec::new(),
            made: Default::default(),
            animating: false,
            preserve_ready: false,
            situation: None,
        };
        // Bug 3: Controlled companion Atton has client object & is_leader -> opens containers!
        assert_eq!(sim.has_client_object(atton_id), Ok(true));
        assert_eq!(sim.is_leader(atton_id), Ok(true));
        assert_eq!(sim.player_creature(), Ok(Some(atton_id)));
        // Bug 2: Security spike (+8 bonus) extracted from active property 0x25, Easy difficulty applies -5 DC!
        assert_eq!(sim.security_item(spike_id, 0x25), Ok((true, 8)));
        assert_eq!(sim.unlock_dc(door_id, true), Ok(20));

        // Bug 2: Call::SkillData reaches party.calls!
        sim.call(tsl_actions::interact::Call::SkillData {
            id: atton_id,
            objects: vec![atton_id, door_id],
            integers: vec![Some(0x149), Some(20), Some(8), Some(20), Some(1), Some(1), Some(0x149)],
        }).unwrap();
        assert!(runner.server.party.calls.iter().any(|c| matches!(c, crate::party_world::Call::SkillData { id, .. } if *id == atton_id)));

        // Bug 8: DoSinglePlayerAutoSave sets autosave_pending -> app_frame transfers to autosave_requested!
        crate::script_misc::answer(&mut runner, &mut crate::script::Quiet, atton_id, "DoSinglePlayerAutoSave", &[]);
        assert!(runner.server.autosave_pending);
    }

    #[test]
    fn delayed_item_cast_charge_marks_deleting_immediately_and_destroys_after_animation() {
        use tsl_world::item::Item;
        use tsl_world::properties::ItemProperty;

        let mut runner = Runner::new(
            crate::server::Server::blank_for_test(),
            tsl_nwscript::nss::Definitions { functions: Vec::new(), constants: Vec::new(), engine_types: Vec::new() },
        );
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(&tsl_formats::lyt::Layout::default(), tsl_walkmesh::SurfaceMaterials::from_masks(masks), |_| Ok(None)).unwrap();
        let mut area = crate::area::Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);
        let droid_id = 0x50u32;
        let grenade_id = 0x60u32;
        let mut droid = tsl_world::Creature::new(ObjectId(droid_id));
        let mut grenade = Item::new(ObjectId(grenade_id));
        grenade.stack_size = 1;
        grenade.properties[0].push(ItemProperty { kind: 10, subtype: 186, cost_value: 1, useable: 1, upgrade_type: 0xff, ..Default::default() });
        droid.inventory.push(grenade);
        area.list.push(ObjectId(droid_id));
        area.objects.insert(
            ObjectId(droid_id),
            crate::area::Thing::Creature(Box::new(crate::area::Creature { data: droid, pathfind: tsl_walkmesh::Walker::new(droid_id, 0.4, 0.4, 1.8) })),
        );
        runner.server.area = Some(area);
        runner.server.clock.start_time = 5_000;
        let now_ms = runner.server.clock.world_time().unwrap_or((0, 0)).1;

        charge_item_after(&mut runner, grenade_id, 0, droid_id, 1000);

        let it = crate::host::find_item(&runner.server, grenade_id).expect("grenade survives through throw animation");
        assert_eq!(it.properties[0][0].useable, 0, "single-use property cleared immediately");
        assert_ne!(it.flags & tsl_world::item::flags::DELETING, 0, "DELETING set immediately so AI cannot re-pick");
        let ev = runner
            .server
            .events
            .events
            .iter()
            .find(|e| e.kind == events::kind::DESTROY_OBJECT && e.object == grenade_id)
            .expect("DESTROY_OBJECT scheduled");
        assert!(ev.time >= now_ms + 1000, "destroy scheduled at +1000ms (got {} vs now {})", ev.time, now_ms);
    }
}
