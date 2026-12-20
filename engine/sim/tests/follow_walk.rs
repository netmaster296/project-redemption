//! The party follows its leader in tsl-sim (walk/follow.rs): a follower's ActionFollowLeader
//! leaves it in movement state 3, UpdateState's quick walk calls for it, which reads the client's party
//! (the leader's trail, the follow points: `party_world::ClientFollow`) and walks the SERVER creature along it
//! (CSWSObject::SetPosition), the client creature only told where to look (CSWCCreature::LookAt).
//!
//! On the 201TEL test save moved into 202TEL, so the party of three stands where PositionParty put it (needs the
//! install and the save; skipped without them).

use std::path::PathBuf;

use tsl_party::client_party::layout;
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

/// 201TEL loaded, then the party taken into 202TEL (the leader and two members, placed by the module load).
fn party_in_202tel() -> Option<(Runner, Lenient)> {
    let (game, dir) = places("201TEL")?;
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &dir).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    r.server.enter_module_at(&dir, "202TEL", Some(b"from_201tel")).unwrap();
    r.scripts.clear();
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some((r, lenient))
}

fn position(r: &Runner, id: u32) -> [f32; 3] {
    r.thing(id).unwrap().object().position()
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// A heading from `start` whose `metres` the area's own test leaves clear for the leader.
fn clear_heading(r: &Runner, leader: u32, start: [f32; 3], metres: f32) -> [f32; 3] {
    let area = r.server.area.as_ref().unwrap();
    let walker = tsl_sim::place::walker(&r.creature_of(leader).unwrap().data, &r.server.rules);
    (0..16)
        .map(|k| {
            let a = k as f32 * std::f32::consts::PI / 8.0;
            [a.cos(), a.sin(), 0.0]
        })
        .find(|f| {
            let end = [start[0] + f[0] * metres, start[1] + f[1] * metres, start[2]];
            let mut objects = tsl_walkmesh::WalkerObjects { objects: area, walker: &walker };
            tsl_walkmesh::test_direct_line(&area.walkmesh, start, end, walker.radius, walker.height, &mut objects) == Ok(tsl_walkmesh::DirectLine::Clear)
        })
        .expect("a clear heading from the leader's spot")
}

/// The runner after a leader's walk, the party's slots, and where they stood before and after.
type Walked = (Runner, Vec<u32>, Vec<[f32; 3]>, Vec<[f32; 3]>);

/// The party's three creatures before and after the leader walked 6 m at 3 m/s (the viewer's drive hands its
/// steps over a frame at a time: `PlaySim::sync_player`), then stood for 10 s, with the client party's follow
/// movement `on` or off.
fn leader_walks_away(on: bool) -> Option<Walked> {
    let (mut r, mut lenient) = party_in_202tel()?;
    let slots = r.server.party.client_slots.clone();
    assert_eq!(slots.len(), 3, "the leader and two members in the client party");
    let leader = slots[0];
    r.server.party.client_follow.on = on;
    r.frame(33_000, &mut lenient);
    let start = position(&r, leader);
    let before: Vec<[f32; 3]> = slots.iter().map(|&id| position(&r, id)).collect();
    let facing = clear_heading(&r, leader, start, 6.0);
    let step_us = 33_000u64;
    let mut walked = 0.0f32;
    for _ in 0..400 {
        if walked < 6.0 {
            walked = (walked + 3.0 * step_us as f32 / 1e6).min(6.0);
            let to = [start[0] + facing[0] * walked, start[1] + facing[1] * walked, start[2]];
            r.server.area.as_mut().unwrap().set_position(ObjectId(leader), to.map(f32::to_bits), true);
            r.server.party.client_follow.leader_rate = 3.0;
        } else {
            r.server.party.client_follow.leader_rate = 0.0;
        }
        r.frame(step_us, &mut lenient);
    }
    let after: Vec<[f32; 3]> = slots.iter().map(|&id| position(&r, id)).collect();
    Some((r, slots, before, after))
}

#[test]
fn followers_walk_after_a_leader_that_walks_away() {
    // Without the client party's follow movement a follower's answers 1 at once and it stands where the
    // module put it (what redemption did before walk/follow.rs).
    let Some((_, slots, before, idle)) = leader_walks_away(false) else { return };
    for k in 1..slots.len() {
        assert_eq!(before[k], idle[k], "follower {k} stands without the follow movement");
    }
    // With it they walk the leader's trail and stop at the follow points behind where it stopped: the formation
    // (the follow range less and plus the scalar behind the newest point), inside 4.5 m and nearer than the ones
    // that stood.
    let Some((r, slots, before, after)) = leader_walks_away(true) else { return };
    for k in 1..slots.len() {
        let (gap, left_behind) = (distance(after[k], after[0]), distance(idle[k], idle[0]));
        println!("follower {k}: moved {:.2} m, {gap:.2} m from the leader (standing: {left_behind:.2} m)", distance(before[k], after[k]));
        assert!(distance(before[k], after[k]) > 1.5, "follower {k} walked ({} m)", distance(before[k], after[k]));
        assert!(gap < 4.5 && gap > 1.0, "follower {k} stopped behind the leader ({gap} m)");
        assert!(gap + 1.0 < left_behind, "follower {k} is nearer the leader ({gap} m) than the one that stood ({left_behind} m)");
    }
    // The server walked them (the quick walk), nothing declined.
    assert_eq!(r.stats.move_stops.get("Declined").copied().unwrap_or(0), 0, "no follow walk declined");
    // Still following: the action stays on the queue.
    for &id in &slots[1..] {
        assert!(r.server.state(id).unwrap().actions.has(tsl_nwscript::commands::actions::kind::FOLLOW_LEADER), "{id:#x} still follows");
    }
    // The client party's entries hold the follow modes the walk left them in.
    let image = r.server.party.client_follow.image.as_ref().unwrap();
    for slot in 1..3 {
        let mode = image.read(layout::slot(slot, layout::STATE)) as i32;
        assert!((-1..=10).contains(&mode), "slot {slot}'s follow mode {mode}");
    }
}

#[test]
fn a_followers_walk_looks_at_the_leader_when_it_stands_and_at_nothing_when_it_moves() {
    let Some((mut r, mut lenient)) = party_in_202tel() else { return };
    let slots = r.server.party.client_slots.clone();
    let leader = slots[0];
    r.server.party.client_follow.on = true;
    // Standing in formation: every follower looks at the leader (LookAt(the leader, 8.0), not-moved branch).
    for _ in 0..10 {
        r.frame(33_000, &mut lenient);
    }
    for &id in &slots[1..] {
        assert_eq!(r.server.party.client_follow.looks.get(&id).copied(), Some(leader), "{id:#x} looks at the leader while it stands");
    }
    // The leader walks off: a follower on the move looks at nothing (LookAt(OBJECT_INVALID, 8.0)).
    let start = position(&r, leader);
    let facing = clear_heading(&r, leader, start, 6.0);
    let mut looked_at_nothing = false;
    let mut walked = 0.0f32;
    for _ in 0..80 {
        walked = (walked + 0.1).min(6.0);
        let to = [start[0] + facing[0] * walked, start[1] + facing[1] * walked, start[2]];
        r.server.area.as_mut().unwrap().set_position(ObjectId(leader), to.map(f32::to_bits), true);
        r.server.party.client_follow.leader_rate = 3.0;
        r.frame(33_000, &mut lenient);
        looked_at_nothing |= slots[1..].iter().any(|id| r.server.party.client_follow.looks.get(id).copied() == Some(tsl_nwscript::commands::INVALID));
    }
    assert!(looked_at_nothing, "a follower that moved looked at nothing");
}

#[test]
fn a_leaders_own_follow_action_fails_and_says_why() {
    let Some((mut r, mut lenient)) = party_in_202tel() else { return };
    let leader = r.server.party.client_slots[0];
    r.server.party.client_follow.on = true;
    r.frame(33_000, &mut lenient);
    r.server.presentation.log.clear();
    r.queue_mut(leader).add(tsl_nwscript::commands::actions::kind::FOLLOW_LEADER, tsl_nwscript::commands::actions::GROUP_NEW, Vec::new());
    for _ in 0..3 {
        r.frame(33_000, &mut lenient);
    }
    // answers 3 for the client party's first character; RunActions deletes the action.
    assert!(!r.server.state(leader).unwrap().actions.has(tsl_nwscript::commands::actions::kind::FOLLOW_LEADER), "the leader's follow action is gone");
    let said = r.server.presentation.log.iter().any(|l| l.contains("the client party's first character") && l.contains("does not follow itself"));
    assert!(said, "the failed action names its reason: {:?}", r.server.presentation.log);
}

/// The distance from `p` to the segment `a` to `b`, seen from above.
fn from_segment(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    distance(p, [a[0] + t * dx, a[1] + t * dy, 0.0])
}

#[test]
fn a_party_member_in_the_leaders_way_steps_aside_and_goes_on_following() {
    let Some((mut r, mut lenient)) = party_in_202tel() else { return };
    let slots = r.server.party.client_slots.clone();
    let (leader, mira) = (slots[0], slots[1]);
    r.server.party.client_follow.on = true;
    for _ in 0..5 {
        r.frame(33_000, &mut lenient);
    }
    // Mira stands 1.2 m ahead of the leader on the line of its step: TestDirectLine answers -3 for her.
    let start = position(&r, leader);
    let facing = clear_heading(&r, leader, start, 6.0);
    let at = |m: f32| [start[0] + facing[0] * m, start[1] + facing[1] * m, start[2]];
    r.server.area.as_mut().unwrap().set_position(ObjectId(mira), at(1.2).map(f32::to_bits), true);
    assert!(from_segment(position(&r, mira), start, at(2.4)) < 0.1, "Mira is in the way");
    // CSWCCreature::SetPrecalculatedPosition's BumpFriends(friend, the position, the target) on the leader: lets
    // the leader bump a party member; ClearAllActions(1) on her (the follow action goes with the rest) and a move to a point
    // beside the line at the head of her queue.
    assert_eq!(r.bump_friends(leader, mira, start, at(2.4)), Ok(true), "the leader bumps a party member");
    let queue: Vec<u32> = r.server.state(mira).unwrap().actions.nodes.iter().map(|n| n.kind).collect();
    assert_eq!(queue, vec![tsl_nwscript::commands::actions::kind::MOVE_TO_POINT], "a move out of the way, nothing else queued");
    for _ in 0..60 {
        r.frame(33_000, &mut lenient);
    }
    let off = from_segment(position(&r, mira), start, at(2.4));
    assert!(off > 0.7, "Mira stepped out of the line of the step ({off} m from it)");
    // The party's own AI (k_hen_heartbt01 -> k_ai_master) puts the follow action back at its next heartbeat: she goes on
    // following the leader.
    for _ in 0..300 {
        r.frame(33_000, &mut lenient);
    }
    assert!(r.server.state(mira).unwrap().actions.has(tsl_nwscript::commands::actions::kind::FOLLOW_LEADER), "following again");
    // And a creature outside the party is not bumped (only the leader's bump of a party member or an owned creature
    // applies in the game, being 1).
    let stranger = {
        let area = r.server.area.as_ref().unwrap();
        area.list.iter().copied().find(|id| area.creature(*id).is_some() && !slots.contains(&id.0) && area.creature(*id).unwrap().data.party_member == 0).map(|id| id.0)
    };
    if let Some(stranger) = stranger {
        assert_eq!(r.bump_friends(leader, stranger, start, at(2.4)), Ok(false), "a creature outside the party stands");
    }
}

/// The leader jumps to `to` and `frames` frames go by.
fn leader_jumps(r: &mut Runner, lenient: &mut Lenient, leader: u32, to: [f32; 3], frames: usize) {
    use tsl_sim::actions::Param;
    let area = r.server.area_id();
    r.queue_mut(leader).add(
        tsl_nwscript::commands::actions::kind::JUMP_TO_POINT,
        0xffff,
        vec![Param::Float(to[0]), Param::Float(to[1]), Param::Float(to[2]), Param::Object(area), Param::Int(1), Param::Float(3.0), Param::Float(0.0), Param::Float(1.0)],
    );
    for _ in 0..frames {
        r.frame(33_000, lenient);
    }
}

#[test]
fn a_jump_of_the_leader_resets_the_followers_follow_data() {
    // The party walks 6 m (the followers come after it and stand in formation), then the leader jumps back to where it
    // started: AIActionJumpToPoint calls CSWParty::ResetAllFollowData(&spot, yaw, 1) for the party's first
    // character, which sets every slot's follow mode to -1 and puts the trail at the spot. turns
    // a -1 into mode 5: the followers stand until the trail has five points again, they do not walk the line across the
    // jump.
    let Some((mut r, slots, before, after)) = leader_walks_away(true) else { return };
    let mut lenient = Lenient::new(&r.scripts.defs);
    let leader = slots[0];
    let standing: Vec<[f32; 3]> = slots.iter().map(|&id| position(&r, id)).collect();
    assert_eq!(standing, after, "the party stands before the jump");
    r.server.presentation.log.clear();
    leader_jumps(&mut r, &mut lenient, leader, before[0], 3);
    assert!(distance(position(&r, leader), before[0]) < 3.5, "the leader jumped back near where it started: {:?}", position(&r, leader));
    let said = r.server.presentation.log.iter().any(|l| l.contains("ResetAllFollowData") && l.contains("follow modes are -1"));
    assert!(said, "the jump says what it did to the follow data: {:?}", r.server.presentation.log);
    // Right after the reset the modes are -1 or, once has seen them, 5.
    let image = r.server.party.client_follow.image.as_ref().unwrap();
    for slot in 1..3 {
        let mode = image.read(layout::slot(slot, layout::STATE)) as i32;
        assert!(mode == -1 || mode == 5, "slot {slot}'s follow mode after the leader's jump is {mode}");
    }
    // Four seconds on, the leader still where it landed: the followers have not crossed to it.
    for _ in 0..120 {
        r.frame(33_000, &mut lenient);
    }
    for (k, &id) in slots.iter().enumerate().skip(1) {
        let moved = distance(position(&r, id), after[k]);
        println!("follower {k}: moved {moved:.2} m in 4 s after the jump");
        assert!(moved < 0.5, "follower {k} walked {moved} m across the jump instead of waiting for the trail");
    }
    let image = r.server.party.client_follow.image.as_ref().unwrap();
    for slot in 1..3 {
        assert_eq!(image.read(layout::slot(slot, layout::STATE)) as i32, 5, "slot {slot} waits for five trail points (mode 5)");
    }
}

#[test]
fn a_jump_without_the_follow_movement_says_there_is_nothing_to_reset() {
    let Some((mut r, mut lenient)) = party_in_202tel() else { return };
    let leader = r.server.party.client_slots[0];
    assert!(!r.server.party.client_follow.on);
    let at = position(&r, leader);
    // (Without the follow movement the leader's own follow action, queued by the party's AI, answers 1 at once and stays at
    // the head of its queue: the jump waits behind it, so the queue is cleared first.)
    r.server.state_mut(leader).actions.nodes.clear();
    r.server.presentation.log.clear();
    leader_jumps(&mut r, &mut lenient, leader, [at[0] + 1.0, at[1], at[2]], 40);
    let said = r.server.presentation.log.iter().any(|l| l.contains("ResetAllFollowData") && l.contains("follow movement is off"));
    assert!(said, "a jump with the follow movement off says why it resets nothing: {:?}", r.server.presentation.log);
}

#[test]
fn followers_the_follow_walk_stands_get_a_calm_line_and_no_stall_alarm() {
    // The party stands in formation for 10 s of game time (the watch's wait is 6 s) with action 0x3d at the tail of each
    // follower's queue. made no move and had each look at the leader: the game's own "stand", so the watch says
    // that the follow walk stands them (with the mode and the distances) and never that they have "stood" stuck.
    let Some((mut r, mut lenient)) = party_in_202tel() else { return };
    r.server.party.client_follow.on = true;
    r.server.presentation.log.clear();
    for _ in 0..320 {
        r.frame(33_000, &mut lenient);
    }
    let log = r.server.presentation.log.clone();
    let calm: Vec<&String> = log.iter().filter(|l| l.contains("by the party's follow walk")).collect();
    assert!(!calm.is_empty(), "a follower the follow walk stands says so: {log:?}");
    assert!(calm.iter().all(|l| l.contains("follow mode") && l.contains("from the leader") && l.contains("formation offset")), "{calm:?}");
    assert!(!log.iter().any(|l| l.contains(" has stood at ")), "a follower the game's walk stood is not stuck: {log:?}");
}
