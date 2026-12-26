//! CSWSObject::RunActions and the action handlers: each AI update an object runs
//! the action at the head of its queue (taken off while it runs). RunActions itself is
//! tsl-actions' lift (`tsl_actions::run`, over `SimRun`): a handler answers 1 (still running:
//! the action goes back to the head and the object's actions stop for this update), 4 (to the
//! back of the queue), or 2 / 3 (done or failed: the action is deleted, the head's start time
//! cleared, and the next action runs in the same update - unless the one that ran was a jump or
//! a move to a point, or the update has used its millisecond, which here it
//! never does). Its switch picks the handler (a creature's only for a creature); this file has
//! tsl-sim's handlers (`Runner::handle_call`).
//!
//! The handlers modelled: move to a point (`walk`), the movement AI's checks, facings, random walk
//! and follow actions (0x02, 0x03, 0x04, 0x0a, 0x11, 0x12, 0x13, 0x2c, 0x2d, 0x31, 0x3d, 0x40
//! 0x46: the game's lifts in tsl-actions `move_checks` and tsl-walkmesh `random_walk`, over the
//! simulation in move_checks.rs), jumps to a point and to an object, animations, SetCommandable
//! the conversation hand-off (`Conversations`), and tsl-actions' lifts through interact.rs: the
//! waits, speech (who hears it: listen.rs), DoCommand's situation, the conversation's pause and
//! resume, the sound action, opening and closing doors and the door saber (0x43), equipping and
//! unequipping, the wait for the round's end, appear and disappear, an encounter's creature
//! destroying itself, the counterspell and actions 0x44 and 0x45 (object_ai.rs
//! "The objects' own handlers"). The attack, cast and combat actions are tsl-combat's; the rest
//! fail at once, counted in `Stats::actions_not_modelled`.

use tsl_nwscript::commands::actions::{Outcome, kind};
use tsl_nwscript::commands::{INVALID, dot_self, sub};
use tsl_walkmesh::Vec3;
use tsl_world::ObjectId;

use crate::actions::Node;
use crate::area::Thing;
use crate::script::{Observer, Runner};

/// How long a held script waits for the recording's run (`Runner::held`): two rounds.
const HELD_MS: u32 = 6000;

/// Actions 0x44 and 0x45 (tsl-actions' creature_ai.rs and object_ai.rs).
const ACTION_44: u32 = 0x44;
const ACTION_45: u32 = 0x45;

/// What the game's conversation code does with action 0x18:
/// tsl-dialogue's, when it is plugged in. The node is the action: its target (object 0), the
/// dialog resref (string 1), private (int 2), the conversation type (int 3), ignore the start
/// range (int 4) and an object to ignore (5).
pub trait Conversations {
    fn start(&mut self, runner: &mut Runner, speaker: u32, node: &Node, observer: &mut dyn Observer) -> Outcome;
}

/// How long after a door starts opening or closing its walkmesh follows: the client's
/// animation reaching its "door" event. The server waits on
/// the client's model; without one, a second.
pub const DOOR_SWING_MS: u32 = 1000;

/// tsl-actions' RunActions over a simulation object: its queue (the script state's), its
/// handlers (`Runner::handle_call`), and the game around it as far as the simulation has it.
struct SimRun<'a> {
    r: &'a mut Runner,
    id: u32,
    observer: &'a mut dyn Observer,
    ty: u8,
    /// The high-resolution timer: a microsecond a look.
    ticks: u64,
}

impl tsl_actions::run::RunWorld for SimRun<'_> {
    type Node = Node;

    fn object_type(&self) -> u8 {
        self.ty
    }

    fn is_creature(&self) -> bool {
        self.r.creature_of(self.id).is_some()
    }

    fn started(&self) -> (u32, u32) {
        self.r.server.state(self.id).map_or((0, 0), |s| s.actions.started)
    }

    fn set_started(&mut self, at: (u32, u32)) {
        self.r.queue_mut(self.id).started = at;
    }

    fn set_current_node(&mut self, _node: Option<&Node>) {}

    fn running_kind(&self) -> u16 {
        self.r.server.state(self.id).map_or(0xffff, |s| s.actions.running)
    }

    fn set_running_kind(&mut self, kind: u16) {
        self.r.queue_mut(self.id).running = kind;
    }

    fn set_last_run(&mut self, at: (u32, u32)) {
        self.r.queue_mut(self.id).last_run = at;
    }

    /// The AI master isn't modelled.
    fn set_master_last_kind(&mut self, _kind: u32) {}

    /// isn't kept (the simulation's attack handler doesn't read it).
    fn set_facing_object(&mut self, _id: u32) {}

    fn lock_orientation(&mut self) -> u32 {
        crate::object_ai::locked_on(self.r, self.id)
    }

    /// The virtual with OBJECT_INVALID: a finished action lets go of the lock.
    fn release_lock(&mut self) {
        crate::combat::lock_orientation(self.r, self.id, INVALID, 0);
    }

    fn effect_count(&self) -> i32 {
        0
    }

    /// Destroyed by its own action.
    fn gone(&self) -> bool {
        self.r.object_kind(self.id).is_none()
    }

    fn queue_empty(&self) -> bool {
        self.r.server.state(self.id).is_none_or(|s| s.actions.nodes.is_empty())
    }

    fn queue_count(&self) -> u32 {
        self.r.server.state(self.id).map_or(0, |s| s.actions.nodes.len() as u32)
    }

    fn remove_head(&mut self) -> Option<Node> {
        self.r.queue_mut(self.id).nodes.pop_front()
    }

    fn add_head(&mut self, node: Node) {
        self.r.queue_mut(self.id).nodes.push_front(node);
    }

    fn add_tail(&mut self, node: Node) {
        self.r.queue_mut(self.id).nodes.push_back(node);
    }

    fn delete_node(&mut self, _node: Node) {}

    fn node_kind(&self, node: &Node) -> u32 {
        node.kind
    }

    fn node_word(&self, node: &Node, i: usize) -> u32 {
        node.word(i)
    }

    /// CSWSCreature::ClearAction (tsl-actions' lift, `Runner::clear_action`): a node AddAction
    /// didn't flag stays; any other object's lets every node go.
    fn clear_action(&mut self, node: &mut Node, head: bool) -> u32 {
        self.r.clear_action(self.id, node, head as u32)
    }

    fn handle(&mut self, call: &'static tsl_actions::run::Call, node: &mut Node) -> u32 {
        self.r.stats.action_why = None;
        let outcome = self.r.handle_call(self.id, call, node, self.observer);
        if matches!(outcome, Outcome::Failed) {
            crate::action_log::failed(self.r, self.id, node);
        }
        outcome as u32
    }

    /// The client's player: the currently controlled party creature.
    fn client_player_creature(&mut self) -> u32 {
        self.r.server.party.controlled_creature()
    }

    fn party_member(&mut self) -> bool {
        self.r.party_member(self.id)
    }

    /// No creature has an owner here (ActionFollowOwner plans none).
    fn has_owner(&mut self) -> bool {
        false
    }

    /// Item casts aren't planned.
    fn clear_item_cast_targets(&mut self) {}

    /// tsl-combat's lift, unless a script the game would have run at once still waits for the
    /// recording's run (then the creature isn't idle in the game: the script queues its next
    /// actions).
    fn forget_targets_when_idle(&mut self) {
        if !self.r.holds_script(self.id) {
            crate::combat::idle(self.r, self.id);
        }
    }

    fn forget_walk_target(&mut self) {
        if !self.r.holds_script(self.id) {
            let m = &mut self.r.server.state_mut(self.id).motion;
            m.walking_to = INVALID;
            m.clear_avoidance();
        }
    }

    fn high_resolution_timer(&mut self) -> u64 {
        self.ticks += 1;
        self.ticks
    }

    /// The client's camera isn't the simulation's.
    fn is_client_leader(&mut self) -> bool {
        false
    }

    fn client_camera_mode(&mut self) -> u8 {
        self.r.server.cutscene.camera_mode
    }

    fn restore_camera(&mut self) {}

    fn report_overflow(&mut self, _code: u32, _value: u32, _limit: u32, _flag: u32) {}

    fn remove_effects_of_duration(&mut self, _duration: u16) {}
}

impl Runner {
    /// The doors whose animations have reached their door events take their new states
    /// (`area::commit_door`).
    pub fn commit_doors(&mut self) {
        let now = self.now();
        let due: Vec<u32> = self.swinging.iter().filter(|(_, at)| self.server.clock.compare(now, *at) >= 0).map(|(d, _)| *d).collect();
        self.swinging.retain(|(d, _)| !due.contains(d));
        if let Some(area) = self.server.area.as_mut() {
            for door in due {
                area.commit_door(ObjectId(door));
            }
        }
    }

    /// CSWSObject::RunActions for `id`: tsl-actions' RunActions over the
    /// simulation's object (`SimRun`), on an empty queue too (a creature then forgets its
    /// targets). The update's millisecond is never spent here: each look at the timer counts a
    /// microsecond, so a queue whose actions keep going to the back stops after a thousand runs.
    pub fn run_actions(&mut self, id: u32, observer: &mut dyn Observer) {
        let now = self.now();
        let Some(ty) = self.object_kind(id) else { return };
        let mut w = SimRun { r: self, id, observer, ty, ticks: 0 };
        tsl_actions::run::run_actions(&mut w, now, 0);
    }

    /// The handler RunActions' switch picked (`call`) on the simulation's object: tsl-sim's
    /// own, or (not modelled) an answer of 3.
    fn handle_call(&mut self, id: u32, call: &'static tsl_actions::run::Call, node: &mut Node, observer: &mut dyn Observer) -> Outcome {
        // The switch gave a creature's handler only to a creature.
        let creature = call.on == tsl_actions::run::On::Creature;
        match node.kind {
            kind::MOVE_TO_POINT if creature => self.ai_move_to_point(id, node, observer),
            // The movement AI's handlers: the game's lifts (move_checks.rs).
            k if creature && tsl_actions::move_checks::HANDLERS.iter().any(|h| h.0 == k) => self.move_check(id, node),
            kind::RANDOM_WALK if creature => self.random_walk(id, node),
            // AIActionDrive: tsl-walkmesh's lift (drive.rs).
            kind::DRIVE if creature => self.ai_drive(id, node, observer),
            // tsl-actions' lifts (jump.rs, animation.rs) over the simulation (interact.rs).
            kind::JUMP_TO_POINT if creature => self.interact(id, node, crate::interact::Handler::JumpToPoint, observer),
            kind::JUMP_TO_OBJECT if creature => self.interact(id, node, crate::interact::Handler::JumpToObject, observer),
            kind::PLAY_ANIMATION => self.interact_mut(id, node, crate::interact::Handler::PlayAnimation, observer),
            // AIActionSpeak: SetActivity and the chat message, whose BroadcastDialog
            // reaches the listeners (listen.rs); AIActionSpeakStrRef, whose listeners
            // aren't modelled. tsl-actions' lifts (object_ai.rs).
            kind::SPEAK => self.interact(id, node, crate::interact::Handler::Speak, observer),
            kind::SPEAK_STRREF => self.interact(id, node, crate::interact::Handler::SpeakStrRef, observer),
            // AIActionBarkString: the strref barked over the object (barks.rs).
            kind::BARK_STRING => {
                // The first parameter's dword, as its memcpy of node reads it.
                let strref = node.int(0) as u32;
                crate::barks::action_bark(self, observer, id, strref);
                Outcome::Complete
            }
            kind::WAIT => self.interact(id, node, crate::interact::Handler::Wait, observer),
            // AIActionOrientCamera: the camera message to the client (cutscene.rs).
            crate::cutscene::ORIENT_CAMERA if creature => {
                self.server.cutscene.orient_camera(node.float(1));
                Outcome::Complete
            }
            // AIActionPauseDialog and AIActionResumeDialog: the conversation's (dialogue.rs).
            kind::PAUSE_DIALOG => self.interact(id, node, crate::interact::Handler::PauseDialog, observer),
            kind::RESUME_DIALOG => self.interact(id, node, crate::interact::Handler::ResumeDialog, observer),
            // AIActionDoCommand: the situation runs for the object (a replay holds it for the
            // recording's run).
            kind::DO_COMMAND => {
                if self.hold_scripts && !self.dead_or_dying(id) {
                    return Outcome::InProgress;
                }
                self.interact_do_command(id, node, observer)
            }
            kind::PLAY_SOUND => self.interact(id, node, crate::interact::Handler::PlaySound, observer),
            kind::SET_COMMANDABLE => {
                if self.dead_or_dying(id) {
                    Outcome::Failed
                } else {
                    self.server.state_mut(id).commandable = node.int(0) != 0;
                    Outcome::Complete
                }
            }
            // The door actions.
            kind::OPEN_DOOR => self.interact(id, node, crate::interact::Handler::OpenDoor, observer),
            kind::CLOSE_DOOR => self.interact(id, node, crate::interact::Handler::CloseDoor, observer),
            tsl_actions::door_actions::DOOR_SABER => self.interact(id, node, crate::interact::Handler::DoorSaber, observer),
            // The locks and the use: tsl-actions' handlers (interact.rs).
            kind::UNLOCK_OBJECT => self.interact(id, node, crate::interact::Handler::UnlockObject, observer),
            kind::LOCK_OBJECT => self.interact(id, node, crate::interact::Handler::LockObject, observer),
            // The item actions (usage.rs).
            kind::USE_OBJECT => self.use_object(id, node, observer),
            // The heal, the drop and the item cast: tsl-actions' handlers (interact.rs).
            kind::HEAL if creature => self.interact_mut(id, node, crate::interact::Handler::Heal, observer),
            tsl_actions::mines::mine_kind::FLAG if creature => self.interact_mut(id, node, crate::interact::Handler::FlagMine, observer),
            tsl_actions::mines::mine_kind::EXAMINE if creature => self.interact_mut(id, node, crate::interact::Handler::ExamineMine, observer),
            tsl_actions::mines::mine_kind::DISARM if creature => self.interact_mut(id, node, crate::interact::Handler::DisarmMine, observer),
            tsl_actions::mines::mine_kind::RECOVER if creature => self.interact_mut(id, node, crate::interact::Handler::RecoverMine, observer),
            tsl_actions::mines::mine_kind::SET if creature => self.interact_mut(id, node, crate::interact::Handler::SetMine, observer),
            kind::DROP_ITEM if creature => self.interact_mut(id, node, crate::interact::Handler::DropItem, observer),
            kind::PICK_UP_ITEM if creature => self.interact_mut(id, node, crate::interact::Handler::PickUpItem, observer),
            kind::GIVE_ITEM => self.interact_mut(id, node, crate::interact::Handler::GiveItem, observer),
            kind::TAKE_ITEM => self.interact_mut(id, node, crate::interact::Handler::TakeItem, observer),
            kind::ITEM_CAST_SPELL if creature => self.interact_mut(id, node, crate::interact::Handler::ItemCastSpell, observer),
            // AIActionEquipItem and AIActionUnequipItem (equip_actions.rs), RunEquip and RunUnequip
            // tsl-items' (usage.rs).
            kind::EQUIP_ITEM if creature => self.interact(id, node, crate::interact::Handler::EquipItem, observer),
            kind::UNEQUIP_ITEM if creature => self.interact(id, node, crate::interact::Handler::UnequipItem, observer),
            kind::APPEAR if creature => self.interact(id, node, crate::interact::Handler::Appear, observer),
            kind::DISAPPEAR if creature => self.interact(id, node, crate::interact::Handler::Disappear, observer),
            kind::ENCOUNTER_DESTROY_SELF if creature => self.interact(id, node, crate::interact::Handler::EncounterDestroySelf, observer),
            kind::COUNTER_SPELL if creature => self.interact(id, node, crate::interact::Handler::CounterSpell, observer),
            ACTION_44 if creature => self.interact(id, node, crate::interact::Handler::Action44, observer),
            ACTION_45 if creature => self.interact(id, node, crate::interact::Handler::Action45, observer),
            kind::SWITCH_WEAPONS => self.ai_switch_weapons(id),
            kind::DIALOG_OBJECT if self.hold_scripts => Outcome::InProgress,
            kind::DIALOG_OBJECT => match self.conversations.take() {
                Some(mut c) => {
                    let outcome = c.start(self, id, node, observer);
                    self.conversations = Some(c);
                    // A conversation action that ends in failure leaves no other trace (the player sees nothing happen): say who asked and with whom.
                    if matches!(outcome, Outcome::Failed) {
                        let note = format!("the conversation action of {id:#x} (type {:?}) with {:#x} \"{}\" failed", self.object_kind(id), node.object(0), String::from_utf8_lossy(node.text(1)));
                        self.server.dialogue.notes.push(crate::dialogue::Note::Problem(note));
                        if self.server.dialogue.gui_state != 0 && crate::dialogue::running(self).is_none() {
                            let others = crate::dialogue::queued_conversation_actions(self).into_iter().any(|q| q != id);
                            if !others {
                                crate::dialogue::set_gui_state(self, 0, format!("failed DIALOG_OBJECT of {id:#x}"));
                            }
                        }
                    }
                    outcome
                }
                None => {
                    self.not_modelled_action(node.kind);
                    Outcome::Complete
                }
            },
            // The attack and combat actions: tsl-combat over the area's creatures (combat.rs).
            kind::ATTACK if creature => crate::combat::attack_action(self, id, node, observer),
            kind::COMBAT if creature => crate::combat::combat_action(self, id, node, observer),
            kind::CAST_SPELL if creature => crate::cast::cast_action(self, id, node, observer),
            // A placeable's cast: tsl-combat's item_cast.rs.
            kind::CAST_SPELL if self.object_kind(id) == Some(tsl_nwscript::commands::kind::PLACEABLE) => crate::item_cast::placeable_cast_action(self, id, node),
            kind::WAIT_FOR_END_OF_ROUND if creature => self.interact(id, node, crate::interact::Handler::WaitForEndOfRound, observer),
            kind::SURRENDER if creature => {
                crate::combat::surrender_creature(self, id, false, observer);
                Outcome::Complete
            }
            _ => {
                self.not_modelled_action(node.kind);
                Outcome::Failed
            }
        }
    }

    fn not_modelled_action(&mut self, kind: u32) {
        crate::action_log::not_modelled(self, kind);
    }

    /// with the closed walkmesh (its last argument 1).
    pub(crate) fn door_closed_use_point(&self, d: &tsl_world::Door, from: Vec3) -> Option<Vec3> {
        let area = self.server.area.as_ref()?;
        let Some(crate::area::ObjectWalkmesh::Door(meshes)) = area.walkmeshes.get(&d.object.id) else { return None };
        let mesh = meshes[0].as_ref()?;
        let placement = tsl_walkmesh::Placement { position: d.object.position(), offset: mesh.position, orientation: d.orientation_quaternion.map(f32::from_bits) };
        let [a, b] = mesh.use_positions.map(|u| placement.to_world(u));
        let walkable = |p: Vec3| area.walkmesh.position_walkable(p).unwrap_or(false);
        let (da, db) = (dot_self([sub(from[0], a[0]), sub(from[1], a[1]), sub(from[2], a[2])]), dot_self([sub(from[0], b[0]), sub(from[1], b[1]), sub(from[2], b[2])]));
        if db > da && walkable(a) {
            return Some(a);
        }
        walkable(b).then_some(b)
    }

    /// RunActions on an empty queue makes the creature forget its targets; a creature for which
    /// a script the game would have run at once still waits for the recording's run isn't idle
    /// in the game (the script queues its next actions), so it isn't here either.
    /// CSWSCreature::AIUpdate's part after SpawnInHeartbeatPerception, as the replay's
    /// movement runs it (its scripts are the recording's): the time since its last update
    /// then RunActions, then the update's time kept. The frames run the whole of it
    /// (`Runner::ai_update`, ai_update.rs).
    pub fn update_actions(&mut self, id: u32, observer: &mut dyn Observer) {
        let now = self.now();
        let last = self.server.state(id).and_then(|s| s.motion.last_update).unwrap_or(now);
        let elapsed = self.server.clock.subtract(now, last).map_or(0, |d| d.1);
        self.server.state_mut(id).motion.elapsed = elapsed;
        // The combat round's tick comes before RunActions.
        crate::combat::tick(self, id, elapsed, observer);
        // On an empty queue (RunActions' else branch) the creature forgets its targets, the
        // object it walked to and its avoidance (`SimRun::forget_*`).
        self.run_actions(id, observer);
        // AIUpdate's combat state after the actions: in
        // combat, out of it once the timer has run out, else the timer counted down by the
        // update's ms unless holds it.
        if self.creature_of(id).is_some() && crate::combat::in_combat(self, id) {
            use crate::combat::{COMBAT_STATE_BYTE, COMBAT_STATE_FLAG, COMBAT_STATE_TIMER, field};
            let timer = field(self, id, COMBAT_STATE_TIMER) as i32;
            if timer <= 0 {
                let byte = field(self, id, COMBAT_STATE_BYTE);
                crate::combat::set_combat_state(self, id, 0, byte, 0, observer);
            } else if field(self, id, COMBAT_STATE_FLAG) == 0 {
                crate::combat::set_field(self, id, COMBAT_STATE_TIMER, timer.wrapping_sub(elapsed as i32) as u32);
            }
        }
        if self.object_kind(id).is_some() {
            self.server.state_mut(id).motion.last_update = Some(now);
        }
    }

    /// The door events the action handlers post: AI event 7 (CSWSDoor::OpenDoor from the
    /// opener: open away from it, the linked door too, OnOpen) and 6 (closed, OnClosed).
    pub fn door_event(&mut self, door: u32, caller: u32, open: bool, observer: &mut dyn Observer) {
        let opener = self.thing(caller).map(|t| t.object().position());
        let Some(area) = self.server.area.as_mut() else { return };
        let done = if open { area.open_door(ObjectId(door), opener) } else { area.close_door(ObjectId(door)) };
        if done.is_none() {
            return;
        }
        let due = self.server.clock.later(DOOR_SWING_MS).unwrap_or((0, 0));
        self.swinging.retain(|(d, _)| *d != door);
        self.swinging.push((door, due));
        let linked = match self.server.area.as_ref().and_then(|a| a.get(ObjectId(door))) {
            Some(Thing::Door(d)) if matches!(d.linked_to_flags, 1 | 2) => Some(d.linked_to.to_ascii_lowercase()),
            _ => None,
        };
        if let Some(tag) = linked
            && let Some(area) = self.server.area.as_ref()
            && let Some(other) = area.list.iter().copied().find(|id| id.0 != door && matches!(area.get(*id), Some(Thing::Door(o)) if o.object.tag == tag))
        {
            self.swinging.retain(|(d, _)| *d != other.0);
            self.swinging.push((other.0, due));
        }
        let script = match self.server.area.as_ref().and_then(|a| a.get(ObjectId(door))) {
            Some(Thing::Door(d)) => d.scripts[if open { 0 } else { 1 }].clone(),
            _ => return,
        };
        self.action_script(&script, door, observer);
    }

    /// CSWSDoor::SetOpenState(state, 1) as the door's handler calls it (its close event: 0; a
    /// linked door's destroy: 3): the current state at once, the walkmesh's when its animation
    /// gets there (`commit_doors`). Whether `door` is a door.
    pub fn set_door_state(&mut self, door: u32, state: u8) -> bool {
        let Some(Thing::Door(d)) = self.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(door))) else { return false };
        d.set_open_state(state, true);
        let due = self.server.clock.later(DOOR_SWING_MS).unwrap_or((0, 0));
        self.swinging.retain(|(d, _)| *d != door);
        self.swinging.push((door, due));
        true
    }

    /// The door's close event's (its linked door) and, when that is a door
    /// SetOpenState(0, 1) on it.
    pub fn close_linked_door(&mut self, door: u32) {
        let linked = self.server.area.as_ref().and_then(|a| a.linked_door(ObjectId(door)));
        if let Some(other) = linked {
            self.set_door_state(other.0, crate::door::CLOSED);
        }
    }

    /// A script an action or its event runs (none while replaying: the recording runs it).
    pub fn action_script(&mut self, script: &[u8], object: u32, observer: &mut dyn Observer) {
        if !self.hold_scripts {
            self.run_script(script, object, observer);
        } else {
            let now = self.now();
            let name = String::from_utf8_lossy(script).to_ascii_lowercase();
            self.held.retain(|(o, n, _)| !(*o == object && *n == name));
            self.held.push((object, name, now));
        }
    }

    /// Replaying: the recording ran `script` for `object`: what was held for it is done; and
    /// what has waited longer than a round's twice is let go (the recording's run went to
    /// another moment).
    pub fn held_ran(&mut self, script: &str, object: u32) {
        let name = script.to_ascii_lowercase();
        let now = self.now();
        let clock = &self.server.clock;
        self.held.retain(|(o, n, at)| !(*o == object && *n == name) && clock.subtract(now, *at).is_some_and(|(d, ms)| d == 0 && ms < HELD_MS));
    }

    /// Whether a held script waits for the object (`held`). Only while replaying the game's
    /// fights (`A` lines): with its own dice the simulation's rounds end at their own times,
    /// and the recording's OnCombatRoundEnd / OnAttacked runs don't answer them (the 10:30
    /// recording: GetIsDead different 105 -> 59 without the wait, ResistForce not modelled
    /// 42 -> 24).
    pub fn holds_script(&self, object: u32) -> bool {
        self.fights.is_some() && self.held.iter().any(|(o, _, _)| *o == object)
    }
}
