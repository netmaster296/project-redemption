use std::collections::BTreeSet;
use std::path::PathBuf;

use tsl_nwscript::commands::INVALID;
use tsl_nwscript::vm::Value;
use tsl_session::owner::{Call, RecordingOwner};
use tsl_sim::Thing;
use tsl_sim::party::{FOLLOWER_RANGES_ROW, LEADER_RANGES_ROW};
use tsl_sim::party_world::client_set_leader;
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

const FRAME_US: u64 = 33_333;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

/// A test save with its load run and client updates on (None without the install or the save).
fn runner(save: &str) -> Option<(Runner, Lenient)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join(save);
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or test save {}; skipped", save.display());
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    r.enable_client_updates();
    Some((r, lenient))
}

/// The frames the client's ring holds, taken:
/// (major, minor, the whole frame).
fn pump(r: &mut Runner) -> Vec<(u8, u8, Vec<u8>)> {
    let mut owner = RecordingOwner::default();
    r.client_state_mut().unwrap().link.pump_client(&mut owner);
    owner
        .calls
        .into_iter()
        .filter_map(|c| match c {
            Call::HandleMessage { frame, .. } if frame.len() >= 3 => Some((frame[1], frame[2], frame)),
            _ => None,
        })
        .collect()
}

/// `n` running frames, the client pumped before each; every frame the client got.
fn run(r: &mut Runner, lenient: &mut Lenient, n: usize) -> Vec<(u8, u8, Vec<u8>)> {
    let mut got = Vec::new();
    for _ in 0..n {
        got.extend(pump(r));
        r.frame(FRAME_US, lenient);
    }
    got.extend(pump(r));
    got
}

/// The objects the client holds: the player's last-update objects.
fn held(r: &Runner) -> BTreeSet<u32> {
    r.client_state().unwrap().player.luos.iter().map(|l| l.luo.id).collect()
}

/// Forced updates until the client holds what the server would send it now (no 'A' or 'D' left).
fn settle(r: &mut Runner) {
    let mut last = None;
    for _ in 0..64 {
        pump(r);
        tsl_sim::client_update::update_client_game_objects(r, 1);
        pump(r);
        let now = held(r);
        if last.as_ref() == Some(&now) {
            return;
        }
        last = Some(now);
    }
    panic!("the updates never settled");
}

fn ranges(r: &Runner, id: u32) -> (f32, f32) {
    let c = r.creature_of(id).unwrap();
    (f32::from_bits(c.data.primary_range), f32::from_bits(c.data.secondary_range))
}

/// The doors and placeables (not static) of the area the client holds.
fn held_doors_and_placeables(r: &Runner) -> usize {
    let area = r.server.area.as_ref().unwrap();
    held(r).iter().filter(|&&id| matches!(area.get(ObjectId(id)), Some(Thing::Door(_)) | Some(Thing::Placeable(_)))).count()
}

// --- (1) the creature the player controls -------------------------------------------------------

#[test]
fn tab_gives_the_new_leader_the_players_ranges_and_the_old_leaders_list() {
    let Some((mut r, mut lenient)) = runner("101PER") else { return };
    run(&mut r, &mut lenient, 30);
    settle(&mut r);
    let old = r.server.party.controlled_creature();
    let before = held(&r);
    let doors_before = held_doors_and_placeables(&r);
    let old_list = r.server.state(old).unwrap().perception.visible.clone();
    let (leader_row, follower_row) = (r.ranges_row(LEADER_RANGES_ROW), r.ranges_row(FOLLOWER_RANGES_ROW));
    assert_eq!((leader_row, follower_row), ((250.0, 20.0), (20.0, 20.0)), "ranges.2da rows 12 and 11 in the install");
    assert_eq!(ranges(&r, old), leader_row);

    let set = client_set_leader(&mut r, -2).unwrap();
    let new = set.after;
    assert!(new != old && r.server.party.controlled_creature() == new);
    assert_eq!(ranges(&r, new), leader_row, "the new leader's /: row 12");
    assert_eq!(ranges(&r, old), follower_row, "the old leader's: row 11");
    assert_eq!(r.server.state(new).unwrap().perception.visible, old_list, "the new leader holds the old leader's entries");
    assert_eq!(r.creature_of(new).unwrap().data.stats.is_pc, 0, "SetLeader writes no PC flag");
    eprintln!("101PER Tab: {old:#x} -> {new:#x}; held before {} ({doors_before} doors and placeables); notes {:?}", before.len(), set.notes);

    settle(&mut r);
    let after = held(&r);
    assert_eq!(held_doors_and_placeables(&r), doors_before, "every door and placeable within 250 m stays sent");
    assert_eq!(after, before, "the client holds what it held: lost {:x?}, new {:x?}", before.difference(&after).collect::<Vec<_>>(), after.difference(&before).collect::<Vec<_>>());

    // The full update of a creature without the PC flag: every 4 s, not every 200 ms.
    let mut changes = 0;
    let mut last = r.server.state(new).unwrap().perception.last_update;
    for _ in 0..90 {
        r.frame(FRAME_US, &mut lenient);
        pump(&mut r);
        let now = r.server.state(new).unwrap().perception.last_update;
        if now != last {
            changes += 1;
            last = now;
        }
    }
    assert!(changes <= 1, "{changes} full updates in 3 s: the 4 s one");
    // Its next full updates (4 s apart) ask DoPerceptionUpdateOnCreature of its
    // entries with the player's own rule: the creature GetPlayerCreatureId names (the
    // player's game object, the new leader) has its line of sight to every creature taken as
    // clear, so nothing the old leader saw through a wall is lost.
    run(&mut r, &mut lenient, 150);
    settle(&mut r);
    let later = held(&r);
    assert_eq!(later, before, "after the new leader's own updates: lost {:x?}", before.difference(&later).collect::<Vec<_>>());
    let log = tsl_sim::client_update::take_log(&mut r);
    assert!(log.iter().any(|l| l.contains("perception ranges of") && l.contains("SetLeader")), "{log:#?}");
}

/// SetPartyLeader ( -> CSWParty::SetLeader(slot)) takes the same path: the leader's
/// ranges and the old leader's list; back to the player (-1: SetLeader(-3)) the same again.
#[test]
fn set_party_leader_hands_the_perception_over_too() {
    let Some((mut r, mut lenient)) = runner("101PER") else { return };
    run(&mut r, &mut lenient, 30);
    let player = r.server.party.controlled_creature();
    let npc = r.server.party.npcs[1];
    let member = r.server.party.creatures[1];
    let list = r.server.state(player).unwrap().perception.visible.clone();
    let leader = r.set_party_leader(npc).expect("the member leads");
    assert_eq!(leader, member);
    assert_eq!((ranges(&r, member), ranges(&r, player)), (r.ranges_row(LEADER_RANGES_ROW), r.ranges_row(FOLLOWER_RANGES_ROW)));
    assert_eq!(r.server.state(member).unwrap().perception.visible, list);
    run(&mut r, &mut lenient, 3);
    let list = r.server.state(member).unwrap().perception.visible.clone();
    assert_eq!(r.set_party_leader(-1), Some(player));
    assert_eq!((ranges(&r, player), ranges(&r, member)), (r.ranges_row(LEADER_RANGES_ROW), r.ranges_row(FOLLOWER_RANGES_ROW)));
    assert_eq!(r.server.state(player).unwrap().perception.visible, list);
}

#[test]
fn a_switched_to_creature_has_the_players_flag_ranges_and_update() {
    let Some((mut r, mut lenient)) = runner("201TEL") else { return };
    run(&mut r, &mut lenient, 30);
    let mira = r.server.party.creatures[2];
    assert!(matches!(r.engine_call("RemovePartyMember", &[Value::Int(7)], INVALID), Answer::Push(v) if v == [Value::Int(1)]));
    assert!(matches!(r.engine_call("SwitchPlayerCharacter", &[Value::Int(7)], INVALID), Answer::Push(v) if v == [Value::Int(1)]));
    assert_eq!(r.server.party.controlled_creature(), mira);
    assert_eq!(r.creature_of(mira).unwrap().data.stats.is_pc, 1);
    assert_eq!(ranges(&r, mira), r.ranges_row(LEADER_RANGES_ROW), "AddCharacter's first slot: row 12");
    let mut changes = 0;
    let mut last = r.server.state(mira).unwrap().perception.last_update;
    for _ in 0..30 {
        r.frame(FRAME_US, &mut lenient);
        pump(&mut r);
        let now = r.server.state(mira).unwrap().perception.last_update;
        if now != last {
            changes += 1;
            last = now;
        }
    }
    assert!(changes >= 4, "{changes} full updates in 1 s: the player's 200 ms");
    settle(&mut r);
    let area = r.server.area.as_ref().unwrap();
    let at = area.creature(ObjectId(mira)).unwrap().data.object.position();
    let far = area.list.iter().filter(|&&ObjectId(id)| matches!(area.get(ObjectId(id)), Some(Thing::Door(_)))).filter(|&&ObjectId(id)| {
        let p = area.get(ObjectId(id)).unwrap().object().position();
        let (dx, dy) = (p[0] - at[0], p[1] - at[1]);
        dx * dx + dy * dy > 30.0 * 30.0
    });
    let far: Vec<u32> = far.map(|o| o.0).collect();
    let held = held(&r);
    assert!(!far.is_empty(), "201TEL has doors beyond 30 m of Mira");
    assert!(far.iter().all(|d| held.contains(d)), "doors beyond 20 m are sent at 250 m: {far:x?}");
}

// --- (2) the client's updates while the game is paused ------------------------------------------

#[test]
fn a_paused_frame_sends_the_clients_updates_and_a_tabs_5_2() {
    let Some((mut r, mut lenient)) = runner("101PER") else { return };
    run(&mut r, &mut lenient, 30);
    settle(&mut r);
    let world = (r.server.clock.snapshot, r.server.clock.world_time());
    let set = client_set_leader(&mut r, -2).unwrap();
    let new = set.after;
    let mut got = Vec::new();
    for _ in 0..30 {
        got.extend(pump(&mut r));
        r.frame_paused(FRAME_US, &mut lenient);
    }
    got.extend(pump(&mut r));
    assert_eq!((r.server.clock.snapshot, r.server.clock.world_time()), world, "the world's time stands still");
    let control: Vec<&Vec<u8>> = got.iter().filter(|g| (g.0, g.1) == (5, 2)).map(|g| &g.2).collect();
    assert_eq!(control, [&tsl_net::small::object_control(new)], "the 5/2 for the new leader, once, during the pause");
    let updates = got.iter().filter(|g| (g.0, g.1) == (5, 1)).count();
    assert!((4..=6).contains(&updates), "{updates} 5/1 frames in 1 s of pause: one every 200 ms of real time");
    assert_eq!(r.client_state().unwrap().player.update.controls, new);
}

/// A module's first updates are cut at 2000 bytes a frame and go on frame after
/// frame; a pause that falls into them (105PER's autopause at the enemy sighted) does not stop
/// them: every door and placeable within range reaches the client while the world's time stands
/// still. (3 s of pause: since rc-sim-other-bodies the triggers, category 5, are sent before the
/// doors and placeables, and their points fill the first frames: 101PER's first update takes ten
/// frames, not seven.)
#[test]
fn a_modules_first_updates_go_on_through_a_pause() {
    let Some((mut r, mut lenient)) = runner("101PER") else { return };
    // Two frames running (the first 'A' records, cut), then the pause.
    run(&mut r, &mut lenient, 2);
    let first = held_doors_and_placeables(&r);
    for _ in 0..90 {
        pump(&mut r);
        r.frame_paused(FRAME_US, &mut lenient);
    }
    pump(&mut r);
    let area = r.server.area.as_ref().unwrap();
    let pc = r.server.party.controlled_creature();
    let at = area.creature(ObjectId(pc)).unwrap().data.object.position();
    let (spot, listen) = ranges(&r, pc);
    let range = spot.max(listen);
    let want = area
        .list
        .iter()
        .filter(|&&ObjectId(id)| match area.get(ObjectId(id)) {
            Some(Thing::Door(_)) => true,
            Some(Thing::Placeable(p)) => p.is_static == 0,
            _ => false,
        })
        .filter(|&&ObjectId(id)| {
            let p = area.get(ObjectId(id)).unwrap().object().position();
            let (dx, dy) = (p[0] - at[0], p[1] - at[1]);
            dx * dx + dy * dy <= range * range
        })
        .count();
    let got = held_doors_and_placeables(&r);
    eprintln!("101PER: {first} doors and placeables held after two frames, {got} of {want} after 3 s of pause");
    assert!(first < want, "the first updates are cut");
    assert_eq!(got, want);
}

// --- (3) CreateObject ----------------------------------------------------------------------------

/// A location `metres` ahead of the controlled creature, facing back at it, at its height.
fn ahead(r: &mut Runner, metres: f32, raise: f32) -> (Value, [f32; 3], [f32; 3]) {
    let pc = r.server.party.controlled_creature();
    let c = r.creature_of(pc).unwrap();
    let (at, o) = (c.data.object.position(), c.data.object.orientation());
    let p = [at[0] + metres * o[0], at[1] + metres * o[1], at[2] + raise];
    let orientation = [-o[0], -o[1], 0.0];
    let h = r.new_engine(tsl_sim::script::Engine::Location { position: p, orientation });
    (Value::Engine(tsl_sim::script::ENGINE_LOCATION, h), p, orientation)
}

fn create(r: &mut Runner, kind: i32, template: &str, loc: Value, appear: i32) -> u32 {
    match r.engine_call("CreateObject", &[Value::Int(kind), Value::String(template.into()), loc, Value::Int(appear)], INVALID) {
        Answer::Push(v) => match v.as_slice() {
            [Value::Object(id)] => *id,
            other => panic!("{other:?}"),
        },
        other => panic!("CreateObject: {other:?}"),
    }
}

#[test]
fn create_object_stands_a_creature_on_the_walkmesh_and_appears() {
    let Some((mut r, mut lenient)) = runner("101PER") else { return };
    run(&mut r, &mut lenient, 30);
    let (loc, position, orientation) = ahead(&mut r, 1.5, 1.0);
    let id = create(&mut r, 1, "n_commf002", loc, 0);
    let area = r.server.area.as_ref().unwrap();
    let c = area.creature(ObjectId(id)).unwrap();
    let at = c.data.object.position();
    let floor = tsl_walkmesh::compute_height(&area.walkmesh, [at[0], at[1], position[2]], true, None).unwrap();
    assert!(floor.1.room.is_some(), "on the walkmesh");
    assert_eq!(at[2], floor.0, "the walkmesh's height, not the location's {}", position[2]);
    assert!((at[2] - (position[2] - 1.0)).abs() < 0.5, "on the floor the player stands on: {at:?} for {position:?}");
    assert_eq!(c.data.object.orientation(), orientation);
    assert!(!r.server.state(id).unwrap().actions.nodes.iter().any(|n| n.kind == 0x34));

    let counter = r.server.effect_counter;
    let (loc, _, _) = ahead(&mut r, 2.5, 0.0);
    let appearing = create(&mut r, 1, "n_commf002", loc, 1);
    assert!(r.server.effect_counter > counter, "CGameEffect(1) takes an id");
    let kinds: Vec<u32> = r.server.state(appearing).unwrap().actions.nodes.iter().map(|n| n.kind).collect();
    assert!(kinds.contains(&0x34), "the appear action 0x34: {kinds:x?}");
    let log = tsl_sim::client_update::take_log(&mut r);
    assert!(log.iter().any(|l| l.contains("create: CreateObject creature") && l.contains("ComputeSafeLocation")), "{log:#?}");
}

/// The placeable case (case 0x40): `new CSWSPlaceable(OBJECT_INVALID)` (never static, so the
/// client is sent it: sorts only a static one out), LoadFromTemplate(resref, 0)
/// SetPosition(the location, 1, 1, 0) - the location's own height, no walkmesh -
/// SetOrientation(its facing), CSWSPlaceable::SetOrientation(the rotation about +z by Yaw(facing)
/// in radians), AddToArea(area, &point, 1): in the area's list, found by its tag. With client
/// updates on, its 'A' goes out at the next update (in range).
#[test]
fn create_object_makes_a_placeable_where_the_location_says() {
    let Some((mut r, mut lenient)) = runner("101PER") else { return };
    run(&mut r, &mut lenient, 30);
    settle(&mut r);
    let (loc, position, orientation) = ahead(&mut r, 3.0, 0.25);
    let id = create(&mut r, 64, "pwrcond001", loc, 0);
    assert!(id != INVALID);
    let area = r.server.area.as_ref().unwrap();
    let Some(Thing::Placeable(p)) = area.get(ObjectId(id)) else { panic!("{id:#x} is no placeable of the area") };
    assert!(area.list.contains(&ObjectId(id)));
    assert_eq!(p.object.position(), position, "the location's point as given");
    assert_eq!(p.object.orientation(), orientation);
    assert!(p.object.tag.eq_ignore_ascii_case(b"XTerminal"), "{:?}", String::from_utf8_lossy(&p.object.tag));
    assert_eq!((p.never_static, p.is_static), (1, 0), "made from OBJECT_INVALID: never static");
    let yaw = f32::from_bits(p.orientation_quaternion[0]);
    assert!(yaw != 1.0 || orientation == [1.0, 0.0, 0.0], "the quaternion turned by the facing's yaw: {:?}", p.orientation_quaternion.map(f32::from_bits));
    assert!(matches!(r.engine_call("GetObjectByTag", &[Value::String("xterminal".into()), Value::Int(0)], INVALID), Answer::Push(v) if v == [Value::Object(id)]));
    settle(&mut r);
    assert!(held(&r).contains(&id), "the client is sent the made placeable");
    // A waypoint or a store: not modelled (wave 3's).
    let (loc, _, _) = ahead(&mut r, 3.0, 0.0);
    assert!(matches!(r.engine_call("CreateObject", &[Value::Int(0x80), Value::String("x".into()), loc, Value::Int(0)], INVALID), Answer::NotModelled(_)));
}

// --- (4) DestroyObject's fade arguments -------------------------------------------------------

/// The creatures the client holds that are not the party's, in the area's order.
fn held_others(r: &Runner) -> Vec<u32> {
    let held = held(r);
    let area = r.server.area.as_ref().unwrap();
    area.list.iter().map(|o| o.0).filter(|id| held.contains(id) && area.creature(ObjectId(*id)).is_some() && !r.party_member(*id)).collect()
}

/// Whether a frame the client got holds this record's bytes.
fn sent(got: &[(u8, u8, Vec<u8>)], record: &[u8]) -> bool {
    got.iter().any(|g| (g.0, g.1) == (5, 1) && g.2.windows(record.len()).any(|w| w == record))
}

#[test]
fn destroy_object_keeps_its_fade_arguments_for_the_d_record() {
    use tsl_net::stages::{Luo, delete_record};
    let Some((mut r, mut lenient)) = runner("101PER") else { return };
    run(&mut r, &mut lenient, 30);
    settle(&mut r);
    let others = held_others(&r);
    assert!(others.len() >= 2, "101PER's creatures the client holds: {others:x?}");
    let (a, b) = (others[0], others[1]);
    // bNoFade 1, fDelayUntilFade 2.5 s, feedback shown: the LUO takes 1 and 2500.
    r.engine_call("DestroyObject", &[Value::Object(a), Value::Float(0.0), Value::Int(1), Value::Float(2.5), Value::Int(0)], INVALID);
    let luo = r.client_state().unwrap().player.luos.iter().find(|l| l.luo.id == a).unwrap().luo;
    assert_eq!((luo.dword_154, luo.dword_158, luo.dword_15c), (1, 0, 2500));
    let appearance = r.creature_of(b).unwrap().data.stats.appearance_type as i32;
    let fade = tsl_world::rules::int_value(&r.server.rules, tsl_world::rules::Table::Appearance, appearance, "FadeDelayOnDeath");
    r.engine_call("DestroyObject", &[Value::Object(b), Value::Float(0.0), Value::Int(0), Value::Float(1.0), Value::Int(1)], INVALID);
    let mut got = run(&mut r, &mut lenient, 1);
    assert!(r.creature_of(a).is_none() && r.creature_of(b).is_none(), "destroyed");
    got.extend(pump(&mut r));
    tsl_sim::client_update::update_client_game_objects(&mut r, 1);
    got.extend(pump(&mut r));
    let want_a = delete_record(&Luo { object_type: 5, id: a, dword_154: 1, dword_158: 0, dword_15c: 2500 });
    assert!(sent(&got, &want_a), "the 'D' for {a:#x} with bNoFade 1 and 2500 ms");
    let want_b = match fade {
        Some(ms) => delete_record(&Luo { object_type: 5, id: b, dword_154: 0, dword_158: 0, dword_15c: ms as u32 }),
        None => delete_record(&Luo { object_type: 5, id: b, dword_154: 0, dword_158: 1, dword_15c: 1000 }),
    };
    assert!(sent(&got, &want_b), "the 'D' for {b:#x} (FadeDelayOnDeath {fade:?})");
    let log = tsl_sim::client_update::take_log(&mut r);
    assert!(log.iter().any(|l| l.contains("internal") && l.contains("LUO")), "{log:#?}");
}

/// Without a LUO for it (an object the client was never sent), the fade times go to the object's
/// and, which the visit's compare and store take into a LUO made later.
#[test]
fn destroy_object_without_a_luo_keeps_the_fade_on_the_object() {
    let Some((mut r, mut lenient)) = runner("101PER") else { return };
    run(&mut r, &mut lenient, 2);
    let held = held(&r);
    let area = r.server.area.as_ref().unwrap();
    let unsent = area.list.iter().map(|o| o.0).find(|id| !held.contains(id) && area.creature(ObjectId(*id)).is_some()).expect("a creature not sent yet");
    r.engine_call("DestroyObject", &[Value::Object(unsent), Value::Float(5.0), Value::Int(1), Value::Float(0.75), Value::Int(0)], INVALID);
    assert_eq!(r.server.state(unsent).unwrap().fade, [1, 0, 750]);
}
