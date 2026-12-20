//! How a conversation's action gets on a queue in the simulation: ActionStartConversation's
//! handler and the client's talk request (case 7 of
//! CSWSMessage::HandlePlayerToServerInputMessage). Both add action 0x18, which the
//! action queue hands to AIActionDialogObject (tsl-actions' lift, run by `SimConversations`):
//! the walk into range when the node asks for one, then the dialogue event to the target
//!
//! - pops the target, then, as far as the call has them, the resref (""), private (0), the
//! conversation type (1: popped and never used), ignore the start range (0) - **overwritten
//! with 1 right after**, the six names of objects to ignore
//! use the leader (0), the bark's x and y (-1)
//! and don't clear the caller's actions (0)
//! - the client party's first character: its client actions cleared and its server object's
//! `ClearAllActions(1)`, always, before any check
//! - nothing more unless some character of the client party's three slots has a server creature
//! above 0 hit points (an empty first slot counts as such), the GUI's dialog state is
//! 0, and the caller is an object
//! - a caller that doesn't take commands adds nothing; else each party creature at or
//! below 0 hit points gets a resurrection effect (type 4, flags 8, instant, integer 0 = 2, the
//! caller its creator), the caller's AI level below 3 is saved in and raised to 3, the
//! GUI's dialog state set to 1, the caller's actions cleared (`ClearAllActions(1)`) unless it
//! asked not to, and action 0x18 added in a new group: the target, the resref, private, 1 (the
//! use-range test), 1 (ignore the start range) and OBJECT_INVALID (no party member to swap).
//!
//! So a script's conversation never walks (AIActionDialogObject skips the walk when int 4 is
//! set); the client's talk request's does (int 3 = 1, int 4 = 0: GetIsInUseRange at 1.0, then a
//! run to halfway).

use tsl_nwscript::commands::actions::{GROUP_NEW, kind};
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::actions::Param;
use tsl_dialogue::model::INVALID_OBJECT;
use crate::script::{Observer, Runner};

pub use tsl_nwscript::commands::conversation::{CONVERSATION_AI_LEVEL, REVIVE_EFFECT, REVIVE_FLAGS, REVIVE_VALUE, Slot, Started};

/// The node adds (AddAction(0x18, 0xffff, 3 target, 4 resref, 1 private, 1 1, 1
/// 1, 3 OBJECT_INVALID)).
pub fn script_node(target: u32, resref: &str, private: i32) -> Vec<Param> {
    vec![Param::Object(target), Param::String(resref.as_bytes().to_vec()), Param::Int(private), Param::Int(1), Param::Int(1), Param::Object(INVALID_OBJECT)]
}

/// The node the client's talk request adds (AddAction(0x18, 0xffff, the target, ""
/// 0, 1, 0, OBJECT_INVALID)): the use-range test, the start range not ignored.
pub fn talk_node(target: u32) -> Vec<Param> {
    vec![Param::Object(target), Param::String(Vec::new()), Param::Int(0), Param::Int(1), Param::Int(0), Param::Object(INVALID_OBJECT)]
}

/// CSWSObject low byte: the object's AI level, 0xff when it is in no list (-1).
fn level_byte(runner: &Runner, id: u32) -> u8 {
    runner.server.ai.levels.get(&id).map_or(0xff, |&l| l as u8)
}

/// : ActionStartConversation run by `me` with `a` (parameter order): tsl-nwscript's
/// `conversation::action_start_conversation` over the simulation.
pub fn action_start_conversation(runner: &mut Runner, observer: &mut dyn Observer, me: u32, a: &[Value]) -> Started {
    let state = runner.server.dialogue.gui_state;
    // The refusal's line names who holds the state before the call (a queued call sets it itself).
    let held = if state != 0 { Some(crate::dialogue::hold_text(runner)) } else { None };
    let target = match a.first() {
        Some(Value::Object(t)) => *t,
        _ => INVALID_OBJECT,
    };
    let resref = match a.get(1) {
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    };
    let mut env = StartSim { runner, observer, me, target, resref };
    let started = tsl_nwscript::commands::conversation::action_start_conversation(a.len() as i32, &mut tsl_nwscript::commands::presentation::Args::new(a), &mut env);
    // A call that queues nothing says why, for a viewer's log (the user's report 15b: the console's
    // OnUsed was refused for a dialog state a trigger's never-run bark had left at 1, and nothing said so).
    let why = match started {
        Started::Queued => None,
        Started::DialogState => Some(format!("the GUI's dialog state is {state} (a conversation is starting or up); {}", held.unwrap_or_default())),
        Started::PartyDown => Some("the client party has no character above 0 hit points".to_string()),
        Started::NoCaller => Some("the caller is not an object".to_string()),
        Started::NotCommandable => Some("the caller does not take commands".to_string()),
        Started::Failed(code) => Some(format!("a parameter could not be read (code {code})")),
    };
    if let Some(why) = why {
        let target = match a.first() {
            Some(Value::Object(t)) => describe(runner, *t),
            _ => "?".to_string(),
        };
        log(runner, format!("ActionStartConversation from {} to {target} queues nothing: {why}", describe(runner, me)));
    }
    started
}

/// An object as a log line names it: its id and tag.
pub(crate) fn describe(runner: &Runner, id: u32) -> String {
    let tag = crate::dialogue::tag_of(runner, id).map(|t| String::from_utf8_lossy(&t).into_owned()).unwrap_or_default();
    format!("{id:#x} ({tag})")
}

/// A line for a viewer's log (the presentation log redemption prints as `scripts:...` each frame
/// module_change.rs's, kept as short).
pub(crate) fn log(runner: &mut Runner, line: String) {
    let log = &mut runner.server.presentation.log;
    if log.len() >= crate::module_change::KEEP {
        log.remove(0);
    }
    log.push(format!("conversation: {line}"));
}

/// What ActionStartConversation asks about: the in-game GUI's parts are the client's and not kept
/// (the six names, the bark's place, the leader flag); the dialog state is `dialogue.gui_state`.
struct StartSim<'a> {
    runner: &'a mut Runner,
    observer: &'a mut dyn Observer,
    me: u32,
    /// The call's target and resref (the dialog state's log line names them).
    target: u32,
    resref: String,
}

impl tsl_nwscript::commands::conversation::StartEnv for StartSim<'_> {
    fn caller(&mut self) -> Option<u32> {
        self.runner.object_kind(self.me).map(|_| self.me)
    }
    fn ignore_name(&mut self, _name: String) {}
    fn bark_position(&mut self, _x: i32, _y: i32) {}
    fn use_leader(&mut self, _on: bool) {}
    fn clear_leader_actions(&mut self) {
        // The client party's first character: its server object's actions cleared, always.
        if let Some(&leader) = self.runner.server.party.client_slots.first()
            && self.runner.object_kind(leader).is_some()
        {
            // A walk to a use or a door stops here: said once, when there was something to clear.
            let queued = self.runner.server.state(leader).map_or(0, |s| s.actions.nodes.len());
            if queued > 0 {
                let line = format!(
                    "ActionStartConversation from {} clears the leader {}'s {queued} queued actions",
                    describe(self.runner, self.me),
                    describe(self.runner, leader)
                );
                log(self.runner, line);
            }
            self.runner.clear_all_actions(leader, true);
        }
    }
    fn party_slot(&mut self, slot: usize) -> Slot {
        match self.runner.server.party.client_slots.get(slot) {
            None => Slot::Empty,
            Some(&id) => Slot::Member(self.runner.creature_of(id).and(self.runner.current_hp(id))),
        }
    }
    fn dialog_state(&mut self) -> i32 {
        self.runner.server.dialogue.gui_state as i32
    }
    fn takes_commands(&mut self, caller: u32) -> bool {
        self.runner.commandable(caller)
    }
    fn revive(&mut self, slot: usize, caller: u32) {
        if let Some(&id) = self.runner.server.party.client_slots.get(slot) {
            revive(self.runner, self.observer, caller, id);
        }
    }
    fn raise_ai_level(&mut self, caller: u32) {
        // The AI level read as a byte: below 3, kept in and raised to
        // 3 (an object in no list, 0xff, stays out).
        let level = level_byte(self.runner, caller);
        if level < CONVERSATION_AI_LEVEL as u8 {
            self.runner.server.dialogue.object_mut(caller).ai_byte = level;
            tsl_events::ai::set_ai_level(&mut self.runner.server.ai, caller, CONVERSATION_AI_LEVEL);
        }
    }
    fn set_dialog_state(&mut self, state: i32) {
        // SetGlobalDialogState(1): the state is held from the queueing, before the action starts.
        let who = format!(
            "ActionStartConversation of {} to {} \"{}\"",
            describe(self.runner, self.me),
            describe(self.runner, self.target),
            self.resref
        );
        crate::dialogue::set_gui_state(self.runner, state as u32, who);
    }
    fn clear_actions(&mut self, caller: u32) {
        self.runner.clear_all_actions(caller, true);
    }
    fn add_dialog_action(&mut self, caller: u32, target: u32, resref: String, private: i32) {
        let node = script_node(target, &resref, private);
        self.runner.queue_mut(caller).add(kind::DIALOG_OBJECT, GROUP_NEW, node);
        self.runner.server.dialogue.stats.actions_queued += 1;
    }
}

/// The resurrection a downed party member gets (CGameEffect(1) of type 4: flags 8, instant,
/// integer 0 = 2, the caller its creator when it is an object; ApplyEffect(effect, 0, 1)).
fn revive(runner: &mut Runner, observer: &mut dyn Observer, me: u32, id: u32) {
    if runner.creature_of(id).is_none() {
        return;
    }
    let creator = if runner.object_kind(me).is_some() { me } else { INVALID_OBJECT };
    let applied = crate::combat::with_view(runner, observer, |v| -> tsl_rules::Answer<()> {
        let mut effect = tsl_combat::NewEffect::new(REVIVE_EFFECT, creator).int(0, REVIVE_VALUE);
        effect.flags = REVIVE_FLAGS;
        let effect = v.build_effect(effect)?;
        let handle = v.add_loose(effect);
        tsl_rules::effect_list::apply_effect(v, ObjectId(id), handle, 0, 1).map(|_| ())
    });
    if !matches!(applied, Some(Ok(()))) {
        runner.not_modelled("ActionStartConversation: the resurrection of a downed party member");
    }
}

/// The client's talk request (HandlePlayerToServerInputMessage's case 7) from the player's
/// creature `pc` at `target`: ActionManager(8) on the creature (not modelled), its AI level 1
/// when it was 0, and action 0x18 in a new group with `talk_node`.
pub fn talk_request(runner: &mut Runner, pc: u32, target: u32) {
    // `cmp dword [creature + 0x78], 0`: level 0 only (not -1, in no list).
    if runner.server.ai.levels.get(&pc) == Some(&0) {
        tsl_events::ai::set_ai_level(&mut runner.server.ai, pc, 1);
    }
    runner.queue_mut(pc).add(kind::DIALOG_OBJECT, GROUP_NEW, talk_node(target));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The script's node never walks: int 3 (the use-range test) and int 4 (ignore the start
    /// range) are both 1 whatever bIgnoreStartRange was.
    #[test]
    fn the_scripts_node_ignores_the_start_range_whatever_the_script_asked() {
        assert_eq!(
            script_node(0x14d, "x", 1),
            vec![Param::Object(0x14d), Param::String(b"x".to_vec()), Param::Int(1), Param::Int(1), Param::Int(1), Param::Object(0x7f00_0000)]
        );
        // The talk request's: the use-range test, the start range kept.
        assert_eq!(talk_node(5)[3..5], [Param::Int(1), Param::Int(0)]);
    }
}
