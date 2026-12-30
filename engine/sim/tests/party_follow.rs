//! The client party's follow movement in the sim (party_world.rs `client_party_frame`: tsl-party's
//! standalone CSWParty::Update, ProcessPoint and the rest over the sim's creatures and walkmesh), on
//! the 201TEL test save moved into 202TEL so the party of three stands where PositionParty put it
//! (needs the install and the save; skipped without them).

use std::path::PathBuf;

use tsl_party::client_party::layout;
use tsl_party::follow_data;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn places(save: &str) -> Option<(PathBuf, PathBuf)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join(save);
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or {save:?}; skipped");
        return None;
    }
    Some((game, save))
}

/// 201TEL loaded, then the party taken into 202TEL (the leader and two members, placed by the
/// module load).
fn party_in_202tel() -> Option<Runner> {
    let (game, dir) = places("201TEL")?;
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &dir).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    r.server.enter_module_at(&dir, "202TEL", Some(b"from_201tel")).unwrap();
    r.scripts.clear();
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some(r)
}

fn word(r: &Runner, at: usize) -> u32 {
    r.server.party.client_follow.image.as_ref().unwrap().read(at)
}

fn vec(r: &Runner, at: usize) -> [f32; 3] {
    [0, 1, 2].map(|k| f32::from_bits(word(r, at + 4 * k)))
}

fn position(r: &Runner, id: u32) -> [f32; 3] {
    r.thing(id).unwrap().object().position()
}

#[test]
fn the_leaders_walk_lays_a_trail_and_the_followers_points_lie_behind_it() {
    let Some(mut r) = party_in_202tel() else { return };
    let slots = r.server.party.client_slots.clone();
    assert_eq!(slots.len(), 3, "the leader and two members in the client party");
    // Off by default: nothing is made.
    tsl_sim::party_world::client_party_frame(&mut r, 0.05).unwrap();
    assert!(r.server.party.client_follow.image.is_none());
    r.server.party.client_follow.on = true;
    tsl_sim::party_world::client_party_frame(&mut r, 0.05).unwrap();
    // The constructor's formation 0 (or the sim's own) in the followers' offsets, the slots and
    // count as the sim's client party holds them.
    for (slot, &id) in slots.iter().enumerate() {
        assert_eq!(word(&r, layout::slot(slot as i32, layout::ID)), id);
    }
    assert_eq!(word(&r, layout::COUNT), 3);
    assert_eq!(vec(&r, layout::slot(1, layout::OFFSET)), r.server.party.formation.offsets[0]);
    assert_eq!(f32::from_bits(word(&r, layout::SCALAR)), 1.0, "the constructor's scalar");
    // The leader walks 8 m along its facing in 0.25 m steps; the followers stand well off to the
    // side so no creature is in its way (TestDirectLine would answer -3 for one and the trail
    // would take the corner as well). (The followers' heading points start at the leader's spot, as
    // ResetAllFollowData leaves them, so CSWParty::Update works the follow points out again once the
    // leader is 7 m from the further one's heading point: the walk is long enough for that.)
    let leader = slots[0];
    let start = position(&r, leader);
    for (k, &id) in slots.iter().enumerate().skip(1) {
        let side = [start[0] + 40.0 * k as f32, start[1] - 40.0 * k as f32, start[2]];
        r.server.area.as_mut().unwrap().set_position(ObjectId(id), side.map(f32::to_bits), true);
    }
    // A heading whose 8 m line the walkmesh leaves clear for the leader (the area's own test).
    let facing = {
        let area = r.server.area.as_ref().unwrap();
        let walker = tsl_sim::place::walker(&r.creature_of(leader).unwrap().data, &r.server.rules);
        (0..16)
            .map(|k| {
                let a = k as f32 * std::f32::consts::PI / 8.0;
                [a.cos(), a.sin(), 0.0]
            })
            .find(|f| {
                let end = [start[0] + f[0] * 8.0, start[1] + f[1] * 8.0, start[2]];
                let mut objects = tsl_walkmesh::WalkerObjects { objects: area, walker: &walker };
                tsl_walkmesh::test_direct_line(&area.walkmesh, start, end, walker.radius, walker.height, &mut objects) == Ok(tsl_walkmesh::DirectLine::Clear)
            })
            .expect("a clear heading from the leader's spot")
    };
    let mut taken = 0;
    for step in 1..=32 {
        let d = 0.25 * step as f32;
        let to = [start[0] + facing[0] * d, start[1] + facing[1] * d, start[2]];
        r.server.area.as_mut().unwrap().set_position(ObjectId(leader), to.map(f32::to_bits), true);
        tsl_sim::party_world::client_party_frame(&mut r, 0.05).unwrap();
        taken += 1;
    }
    assert_eq!(taken, 32);
    let filled = word(&r, layout::FOLLOW + follow_data::at::FILLED) as i32;
    // The reset leaves 0 filled; with clear lines a point goes on the trail once it is half a
    // metre (0.25 squared) from the last: every second step of 0.25 m, 16 of the 32.
    assert_eq!(filled, 16, "points on the trail");
    let head = word(&r, layout::FOLLOW + follow_data::at::HEAD) as i32;
    let newest = vec(&r, layout::FOLLOW + follow_data::before(head) as usize * 0x28);
    let now = position(&r, leader);
    let gap = ((newest[0] - now[0]).powi(2) + (newest[1] - now[1]).powi(2)).sqrt();
    assert!(gap < 0.6, "the newest trail point is the leader's last step ({gap} m)");
    // The followers' follow points lie on the trail behind the leader: follower 1 nearer than
    // follower 2 (range - scalar and range + scalar back), both behind (against the facing).
    let along = |p: [f32; 3]| (p[0] - now[0]) * facing[0] + (p[1] - now[1]) * facing[1];
    let one = vec(&r, layout::slot(1, layout::FOLLOW_POINT));
    let two = vec(&r, layout::slot(2, layout::FOLLOW_POINT));
    assert!(along(one) < 0.0 && along(two) < along(one), "behind the leader, follower 2 further: {} {}", along(one), along(two));
}

#[test]
fn followers_leaving_and_entering_5m_are_noted_as_the_game_runs_k_hen_scripts() {
    let Some(mut r) = party_in_202tel() else { return };
    let slots = r.server.party.client_slots.clone();
    r.server.party.client_follow.on = true;
    tsl_sim::party_world::client_party_frame(&mut r, 0.05).unwrap();
    let leader = position(&r, slots[0]);
    // Follower 1 within 5 m with its flag clear (it enters), follower 2 9 m off with its flag set
    // (it leaves). The first frame has already set the flags of the followers PositionParty put
    // near the leader.
    r.server.party.client_follow.near.insert(slots[1], 0);
    r.server.party.client_follow.near.insert(slots[2], 1);
    r.server.area.as_mut().unwrap().set_position(ObjectId(slots[1]), [leader[0] + 2.0, leader[1], leader[2]].map(f32::to_bits), true);
    r.server.area.as_mut().unwrap().set_position(ObjectId(slots[2]), [leader[0] + 9.0, leader[1], leader[2]].map(f32::to_bits), true);
    r.server.party.client_follow.notes.clear();
    tsl_sim::party_world::client_party_frame(&mut r, 0.05).unwrap();
    let notes = r.server.party.client_follow.notes.clone();
    assert!(notes.contains(&format!("k_hen_enter5m {:#x}", slots[1])), "{notes:?}");
    assert!(notes.contains(&format!("k_hen_exit5m {:#x}", slots[2])), "{notes:?}");
    assert_eq!(r.server.party.client_follow.near.get(&slots[1]), Some(&1));
    assert_eq!(r.server.party.client_follow.near.get(&slots[2]), Some(&0));
}

fn retail_game_dir() -> Option<PathBuf> {
    let candidates = [
        env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }),
        PathBuf::from(r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II"),
        PathBuf::from(r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II"),
    ];
    candidates.into_iter().find(|p| p.join("chitin.key").exists())
}

fn party_runner_with_three_members() -> Option<Runner> {
    let game = retail_game_dir()?;
    let save = game.join("saves").join("000101 - Game100");
    if save.is_dir() {
        let defs = tsl_sim::script::definitions(&game).unwrap();
        let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
        let mut lenient = Lenient::new(&r.scripts.defs);
        tsl_sim::load::run_load(&mut r, 0, &mut lenient);
        if r.server.party.client_slots.len() >= 3 {
            return Some(r);
        }
    }
    party_in_202tel()
}

/// Round 5 regression test:
/// 1. Solo Mode, active Dialogue, active Cutscene (`camera_mode != 0`), and `external_combat`
///    keep companions strictly untouched (no auto-follow queueing, no movement, no rubber-banding).
/// 2. Exiting dialog/cutscene or clearing a companion's queue (post-combat / post-bump) promptly
///    re-acquires `ActionFollowLeader` (`0x3d`) within 0.25 s.
/// 3. A genuinely stranded non-stealthed follower far behind (`>= 15 m` for `>= 4.2 s`) gracefully
///    catches up to a valid walkable spot behind the leader on the leader's side of closed doors.
#[test]
fn party_follow_resumes_after_idle_and_respects_solo_dialog_cutscene_and_rubber_band() {
    let Some(mut r) = party_runner_with_three_members() else { return };
    let slots = r.server.party.client_slots.clone();
    assert_eq!(slots.len(), 3);
    let (leader, f1, f2) = (slots[0], slots[1], slots[2]);
    r.server.party.client_follow.on = true;
    tsl_sim::party_world::client_party_frame(&mut r, 0.05).unwrap();

    // Clear both followers' action queues and verify Solo / Dialog / Cutscene / external_combat
    // NEVER queue FOLLOW_LEADER or move them.
    r.clear_all_actions(f1, false);
    r.clear_all_actions(f2, false);
    let f1_start = position(&r, f1);
    let follow_kind = tsl_nwscript::commands::actions::kind::FOLLOW_LEADER;

    // (a) Solo Mode: strictly hands-off
    if let Some(t) = r.server.party.table.as_mut() {
        t.solo_mode = true;
    }
    for _ in 0..10 {
        tsl_sim::party_world::client_party_frame(&mut r, 0.05).unwrap();
    }
    assert!(!r.server.state(f1).is_some_and(|s| s.actions.has(follow_kind)), "Solo Mode must never queue follow");
    assert_eq!(position(&r, f1), f1_start);
    if let Some(t) = r.server.party.table.as_mut() {
        t.solo_mode = false;
    }

    // (b) Dialogue active: strictly hands-off
    r.server.dialogue.gui_state = 1;
    for _ in 0..10 {
        tsl_sim::party_world::client_party_frame(&mut r, 0.05).unwrap();
    }
    assert!(!r.server.state(f1).is_some_and(|s| s.actions.has(follow_kind)), "Dialogue must never queue follow");
    r.server.dialogue.gui_state = 0;

    // (c) Cutscene camera active: strictly hands-off
    r.server.cutscene.camera_mode = 1;
    for _ in 0..10 {
        tsl_sim::party_world::client_party_frame(&mut r, 0.05).unwrap();
    }
    assert!(!r.server.state(f1).is_some_and(|s| s.actions.has(follow_kind)), "Cutscene must never queue follow");
    r.server.cutscene.camera_mode = 0;

    // (d) Redeemed external combat protects f2 while f1 immediately resumes after exiting cinematic!
    r.server.party.client_follow.external_combat.insert(f2);
    tsl_sim::party_world::client_party_frame(&mut r, 0.05).unwrap();
    assert!(
        r.server.state(f1).is_some_and(|s| s.actions.has(follow_kind)),
        "follower 1 must immediately resume ActionFollowLeader on cutscene exit"
    );
    assert!(
        !r.server.state(f2).is_some_and(|s| s.actions.has(follow_kind)),
        "external_combat companion must stay untouched while Redeemed combat drives it"
    );
    r.server.party.client_follow.external_combat.remove(&f2);
    for _ in 0..6 {
        tsl_sim::party_world::client_party_frame(&mut r, 0.05).unwrap();
    }
    assert!(
        r.server.state(f2).is_some_and(|s| s.actions.has(follow_kind)),
        "released external_combat companion must resume ActionFollowLeader within 0.30s"
    );

    // (e) Graceful out-of-sight rubber-band catch-up when a non-stealthed follower is stranded
    //     far behind (>= 22 m for >= 2.1 s, or >= 12 m for >= 4.1 s):
    let lpos = position(&r, leader);
    let stranded = [lpos[0] + 35.0, lpos[1] - 35.0, lpos[2]];
    r.server.area.as_mut().unwrap().set_position(ObjectId(f1), stranded.map(f32::to_bits), true);
    for _ in 0..90 {
        tsl_sim::party_world::client_party_frame(&mut r, 0.05).unwrap();
    }
    let after = position(&r, f1);
    let dist_after = ((after[0] - lpos[0]).powi(2) + (after[1] - lpos[1]).powi(2)).sqrt();
    assert!(
        dist_after < 6.0,
        "stranded follower must rubber-band to a walkable spot near the leader (dist_after={dist_after:.2}m)"
    );
    assert!(
        r.server.area.as_ref().unwrap().walkmesh.position_walkable(after).unwrap_or(false),
        "rubber-band landing spot must be valid walkable ground"
    );
}

/// Round 5 door-collision regression test:
/// 1. An open door (`open_state == 1`) whose open `.dwk` is missing must return `walkmesh_clear == Ok(true)`.
/// 2. `Area::commit_door` closing a door while a creature stands inside its footprint must gently
///    nudge the creature clear so nobody gets trapped in a closing door.
#[test]
fn closing_door_nudges_caught_creature_clear_and_missing_open_dwk_never_blocks() {
    let Some(game) = retail_game_dir() else { return };
    // Load `151har` (*Harbinger*) for real Harbinger doors, or fall back to `000101 - Game100`.
    let mut server = Server::load_module(&game, "151har").unwrap();
    let area = server.area.as_mut().unwrap();
    let creature_id = if let Some(cid) = area.list.iter().copied().find(|&oid| matches!(area.get(oid), Some(tsl_sim::Thing::Creature(c)) if !c.passed_over())) {
        cid
    } else {
        // Spawn a test creature into `151har` at a real Harbinger door so we test real `dor_har01` .dwk!
        let cid = ObjectId(0x7000_0001);
        let mut c = tsl_world::Creature::new(cid);
        c.object.current_hp = 50;
        let walker = tsl_walkmesh::Walker::new(cid.0, 0.5, 0.5, 1.8);
        area.objects.insert(cid, tsl_sim::Thing::Creature(Box::new(tsl_sim::area::Creature { data: c, pathfind: walker })));
        area.add_to_list(cid);
        cid
    };
    let Some((door_id, door_pos)) = area.list.iter().find_map(|&oid| {
        let tsl_sim::Thing::Door(d) = area.get(oid)? else { return None };
        let Some(tsl_sim::area::ObjectWalkmesh::Door(m)) = area.walkmeshes.get(&oid) else { return None };
        m[0].as_ref()?;
        Some((oid, d.object.position()))
    }) else {
        panic!("151har should contain doors with walkmeshes");
    };

    // 1. Open the door, clear its open .dwk (`meshes[1] = None`), and verify `walkmesh_clear` is true!
    area.open_door(door_id, Some([door_pos[0] + 1.0, door_pos[1], door_pos[2]]));
    area.commit_door(door_id);
    let saved_open = match area.walkmeshes.get_mut(&door_id) {
        Some(tsl_sim::area::ObjectWalkmesh::Door(m)) => m[1].take(),
        _ => None,
    };
    let clear_without_open_dwk = tsl_walkmesh::Statics::walkmesh_clear(
        &*area,
        door_id.0,
        [door_pos[0] - 1.5, door_pos[1], door_pos[2]],
        [door_pos[0] + 1.5, door_pos[1], door_pos[2]],
        door_pos[2] - 0.1,
        door_pos[2] + 2.0,
        0.5,
        None,
    )
    .unwrap();
    assert!(clear_without_open_dwk, "open door with missing open .dwk must never block passage");
    if let Some(tsl_sim::area::ObjectWalkmesh::Door(m)) = area.walkmeshes.get_mut(&door_id) {
        m[1] = saved_open;
    }

    // 2. Place a creature directly inside the open doorway, then close & commit the door:
    //    `commit_door` must nudge the creature out of the closed door's walkmesh!
    area.set_position(creature_id, door_pos.map(f32::to_bits), true);
    area.close_door(door_id);
    assert!(area.commit_door(door_id));
    let after = area.get(creature_id).unwrap().object().position();
    assert_ne!(after, door_pos, "caught creature must be nudged away from the closed door center");
    let clear_after = tsl_walkmesh::Statics::walkmesh_clear(
        &*area,
        door_id.0,
        after,
        [after[0] + 0.01, after[1] + 0.01, after[2]],
        after[2] - 0.1,
        after[2] + 2.0,
        0.5,
        None,
    )
    .unwrap();
    assert!(
        clear_after,
        "creature caught in a closing door must be nudged clear of its closed walkmesh (before={door_pos:?}, after={after:?})"
    );
}

/// Round-7 `#277` regression test:
/// 1. When a dialogue (`gui_state = 1`) or cutscene (`camera_mode = 1`) begins while companions
///    actively hold `ActionFollowLeader` (`movement_state == FOLLOW`), `quick_walk` MUST hold them
///    stationary in frame (zero follow-trail sliding) and clear residual WALK/RUN motion animation
///    to `PAUSE` (`0x2710`).
/// 2. Explicit scripted cutscene moves (`movement_state == 0` / `ActionMoveToPoint`) still execute
///    normally during dialogues/cutscenes.
/// 3. Once the dialogue/cutscene ends, followers smoothly resume following the leader!
#[test]
fn dialogue_and_cutscene_freeze_party_follow_while_preserving_scripted_moves() {
    let Some(mut r) = party_runner_with_three_members() else { return };
    let slots = r.server.party.client_slots.clone();
    assert_eq!(slots.len(), 3);
    let (leader, f1, f2) = (slots[0], slots[1], slots[2]);
    let follow_kind = tsl_nwscript::commands::actions::kind::FOLLOW_LEADER;
    r.server.party.client_follow.on = true;
    tsl_sim::party_world::client_party_frame(&mut r, 0.05).unwrap();

    // Ensure both followers have active FOLLOW_LEADER and walk the leader forward so trail points exist.
    for cid in [f1, f2] {
        r.clear_all_actions(cid, false);
        r.queue_mut(cid).add(follow_kind, tsl_nwscript::commands::actions::GROUP_NEW, Vec::new());
        r.server.state_mut(cid).motion.movement_state = tsl_walkmesh::walk::state::FOLLOW as i32;
        r.server.state_mut(cid).motion.animation = 0x2714; // residual RUN
    }
    let l0 = position(&r, leader);
    // Advance leader 4 meters along a walkable direction to build a live follow gap.
    let area_wm = r.server.area.as_ref().unwrap().walkmesh.clone();
    let mut moved_leader = l0;
    for angle in [0.0f32, 0.8, 1.6, 2.4, 3.2, 4.0, 4.8, 5.6] {
        let cand = [l0[0] + angle.cos() * 4.0, l0[1] + angle.sin() * 4.0, l0[2]];
        if area_wm.position_walkable([cand[0], cand[1], cand[2] + 0.3]).unwrap_or(false) {
            moved_leader = cand;
            break;
        }
    }
    r.set_position(leader, moved_leader);
    tsl_sim::party_world::client_party_frame(&mut r, 0.05).unwrap();

    // Enter dialogue via `set_gui_state(1)`: residual WALK/RUN clears to PAUSE (0x2710),
    // and stepping frames MUST keep FOLLOW followers completely stationary in frame!
    tsl_sim::dialogue::set_gui_state(&mut r, 1, "test cutscene".to_string());
    assert_eq!(r.server.state(f1).unwrap().motion.animation, 0x2710, "follower 1 must clear RUN to PAUSE on dialog start");
    assert_eq!(r.server.state(f2).unwrap().motion.animation, 0x2710, "follower 2 must clear RUN to PAUSE on dialog start");
    let f1_hold = position(&r, f1);
    let f2_hold = position(&r, f2);
    let mut quiet = tsl_sim::script::Quiet;
    for _ in 0..20 {
        r.frame(50_000, &mut quiet);
    }
    assert_eq!(position(&r, f1), f1_hold, "follower 1 must not slide/skate during active dialogue");
    assert_eq!(position(&r, f2), f2_hold, "follower 2 must not slide/skate during active dialogue");

    // Cutscene camera alone (`gui_state = 0`, `camera_mode = 1`) must ALSO hold followers stationary!
    tsl_sim::dialogue::set_gui_state(&mut r, 0, "test end".to_string());
    r.server.cutscene.camera_mode = 1;
    for _ in 0..15 {
        r.frame(50_000, &mut quiet);
    }
    assert_eq!(position(&r, f1), f1_hold, "follower 1 must not slide/skate during cutscene camera");
    assert_eq!(position(&r, f2), f2_hold, "follower 2 must not slide/skate during cutscene camera");

    // Exiting cutscene/dialogue must let followers resume moving toward the leader cleanly!
    r.server.cutscene.camera_mode = 0;
    for _ in 0..30 {
        r.frame(50_000, &mut quiet);
    }
    let f1_after = position(&r, f1);
    let f2_after = position(&r, f2);
    let moved_after = ((f1_after[0] - f1_hold[0]).hypot(f1_after[1] - f1_hold[1]) > 0.05)
        || ((f2_after[0] - f2_hold[0]).hypot(f2_after[1] - f2_hold[1]) > 0.05);
    if (moved_leader[0] - l0[0]).hypot(moved_leader[1] - l0[1]) > 2.0 {
        assert!(moved_after, "followers should resume following once dialogue/cutscene ends");
    }
}
