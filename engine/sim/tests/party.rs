//! The client's party and the saved action queues when a save loads (needs the install and
//! the 001EBO test save; skipped without them):
//! - the client's party is put together at the leader change (CSWParty::AddCharacter: the
//! members first, the player last; every slot but the first adds a follow-leader action),
//! rotated to the player (SetLeader), and the player's follow-leader action ends at its next
//! update while a member's keeps it following;
//! - the party across a transition (the 201TEL test save into 202TEL, where tools/slice.sh goes):
//! re-created in the party table's order, placed round the leader at the start waypoint,
//! the client's party answering the script functions, and the functions that change it;
//! - a module whose state the save holds gives its objects their saved action queues
//! (LoadObjectState's ActionList): 301NAR's creature 0x42 has the wait its ambient walk left,
//! which the recorded session's first heartbeat for it saw as ACTION_WAIT.

use std::path::PathBuf;

use tsl_nwscript::commands::INVALID;
use tsl_nwscript::commands::actions::kind;
use tsl_nwscript::vm::Value;
use tsl_sim::Thing;
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn places() -> Option<(PathBuf, PathBuf)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("001EBO");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or test save; skipped");
        return None;
    }
    Some((game, save))
}

fn follows(r: &Runner, id: u32) -> usize {
    r.server.state(id).map_or(0, |s| s.actions.nodes.iter().filter(|n| n.kind == kind::FOLLOW_LEADER).count())
}

#[test]
fn the_client_party_is_put_together_at_the_leader_change() {
    let Some((game, save)) = places() else { return };
    let server = Server::load_save(&game, &save).unwrap();
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(server, defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    r.queue_load_events();
    r.run_due_events(&mut lenient);
    let party = r.server.party.creatures.clone();
    assert_eq!(party.len(), 3, "the player and two members");
    assert!(r.server.party.client_slots.is_empty() && !r.server.party.client_ready);
    for &id in &party {
        assert_eq!(follows(&r, id), 0, "{id:#x} before the leader change");
    }

    tsl_sim::load::leader_change_begins(&mut r);
    assert_eq!(r.server.party.client_slots, party, "rotated to the player, the members in order");
    assert_eq!(follows(&r, party[1]), 0, "the first member took the first slot");
    assert_eq!(follows(&r, party[2]), 1, "the second member follows");
    assert_eq!(follows(&r, party[0]), 1, "the player, added last, follows too");
    assert!(!r.server.party.client_ready, "the party answers only after k_hen_leadchng");
    tsl_sim::load::leader_set(&mut r);
    assert!(r.server.party.client_ready);

    // The leader's follow-leader action fails at its next update; a member's keeps it following.
    r.server.clock.advance(33_333);
    r.update_actions(party[0], &mut lenient);
    assert_eq!(follows(&r, party[0]), 0);
    r.update_actions(party[2], &mut lenient);
    assert_eq!(follows(&r, party[2]), 1);
    assert_eq!(r.server.state(party[2]).map(|s| s.motion.movement_state), Some(3));
}

#[test]
fn a_saved_module_state_restores_its_objects_action_queues() {
    let Some((game, save)) = places() else { return };
    let mut server = Server::load_save(&game, &save).unwrap();
    server.enter_module(&save, "301NAR").unwrap();
    let mut with_actions: Vec<u32> = server.states.iter().filter(|(_, s)| !s.actions.nodes.is_empty()).map(|(id, _)| *id).collect();
    with_actions.sort_unstable();
    // The save's 301nar.git: five creatures with an ActionList (four with a play-animation
    // action, 0x42 with a wait).
    assert_eq!(with_actions, [0x9, 0xc, 0x35, 0x41, 0x42], "301NAR's saved objects keep their queues");
    let q = &server.state(0x42).expect("creature 0x42").actions;
    assert_eq!(q.current_action(), 36, "{:?}", q.nodes);
    // A saved node's group is the saved one; the counter starts over.
    assert_eq!(q.groups.counter, 0);
}

/// The 201TEL test save (the one tools/slice.sh plays); skipped without it.
fn telos_save() -> Option<(PathBuf, PathBuf)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("201TEL");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 201TEL test save; skipped");
        return None;
    }
    Some((game, save))
}

/// An engine function's answer as values.
fn call(r: &mut Runner, name: &str, args: &[Value], me: u32) -> Vec<Value> {
    match r.engine_call(name, args, me) {
        Answer::Push(values) => values,
        other => panic!("{name}: {other:?}"),
    }
}

fn object(r: &mut Runner, name: &str, args: &[Value]) -> u32 {
    match call(r, name, args, INVALID).as_slice() {
        [Value::Object(o)] => *o,
        other => panic!("{name}: {other:?}"),
    }
}

fn int(r: &mut Runner, name: &str, args: &[Value]) -> i32 {
    match call(r, name, args, INVALID).as_slice() {
        [Value::Int(i)] => *i,
        other => panic!("{name}: {other:?}"),
    }
}

/// The 201TEL save's party goes through the transition into 202TEL (the door "urban" leads to
/// the waypoint "from_201tel"): the player and then its two members are made in the party
/// table's order, the player stands at the waypoint facing its way, the members in the
/// formation's offsets round it (right and behind, left and ahead), the client's party has the
/// leader first and then the members, and the party's script functions answer from it.
#[test]
fn the_party_arrives_in_202tel_in_order_round_the_leader() {
    let Some((game, save)) = telos_save() else { return };
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    let before = r.server.party.creatures.clone();
    assert_eq!((before.len(), r.server.party.npcs.clone()), (3, vec![-1, 0, 7]), "the player, Atton and Mira");

    r.server.enter_module_at(&save, "202TEL", Some(b"from_201tel")).unwrap();
    r.scripts.clear();
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    let party = r.server.party.creatures.clone();
    assert_eq!(r.server.party.npcs, [-1, 0, 7], "the table's order: the player, then Atton, then Mira");
    assert!(party[0] >= 0x7f00_0001 && party[1] < party[2] && party[2] < 0x7f00_0000, "{party:x?}: the player's id from the characters' counter, the members' from the module's in table order");
    assert!(party.iter().all(|id| !before.contains(id)), "made anew: {party:x?} against {before:x?}");

    // Where they stand.
    let area = r.server.area.as_ref().unwrap();
    let waypoint = area
        .things()
        .find_map(|t| match t {
            Thing::Waypoint(w) if w.object.tag.eq_ignore_ascii_case(b"from_201tel") => Some((w.object.position(), w.object.orientation())),
            _ => None,
        })
        .expect("the waypoint from_201tel");
    let at = |id: u32| area.creature(ObjectId(id)).unwrap().data.object.position();
    let leader = at(party[0]);
    let d = |a: [f32; 3], b: [f32; 3]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
    assert!(d(leader, waypoint.0) < 1.0, "the player {leader:?} at the waypoint {:?}", waypoint.0);
    assert_eq!(area.creature(ObjectId(party[0])).unwrap().data.object.orientation(), waypoint.1, "facing the waypoint's way");
    // PositionParty's formation: the first member right and a little behind, the second left and a
    // little ahead of the leader (the offsets turned by its yaw), on the walkmesh.
    for (slot, &id) in party[1..].iter().enumerate() {
        let expected = tsl_sim::transition::follower_spot(leader, waypoint.1, slot);
        assert!(d(at(id), expected) < 1.5, "member {slot} at {:?}, the formation's spot {expected:?}", at(id));
        assert!(d(at(id), leader) > 1.0 && d(at(id), leader) < 2.2, "member {slot} {} m from the leader", d(at(id), leader));
        assert!(tsl_walkmesh::compute_height(&area.walkmesh, at(id), true, None).is_ok_and(|(_, found)| found.room.is_some()), "member {slot} on the walkmesh");
        assert_eq!(area.creature(ObjectId(id)).unwrap().data.object.orientation(), waypoint.1, "the leader's way");
    }
    let (right, left) = (at(party[1]), at(party[2]));
    let (dx, dy) = (waypoint.1[0], waypoint.1[1]);
    // In the leader's frame (forward = its facing, left = forward turned a quarter): the first
    // member stands to the right and behind, the second to the left and ahead.
    let side = |p: [f32; 3]| -(p[0] - leader[0]) * dy + (p[1] - leader[1]) * dx;
    let ahead = |p: [f32; 3]| (p[0] - leader[0]) * dx + (p[1] - leader[1]) * dy;
    assert!(side(right) < 0.0 && side(left) > 0.0, "right {} and left {}", side(right), side(left));
    assert!(ahead(right) < ahead(left), "behind {} and ahead {}", ahead(right), ahead(left));
    // The area's list is in x order, with the three in it.
    let xs: Vec<f32> = area.list.iter().filter_map(|id| area.get(*id)).map(|t| t.object().position()[0]).collect();
    assert!(xs.windows(2).all(|w| w[0] <= w[1]), "the list sorted by x");
    assert!(party.iter().all(|id| area.list.contains(&ObjectId(*id))));

    let (p, atton, mira) = (party[0], party[1], party[2]);
    assert_eq!(r.server.party.client_slots, [p, mira, atton], "the player rotated to the front, the members reversed");
    for (i, want) in [p, mira, atton, INVALID].into_iter().enumerate() {
        assert_eq!(object(&mut r, "GetPartyMemberByIndex", &[Value::Int(i as i32)]), want, "GetPartyMemberByIndex({i})");
    }
    assert_eq!(int(&mut r, "GetPartyMemberCount", &[]), 3);
    assert_eq!(object(&mut r, "GetFirstPC", &[]), p);
    assert_eq!(object(&mut r, "GetPartyLeader", &[]), p);
    assert_eq!(int(&mut r, "GetIsPartyLeader", &[Value::Object(p)]), 1);
    assert_eq!(int(&mut r, "GetIsPartyLeader", &[Value::Object(atton)]), 0);
    assert_eq!(int(&mut r, "IsObjectPartyMember", &[Value::Object(atton)]), 1);
    assert_eq!(int(&mut r, "IsNPCPartyMember", &[Value::Int(0)]), 1);
    assert_eq!(int(&mut r, "IsNPCPartyMember", &[Value::Int(3)]), 0);
    // GetNextPC walks the table's members after GetFirstPC.
    let walk: Vec<u32> = ["GetFirstPC", "GetNextPC", "GetNextPC", "GetNextPC"].iter().map(|n| object(&mut r, n, &[])).collect();
    assert_eq!(walk, [p, atton, mira, INVALID]);

    // The follow-leader action: AddCharacter gives it to every slot but the first, so Atton
    // (added second) has it; Mira (added first, into slot 0) gets hers from her own scripts:
    // SetLeader's rotation to the player hands her visible list to the player and builds hers
    // again (CSWSCreature::UpdateVisibleList(0) at ), so she perceives the party anew and
    // her OnPerception (k_hen_percept01) runs for each of them, which queues her follow.
    assert_eq!(follows(&r, atton), 1);
    assert_eq!(follows(&r, mira), 1);

    // SetPartyLeader(0): Atton leads, k_hen_leadchng ran on him inside the call, GetFirstPC follows.
    assert_eq!(int(&mut r, "SetPartyLeader", &[Value::Int(0)]), 1);
    assert_eq!(r.server.party.client_slots[0], atton);
    assert_eq!(object(&mut r, "GetPartyMemberByIndex", &[Value::Int(0)]), atton);
    assert_eq!(object(&mut r, "GetFirstPC", &[]), atton);
    assert_eq!(int(&mut r, "GetIsPartyLeader", &[Value::Object(atton)]), 1);
    // SetPartyLeader(-1): the player again.
    assert_eq!(int(&mut r, "SetPartyLeader", &[Value::Int(-1)]), 1);
    assert_eq!(object(&mut r, "GetFirstPC", &[]), p);
    assert_eq!(r.server.party.client_slots[0], p);

    // RemovePartyMember(7) takes Mira out of the party (her creature stays), AddPartyMember puts
    // her back at the end of the table and the slots; RemoveNPCFromPartyToBase deletes Atton.
    assert_eq!(int(&mut r, "RemovePartyMember", &[Value::Int(7)]), 1);
    assert_eq!((int(&mut r, "GetPartyMemberCount", &[]), int(&mut r, "IsObjectPartyMember", &[Value::Object(mira)])), (2, 0));
    assert_eq!(int(&mut r, "RemovePartyMember", &[Value::Int(7)]), 0, "not a member any more");
    assert_eq!(int(&mut r, "AddPartyMember", &[Value::Int(7), Value::Object(mira)]), 1);
    assert_eq!((int(&mut r, "GetPartyMemberCount", &[]), object(&mut r, "GetPartyMemberByIndex", &[Value::Int(2)])), (3, mira));
    assert_eq!(int(&mut r, "AddPartyMember", &[Value::Int(0), Value::Object(atton)]), 0, "a member already");
    assert_eq!(int(&mut r, "RemoveNPCFromPartyToBase", &[Value::Int(0)]), 1);
    assert_eq!(int(&mut r, "GetPartyMemberCount", &[]), 2);
    assert_eq!(int(&mut r, "GetIsObjectValid", &[Value::Object(atton)]), 0, "Atton's creature is gone");
    assert_eq!(object(&mut r, "GetPartyMemberByIndex", &[Value::Int(1)]), mira);
}

/// A module entered without a start waypoint (a warp) puts the party round the module's entry
/// point, and a module change takes the party that is in it then, not the save's.
#[test]
fn a_party_changed_by_scripts_is_the_party_the_next_module_gets() {
    let Some((game, save)) = telos_save() else { return };
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    assert_eq!(int(&mut r, "RemoveNPCFromPartyToBase", &[Value::Int(0)]), 1);
    r.server.enter_module(&save, "202TEL").unwrap();
    r.scripts.clear();
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    assert_eq!(r.server.party.npcs, [-1, 7], "Atton left the party, Mira stays");
    // The entry point: the player's safe location near it, Mira round that.
    let area = r.server.area.as_ref().unwrap();
    let entry = r.server.module.entry_position;
    let leader = area.creature(ObjectId(r.server.party.creatures[0])).unwrap().data.object.position();
    assert!(((leader[0] - entry[0]).powi(2) + (leader[1] - entry[1]).powi(2)).sqrt() < 20.0, "{leader:?} near the entry point {entry:?}");
    assert_eq!(int(&mut r, "GetPartyMemberCount", &[]), 2);
}

/// SwitchPlayerCharacter: the player plays Mira's creature and then
/// its own character again. The creature played so far is deleted (written out), the members are
/// removed and their creatures deleted, the client's party is cleared and takes the new creature
/// the controlled NPC is the NPC's number, the leader the player's character.
#[test]
fn the_player_switches_to_an_npc_and_back() {
    let Some((game, save)) = telos_save() else { return };
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    let (p, atton, mira) = (r.server.party.creatures[0], r.server.party.creatures[1], r.server.party.creatures[2]);
    let at = |r: &Runner, id: u32| r.server.area.as_ref().unwrap().creature(ObjectId(id)).unwrap().data.object.position();
    let mira_at = at(&r, mira);

    assert_eq!(int(&mut r, "SwitchPlayerCharacter", &[Value::Int(-1)]), 1, "already the player's own");
    assert_eq!(r.server.party.creatures[0], p);
    let unavailable = r.server.party.table.as_ref().unwrap().npcs.iter().position(|n| !n.available).map_or(12, |i| i as i32);
    assert_eq!(int(&mut r, "SwitchPlayerCharacter", &[Value::Int(unavailable)]), 0, "an NPC that isn't available");
    assert_eq!(r.server.party.creatures[0], p, "nothing changed");

    // To Mira: she has to be out of the party (the party select screen removes her first), her
    // creature then stays where it is and becomes the player's.
    assert_eq!(int(&mut r, "RemovePartyMember", &[Value::Int(7)]), 1);
    assert_eq!(int(&mut r, "SwitchPlayerCharacter", &[Value::Int(7)]), 1);
    assert_eq!(int(&mut r, "SwitchPlayerCharacter", &[Value::Int(7)]), 1, "already playing her");
    assert_eq!(int(&mut r, "GetIsObjectValid", &[Value::Object(p)]), 0, "the player's creature is deleted");
    assert_eq!(int(&mut r, "GetIsObjectValid", &[Value::Object(atton)]), 0, "so are the members'");
    assert_eq!(r.server.party.table.as_ref().unwrap().members.len(), 0);
    assert_eq!((r.server.party.creatures.clone(), r.server.party.npcs.clone()), (vec![mira], vec![7]));
    assert_eq!(r.server.party.table.as_ref().unwrap().controlled_npc, 7);
    assert_eq!(at(&r, mira), mira_at, "an existing creature isn't moved");
    assert_eq!(int(&mut r, "GetPartyMemberCount", &[]), 1);
    assert_eq!(object(&mut r, "GetPartyMemberByIndex", &[Value::Int(0)]), mira);
    assert_eq!(object(&mut r, "GetFirstPC", &[]), mira);
    assert_eq!(object(&mut r, "GetPartyLeader", &[]), mira);
    assert_eq!(int(&mut r, "IsObjectPartyMember", &[Value::Object(mira)]), 1);
    assert_eq!((int(&mut r, "IsNPCPartyMember", &[Value::Int(7)]), int(&mut r, "IsNPCPartyMember", &[Value::Int(0)])), (1, 0));
    assert_eq!(r.server.party.leader_npc(), -1);
    assert!(r.creature_of(mira).unwrap().data.stats.is_pc != 0, "IsPC");

    // Back to the player's own character: a new creature (the next ids) where Mira stands; Mira is
    // written out and deleted.
    let before = r.server.ids;
    assert_eq!(int(&mut r, "SwitchPlayerCharacter", &[Value::Int(-1)]), 1);
    let new = r.server.party.creatures[0];
    assert!(new != p && new != mira && r.server.ids != before, "a new id: {new:x}");
    assert_eq!(int(&mut r, "GetIsObjectValid", &[Value::Object(mira)]), 0);
    assert_eq!(at(&r, new), mira_at, "where the played creature stood");
    assert_eq!(r.server.party.npcs, [-1]);
    assert_eq!(object(&mut r, "GetFirstPC", &[]), new);
    assert_eq!(r.server.party.client_slots, [new]);
    assert!(r.server.party.npc_saved.contains_key(&7));

    // Mira again: made from what was written, at the player's place, with a new id.
    assert_eq!(int(&mut r, "SwitchPlayerCharacter", &[Value::Int(7)]), 1);
    let again = r.server.party.creatures[0];
    assert!(again != mira && again != new);
    assert_eq!(at(&r, again), mira_at);
    assert_eq!(int(&mut r, "GetIsObjectValid", &[Value::Object(new)]), 0);
    assert_eq!(int(&mut r, "GetIsObjectValid", &[Value::Object(again)]), 1);
}

#[test]
fn the_client_adds_the_characters_in_the_order_the_recorded_warps_show() {
    let Some((game, save)) = places() else { return };
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    assert_eq!(r.server.party.npcs, [-1, 0, 7], "the player, Atton, Mira");
    for (module, want, rotated) in [("101PER", [7, 0, -1], true), ("201TEL", [0, 7, -1], true), ("301NAR", [7, 0, -1], true), ("601DAN", [-1, 0, 7], false)] {
        r.server.enter_module(&save, module).unwrap();
        r.scripts.clear();
        let spawned: Vec<[f32; 3]> = r.server.party.spawned_at.iter().map(|s| s.1).collect();
        let npc_of = |r: &Runner, id: u32| r.server.party.npc_of(id).unwrap();
        let order: Vec<i32> = tsl_sim::load::client_party_order(&r.server).into_iter().map(|id| npc_of(&r, id)).collect();
        assert_eq!(order, want, "{module}: the members made at {spawned:?}, the player arriving at {:?}", r.server.party.arrival);
        assert!(spawned.iter().all(|p| p[0] == 0.0 && p[1] == 0.0), "{module}: CreateParty put both at the origin: {spawned:?}");
        assert_eq!(tsl_sim::load::leader_change_begins(&mut r), rotated, "{module}: k_hen_leadchng runs when a member was first");
        assert_eq!(npc_of(&r, r.server.party.client_slots[0]), -1, "{module}: the player leads");
        tsl_sim::load::leader_set(&mut r);
    }
}

/// InvertFormation negates both offsets' x and flips the flag, nothing swaps them; the
/// client's formation stays across a module change, so the next module's PositionParty puts the
/// first follower on the left.
#[test]
fn an_inverted_formation_mirrors_the_party_in_the_next_module() {
    let Some((game, save)) = telos_save() else { return };
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    r.server.party.formation.invert();
    assert_eq!(r.server.party.formation.offsets, [[-1.5, -0.7, 0.0], [1.5, 0.8, 0.0]]);
    assert!(r.server.party.formation.inverted);

    r.server.enter_module_at(&save, "202TEL", Some(b"from_201tel")).unwrap();
    r.scripts.clear();
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    assert!(r.server.party.formation.inverted, "the flag survives the module change");
    let party = r.server.party.creatures.clone();
    let area = r.server.area.as_ref().unwrap();
    let at = |id: u32| area.creature(ObjectId(id)).unwrap().data.object.position();
    let facing = area.creature(ObjectId(party[0])).unwrap().data.object.orientation();
    let leader = at(party[0]);
    let side = |p: [f32; 3]| -(p[0] - leader[0]) * facing[1] + (p[1] - leader[1]) * facing[0];
    assert!(side(at(party[1])) > 0.0 && side(at(party[2])) < 0.0, "the first follower on the left now: {} and {}", side(at(party[1])), side(at(party[2])));
}
