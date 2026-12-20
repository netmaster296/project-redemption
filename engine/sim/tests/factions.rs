use std::collections::BTreeMap;
use std::path::PathBuf;

use tsl_nwscript::commands::INVALID;
use tsl_nwscript::vm::Value;
use tsl_sim::Thing;
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn loaded(save: &str) -> Option<Runner> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let dir = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join(save);
    if !game.join("chitin.key").exists() || !dir.is_dir() {
        eprintln!("no install or {dir:?}; skipped");
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &dir).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some(r)
}

fn one(r: &mut Runner, name: &str, args: &[Value]) -> Value {
    match r.engine_call(name, args, INVALID) {
        Answer::Push(v) if v.len() == 1 => v[0].clone(),
        other => panic!("{name}: {other:?}"),
    }
}

struct Member {
    xp: u32,
    good_evil: u16,
    cr: f32,
}

#[test]
fn faction_routines_on_the_test_saves() {
    let mut total = 0;
    for save in ["201TEL", "301NAR", "401DXN", "601DAN", "701KOR", "851NIH"] {
        let Some(mut r) = loaded(save) else { continue };
        let asked = check(&mut r);
        eprintln!("{save}: {asked} NPC factions asked");
        total += asked;
    }
    if loaded("201TEL").is_some() {
        assert!(total > 3, "too few NPC factions in the saves' areas");
    }
}

fn check(r: &mut Runner) -> usize {
    let count = r.server.factions.count;
    // The area's creatures by faction, in id order.
    let mut factions: BTreeMap<u32, Vec<(u32, Member)>> = BTreeMap::new();
    for (id, t) in &r.server.area.as_ref().unwrap().objects {
        if let Thing::Creature(c) = t {
            let s = &c.data.stats;
            let m = Member { xp: s.experience, good_evil: s.good_evil, cr: f32::from_bits(s.challenge_rating) };
            factions.entry(s.faction).or_default().push((id.0, m));
        }
    }
    let mut asked = 0;
    for (&f, members) in &mut factions {
        members.sort_by_key(|m| m.0);
        let (first, _) = members[0];
        if !(1..=count as u32).contains(&f) {
            // A player's faction: not modelled.
            assert!(matches!(r.engine_call("GetFactionAverageXP", &[Value::Object(first)], INVALID), Answer::NotModelled(_)));
            continue;
        }
        let n = members.len() as i32;
        let xp = members.iter().fold(0i32, |a, m| a.wrapping_add(m.1.xp as i32)) / n;
        assert_eq!(one(r, "GetFactionAverageXP", &[Value::Object(first)]), Value::Int(xp), "faction {f}");
        assert_eq!(one(r, "GetFactionGold", &[Value::Object(first)]), Value::Int(0));
        // The categories' sum: one member gives its own; more the nearer of 2 and 3.
        let sum: i32 = members.iter().map(|m| if m.1.good_evil <= 40 { 3 } else if m.1.good_evil < 60 { 1 } else { 2 }).sum();
        let want = if n == 1 { sum } else if sum / n >= 3 { 3 } else { 2 };
        assert_eq!(one(r, "GetFactionAverageGoodEvilAlignment", &[Value::Object(first)]), Value::Int(want), "faction {f}");
        // The leader: the first largest challenge rating above 0.
        let mut best = (0.0f32, INVALID);
        for (id, m) in members.iter() {
            if best.0 < m.cr {
                best = (m.cr, *id);
            }
        }
        assert_eq!(one(r, "GetFactionLeader", &[Value::Object(first)]), Value::Object(best.1), "faction {f}");
        // The weakest and strongest without the line of sight: members of the faction.
        for name in ["GetFactionWeakestMember", "GetFactionStrongestMember"] {
            if let Value::Object(o) = one(r, name, &[Value::Object(first), Value::Int(0)]) {
                assert!(o == INVALID || members.iter().any(|m| m.0 == o), "{name} of faction {f}: {o:#x}");
            }
        }
        // The AC scans: the game faults with a creature member; not modelled.
        assert!(matches!(r.engine_call("GetFactionBestAC", &[Value::Object(first), Value::Int(0)], INVALID), Answer::NotModelled(_)));
        asked += 1;
    }
    // Someone who isn't a creature: the defaults.
    assert_eq!(one(r, "GetFactionAverageLevel", &[Value::Object(INVALID)]), Value::Int(-1));
    assert_eq!(one(r, "GetFactionLeader", &[Value::Object(INVALID)]), Value::Object(INVALID));
    asked
}
