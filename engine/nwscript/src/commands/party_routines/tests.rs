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
    creatures: Vec<(u32, u32, u32)>,
    factions: Vec<u32>,
    clients: Vec<u32>,
    npcs: Vec<(i32, u32)>,
    puppets: Vec<(u32, i32)>,
    owners: Vec<(i32, u32)>,
    slots: Vec<u32>,
    server_of_client: Vec<(u32, u32)>,
    dead: Vec<u32>,
    hit_points: Vec<(u32, i16)>,
    table: bool,
    tags: Vec<(&'static str, u32)>,
    available: Vec<i32>,
    puppets_available: Vec<i32>,
    spells: Vec<(u32, i32)>,
    answer: u32,
    asked: Vec<String>,
    calls: Vec<PartyCall>,
}

impl PartyEnv for World {
    fn creature(&mut self, id: u32) -> bool {
        self.asked.push(format!("creature {id:#x}"));
        self.creatures.iter().any(|c| c.0 == id)
    }
    fn creature_dword(&mut self, c: u32, offset: usize) -> u32 {
        let found = self.creatures.iter().find(|x| x.0 == c).copied().unwrap_or_default();
        match offset {
            CREATURE_CONTROLLED => found.1,
            CREATURE_PARTY_MEMBER => found.2,
            _ => panic!("{offset:#x}"),
        }
    }
    fn has_faction(&mut self, c: u32) -> bool {
        self.factions.contains(&c)
    }
    fn client_creature(&mut self, id: u32) -> bool {
        self.asked.push(format!("client {id:#x}"));
        self.clients.contains(&id)
    }
    fn npc_object(&mut self, npc: i32) -> u32 {
        self.npcs.iter().find(|n| n.0 == npc).map_or(INVALID, |n| n.1)
    }
    fn puppet_number(&mut self, id: u32) -> i32 {
        self.puppets.iter().find(|p| p.0 == id).map_or(-1, |p| p.1)
    }
    fn puppet_owner(&mut self, puppet: i32) -> Option<u32> {
        self.owners.iter().find(|o| o.0 == puppet).map(|o| o.1)
    }
    fn client_id(&mut self, id: u32) -> u32 {
        id | 0x8000_0000
    }
    fn client_slots(&mut self) -> Vec<u32> {
        self.slots.clone()
    }
    fn server_creature_of_client(&mut self, client: u32) -> Option<u32> {
        self.server_of_client.iter().find(|s| s.0 == client).map(|s| s.1)
    }
    fn dead(&mut self, c: u32) -> bool {
        self.asked.push(format!("dead {c:#x}"));
        self.dead.contains(&c)
    }
    fn current_hit_points(&mut self, c: u32) -> i16 {
        self.asked.push(format!("hp {c:#x}"));
        self.hit_points.iter().find(|h| h.0 == c).map_or(10, |h| h.1)
    }
    fn table_and_module(&mut self) -> bool {
        self.table
    }
    fn object_by_tag(&mut self, tag: &str) -> u32 {
        self.asked.push(format!("tag {tag}"));
        self.tags.iter().find(|t| t.0 == tag).map_or(INVALID, |t| t.1)
    }
    fn npc_available(&mut self, npc: i32) -> bool {
        self.available.contains(&npc)
    }
    fn puppet_available(&mut self, p: i32) -> bool {
        self.puppets_available.contains(&p)
    }
    fn has_spell(&mut self, c: u32, spell: i32) -> bool {
        self.spells.contains(&(c, spell))
    }
    fn call(&mut self, call: PartyCall) -> u32 {
        self.calls.push(call);
        self.answer
    }
}

fn i(v: i32) -> Value {
    Value::Int(v)
}

fn o(v: u32) -> Value {
    Value::Object(v)
}

fn go(w: &mut World, routine: u16, args: &[Value]) -> Done {
    run(routine, args.len() as i32, &mut Args::new(args), w).unwrap()
}

#[test]
fn a_failed_pop_is_minus_2001_and_calls_nothing() {
    for (routine, args) in [
        (routine::ADD_TO_PARTY, vec![o(1)]),
        (routine::REMOVE_FROM_PARTY, vec![i(1)]),
        (routine::ADD_PARTY_MEMBER, vec![i(1)]),
        (routine::REMOVE_PARTY_MEMBER, vec![o(1)]),
        (routine::REMOVE_NPC_FROM_PARTY_TO_BASE, vec![]),
        (routine::SPAWN_AVAILABLE_NPC, vec![i(1), i(2)]),
        (routine::SPAWN_AVAILABLE_PUP, vec![i(1)]),
        (routine::ADD_PARTY_PUPPET, vec![i(0)]),
        (routine::GET_PUP_OWNER, vec![]),
        (routine::SWITCH_PLAYER_CHARACTER, vec![]),
        (routine::SET_PARTY_LEADER, vec![o(1)]),
        (routine::SHOW_PARTY_SELECTION_GUI, vec![i(1)]),
        (routine::SET_FORMATION, vec![o(1), o(2), i(1)]),
        (routine::SET_CURRENT_FORM, vec![o(1)]),
    ] {
        let mut w = World { answer: 1, ..World::default() };
        assert_eq!(go(&mut w, routine, &args), Done { code: POP_FAILED, push: None }, "{routine}");
        assert!(w.calls.is_empty(), "{routine}");
    }
}

#[test]
fn add_to_party_needs_two_controlled_creatures_and_the_leaders_faction() {
    let world = || World { creatures: vec![(0x10, 1, 1), (0x20, 1, 0), (0x30, 0, 0)], factions: vec![0x20], ..World::default() };
    let mut w = world();
    // AddToParty(member 0x10, leader 0x20): the leader's creature is looked up first.
    assert_eq!(go(&mut w, routine::ADD_TO_PARTY, &[o(0x10), o(0x20)]), Done { code: 0, push: None });
    assert_eq!(w.asked, ["creature 0x20", "creature 0x10"]);
    assert_eq!(w.calls, [PartyCall::JoinFaction { leader: 0x20, member: 0x10 }]);
    for (member, leader) in [(0x30, 0x20), (0x10, 0x30), (0x99, 0x20), (0x20, 0x10)] {
        let mut w = world();
        go(&mut w, routine::ADD_TO_PARTY, &[o(member), o(leader)]);
        assert!(w.calls.is_empty(), "{member:#x} {leader:#x}");
    }
    let mut w = world();
    go(&mut w, routine::REMOVE_FROM_PARTY, &[o(0x20)]);
    assert_eq!(w.calls, [PartyCall::LeaveFaction { creature: 0x20 }]);
    for id in [0x10, 0x30, 0x99] {
        let mut w = world();
        go(&mut w, routine::REMOVE_FROM_PARTY, &[o(id)]);
        assert!(w.calls.is_empty(), "{id:#x}");
    }
}

#[test]
fn a_member_joins_the_table_then_both_creatures_are_told_client_first() {
    let mut w = World { creatures: vec![(0x10, 0, 0)], clients: vec![0x10], answer: 1, ..World::default() };
    assert_eq!(go(&mut w, routine::ADD_PARTY_MEMBER, &[i(4), o(0x10)]).push, Some(Value::Int(1)));
    assert_eq!(w.calls, [PartyCall::AddNpc { npc: 4, creature: 0x10 }, PartyCall::ClientInParty { creature: 0x10, on: true }, PartyCall::InParty { creature: 0x10, on: true }]);
    // Both looked up before either is told.
    assert_eq!(w.asked, ["client 0x10", "creature 0x10"]);
    // Refused: nothing more, 0 pushed.
    let mut w = World { creatures: vec![(0x10, 0, 0)], clients: vec![0x10], answer: 0, ..World::default() };
    assert_eq!(go(&mut w, routine::ADD_PARTY_MEMBER, &[i(4), o(0x10)]).push, Some(Value::Int(0)));
    assert_eq!(w.calls, [PartyCall::AddNpc { npc: 4, creature: 0x10 }]);
}

#[test]
fn a_member_leaves_by_the_creature_it_had_before_the_removal() {
    let mut w = World { creatures: vec![(0x10, 0, 1)], npcs: vec![(2, 0x10)], answer: 1, ..World::default() };
    assert_eq!(go(&mut w, routine::REMOVE_PARTY_MEMBER, &[i(2)]).push, Some(Value::Int(1)));
    // No client creature: only the server's.
    assert_eq!(w.calls, [PartyCall::RemoveNpc { npc: 2 }, PartyCall::InParty { creature: 0x10, on: false }]);
    // To base: the creature's removal follows whatever the removal answered, and its answer is pushed.
    let mut w = World { creatures: vec![(0x10, 0, 1)], clients: vec![0x10], npcs: vec![(2, 0x10)], answer: 0, ..World::default() };
    assert_eq!(go(&mut w, routine::REMOVE_NPC_FROM_PARTY_TO_BASE, &[i(2)]).push, Some(Value::Int(0)));
    assert_eq!(w.calls, [PartyCall::RemoveNpc { npc: 2 }, PartyCall::RemoveNpcCreature { npc: 2 }]);
}

#[test]
fn spawns_push_the_creature_the_table_made() {
    let args = [i(3), Value::Engine(2, 77)];
    let mut w = World { answer: 0x123, ..World::default() };
    assert_eq!(go(&mut w, routine::SPAWN_AVAILABLE_NPC, &args).push, Some(Value::Object(0x123)));
    assert_eq!(w.calls, [PartyCall::SpawnNpc { npc: 3, location: 77 }]);
    let mut w = World { answer: 0x124, ..World::default() };
    assert_eq!(go(&mut w, routine::SPAWN_AVAILABLE_PUP, &args).push, Some(Value::Object(0x124)));
    assert_eq!(w.calls, [PartyCall::SpawnPuppet { puppet: 3, location: 77 }]);
}

#[test]
fn a_puppet_joins_with_both_flags_and_its_owner_is_found_through_its_number() {
    let mut w = World { creatures: vec![(0x40, 0, 0)], clients: vec![0x40], answer: 1, ..World::default() };
    assert_eq!(go(&mut w, routine::ADD_PARTY_PUPPET, &[i(0), o(0x40)]).push, Some(Value::Int(1)));
    assert_eq!(w.calls, [PartyCall::AddPuppet { puppet: 0, creature: 0x40 }, PartyCall::ClientPuppet { creature: 0x40 }, PartyCall::Puppet { creature: 0x40 }]);
    let mut w = World { puppets: vec![(0x40, 0)], owners: vec![(0, 0x11)], ..World::default() };
    assert_eq!(go(&mut w, routine::GET_PUP_OWNER, &[o(0x40)]).push, Some(Value::Object(0x11)));
    assert_eq!(go(&mut w, routine::GET_PUP_OWNER, &[o(0x41)]).push, Some(Value::Object(INVALID)));
    let mut w = World { answer: 1, ..World::default() };
    assert_eq!(go(&mut w, routine::SWITCH_PLAYER_CHARACTER, &[i(-1)]).push, Some(Value::Int(1)));
    assert_eq!(w.calls, [PartyCall::Switch { npc: -1 }]);
}

#[test]
fn the_player_leads_again_and_the_downed_members_he_controls_are_raised() {
    let mut w = World {
        // Three slots: a member the player controls who is dead, one at 0 hit points, one alive and
        // one the player doesn't control at -5.
        slots: vec![0x8000_0010, 0x8000_0020, 0x8000_0030, 0x8000_0040],
        server_of_client: vec![(0x8000_0010, 0x10), (0x8000_0020, 0x20), (0x8000_0030, 0x30), (0x8000_0040, 0x40)],
        creatures: vec![(0x10, 1, 1), (0x20, 1, 1), (0x30, 1, 1), (0x40, 0, 1)],
        dead: vec![0x10],
        hit_points: vec![(0x20, 0), (0x40, -5)],
        ..World::default()
    };
    assert_eq!(go(&mut w, routine::SET_PARTY_LEADER, &[i(-1)]).push, Some(Value::Int(1)));
    assert_eq!(
        w.calls,
        [
            PartyCall::Resurrect { creature: 0x10 },
            PartyCall::Resurrected { creature: 0x10 },
            PartyCall::Resurrect { creature: 0x20 },
            PartyCall::Resurrected { creature: 0x20 },
            PartyCall::SetLeader { slot: LEADER_PLAYER },
        ]
    );
    // The hit points are asked only of a creature the virtual 0x94 doesn't call dead.
    assert_eq!(w.asked, ["dead 0x10", "dead 0x20", "hp 0x20", "dead 0x30", "hp 0x30"]);
}

#[test]
fn an_npc_leads_from_the_slot_holding_its_client_id() {
    let world = || World { npcs: vec![(1, 0x20), (2, 0x30)], slots: vec![0x8000_0010, 0x8000_0020], ..World::default() };
    let mut w = world();
    assert_eq!(go(&mut w, routine::SET_PARTY_LEADER, &[i(1)]).push, Some(Value::Int(1)));
    assert_eq!(w.calls, [PartyCall::SetLeader { slot: 1 }]);
    let mut w = world();
    assert_eq!(go(&mut w, routine::SET_PARTY_LEADER, &[i(2)]).push, Some(Value::Int(0)));
    assert!(w.calls.is_empty());
}

#[test]
fn the_selection_screen_takes_its_optional_arguments_by_argc() {
    let mut w = World::default();
    let args = [Value::String("k_exit".into()), i(3), i(5), i(1)];
    go(&mut w, routine::SHOW_PARTY_SELECTION_GUI, &args);
    assert_eq!(w.calls, [PartyCall::PartySelection { script: "k_exit".into(), npc1: 3, npc2: 5, cancel: 1 }]);
    // argc 3 pops the two NPCs only; argc 2 (no compiled script passes it) neither.
    let mut w = World::default();
    run(routine::SHOW_PARTY_SELECTION_GUI, 3, &mut Args::new(&args), &mut w).unwrap();
    assert_eq!(w.calls, [PartyCall::PartySelection { script: "k_exit".into(), npc1: 3, npc2: 5, cancel: 0 }]);
    let mut w = World::default();
    run(routine::SHOW_PARTY_SELECTION_GUI, 2, &mut Args::new(&args), &mut w).unwrap();
    assert_eq!(w.calls, [PartyCall::PartySelection { script: "k_exit".into(), npc1: -1, npc2: -1, cancel: 0 }]);
}

#[test]
fn the_table_is_rebuilt_from_the_tags_of_the_available_npcs() {
    let mut w = World { table: true, tags: vec![("atton", 0x51), ("kreia", 0x56), ("mira", 0x57), ("remote", 0x60)], available: vec![0, 7], puppets_available: vec![0], ..World::default() };
    go(&mut w, routine::REBUILD_PARTY_TABLE, &[]);
    // Kreia is in the module but not available.
    assert_eq!(w.calls, [PartyCall::SetNpcObject { npc: 0, id: 0x51 }, PartyCall::SetNpcObject { npc: 7, id: 0x57 }, PartyCall::SetPuppetObject { puppet: 0, id: 0x60 }]);
    // Every tag is asked, in NPC order, then the puppet's.
    let tags: Vec<&str> = w.asked.iter().map(|a| a.trim_start_matches("tag ")).collect();
    let expected: Vec<&str> = NPC_TAGS.iter().map(|t| t.0).chain([PUPPET_TAG.0]).collect();
    assert_eq!(tags, expected);
    let mut w = World { table: false, tags: vec![("atton", 0x51)], available: vec![0], ..World::default() };
    go(&mut w, routine::REBUILD_PARTY_TABLE, &[]);
    assert!(w.calls.is_empty() && w.asked.is_empty());
}

#[test]
fn the_formation_and_the_form() {
    let mut w = World { creatures: vec![(0x10, 0, 0)], spells: vec![(0x10, 131)], ..World::default() };
    go(&mut w, routine::SET_FORMATION, &[o(0x20), o(0x10), i(2), i(1)]);
    assert_eq!(w.calls, [PartyCall::SetFormation { creature: 0x10, anchor: 0x20, pattern: 2, position: 1 }]);
    let mut w = World { creatures: vec![(0x10, 0, 0)], spells: vec![(0x10, 131)], ..World::default() };
    go(&mut w, routine::SET_FORMATION, &[o(0x10), o(0x20), i(2), i(1)]);
    assert!(w.calls.is_empty());
    go(&mut w, routine::SET_CURRENT_FORM, &[o(0x10), i(131)]);
    go(&mut w, routine::SET_CURRENT_FORM, &[o(0x10), i(132)]);
    go(&mut w, routine::SET_CURRENT_FORM, &[o(0x20), i(131)]);
    assert_eq!(w.calls, [PartyCall::SetForm { creature: 0x10, form: 131 }]);
}
