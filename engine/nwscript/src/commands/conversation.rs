use super::INVALID;
use super::presentation::{POP_FAILED, PUSH_FAILED, Stack};
use crate::vm::Value;

/// The AI level ActionStartConversation raises its caller to.
pub const CONVERSATION_AI_LEVEL: i32 = 3;
/// The resurrection effect the downed party members get (CGameEffect type 4, the word at
/// ), its integer 0 (2) and its flags (subtype bits 3-4: 8; instant).
pub const REVIVE_EFFECT: u16 = 4;
pub const REVIVE_VALUE: i32 = 2;
pub const REVIVE_FLAGS: u16 = 8;
/// The action ActionStartConversation adds (AIActionDialogObject).
pub const ACTION_DIALOG_OBJECT: u16 = 0x18;
/// The mark BeginConversation leaves in a player's last update record.
pub const UPDATE_MARK: u32 = 10_000;

/// A client party slot: nothing in it, or a character whose server creature has this many hit
/// points (None: no server creature).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Empty,
    Member(Option<i16>),
}

/// What a call did, for tests and the replay's report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Started {
    /// Action 0x18 added to the caller's queue.
    Queued,
    /// The whole client party is down (no character above 0 hit points).
    PartyDown,
    /// The GUI's dialog state is set (a conversation is starting or showing).
    DialogState,
    /// The caller isn't an object.
    NoCaller,
    /// The caller doesn't take commands.
    NotCommandable,
    /// A pop failed (the code).
    Failed(i32),
}

/// What ActionStartConversation asks of the world.
pub trait StartEnv {
    /// The script's OBJECT_SELF (+4 is 1 and the object exists).
    fn caller(&mut self) -> Option<u32>;
    /// : one of the six names of objects to ignore, given to the in-game GUI.
    fn ignore_name(&mut self, name: String);
    /// The bark panel's position.
    fn bark_position(&mut self, x: i32, y: i32);
    /// The GUI's.
    fn use_leader(&mut self, on: bool);
    /// The client party's first character: its client actions cleared and its server object's
    /// ClearAllActions(1), if it has one.
    fn clear_leader_actions(&mut self);
    fn party_slot(&mut self, slot: usize) -> Slot;
    /// The in-game GUI's dialog state.
    fn dialog_state(&mut self) -> i32;
    /// The caller takes commands.
    fn takes_commands(&mut self, caller: u32) -> bool;
    /// The resurrection effect on a party slot's creature, the caller its creator.
    fn revive(&mut self, slot: usize, caller: u32);
    /// The caller's AI level below 3: kept in, set to 3.
    fn raise_ai_level(&mut self, caller: u32);
    /// CGuiInGame::SetGlobalDialogState.
    fn set_dialog_state(&mut self, state: i32);
    fn clear_actions(&mut self, caller: u32);
    /// Action 0x18 in a new group.
    fn add_dialog_action(&mut self, caller: u32, target: u32, resref: String, private: i32);
}

/// ActionStartConversation.
pub fn action_start_conversation(argc: i32, stack: &mut dyn Stack, env: &mut dyn StartEnv) -> Started {
    let fail = |code| Started::Failed(code);
    let Some(target) = stack.object() else { return fail(PUSH_FAILED) };
    let mut resref = String::new();
    let (mut private, mut dont_clear, mut use_leader) = (0, 0, 0);
    if argc > 1 {
        match stack.string() {
            Some(s) => resref = s,
            None => return fail(PUSH_FAILED),
        }
    }
    if argc > 2 {
        match stack.int() {
            Some(v) => private = v,
            None => return fail(PUSH_FAILED),
        }
    }
    // The conversation type and the start range flag: popped, not used.
    for at in [3, 4] {
        if argc > at && stack.int().is_none() {
            return fail(PUSH_FAILED);
        }
    }
    if argc > 5 {
        for _ in 0..6 {
            match stack.string() {
                Some(name) => env.ignore_name(name),
                None => return fail(PUSH_FAILED),
            }
        }
    }
    if argc > 11 {
        match stack.int() {
            Some(v) => use_leader = v,
            None => return fail(PUSH_FAILED),
        }
    }
    let (mut x, mut y) = (-1, -1);
    if argc > 13 {
        match (stack.int(), stack.int()) {
            (Some(a), Some(b)) => (x, y) = (a, b),
            _ => return fail(POP_FAILED),
        }
    }
    if argc > 14 {
        match stack.int() {
            Some(v) => dont_clear = v,
            None => return fail(POP_FAILED),
        }
    }
    env.bark_position(x, y);
    env.use_leader(use_leader != 0);
    env.clear_leader_actions();
    // Someone of the client party above 0 hit points; an empty first slot counts as such.
    let mut down = true;
    for slot in 0..3 {
        match env.party_slot(slot) {
            Slot::Empty if slot == 0 => {
                down = false;
                break;
            }
            Slot::Member(Some(hp)) if hp > 0 => {
                down = false;
                break;
            }
            _ => {}
        }
    }
    if env.dialog_state() != 0 {
        return Started::DialogState;
    }
    if down {
        return Started::PartyDown;
    }
    let Some(caller) = env.caller() else { return Started::NoCaller };
    if !env.takes_commands(caller) {
        return Started::NotCommandable;
    }
    for slot in 0..3 {
        if let Slot::Member(Some(hp)) = env.party_slot(slot)
            && hp < 1
        {
            env.revive(slot, caller);
        }
    }
    env.raise_ai_level(caller);
    env.set_dialog_state(1);
    if dont_clear == 0 {
        env.clear_actions(caller);
    }
    env.add_dialog_action(caller, target, resref, private);
    Started::Queued
}

/// What BeginConversation asks of the world.
pub trait BeginEnv {
    /// The in-game GUI's dialog state.
    fn dialog_state(&mut self) -> i32;
    /// (the action-conversation flag), then SetActionConversation(0).
    fn take_action_conversation(&mut self) -> bool;
    /// The script's OBJECT_SELF (+4 is 1 and the object resolves).
    fn caller(&mut self) -> Option<u32>;
    /// The caller's (the one that spoke to it last).
    fn last_speaker(&mut self, caller: u32) -> u32;
    /// The object resolves (GetGameObject).
    fn object_exists(&mut self, id: u32) -> bool;
    /// The player's creature; None without a client object.
    fn player_creature(&mut self) -> Option<u32>;
    /// AsSWSCreature is not null.
    fn is_creature(&mut self, id: u32) -> bool;
    /// For a creature with a player: ClearAllActions(1) unless it is the player's creature, its
    /// orientation noted and the player's last update record marked [`UPDATE_MARK`].
    fn stop(&mut self, id: u32, is_player: bool) -> [f32; 3];
    /// The caller's (its conversation).
    fn default_resref(&mut self, caller: u32) -> String;
    /// The caller's.
    fn dialog_arg(&mut self, caller: u32) -> u32;
    /// The creature's.
    fn party_member(&mut self, id: u32) -> bool;
    /// StartConversation on `owner` with `speaker`: whether it started.
    fn start(&mut self, owner: u32, speaker: u32, resref: &str, arg: u32) -> bool;
    /// A creature's orientation lock off (SetLockOrientationToObject(INVALID, 0)) and the noted
    /// orientation put back.
    fn restore(&mut self, id: u32, orientation: [f32; 3]);
    fn set_dialog_state(&mut self, state: i32);
}

/// BeginConversation: 1 if a conversation started. The answer is
/// pushed in the [`Done`](super::presentation::Done) the host builds from it.
pub fn begin_conversation(argc: i32, stack: &mut dyn Stack, env: &mut dyn BeginEnv) -> (i32, Option<Value>) {
    let mut resref = String::new();
    let mut target = INVALID;
    if argc > 0 {
        match stack.string() {
            Some(s) => resref = s,
            None => return (POP_FAILED, None),
        }
    }
    if argc > 1 {
        match stack.object() {
            Some(o) => target = o,
            None => return (POP_FAILED, None),
        }
    }
    let gui = env.dialog_state();
    let action = env.take_action_conversation();
    let mut started = false;
    if (action || gui == 0)
        && let Some(me) = env.caller()
    {
        if target == INVALID {
            target = env.last_speaker(me);
        }
        if env.object_exists(target) {
            started = begin(env, me, target, resref);
        }
    }
    if !started {
        env.set_dialog_state(0);
    }
    (0, Some(Value::Int(started as i32)))
}

fn begin(env: &mut dyn BeginEnv, me: u32, target: u32, mut resref: String) -> bool {
    let player = env.player_creature();
    let mut target_facing = [0.0; 3];
    let mut my_facing = [0.0; 3];
    let target_creature = env.is_creature(target);
    if player.is_some() {
        if target_creature {
            target_facing = env.stop(target, Some(target) == player);
        }
        if env.is_creature(me) {
            my_facing = env.stop(me, Some(me) == player);
        }
    }
    if resref.is_empty() {
        resref = env.default_resref(me);
    }
    let arg = env.dialog_arg(me);
    // the engine reads the player's client object without a test here; a game always has one.
    let player = player.unwrap_or(INVALID);
    let (owner, speaker) = if target == player {
        (me, target)
    } else if me == player {
        (target, me)
    } else if !env.is_creature(me) || !env.party_member(me) {
        (me, target)
    } else {
        (target, me)
    };
    if env.start(owner, speaker, &resref, arg) {
        return true;
    }
    if target_creature {
        env.restore(target, target_facing);
    }
    if env.is_creature(me) {
        env.restore(me, my_facing);
    }
    false
}

#[cfg(test)]
mod tests;
