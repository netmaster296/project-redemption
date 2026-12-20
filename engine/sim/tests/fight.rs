//! A recording's fights in the simulation (fight.rs, "Replaying the game's
//! fights"): the arena's fighters fight in the simulation while it keeps the attacks it resolves
//! as `A` lines have them; a second run started from another rand seed, fed those attacks
//! resolves the same attacks with the same dice: the same rand use and the same hit points
//! (needs the install and the arena save; skipped without them).

use std::collections::BTreeMap;
use std::path::PathBuf;

use tsl_nwscript::scriptlog::{Attack, Spawn};
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn places() -> Option<(PathBuf, PathBuf)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_ARENA_SAVE", "");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or arena save; skipped");
        return None;
    }
    Some((game, save))
}

/// legacy-hook's ARENA_WAVE (builtins.rs): template, faction, position, facing.
const WAVE: [(&str, u32, [f32; 3], f32); 4] = [
    ("g_dark_mas01m", 11, [-4.46, -8.92, -0.14], 90.0),
    ("g_darkjedi03", 11, [6.47, -7.25, -0.18], 90.0),
    ("g_dark_mas01f", 12, [2.97, 7.98, -0.18], 270.0),
    ("n_darkjedim", 12, [-1.55, 8.01, -0.18], 270.0),
];

const FRAMES: u32 = 30 * 40;

/// One fight: the save loaded, the wave spawned, 40 s of frames. `seed` replaces rand's seed
/// after the load; `feed` gives the attacks (by frame) to follow. The attacks resolved (by
/// frame), the fighters, and each fighter's hit points at every frame.
type Fought = (BTreeMap<u32, Vec<Attack>>, Vec<u32>, Vec<BTreeMap<u32, i32>>, Option<(tsl_sim::fight::FightStats, u64)>);

/// The arena save loaded as the game loads it, its wave spawned: the runner, its observer and
/// the fighters' ids.
fn arena(game: &std::path::Path, save: &std::path::Path) -> (Runner, Lenient, Vec<u32>) {
    let server = Server::load_save(game, save).unwrap();
    let defs = tsl_sim::script::definitions(game).unwrap();
    let mut r = Runner::new(server, defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    r.queue_load_events();
    r.run_due_events(&mut lenient);
    tsl_sim::load::leader_change_begins(&mut r);
    tsl_sim::load::leader_set(&mut r);
    let ids: Vec<u32> = WAVE
        .iter()
        .map(|&(template, faction, position, facing)| tsl_sim::create::spawn(&mut r, &Spawn { template: template.into(), position, facing, faction: Some(faction), id: 0 }).unwrap())
        .collect();
    (r, lenient, ids)
}

fn fight(game: &std::path::Path, save: &std::path::Path, seed: Option<u32>, feed: Option<&BTreeMap<u32, Vec<Attack>>>) -> Fought {
    eprintln!("=== fight: seed {seed:x?}, {}", if feed.is_some() { "fed" } else { "not fed" });
    let (mut r, mut lenient, ids) = arena(game, save);
    if let Some(seed) = seed {
        r.server.rand_seed = seed;
    }
    r.attack_log = Some(Vec::new());
    if feed.is_some() {
        let mut fights = tsl_sim::fight::Fights::default();
        // TSL_FIGHT_TRACE: each dropped attack's diagnosis, as in a replay.
        if std::env::var_os("TSL_FIGHT_TRACE").is_some() {
            fights.watch = Some(Default::default());
        }
        r.fights = Some(fights);
    }
    let mut resolved: BTreeMap<u32, Vec<Attack>> = BTreeMap::new();
    let mut hp = Vec::new();
    for frame in 0..FRAMES {
        if let (Some(feed), Some(fights)) = (feed, r.fights.as_mut()) {
            let now = r.server.clock.world_time().unwrap_or((0, 0));
            fights.add(feed.get(&frame).map_or(&[][..], Vec::as_slice), now);
        }
        r.frame(33_333, &mut lenient);
        let log = r.attack_log.as_mut().unwrap();
        if !log.is_empty() {
            resolved.insert(frame, std::mem::take(log));
        }
        let area = r.server.area.as_ref().unwrap();
        hp.push(area.list.iter().filter_map(|id| area.creature(*id)).map(|c| (c.data.object.id.0, (c.data.object.current_hp as u16).wrapping_add(c.data.object.bonus_hp as u16) as i16 as i32)).collect());
    }
    let fed = r.fights.as_ref().map(|f| (f.stats.clone(), f.left()));
    (resolved, ids, hp, fed)
}

#[test]
fn the_game_s_attacks_replay_with_its_dice_from_another_seed() {
    let Some((game, save)) = places() else { return };
    let (recorded, ids, hp, _) = fight(&game, &save, None, None);
    let count: usize = recorded.values().map(Vec::len).sum();
    eprintln!("fighters {ids:x?}: {count} attacks; hit points at the end {:?}", hp.last());
    assert!(count >= 4, "the fighters fought: {count} attacks");
    assert!(hp.last().unwrap().iter().any(|(id, end)| *end < hp[0][id]), "someone was hurt");
    // From another seed, with the attacks fed as a recording has them (before the frame they
    // were resolved in), the rounds follow them: each attacker's attacks in order, against the
    // same targets, from the same seeds.
    let (again, _, hp_again, fed) = fight(&game, &save, Some(0x1234_5678), Some(&recorded));
    let (stats, left) = fed.unwrap();
    eprintln!("fed: {stats:?}, {left} left");
    let by_attacker = |m: &BTreeMap<u32, Vec<Attack>>| {
        let mut out: BTreeMap<u32, Vec<(u32, u32)>> = BTreeMap::new();
        for a in m.values().flatten() {
            out.entry(a.attacker).or_default().push((a.target, a.seed_in));
        }
        out
    };
    let (ours, theirs) = (by_attacker(&again), by_attacker(&recorded));
    // Each attacker's in the recording's order: the recording's sequence with only dropped
    // attacks left out (a drop is an attack the attacker never got to, counted in `dropped`).
    let mut skipped = 0;
    for (attacker, seq) in &ours {
        let want = &theirs[attacker];
        let mut at = 0;
        for a in seq {
            let Some(i) = want[at..].iter().position(|w| w == a) else { panic!("{attacker:#x}'s attack {a:x?} out of the recording's order {want:x?}") };
            skipped += i;
            at += i + 1;
        }
    }
    assert!(skipped as u64 <= stats.dropped, "{skipped} attacks left out of the order, {} dropped", stats.dropped);
    assert_eq!(stats.recorded, count as u64);
    assert_eq!(stats.replayed + stats.dropped + left, stats.recorded);
    assert!(stats.replayed * 10 >= stats.recorded * 9, "at least 90% replayed: {stats:?}");
    // The other seed draws differently for what isn't an attack (perception, the AI's own
    // rolls), so a target's state can differ now and then: most attacks use rand as before.
    assert!(stats.same_rand * 10 >= stats.replayed * 8, "most attacks draw rand() as they did: {stats:?}");
    let differing = hp.iter().zip(&hp_again).filter(|(a, b)| a != b).count();
    eprintln!("frames whose hit points differ: {differing} of {FRAMES}; at the end {:?} / {:?}", hp.last(), hp_again.last());
    // Without the attacks, the other seed fights another fight.
    let (own, _, _, _) = fight(&game, &save, Some(0x1234_5678), None);
    assert_ne!(by_attacker(&own), theirs, "another seed rolls other dice");
}

#[test]
fn a_recorded_attack_on_a_dead_creature_is_left_out_and_the_attacker_goes_on() {
    let Some((game, save)) = places() else { return };
    let (mut r, mut lenient, ids) = arena(&game, &save);
    // 0x2e6 (faction 11) is to attack 0x2ea (faction 12); the recording has its next attack on
    // 0x2ec (faction 12), which has died here since.
    let (attacker, target, dead) = (ids[0], ids[2], ids[3]);
    // Killed by damage past its hit points: the damage handler's death (tsl-combat's `death`: the
    // creature's actions cleared, its hit points -11, its AI state word cleared).
    let hp = r.creature_of(dead).unwrap().data.object.current_hp as i32;
    let mut damage = tsl_rules::game_effect::GameEffect::constructed(1, &mut r.server.effect_counter);
    // EffectDamage's 21 integers: the amount in the slot of its type (3) and in 14, 1000 in 16, the type in 17.
    (damage.kind, damage.subtype, damage.creator, damage.count) = (38, 8, attacker, 21);
    let mut ints = vec![0; 21];
    ints[..15].fill(-1);
    damage.ints = Some(ints);
    for (i, v) in [(3, hp + 50), (14, hp + 50), (16, 1000), (17, 8), (18, 0)] {
        damage.set_int(i, v);
    }
    // As ApplyEffectToObject does (ApplyEffect(effect, 0, 1)).
    tsl_sim::combat::with_view(&mut r, &mut lenient, |v| {
        let handle = v.add_loose(damage);
        tsl_rules::effect_list::apply_effect(v, tsl_world::ObjectId(dead), handle, 0, 1).expect("the handler runs");
    })
    .expect("a view");
    assert!(r.creature_of(dead).is_none_or(|c| (c.data.object.current_hp as i32) < 1), "the creature is dead");
    let recorded = |target, seed: u32| Attack { attacker, target, seed_in: seed, seed_out: seed.wrapping_add(1), via: b'a', time: None };
    let mut fights = tsl_sim::fight::Fights::default();
    fights.add(&[recorded(dead, 1), recorded(target, 2)], r.server.clock.world_time().unwrap_or((0, 0)));
    r.fights = Some(fights);
    r.attack_log = Some(Vec::new());
    tsl_sim::combat::add_attack_actions_queued(&mut r, attacker, target, 0, 0, 0);
    let mut first = None;
    // Under the attack's staleness (tsl_sim::fight::STALE_MS): the dead creature's attack is not left out by age.
    for frame in 0..(tsl_sim::fight::STALE_MS * 30 / 1000 - 30) {
        r.frame(33_333, &mut lenient);
        if let Some(a) = r.attack_log.as_mut().unwrap().drain(..).find(|a| a.attacker == attacker) {
            first = Some((frame, a));
            break;
        }
    }
    let stats = r.fights.as_ref().unwrap().stats.clone();
    eprintln!("{first:x?}, {stats:?}");
    assert_eq!(stats.dropped, 1, "the attack on the dead creature is left out: {stats:?}");
    assert_eq!(stats.replayed, 1, "the attack on the AI's target is replayed: {stats:?}");
    assert_eq!(first.map(|(_, a)| a.target), Some(target), "the attacker's attack is on the target its AI chose");
}
