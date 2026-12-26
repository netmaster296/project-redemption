use super::*;
use crate::commands::presentation::Args;

#[derive(Default)]
struct Start {
    caller: Option<u32>,
    commands: bool,
    state: i32,
    slots: [Option<Slot>; 3],
    log: Vec<String>,
}

impl StartEnv for Start {
    fn caller(&mut self) -> Option<u32> {
        self.caller
    }
    fn ignore_name(&mut self, name: String) {
        self.log.push(format!("ignore {name}"));
    }
    fn bark_position(&mut self, x: i32, y: i32) {
        self.log.push(format!("bark {x} {y}"));
    }
    fn use_leader(&mut self, on: bool) {
        self.log.push(format!("leader {on}"));
    }
    fn clear_leader_actions(&mut self) {
        self.log.push("clear leader".into());
    }
    fn party_slot(&mut self, slot: usize) -> Slot {
        self.slots[slot].unwrap_or(Slot::Empty)
    }
    fn dialog_state(&mut self) -> i32 {
        self.state
    }
    fn takes_commands(&mut self, _: u32) -> bool {
        self.commands
    }
    fn revive(&mut self, slot: usize, caller: u32) {
        self.log.push(format!("revive {slot} by {caller}"));
    }
    fn raise_ai_level(&mut self, caller: u32) {
        self.log.push(format!("ai {caller}"));
    }
    fn set_dialog_state(&mut self, state: i32) {
        self.log.push(format!("state {state}"));
    }
    fn clear_actions(&mut self, caller: u32) {
        self.log.push(format!("clear {caller}"));
    }
    fn add_dialog_action(&mut self, caller: u32, target: u32, resref: String, private: i32) {
        self.log.push(format!("action {caller} {target} {resref} {private}"));
    }
}

fn full(extra: &[Value]) -> Vec<Value> {
    let mut a = vec![Value::Object(0x14d), Value::String("x".into()), Value::Int(1), Value::Int(0), Value::Int(0)];
    a.extend((0..6).map(|i| Value::String(format!("n{i}"))));
    a.extend([Value::Int(1), Value::Int(30), Value::Int(40)]);
    a.extend_from_slice(extra);
    a
}

fn alive() -> Start {
    Start { caller: Some(9), commands: true, slots: [Some(Slot::Member(Some(10))), None, None], ..Start::default() }
}

#[test]
fn start_with_every_argument() {
    let mut e = alive();
    let a = full(&[Value::Int(1)]);
    let r = action_start_conversation(a.len() as i32, &mut Args::new(&a), &mut e);
    assert_eq!(r, Started::Queued);
    assert_eq!(e.log[..6], (0..6).map(|i| format!("ignore n{i}")).collect::<Vec<_>>());
    assert_eq!(e.log[6..], ["bark 30 40", "leader true", "clear leader", "ai 9", "state 1", "action 9 333 x 1"]);
}

#[test]
fn the_ignore_start_range_flag_is_not_what_the_node_gets() {
    // The node carries 1 and 1 whatever the script asked: add_dialog_action has no such argument.
    let mut e = alive();
    let a = full(&[Value::Int(0)]);
    assert_eq!(action_start_conversation(a.len() as i32, &mut Args::new(&a), &mut e), Started::Queued);
    assert!(e.log.contains(&"clear 9".to_string()));
}

#[test]
fn missing_arguments_take_the_defaults() {
    let mut e = alive();
    assert_eq!(action_start_conversation(1, &mut Args::new(&[Value::Object(7)]), &mut e), Started::Queued);
    assert_eq!(e.log, ["bark -1 -1", "leader false", "clear leader", "ai 9", "state 1", "clear 9", "action 9 7  0"]);
}

#[test]
fn pop_failures_end_the_call_with_expected_codes() {
    let mut e = alive();
    assert_eq!(action_start_conversation(1, &mut Args::new(&[]), &mut e), Started::Failed(PUSH_FAILED));
    assert_eq!(action_start_conversation(2, &mut Args::new(&[Value::Object(1), Value::Int(1)]), &mut e), Started::Failed(PUSH_FAILED));
    // Past the use-leader flag the code is -2001.
    let a = full(&[]);
    assert_eq!(action_start_conversation(15, &mut Args::new(&a), &mut e), Started::Failed(POP_FAILED));
    assert_eq!(action_start_conversation(15, &mut Args::new(&full(&[Value::String("no".into())])), &mut e), Started::Failed(POP_FAILED));
    // The names popped before the failure were handed to the GUI; nothing after.
    assert!(e.log.iter().all(|l| l.starts_with("ignore")));
}

#[test]
fn the_conditions_that_skip_the_action() {
    // Whoever the party is, the leader's actions are cleared first.
    let down = Some(Slot::Member(Some(0)));
    let mut e = Start { slots: [down, down, None], ..alive() };
    assert_eq!(action_start_conversation(1, &mut Args::new(&[Value::Object(7)]), &mut e), Started::PartyDown);
    assert!(e.log.contains(&"clear leader".to_string()));
    // An empty first slot counts as someone alive; so does a later one with hit points.
    let mut e = Start { slots: [None, None, None], ..alive() };
    assert_eq!(action_start_conversation(1, &mut Args::new(&[Value::Object(7)]), &mut e), Started::Queued);
    let mut e = Start { slots: [Some(Slot::Member(None)), down, Some(Slot::Member(Some(3)))], ..alive() };
    assert_eq!(action_start_conversation(1, &mut Args::new(&[Value::Object(7)]), &mut e), Started::Queued);
    assert!(e.log.contains(&"revive 1 by 9".to_string()) && !e.log.iter().any(|l| l.starts_with("revive 0")));
    let mut e = Start { state: 1, ..alive() };
    assert_eq!(action_start_conversation(1, &mut Args::new(&[Value::Object(7)]), &mut e), Started::DialogState);
    let mut e = Start { caller: None, ..alive() };
    assert_eq!(action_start_conversation(1, &mut Args::new(&[Value::Object(7)]), &mut e), Started::NoCaller);
    let mut e = Start { commands: false, ..alive() };
    assert_eq!(action_start_conversation(1, &mut Args::new(&[Value::Object(7)]), &mut e), Started::NotCommandable);
    assert!(!e.log.iter().any(|l| l.starts_with("action")));
}

#[derive(Default)]
struct Begin {
    state: i32,
    action: bool,
    me: Option<u32>,
    speaker: u32,
    player: Option<u32>,
    creatures: Vec<u32>,
    party: Vec<u32>,
    starts: bool,
    log: Vec<String>,
}

impl BeginEnv for Begin {
    fn dialog_state(&mut self) -> i32 {
        self.state
    }
    fn take_action_conversation(&mut self) -> bool {
        std::mem::take(&mut self.action)
    }
    fn caller(&mut self) -> Option<u32> {
        self.me
    }
    fn last_speaker(&mut self, _: u32) -> u32 {
        self.speaker
    }
    fn object_exists(&mut self, id: u32) -> bool {
        id != 0x7f00_0000
    }
    fn player_creature(&mut self) -> Option<u32> {
        self.player
    }
    fn is_creature(&mut self, id: u32) -> bool {
        self.creatures.contains(&id)
    }
    fn stop(&mut self, id: u32, is_player: bool) -> [f32; 3] {
        self.log.push(format!("stop {id} {is_player}"));
        [id as f32, 0.0, 0.0]
    }
    fn default_resref(&mut self, _: u32) -> String {
        "own".into()
    }
    fn dialog_arg(&mut self, _: u32) -> u32 {
        4
    }
    fn party_member(&mut self, id: u32) -> bool {
        self.party.contains(&id)
    }
    fn start(&mut self, owner: u32, speaker: u32, resref: &str, arg: u32) -> bool {
        self.log.push(format!("start {owner} {speaker} {resref} {arg}"));
        self.starts
    }
    fn restore(&mut self, id: u32, o: [f32; 3]) {
        self.log.push(format!("restore {id} {}", o[0]));
    }
    fn set_dialog_state(&mut self, state: i32) {
        self.log.push(format!("state {state}"));
    }
}

fn begin_env() -> Begin {
    Begin { me: Some(2), speaker: 3, player: Some(1), creatures: vec![1, 2, 3], starts: true, action: true, ..Begin::default() }
}

fn begin_call(e: &mut Begin, resref: &str, target: u32) -> (i32, Option<Value>) {
    let a = [Value::String(resref.into()), Value::Object(target)];
    begin_conversation(2, &mut Args::new(&a), e)
}

#[test]
fn who_owns_the_conversation() {
    // The target is the player: the caller owns it.
    let mut e = begin_env();
    assert_eq!(begin_call(&mut e, "r", 1), (0, Some(Value::Int(1))));
    assert_eq!(e.log, ["stop 1 true", "stop 2 false", "start 2 1 r 4"]);
    // The caller is the player: the target owns it.
    let mut e = Begin { me: Some(1), ..begin_env() };
    begin_call(&mut e, "r", 2);
    assert_eq!(e.log.last().unwrap(), "start 2 1 r 4");
    // Neither: the caller owns it, unless it is in the party.
    let mut e = begin_env();
    begin_call(&mut e, "r", 3);
    assert_eq!(e.log.last().unwrap(), "start 2 3 r 4");
    let mut e = Begin { party: vec![2], ..begin_env() };
    begin_call(&mut e, "r", 3);
    assert_eq!(e.log.last().unwrap(), "start 3 2 r 4");
    // A caller that is no creature owns it whatever.
    let mut e = Begin { creatures: vec![1, 3], party: vec![2], ..begin_env() };
    begin_call(&mut e, "r", 3);
    assert_eq!(e.log.last().unwrap(), "start 2 3 r 4");
}

#[test]
fn defaults_and_the_gate() {
    // No target: the last speaker; no resref: the caller's own.
    let mut e = begin_env();
    begin_call(&mut e, "", 0x7f00_0000);
    assert_eq!(e.log.last().unwrap(), "start 2 3 own 4");
    // Showing a dialog without an action conversation: refused, and the state reset.
    let mut e = Begin { state: 1, action: false, ..begin_env() };
    assert_eq!(begin_call(&mut e, "r", 3), (0, Some(Value::Int(0))));
    assert_eq!(e.log, ["state 0"]);
    // With the flag set it goes on; the flag is taken either way.
    let mut e = Begin { state: 1, ..begin_env() };
    assert_eq!(begin_call(&mut e, "r", 3).1, Some(Value::Int(1)));
    assert!(!e.action);
    // No caller.
    let mut e = Begin { me: None, ..begin_env() };
    assert_eq!(begin_call(&mut e, "r", 3).1, Some(Value::Int(0)));
}

#[test]
fn a_start_that_fails_puts_the_orientations_back() {
    let mut e = Begin { starts: false, ..begin_env() };
    assert_eq!(begin_call(&mut e, "r", 3).1, Some(Value::Int(0)));
    // The target's first, then the caller's, then the dialog state.
    assert_eq!(e.log, ["stop 3 false", "stop 2 false", "start 2 3 r 4", "restore 3 3", "restore 2 2", "state 0"]);
}

#[test]
fn begin_pops_the_resref_then_the_target() {
    let mut e = begin_env();
    assert_eq!(begin_conversation(2, &mut Args::new(&[Value::Object(1), Value::String("r".into())]), &mut e).0, POP_FAILED);
    // 1-arg call: pops resref and defaults target to OBJECT_INVALID (using last_speaker).
    let mut e = begin_env();
    assert_eq!(begin_conversation(1, &mut Args::new(&[Value::String("r".into())]), &mut e), (0, Some(Value::Int(1))));
    assert_eq!(e.log.last().unwrap(), "start 2 3 r 4");
    // No arguments at all: the last speaker and the caller's resref.
    let mut e = begin_env();
    begin_conversation(0, &mut Args::new(&[]), &mut e);
    assert_eq!(e.log.last().unwrap(), "start 2 3 own 4");
}
