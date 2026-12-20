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
