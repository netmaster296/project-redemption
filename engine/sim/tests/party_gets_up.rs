//! A fallen companion gets up after five seconds with no hostile creature near that sees the party (TempDeathUpdate
//! ), and not while one does (needs the install and the 301NAR-party test save; skipped without them).
//!
//! the game's rules: every second while a member is down the area's creatures
//! are walked for one that is not a party member, whose reputation toward the last member of the party is 10 or less
//! and whose visible list holds a seen party member; each second without one adds to
//! the clock, which any hostile or nobody down puts back to 0, and past 5000 ms each fallen member is put at a
//! safe location within 5 m and given a resurrection effect (type 4, instant, no integer: one hit point) and the raiseable
//! flag. The simulation had the walk, the reputation and the perception list unanswered, and the fallen never got up.

use std::path::PathBuf;

use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

const FRAME_US: u64 = 33_333;

fn hp(r: &Runner, id: u32) -> i32 {
    r.creature_of(id).map_or(i32::MIN, |c| c.data.object.current_hp as i16 as i32)
}

fn find(r: &Runner, tag: &str) -> u32 {
    let area = r.server.area.as_ref().unwrap();
    area.list.iter().find(|id| area.creature(**id).is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(tag.as_bytes()))).unwrap_or_else(|| panic!("no creature {tag}")).0
}

fn scene() -> Option<(Runner, Lenient, Vec<u32>)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("301NAR-party");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 301NAR-party save; skipped");
        return None;
    }
    let server = Server::load_save(&game, &save).unwrap();
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(server, defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    r.queue_load_events();
    r.run_due_events(&mut lenient);
    tsl_sim::load::leader_change_begins(&mut r);
    tsl_sim::load::leader_set(&mut r);
    let party = r.server.party.creatures.clone();
    assert!(party.len() >= 3, "the save's party: {party:x?}");
    // The viewer plays the client: TempDeathUpdate runs (party_world.rs `TempDeath`).
    r.server.temp_death.enabled = true;
    Some((r, lenient, party))
}

fn set_hp(r: &mut Runner, id: u32, to: u32) {
    if let Some(tsl_sim::area::Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(id)) {
        c.data.object.current_hp = to;
    }
}

/// Runs `seconds` of frames; the second a downed `id` is above 0 hit points again (None while it never is).
fn run_until_up(r: &mut Runner, lenient: &mut Lenient, id: u32, seconds: u32) -> Option<f32> {
    for frame in 1..=seconds * 30 {
        r.frame(FRAME_US, lenient);
        if hp(r, id) > 0 {
            return Some(frame as f32 / 30.0);
        }
    }
    None
}

#[test]
fn a_fallen_companion_gets_up_after_five_seconds_with_no_hostile_near() {
    let Some((mut r, mut lenient, party)) = scene() else { return };
    let atton = party[1];
    set_hp(&mut r, atton, 0);
    let up = run_until_up(&mut r, &mut lenient, atton, 12);
    let last = r.server.temp_death.last;
    assert!(up.is_some(), "Atton never got up in 12 s; TempDeathUpdate's last run: {last:?}");
    let seconds = up.unwrap();
    // Five seconds of nobody hostile (the clock counts from the first frame it sees a member down; the hostile check
    // itself runs once a second), then the frame that applies the effect.
    assert!((5.0..=7.5).contains(&seconds), "Atton got up after {seconds} s");
    // The resurrection's hit points: integer 0 below 1 is one hit point.
    assert_eq!(hp(&r, atton), 1);
    // The raiseable flag TempDeathUpdate sets.
    assert_eq!(r.creature_of(atton).unwrap().data.is_raiseable, 1);
}

#[test]
fn a_hostile_that_sees_the_party_keeps_the_fallen_down() {
    let Some((mut r, mut lenient, party)) = scene() else { return };
    let atton = party[1];
    // The duros next to the party, hostile with a lot of hit points, standing by (nothing queued): it perceives the
    // companions within its 4 s update, and the clock of the fallen's five seconds goes back to 0 each time it is seen.
    let foe = find(&r, "duros");
    let at = r.creature_of(party[0]).unwrap().data.object.position.map(f32::from_bits);
    if let Some(tsl_sim::area::Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(foe)) {
        c.data.object.current_hp = 5000;
        c.data.object.max_hp = 5000;
        c.data.stats.faction = 1;
    }
    r.set_position(foe, [at[0] + 5.0, at[1], at[2]]);
    set_hp(&mut r, atton, 0);
    let up = run_until_up(&mut r, &mut lenient, atton, 16);
    assert!(up.is_none(), "Atton got up at {up:?} s with a hostile creature next to the party");
    // It stops seeing them when it is gone: the fallen get up five seconds after.
    r.destroy(foe);
    let after = run_until_up(&mut r, &mut lenient, atton, 12);
    assert!(after.is_some_and(|s| s <= 8.0), "Atton got up {after:?} s after the hostile was gone (TempDeathUpdate's last run: {:?})", r.server.temp_death.last);
}
