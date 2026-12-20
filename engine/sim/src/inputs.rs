//! The server side of the player-to-server messages: tsl-net's handlers (`toserver`, the
//! CSWSMessage::HandlePlayerToServer* lift) over the simulation, as legacy-hook's inputs.rs runs
//! them over the game. A client's frame (an attack, a door, a conversation, a reply, a use, an
//! item picked up or dropped, the party list, ...) goes through the same code the game's
//! server runs; its questions are answered from tsl-sim's objects and its actions land in their
//! queues.
//!
//! What the simulation models: the action queue (AddAction, AddActionToFront, the door, use,
//! lock and unlock, pick-up and drop adders, ActionManager's and ClearAllActions' clears, the
//! attack's combat action and its round attack), a conversation reply (tsl-dialogue's
//! ReplyDialog) and the party's questions. The replies the server sends back (feedback,
//! examine, cancels, the party list, chat, a map pin, the character list, ...) are listed in
//! `sent`; the calls the simulation doesn't model (the login and module handlers' server
//! calls, the script variable table the map pins live in, the NWN faction parties, the level up)
//! are listed in `unmodelled` and answered as done (1). The character list and download
//! writers themselves (tsl-net `charlist`) run over a folder of .bic files supplied by the
//! caller (`CharFiles`, `DownloadHost`); the simulation has none.

use tsl_net::toserver::{self, Ask, Call, Decline, Handled, INVALID, NONE, Param as NetParam, Res, Server};
use tsl_nwscript::commands::actions::{GROUP_NEW, kind};
use tsl_nwscript::commands::{kind as object_kind, tags};

use crate::actions::Param;
use crate::area::Thing;
use crate::script::{Quiet, Runner};

/// The simulation as the handlers see it, for one player.
pub struct SimInputs<'a> {
    pub runner: &'a mut Runner,
    /// The network player id the messages come from.
    pub player: u32,
    /// The creature it controls.
    pub creature: u32,
    /// What the server sends back (messages and feedback), in order.
    pub sent: Vec<Call>,
    /// The calls the simulation doesn't model, in order (each answered 1).
    pub unmodelled: Vec<Call>,
}

/// What a client's frame did.
#[derive(Debug)]
pub struct Outcome {
    pub handled: Result<Handled, Decline>,
    pub sent: Vec<Call>,
    pub unmodelled: Vec<Call>,
}

impl Runner {
    /// A frame from `player` (who controls `creature`) handled as the server does
    /// (`HandlePlayerToServerMessage`).
    pub fn handle_client_frame(&mut self, player: u32, creature: u32, frame: &[u8]) -> Outcome {
        let mut s = SimInputs { runner: self, player, creature, sent: Vec::new(), unmodelled: Vec::new() };
        let handled = toserver::handle(&mut s, player, frame);
        Outcome { handled, sent: s.sent, unmodelled: s.unmodelled }
    }
}

fn client_party_ids(party: &crate::server::Party) -> &[u32] {
    if party.client_slots.is_empty() { &party.creatures } else { &party.client_slots }
}

fn param(p: &NetParam) -> Param {
    match p {
        NetParam::Int(v) => Param::Int(*v as i32),
        NetParam::Float(bits) => Param::Float(f32::from_bits(*bits)),
        NetParam::Object(o) => Param::Object(*o),
        NetParam::Str(s) => Param::String(s.clone()),
    }
}

impl SimInputs<'_> {
    fn is(&self, id: u32, f: impl Fn(&Thing) -> bool) -> bool {
        self.runner.thing(id).is_some_and(f)
    }

    fn exists(&self, id: u32) -> bool {
        id != INVALID && self.runner.object_kind(id).is_some()
    }

    fn locked(&self, id: u32) -> Res<u32> {
        self.runner.lock_of(id).map(|l| l.locked as u32).ok_or(Decline::Left("a lock on what isn't a door or placeable"))
    }

    /// : tsl-rules' can_cast_as_class over the simulation's
    /// creatures.
    fn cast_question(&mut self, q: Ask) -> Res<u32> {
        let Ask::CanCast { creature, spell, a, .. } = q else { return Err(Decline::Left("not a cast")) };
        let can = crate::combat::with_view(self.runner, &mut Quiet, |view| {
            use tsl_rules::Creatures;
            let stats = view.creature_stats(tsl_world::ObjectId(creature))?;
            tsl_rules::stats::can_cast_as_class(view, stats, spell as i32, a).ok()
        });
        can.flatten().map(u32::from).ok_or(Decline::Left("a cast the rules can't answer"))
    }

    fn add(&mut self, object: u32, kind: u32, params: Vec<Param>, front: bool) -> u32 {
        if !self.runner.commandable(object) {
            return 0;
        }
        let queue = self.runner.queue_mut(object);
        if front {
            queue.add_to_front(kind, GROUP_NEW, params);
        } else {
            queue.add(kind, GROUP_NEW, params);
        }
        1
    }
}

impl Server for SimInputs<'_> {
    fn ask(&mut self, q: Ask) -> Res<u32> {
        use Ask as A;
        if let A::CanCast { .. } = q {
            return self.cast_question(q);
        }
        let r = &*self.runner;
        let b = |v: bool| Ok(v as u32);
        match q {
            A::PlayerExists(p) => b(p == self.player),
            A::PlayerObject(p) => Ok(if p == self.player { self.creature } else { NONE }),
            A::PlayerOpenContainer(_) => Ok(INVALID),
            A::PlayerMayShowSheet(_, o) => b(o == self.creature || r.party_member(o)),
            A::PlayerSheetCreature(_) => Ok(self.creature),
            A::Exists(o) => b(self.exists(o)),
            A::Kind(o) => r.object_kind(o).map(u32::from).ok_or(Decline::Refused("the type of no object")),
            A::IsCreature(o) | A::CreatureById(o) | A::HasStats(o) => b(r.creature_of(o).is_some()),
            A::IsDoor(o) => b(self.is(o, |t| matches!(t, Thing::Door(_)))),
            A::IsPlaceable(o) | A::PlaceableById(o) => b(self.is(o, |t| matches!(t, Thing::Placeable(_)))),
            A::IsItem(o) | A::ItemById(o) => b(r.object_kind(o) == Some(object_kind::ITEM)),
            A::IsObject(o) => b(r.thing(o).is_some()),
            A::Commandable(o) => b(r.commandable(o)),
            A::Area(o) => Ok(if r.thing(o).is_some() { r.server.area_id() } else { NONE }),
            A::Position(o, i) if i < 3 => r.thing(o).map(|t| t.object().position()[i as usize].to_bits()).ok_or(Decline::Refused("the position of no object")),
            A::FirstAction(o) => Ok(r.server.state(o).and_then(|s| s.actions.nodes.front()).map_or(NONE, |n| n.kind)),
            A::DoorLocked(o) | A::PlaceableLocked(o) => self.locked(o),
            A::InCombat(o) => b(crate::combat::in_combat(r, o)),
            A::Creature10f0(_) | A::Activity(_) | A::AiState(_) => Ok(0),
            A::AiStateObject(_) | A::AttemptedTarget(_) | A::RoundTarget(_) => Ok(INVALID),
            A::PartyMember(o) => b(r.party_member(o)),
            // The AI level is the event lists' (tsl-events): not asked for.
            A::Creature78(_) => Ok(1),
            A::HitPoints(o) => r.creature_of(o).map(|c| c.data.object.current_hp as i16 as i32 as u32).ok_or(Decline::Refused("the hit points of no creature")),
            A::FactionCount(o) => Ok(if r.creature_of(o).is_some() { 1 } else { NONE }),
            A::ModuleTagObject(tag) => tags::object_by_tag(&r.server.module.tags, &tags::tag_arg(tag), 0).ok_or(Decline::Left("the tag table")),
            A::ModuleExists => Ok(1),
            A::ServerMode => Ok(2),
            A::PauseState(_) | A::SoloMode | A::PartyTable250 => Ok(0),
            A::PlayersMayPause => Ok(1),
            A::ClientPartyCount => Ok(client_party_ids(&r.server.party).len() as u32),
            A::ClientPartyMember(i) => Ok(client_party_ids(&r.server.party).get(i as usize).copied().unwrap_or(NONE)),
            A::EquipScreenMember => Ok(u32::MAX),
            // The cheat console (tsl-net cheat.rs): the simulation is never in debug mode, no
            // player is an administrator and there is no client party, so the gate stays shut
            // (every cheat behind it is skipped; 15/2 and 15/4 are the ones the client sends).
            A::Cheat(toserver::cheat::CheatAsk::DebugMode | toserver::cheat::CheatAsk::PlayerAdmin(_) | toserver::cheat::CheatAsk::ClientPartyExists) => Ok(0),
            _ => Err(Decline::Left("a question tsl-sim doesn't answer")),
        }
    }

    fn act(&mut self, c: Call) -> Res<u32> {
        use Call as C;
        let r = match &c {
            // CSWSCreature::ActionManager: ComputeAIState, then 1 and 2 clear the queue
            // (ClearAllActions(1)) when the AI state byte is below 10 (what
            // the queue holds is an attack, a move or nothing, not a use, a cast or a dialogue), and 4
            // and 8 always. So a click on a door, a console or a lock while the player is in a fight
            // (an attack's approach that found no path, a queued round) ends the fight's queue first.
            C::ActionManager { creature, n } => {
                self.runner.compute_ai_state(*creature);
                let state = crate::combat::field(self.runner, *creature, crate::heartbeat::AI_STATE) as u8;
                let clears = matches!(n, 4 | 8) || (matches!(n, 1 | 2) && tsl_ai::state::below_ten(state));
                if clears {
                    self.runner.clear_all_actions(*creature, true);
                } else if matches!(n, 1 | 2) {
                    crate::action_log::note_keyed(self.runner, (*creature, 0x563c90, "ActionManager"), format!("ActionManager({n}) on {} keeps its queue: the AI state is {state:#x}, not below 10; the new action is queued behind it", crate::action_log::who(self.runner, *creature)));
                }
                0
            }
            C::ClearAllActions { object, flag } => {
                self.runner.clear_all_actions(*object, *flag != 0);
                0
            }
            C::AddAction { object, kind, group, params } => {
                self.runner.queue_mut(*object).add(*kind, *group as u16, params.iter().map(param).collect());
                1
            }
            C::AddActionToFront { object, kind, group, params } => {
                self.runner.queue_mut(*object).add_to_front(*kind, *group as u16, params.iter().map(param).collect());
                1
            }
            C::AddOpenDoorAction { object, door, flag } => self.add(*object, kind::OPEN_DOOR, vec![Param::Object(*door), Param::Int(*flag as i32)], false),
            C::AddCloseDoorAction { object, door, flag } => self.add(*object, kind::CLOSE_DOOR, vec![Param::Object(*door), Param::Int(*flag as i32)], false),
            C::AddUseObjectAction { object, target } => self.add(*object, kind::USE_OBJECT, vec![Param::Object(*target)], false),
            C::AddLockObjectAction { object, target } => {
                if self.runner.creature_of(*object).is_some() && !self.runner.can_use_security(*object) {
                    0
                } else {
                    self.add(*object, kind::LOCK_OBJECT, vec![Param::Object(*target)], false)
                }
            }
            C::AddUnlockObjectAction { object, target, item, flag } => {
                if self.runner.creature_of(*object).is_some() && !self.runner.can_use_security(*object) {
                    self.sent.push(C::Feedback { creature: *object, kind: 0, ids: None });
                    0
                } else {
                    self.add(*object, kind::UNLOCK_OBJECT, vec![Param::Object(*target), Param::Object(*item), Param::Int(*flag as i32)], false)
                }
            }
            // CSWSCreature::UseItem(item, property, sub, target, &location, area, flag) for the use-item
            // message (6/9): tsl-combat's lift over the combat view (an item's cast, a skill property, a trap kit's
            // mine: item_cast.rs); the answer is the handler's (0: the client is told the item can't be used).
            C::UseItem { creature, item, property, sub, target, location, area: _, flag } => {
                match crate::item_cast::use_item_answer(self.runner, *creature, *item, *property as u8, *sub as u8, *target, location.map(f32::from_bits), *flag) {
                    Ok(answer) => answer,
                    Err(why) => {
                        let who = crate::action_log::who(self.runner, *creature);
                        crate::action_log::note(self.runner, format!("{who} UseItem {item:#x} (6/9, property {property}) left: {why}; nothing queued"));
                        self.unmodelled.push(c.clone());
                        return Ok(1);
                    }
                }
            }
            C::Creature547b40 { creature, target } => self.add(*creature, tsl_actions::door_actions::DOOR_SABER, vec![Param::Object(*target)], false),
            // (6/0x26, H key / BTN_SWAPWEAPONS): swap primary & secondary weapon sets.
            C::Creature547bb0 { creature, flag } => {
                if !self.runner.commandable(*creature) || self.runner.creature_of(*creature).is_none() {
                    0
                } else {
                    let in_combat = crate::combat::in_combat(self.runner, *creature);
                    if *flag != 0 || !in_combat {
                        self.runner.clear_all_actions(*creature, true);
                        self.add(*creature, kind::SWITCH_WEAPONS, Vec::new(), false)
                    } else {
                        self.add(*creature, kind::SWITCH_WEAPONS, Vec::new(), true)
                    }
                }
            }
            // CSWSCreature::UseSkill: Demolitions (1: disarm/recover/flag/examine mine)
            // Stealth (2: toggle stealth mode via ), Security (6: unlock object).
            C::UseSkill { creature, skill, sub, target, location, item, flag, .. } => {
                let loc = location.map(f32::from_bits);
                let (ans, feedback) = self.runner.use_skill(*creature, *skill as u8, *sub as u8, *target, loc, *item, *flag);
                if let Some(kind) = feedback {
                    self.sent.push(C::Feedback { creature: *creature, kind, ids: None });
                }
                ans
            }
            // (6/0xa): stealth mode toggle (1) or clear (0).
            C::SetCombatModeByte { creature, mode } => {
                let id = *creature;
                if *mode == 1 {
                    if let Some(kind) = self.runner.toggle_stealth(id) {
                        self.sent.push(C::Feedback { creature: id, kind, ids: None });
                    }
                } else if *mode == 0 {
                    self.runner.set_stealth_mode(id, false, 0);
                }
                1
            }
            C::AddPickUpItemActions { creature, item, from, byte } => {
                self.add(*creature, kind::PICK_UP_ITEM, vec![Param::Object(*item), Param::Object(*from), Param::Int(*byte as i32)], false)
            }
            // AddDriveAction (drive.rs): x and y, the heading word, the path id, the keys, the steps.
            C::AddDriveAction { creature, group, v, a, b, c, d } => {
                let [x, y, z] = v.map(f32::from_bits);
                let action = tsl_walkmesh::drive::DriveAction { group: *group as u16, point: [x, y, z], angle: *a as u16, client_path: *b, keys: *c, steps: *d };
                let mut quiet = Quiet;
                self.runner.add_drive_action(*creature, action, &mut quiet)
            }
            // AbortDriveControl: the head drive's steps left.
            C::WriteFirstAction4c { creature, value } => {
                self.runner.abort_drive(*creature, *value);
                0
            }
            C::AddDropItemActions { creature, item, location, flag } => {
                let [x, y, z] = location.map(f32::from_bits);
                self.add(*creature, kind::DROP_ITEM, vec![Param::Object(*item), Param::Float(x), Param::Float(y), Param::Float(z), Param::Int(*flag as i32)], false)
            }
            // AddAttackActions with the message's arguments (combat.rs: the queued path for the
            // player's attack, the attack path for a party member joining it).
            C::AddAttackActions { creature, target, args } => {
                if self.runner.creature_of(*creature).is_none() {
                    0
                } else {
                    crate::combat::add_attack_actions(self.runner, *creature, *target, args)
                }
            }
            // AddCastSpellActions: client 6/0x12 Force power / spell cast (R2-27).
            C::AddCastSpellActions { creature, args } => crate::cast::add_cast_spell_actions(self.runner, *creature, args),
            C::ReplyDialog { object, player, link, abort, entry, last } => {
                let mut quiet = Quiet;
                let mut h = crate::dialogue::SimHost { runner: self.runner, observer: &mut quiet, obj: *object, dialog: 0 };
                tsl_dialogue::flow::reply_dialog(&mut h, *player, *link, *abort, *entry, *last)
            }
            C::Feedback { .. }
            | C::Examine { .. }
            | C::ServerChat { .. }
            | C::ExportReply { .. }
            | C::InventoryCancel { .. }
            | C::LearnScroll { .. }
            | C::ServerStatus { .. }
            | C::QuickChat { .. }
            | C::PartyList { .. }
            | C::PlayerListAdd { .. }
            | C::PlayerListAll { .. }
            | C::SendPauseState { .. }
            | C::SheetNotPermitted { .. }
            | C::CharacterDownload { .. }
            | C::ChatMessage { .. }
            | C::MapPinSend { .. }
            | C::LoginReply { .. }
            | C::SendCharList { .. }
            | C::SendCharDownload { .. }
            | C::PlayModuleCharacterEntry { .. } => {
                self.sent.push(c);
                return Ok(1);
            }
            _ => {
                self.unmodelled.push(c);
                return Ok(1);
            }
        };
        Ok(r)
    }

    fn last_item_out(&mut self) -> Res<u32> {
        Err(Decline::Left("item repositories (tsl-items)"))
    }
}

impl Runner {
    /// Keeps both `state.perception.stealth_mode` and the combat-round fields (`STEALTH_MODE`
    /// `STEALTH_EXTRA`, and `ACTIVITIES` bit 0) synchronized.
    pub fn set_stealth_mode(&mut self, id: u32, on: bool, extra: u32) {
        if self.creature_of(id).is_none() {
            return;
        }
        let mode = u8::from(on);
        let st = self.server.state_mut(id);
        let was = st.perception.stealth_mode;
        st.perception.stealth_mode = mode;
        if on && was == 0 {
            st.perception.rolled_at = (0, 0);
        }
        crate::combat::set_field(self, id, tsl_combat::CreatureField(tsl_world::creature_new::STEALTH_MODE, 1), u32::from(mode));
        if !on || extra != 0 {
            crate::combat::set_field(self, id, tsl_combat::CreatureField(tsl_world::creature_new::STEALTH_EXTRA, 4), extra);
        }
        let activity = crate::combat::field(self, id, tsl_combat::cast::field::ACTIVITY_1120);
        let next = if on { activity | 1 } else { activity & !1 };
        if next != activity {
            crate::combat::set_field(self, id, tsl_combat::cast::field::ACTIVITY_1120, next);
        }
    }

    /// `CSWSCreature::SetActivity(flags, on, extra)`: updates bits and
    /// synchronizes stealth state when bit 0 (stealth) changes.
    pub fn set_activity(&mut self, id: u32, flags: u32, on: bool, extra: u32) {
        if self.creature_of(id).is_none() {
            return;
        }
        let activity = crate::combat::field(self, id, tsl_combat::cast::field::ACTIVITY_1120);
        let next = if on { activity | flags } else { activity & !flags };
        crate::combat::set_field(self, id, tsl_combat::cast::field::ACTIVITY_1120, next);
        if flags & 1 != 0 {
            self.set_stealth_mode(id, on, extra);
        }
    }

    /// : toggles stealth mode on a living creature (returns feedback `0x3c` if refused in combat).
    pub fn toggle_stealth(&mut self, id: u32) -> Option<u32> {
        let dead = self.get_dead(id) || (self.party_member(id) && self.current_hp(id).unwrap_or(0) < 1);
        if dead || self.creature_of(id).is_none() {
            return None;
        }
        let on = self.server.state(id).is_some_and(|s| s.perception.stealth_mode == 1);
        if on {
            self.set_stealth_mode(id, false, 0);
            None
        } else if !crate::combat::in_combat(self, id) {
            self.set_stealth_mode(id, true, 0);
            None
        } else {
            Some(0x3c)
        }
    }

    /// via `tsl_rules::creature::can_use_skill` (e.g. skill 1 = Demolitions
    /// skill 6 = Security) for creature `id`.
    pub fn can_use_skill(&self, id: u32, skill: u8) -> bool {
        self.creature_of(id).is_some_and(|c| {
            crate::interact::can_use_skill_with(
                &c.data,
                self.server.rules.rule_tables.as_ref(),
                crate::creature_stats::rules_server(self),
                id,
                skill,
            )
        })
    }

    /// `CSWSCreature::UseSkill`, shared by client 6/7 messages, NWScript
    /// `ActionUseSkill`, and AI `ActionUseTalentOnObject` (Skill). Returns `(answer, feedback)`.
    #[allow(clippy::too_many_arguments)]
    pub fn use_skill(&mut self, id: u32, skill: u8, sub: u8, target: u32, location: [f32; 3], item: u32, flag: u32) -> (u32, Option<u32>) {
        if self.creature_of(id).is_none() {
            return (0, None);
        }
        let can = self.can_use_skill(id, skill);
        if !can {
            return (0, Some(0));
        }
        match skill {
            1 => {
                use tsl_actions::adders::{add_mine_actions, mine_kind};
                let mk = match sub {
                    0x64 => mine_kind::EXAMINE,
                    0x65 => mine_kind::FLAG,
                    0x66 => mine_kind::RECOVER,
                    _ => mine_kind::DISARM,
                };
                let ans = self.with_adders(id, |w| add_mine_actions(w, id, target, mk, INVALID, location)).unwrap_or(0);
                (ans, None)
            }
            2 => (1, self.toggle_stealth(id)),
            3 => {
                self.set_stealth_mode(id, false, 0);
                (1, None)
            }
            6 => {
                if self.commandable(id) {
                    self.clear_all_actions(id, true);
                    let params = vec![Param::Object(target), Param::Object(item), Param::Int(flag as i32)];
                    self.queue_mut(id).add(kind::UNLOCK_OBJECT, GROUP_NEW, params);
                    (1, None)
                } else {
                    (0, None)
                }
            }
            _ => (1, None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(hex: &str) -> Vec<u8> {
        (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn param_values_keep_their_bits() {
        assert_eq!(param(&NetParam::Int(u32::MAX)), Param::Int(-1));
        assert_eq!(param(&NetParam::float(1.5)), Param::Float(1.5));
        assert_eq!(param(&NetParam::Str(b"x".to_vec())), Param::String(b"x".to_vec()));
        assert_eq!(frame("7006"), [0x70, 6]);
    }

    #[test]
    fn client_party_ids_prefers_active_client_slots_over_server_creatures() {
        let mut party = crate::server::Party::default();
        party.creatures = vec![0x100, 0x200, 0x300];
        assert_eq!(client_party_ids(&party), &[0x100, 0x200, 0x300]);
        // After switching party leader to companion 0x200, client_slots[0] is the active leader.
        party.client_slots = vec![0x200, 0x100, 0x300];
        assert_eq!(client_party_ids(&party), &[0x200, 0x100, 0x300]);
    }
}
