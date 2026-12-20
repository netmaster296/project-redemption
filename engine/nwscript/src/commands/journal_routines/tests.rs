use super::*;
use crate::commands::presentation::Args;

#[test]
fn handlers_are_the_registrys_and_end_with_ret_8() {
    for h in HANDLERS {
        for &r in h.routines {
            assert_eq!(handler_of(r).map(|x| x.address), Some(h.address));
        }
    }
}

#[derive(Default)]
struct World {
    module: bool,
    message: bool,
    time: (u32, u32),
    players: Option<Vec<Player>>,
    xp: Vec<(String, i32)>,
    creatures: Vec<u32>,
    factions: Vec<(u32, Option<Vec<u32>>)>,
    asked: Vec<String>,
    calls: Vec<JournalCall>,
}

impl JournalEnv for World {
    fn has_module(&mut self) -> bool {
        self.asked.push("module".into());
        self.module
    }
    fn has_message(&mut self) -> bool {
        self.asked.push("message".into());
        self.message
    }
    fn world_time(&mut self) -> (u32, u32) {
        self.asked.push("time".into());
        self.time
    }
    fn players(&mut self) -> Option<Vec<Player>> {
        self.players.clone()
    }
    fn quest_experience(&mut self, plot: &str) -> i32 {
        self.xp.iter().find(|x| x.0 == plot).map_or(0, |x| x.1)
    }
    fn creature(&mut self, id: u32) -> bool {
        self.creatures.contains(&id)
    }
    fn faction_members(&mut self, creature: u32) -> Option<Vec<u32>> {
        self.factions.iter().find(|f| f.0 == creature).and_then(|f| f.1.clone())
    }
    fn call(&mut self, call: JournalCall) {
        self.calls.push(call);
    }
}

fn s(v: &str) -> Value {
    Value::String(v.into())
}

fn i(v: i32) -> Value {
    Value::Int(v)
}

fn o(v: u32) -> Value {
    Value::Object(v)
}

fn go(w: &mut World, routine: u16, args: &[Value]) -> Done {
    run(routine, args.len() as i32, &mut Args::new(args), w).unwrap().unwrap()
}

fn player(handle: u32, object: Option<u32>, creature: bool) -> Player {
    Player { handle, object, creature }
}

/// Two players: one with a creature, one whose game object is gone.
fn world() -> World {
    World {
        module: true,
        message: true,
        time: (12, 345_000),
        players: Some(vec![player(1, Some(0x10), true), player(2, None, false), player(3, Some(0x30), false)]),
        ..World::default()
    }
}

#[test]
fn a_world_entry_goes_to_the_module_then_to_each_player_with_a_game_object() {
    let mut w = world();
    let d = go(&mut w, routine::ADD_JOURNAL_WORLD_ENTRY, &[i(4), s("The text"), s("World Entry")]);
    assert_eq!(d, Done { code: 0, push: None });
    // The message object and the module are asked before the pops; the time after them.
    assert_eq!(w.asked, ["message", "module", "time"]);
    let entry = |player| JournalCall::SendWorldEntry { player, index: 4, text: "The text".into(), title: "World Entry".into(), day: 12, time: 345_000 };
    assert_eq!(
        w.calls,
        [JournalCall::AddWorldEntry { index: 4, text: "The text".into(), title: "World Entry".into(), day: 12, time: 345_000 }, entry(1), entry(3)]
    );
    // No module: only the messages; no message object: none sent.
    let mut w = World { module: false, ..world() };
    go(&mut w, routine::ADD_JOURNAL_WORLD_ENTRY, &[i(4), s("a"), s("b")]);
    assert_eq!(w.calls.len(), 2);
    let mut w = World { message: false, ..world() };
    go(&mut w, routine::ADD_JOURNAL_WORLD_ENTRY, &[i(4), s("a"), s("b")]);
    assert_eq!(w.calls.len(), 1);
    // A null player list: the module's entry only, 0.
    let mut w = World { players: None, ..world() };
    assert_eq!(go(&mut w, routine::ADD_JOURNAL_WORLD_ENTRY, &[i(4), s("a"), s("b")]).code, 0);
    assert_eq!(w.calls.len(), 1);
}

#[test]
fn a_failed_pop_ends_the_handler_with_minus_2001_before_any_call() {
    for (routine, args) in [
        (routine::ADD_JOURNAL_WORLD_ENTRY, vec![i(4), s("a")]),
        (routine::ADD_JOURNAL_WORLD_ENTRY, vec![s("a")]),
        (routine::ADD_JOURNAL_WORLD_ENTRY_STRREF, vec![i(1)]),
        (routine::DELETE_JOURNAL_WORLD_ENTRY, vec![]),
        (routine::DELETE_JOURNAL_WORLD_ENTRY_STRREF, vec![s("x")]),
        (routine::REMOVE_JOURNAL_QUEST_ENTRY, vec![i(1)]),
        (routine::GET_JOURNAL_QUEST_EXPERIENCE, vec![]),
        (routine::SET_JOURNAL_QUEST_ENTRY_PICTURE, vec![s("p"), o(0x10), i(1), i(1)]),
    ] {
        let mut w = world();
        assert_eq!(go(&mut w, routine, &args), Done { code: POP_FAILED, push: None }, "{routine}");
        assert!(w.calls.is_empty());
    }
}

#[test]
fn the_strref_entry_and_the_removals() {
    let mut w = world();
    go(&mut w, routine::ADD_JOURNAL_WORLD_ENTRY_STRREF, &[i(1000), i(2000)]);
    assert_eq!(
        w.calls,
        [
            JournalCall::AddWorldEntryStrref { strref: 1000, title: 2000, day: 12, time: 345_000 },
            JournalCall::SendWorldEntryStrref { player: 1, strref: 1000, title: 2000, day: 12, time: 345_000 },
            JournalCall::SendWorldEntryStrref { player: 3, strref: 1000, title: 2000, day: 12, time: 345_000 },
        ]
    );
    let mut w = world();
    go(&mut w, routine::DELETE_JOURNAL_WORLD_ENTRY, &[i(2)]);
    assert_eq!(w.calls, [JournalCall::RemoveWorldEntry { index: 2 }, JournalCall::SendWorldEntryRemoved { player: 1, index: 2 }, JournalCall::SendWorldEntryRemoved { player: 3, index: 2 }]);
    let mut w = world();
    go(&mut w, routine::DELETE_JOURNAL_WORLD_ENTRY_STRREF, &[i(77)]);
    assert_eq!(w.calls[0], JournalCall::RemoveWorldEntryStrref { strref: 77 });
    assert_eq!(w.calls[2], JournalCall::SendWorldEntryStrrefRemoved { player: 3, strref: 77 });
    let mut w = world();
    assert_eq!(go(&mut w, routine::DELETE_JOURNAL_WORLD_ALL_ENTRIES, &[]).code, 0);
    assert_eq!(w.calls, [JournalCall::ClearWorldJournal, JournalCall::SendWorldJournalCleared { player: 1 }, JournalCall::SendWorldJournalCleared { player: 3 }]);
}

#[test]
fn a_quest_is_removed_from_each_players_creature_and_no_player_list_answers_1() {
    let mut w = world();
    assert_eq!(go(&mut w, routine::REMOVE_JOURNAL_QUEST_ENTRY, &[s("tel_plot")]).code, 0);
    // Player 3's game object is no creature.
    assert_eq!(w.calls, [JournalCall::RemoveQuest { creature: 0x10, plot: "tel_plot".into() }]);
    let mut w = World { players: None, ..world() };
    assert_eq!(go(&mut w, routine::REMOVE_JOURNAL_QUEST_ENTRY, &[s("tel_plot")]), Done { code: NO_PLAYER_LIST, push: None });
}

#[test]
fn the_quest_experience_is_pushed() {
    let mut w = World { xp: vec![("Kreia".into(), 250)], ..world() };
    assert_eq!(go(&mut w, routine::GET_JOURNAL_QUEST_EXPERIENCE, &[s("Kreia")]).push, Some(Value::Int(250)));
    assert_eq!(go(&mut w, routine::GET_JOURNAL_QUEST_EXPERIENCE, &[s("kreia")]).push, Some(Value::Int(0)));
}

#[test]
fn the_picture_goes_to_the_creature_and_its_faction_or_to_every_player() {
    let set = |creature| JournalCall::SetLocalInt { creature, name: "NW_JOURNAL_PICTUREtel_plot".into(), value: 7 };
    // The creature first, then its faction's members in list order, itself and the gone ones skipped.
    let mut w = World { creatures: vec![0x10, 0x11, 0x13], factions: vec![(0x10, Some(vec![0x11, 0x10, 0x12, 0x13]))], ..world() };
    go(&mut w, routine::SET_JOURNAL_QUEST_ENTRY_PICTURE, &[s("tel_plot"), o(0x10), i(7), i(1), i(0)]);
    assert_eq!(w.calls, [set(0x10), set(0x11), set(0x13)]);
    // Not the party: the creature alone; no creature: nothing.
    let mut w = World { creatures: vec![0x10, 0x11], factions: vec![(0x10, Some(vec![0x11]))], ..world() };
    go(&mut w, routine::SET_JOURNAL_QUEST_ENTRY_PICTURE, &[s("tel_plot"), o(0x10), i(7), i(0), i(0)]);
    assert_eq!(w.calls, [set(0x10)]);
    let mut w = world();
    go(&mut w, routine::SET_JOURNAL_QUEST_ENTRY_PICTURE, &[s("tel_plot"), o(0x99), i(7), i(1), i(0)]);
    assert!(w.calls.is_empty());
    // A faction with a null list, or none.
    let mut w = World { creatures: vec![0x10], factions: vec![(0x10, Some(vec![]))], ..world() };
    go(&mut w, routine::SET_JOURNAL_QUEST_ENTRY_PICTURE, &[s("tel_plot"), o(0x10), i(7), i(1), i(0)]);
    assert_eq!(w.calls, [set(0x10)]);
    // All players: each player's creature; the object is not asked.
    let mut w = world();
    go(&mut w, routine::SET_JOURNAL_QUEST_ENTRY_PICTURE, &[s("tel_plot"), o(0x99), i(7), i(1), i(1)]);
    assert_eq!(w.calls, [set(0x10)]);
    let mut w = World { players: None, ..world() };
    assert_eq!(go(&mut w, routine::SET_JOURNAL_QUEST_ENTRY_PICTURE, &[s("tel_plot"), o(0x10), i(7), i(1), i(1)]).code, NO_PLAYER_LIST);
}

#[test]
fn an_empty_plot_is_left_to_the_game() {
    let args = [s(""), o(0x10), i(7), i(1), i(0)];
    let mut w = World { creatures: vec![0x10], ..world() };
    assert_eq!(run(routine::SET_JOURNAL_QUEST_ENTRY_PICTURE, 5, &mut Args::new(&args), &mut w), Some(Err(Declined::EmptyPlot)));
    assert!(w.calls.is_empty());
    assert_eq!(run(999, 0, &mut Args::new(&[]), &mut w), None);
}
