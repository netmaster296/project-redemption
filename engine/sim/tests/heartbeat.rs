//! The heartbeat's regeneration (tsl-actions' heartbeat.rs over the simulation, sim/src/heartbeat.rs)
//! on the 301NAR-party test save's creatures: the hit points and Force points that come back over
//! AI updates, never past the maximum, the stats' fractions carried from one update to the next.
//! Needs the install and the save (skipped without them).

use tsl_sim::Thing;
use std::path::PathBuf;

use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner() -> Option<(Runner, Lenient)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("301NAR-party");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 301NAR-party test save; skipped");
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some((r, lenient))
}
use tsl_sim::script::{Lenient, Runner};

fn hp(r: &Runner, id: u32) -> i32 {
    r.server.area.as_ref().unwrap().creature(ObjectId(id)).unwrap().data.object.current_hp as i32
}

fn max_hp(r: &mut Runner, lenient: &mut Lenient, id: u32) -> i32 {
    tsl_sim::combat::with_view(r, lenient, |v| tsl_rules::creature::max_hit_points_virtual(&*v, ObjectId(id), true)).unwrap().unwrap() as i32
}

#[test]
fn a_hurt_party_member_regains_its_hit_points_and_stops_at_the_maximum() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let max = max_hp(&mut r, &mut lenient, pc);
    if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc)) {
        c.data.object.set_current_hp(max / 2);
    }
    let mut last = hp(&r, pc);
    let mut gained = 0;
    // Updates of 6 s: each brings some back (TimePerHP 6.0, a base of at least 1.0 out of combat).
    for _ in 0..400 {
        r.server.state_mut(pc).motion.elapsed = 6000;
        assert!(r.regenerate(pc, &mut lenient));
        let now = hp(&r, pc);
        assert!(now >= last && now <= max, "{last} -> {now} (max {max})");
        gained += now - last;
        last = now;
        let fraction = r.server.state(pc).unwrap().regeneration.0;
        assert!((0.0..1.0).contains(&fraction), "the fraction stays below one point: {fraction}");
    }
    assert_eq!(last, max, "back to the maximum");
    assert_eq!(gained, max - max / 2);
}

#[test]
fn no_time_brings_nothing_back() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let max = max_hp(&mut r, &mut lenient, pc);
    if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc)) {
        c.data.object.set_current_hp(max / 2);
    }
    r.server.state_mut(pc).motion.elapsed = 0;
    assert!(r.regenerate(pc, &mut lenient));
    assert_eq!(hp(&r, pc), max / 2);
    assert_eq!(r.server.state(pc).unwrap().regeneration, (0.0, 0.0));
}
#[test]
fn disable_health_regen_holds_the_hit_points_back_until_it_is_turned_off() {
    use tsl_nwscript::commands::INVALID;
    use tsl_nwscript::vm::Value;
    use tsl_sim::script::Answer;
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let max = max_hp(&mut r, &mut lenient, pc);
    if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc)) {
        c.data.object.set_current_hp(max / 2);
    }
    let disable = |r: &mut Runner, value: i32| {
        assert!(matches!(r.engine_call("DisableHealthRegen", &[Value::Int(value)], INVALID), Answer::Push(v) if v.is_empty()), "answered, not left unmodelled");
    };
    disable(&mut r, 1);
    assert_eq!(r.server.party.disable_regen, 1);
    for _ in 0..20 {
        r.server.state_mut(pc).motion.elapsed = 6000;
        assert!(r.regenerate(pc, &mut lenient));
    }
    assert_eq!(hp(&r, pc), max / 2, "nothing comes back while it is on");
    disable(&mut r, 0);
    for _ in 0..20 {
        r.server.state_mut(pc).motion.elapsed = 6000;
        assert!(r.regenerate(pc, &mut lenient));
    }
    assert!(hp(&r, pc) > max / 2, "{} after it is off", hp(&r, pc));
}
