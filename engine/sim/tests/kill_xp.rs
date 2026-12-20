//! A kill's experience in the simulation (kill_xp.rs; and through tsl-party's
//! `kill_xp`; "Kill experience in tsl-sim"): the 231TEL test save (a COPY of it, in the
//! temporary folder: the test saves are read only), its hostile cannok killed by the party's
//! fight, and the cases the engine gives nothing for. Needs the install and the save (skipped without).
//!
//! The expected amounts are worked out here from the 2DAs and the game's formula, not by the code under
//! test: xptable.2da's row (the first player's level - 1) and column (the creature's rating + 1) times
//! npc.2da row 13's PercentXP / 100, times 1 + the members x row 14's PercentXP / 100 when that is
//! above 0, rounded up.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use tsl_formats::ResType;
use tsl_nwscript::commands::factions;
use tsl_nwscript::vm::Value;
use tsl_sim::kill_xp;
use tsl_sim::party_world::Call;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;
use tsl_world::c2da::C2da;

fn game_dir() -> PathBuf {
    std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into())
}

/// The 231TEL save copied into the temporary folder once; None without the install or the save.
fn save_copy() -> Option<&'static Path> {
    static COPY: OnceLock<Option<PathBuf>> = OnceLock::new();
    COPY.get_or_init(|| {
        let from = std::env::var_os("TSL_TEST_SAVES").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }.into()).join("231TEL");
        if !game_dir().join("chitin.key").exists() || !from.is_dir() {
            eprintln!("no install or 231TEL save; skipped");
            return None;
        }
        let to = std::env::temp_dir().join("tsl-kill-xp-231TEL");
        std::fs::create_dir_all(&to).ok()?;
        for entry in std::fs::read_dir(&from).ok()? {
            let entry = entry.ok()?;
            let target = to.join(entry.file_name());
            let size = entry.metadata().ok()?.len();
            if target.metadata().map(|m| m.len()).ok() != Some(size) {
                // Written to a name of its own and renamed, so a second test process never reads half a file.
                let part = to.join(format!("{}.{}.part", entry.file_name().to_string_lossy(), std::process::id()));
                std::fs::copy(entry.path(), &part).ok()?;
                std::fs::rename(&part, &target).ok()?;
            }
        }
        Some(to)
    })
    .as_deref()
}

/// The save loaded as a session loads it: the party, the leader; the cannok's id.
fn world() -> Option<(Runner, Lenient, u32)> {
    let save = save_copy()?;
    let game = game_dir();
    let server = Server::load_save(&game, save).unwrap();
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(server, defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    r.queue_load_events();
    r.run_due_events(&mut lenient);
    tsl_sim::load::leader_change_begins(&mut r);
    tsl_sim::load::leader_set(&mut r);
    assert!(r.server.party.creatures.len() >= 3, "the save's party: {:x?}", r.server.party.creatures);
    // The save's player is level 29, where xptable.2da is flat across the ratings; level 3 (3,000 xp) is not.
    let player = r.server.party.creatures[0];
    set_creature(&mut r, player, |c| c.stats.experience = 3000);
    let area = r.server.area.as_ref().unwrap();
    let foe = area.list.iter().find(|id| area.creature(**id).is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(b"cannok"))).expect("a cannok").0;
    Some((r, lenient, foe))
}

fn table(r: &Runner, name: &str) -> C2da {
    C2da::load(&r.server.resman.read(name, ResType(2017)).unwrap().unwrap()).unwrap()
}

fn xp_of(r: &Runner, id: u32) -> u32 {
    r.creature_of(id).unwrap().data.stats.experience
}

fn set_creature(r: &mut Runner, id: u32, f: impl FnOnce(&mut tsl_world::Creature)) {
    let Some(tsl_sim::area::Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(id)) else { panic!("no creature {id:#x}") };
    f(&mut c.data);
}

fn kill_lines(r: &Runner) -> Vec<String> {
    r.server.party.calls.iter().filter_map(|c| if let Call::Kill { line, .. } = c { Some(line.clone()) } else { None }).collect()
}

/// The amount the game's formula gives for a creature of `rating` when the first player has `player_xp`:
/// and scaling, worked from the tables.
fn expected_amount(r: &Runner, player_xp: u32, rating: i32) -> i32 {
    // The level the experience reaches (KOTOR's table: level n at 500 n (n - 1)).
    let level = (1..=50).rev().find(|&n| 500 * n * (n - 1) <= player_xp as i64).unwrap();
    let xptable = table(r, "xptable");
    let npc = table(r, "npc");
    let row = (level - 1).min(30) as i32;
    let column = (rating + 1).min(31);
    let cell = xptable.float_entry_at(row, column).0;
    let percent = npc.float_entry(13, b"PercentXP").0;
    let mut xp = (percent as f64 / 100.0 * cell as f64) as f32;
    let share = npc.int_entry(14, b"PercentXP").0.unwrap_or(0);
    if share > 0 {
        let members = r.server.party.table.as_ref().map_or(0, |t| t.members.len()) as f64;
        let scale = (members * (share as f64 / 100.0) + 1.0) as f32;
        xp = (xp as f64 * scale as f64) as f32;
    }
    eprintln!("expected: level {level}, xptable[{row}][{column}] = {cell}, row 13 {percent}%, share {share}% -> {xp}");
    (xp as f64).ceil() as i32
}

/// The factions the NPC factions hate (reputation of the creature's faction toward the player's 10 or less) and the ones they don't.
fn factions_of(r: &Runner) -> (u32, u32) {
    let rep = |f: u32| factions::npc_reputation(&r.server.factions, f as i32, 0).unwrap();
    let hostile = (1..=r.server.factions.count as u32).find(|&f| rep(f) <= 10).expect("a hostile faction");
    let friendly = (1..=r.server.factions.count as u32).find(|&f| rep(f) > 10).expect("a friendly faction");
    (hostile, friendly)
}

/// The cannok (hostile in the save) 1.2 m from the player, attacking it, with `hp` hit points; the party kills it.
fn fight(r: &mut Runner, lenient: &mut Lenient, foe: u32, hp: u32) -> bool {
    let party = r.server.party.creatures.clone();
    let at = r.server.area.as_ref().unwrap().creature(ObjectId(party[0])).unwrap().data.object.position.map(f32::from_bits);
    set_creature(r, foe, |c| c.object.current_hp = hp);
    r.set_position(foe, [at[0] + 1.2, at[1], at[2]]);
    assert_eq!(r.action_call(foe, "ActionAttack", &[Value::Object(party[0]), Value::Int(0)], None), tsl_sim::actions::Called::Done);
    for _ in 0..30 * 40 {
        r.frame(33_333, lenient);
        if kill_lines(r).iter().any(|l| l.contains("cannok")) {
            return true;
        }
    }
    false
}

#[test]
fn a_hostile_the_party_kills_gives_the_tables_experience() {
    let Some((mut r, mut lenient, foe)) = world() else { return };
    let party = r.server.party.creatures.clone();
    let before: Vec<u32> = party.iter().map(|&m| xp_of(&r, m)).collect();
    let player_xp = before[0];
    let rating = f32::from_bits(r.creature_of(foe).unwrap().data.stats.challenge_rating) as i32;
    let faction = r.creature_of(foe).unwrap().data.stats.faction;
    let (hostile, _) = factions_of(&r);
    eprintln!("the cannok: faction {faction}, rating {rating}, multiplier set {}; the player has {player_xp} xp", r.creature_of(foe).unwrap().data.multiplier_set);
    set_creature(&mut r, foe, |c| c.multiplier_set = 0);
    assert!(fight(&mut r, &mut lenient, foe, 20), "the cannok died in 40 s");
    let lines = kill_lines(&r);
    eprintln!("{}", lines.join("\n"));
    assert_eq!(lines.len(), 1, "one kill, one line: {lines:?}");
    let want = expected_amount(&r, player_xp, rating);
    assert!(want > 0, "the table gives something for a rating {rating} creature at this level");
    // The client's note,.
    let notes: Vec<_> = r.server.client_notes.iter().filter(|n| n.0 == tsl_combat::client_id(foe)).collect();
    assert_eq!(notes.as_slice(), &[&(tsl_combat::client_id(foe), 3u8, want)], "the client's note carries the amount");
    // The death handler joined the creature to the player's faction afterwards, as the engine does: the test above
    // read it before (a creature already of that faction would have given nothing).
    assert_eq!(r.creature_of(foe).unwrap().data.stats.faction, 0, "joined the first faction after the call");
    assert!(faction == hostile || factions::npc_reputation(&r.server.factions, faction as i32, 0).unwrap() <= 10);
    // The party's share: each member took the amount (the first player's PercentXP row is row 13's).
    let npc = table(&r, "npc");
    let all = npc.float_entry(13, b"PercentXP").0;
    for (i, &m) in party.iter().enumerate() {
        let rise = xp_of(&r, m) - before[i];
        eprintln!("member {m:#x}: {} -> {} (+{rise})", before[i], xp_of(&r, m));
        assert!(rise > 0, "{m:#x} took experience");
    }
    // The first player is no NPC: only row 13's scale applies to what it is given.
    assert_eq!(all, 100.0, "npc.2da's row 13 is the install's 100%");
    assert_eq!(xp_of(&r, party[0]) - player_xp, want as u32, "the first player took the table's amount");
    // The message to the recipient (the killer, here a party member, or the player's creature), CC kind 4.
    let told: Vec<_> = r.server.party.calls.iter().filter_map(|c| if let Call::KillMessage { recipient, creature, xp } = c { Some((*recipient, *creature, *xp)) } else { None }).collect();
    eprintln!("messages: {told:x?}");
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].1, foe);
    assert!(party.contains(&told[0].0), "told to the killer, a party member");
}

#[test]
fn a_creature_the_npc_factions_do_not_hate_gives_none() {
    let Some((mut r, _lenient, foe)) = world() else { return };
    let (_, friendly) = factions_of(&r);
    let before: Vec<u32> = r.server.party.creatures.iter().map(|&m| xp_of(&r, m)).collect();
    set_creature(&mut r, foe, |c| c.stats.faction = friendly);
    let killer = r.server.party.creatures[1];
    kill_xp::award(&mut r, foe, friendly, killer);
    let after: Vec<u32> = r.server.party.creatures.iter().map(|&m| xp_of(&r, m)).collect();
    assert_eq!(before, after, "no experience for a creature of friendly faction {friendly}");
    assert!(r.server.client_notes.is_empty(), "no note");
    let lines = kill_lines(&r);
    eprintln!("{}", lines.join("\n"));
    assert!(lines[0].contains("not an enemy"), "{lines:?}");
}

#[test]
fn a_party_member_and_the_player_give_none() {
    let Some((mut r, _lenient, _)) = world() else { return };
    let party = r.server.party.creatures.clone();
    let before: Vec<u32> = party.iter().map(|&m| xp_of(&r, m)).collect();
    let (hostile, _) = factions_of(&r);
    // A member (a hostile faction would pass the reputation test, so it is the party table that refuses) ...
    kill_xp::award(&mut r, party[1], hostile, party[0]);
    // ... and the creature with the PC flag.
    kill_xp::award(&mut r, party[0], hostile, party[1]);
    let after: Vec<u32> = party.iter().map(|&m| xp_of(&r, m)).collect();
    assert_eq!(before, after);
    assert!(r.server.client_notes.is_empty());
    let lines = kill_lines(&r);
    eprintln!("{}", lines.join("\n"));
    assert!(lines[0].contains("a party member"), "{lines:?}");
    assert!(lines[1].contains("PC flag"), "{lines:?}");
}

#[test]
fn a_kill_by_a_creature_outside_the_party_still_gives_experience() {
    // the engine has no rule about who killed it: the killer only picks who the message is told to.
    let Some((mut r, _lenient, foe)) = world() else { return };
    let party = r.server.party.creatures.clone();
    let player_xp = xp_of(&r, party[0]);
    let rating = f32::from_bits(r.creature_of(foe).unwrap().data.stats.challenge_rating) as i32;
    let (hostile, _) = factions_of(&r);
    // Another hostile creature (the cannok's faction) as the killer: not the player's faction, so no message goes to the player.
    set_creature(&mut r, foe, |c| c.multiplier_set = 0);
    let area = r.server.area.as_ref().unwrap();
    let other = area.list.iter().map(|o| o.0).find(|&id| id != foe && area.creature(ObjectId(id)).is_some_and(|c| !party.contains(&id) && c.data.stats.faction == hostile)).expect("another hostile creature");
    kill_xp::award(&mut r, foe, hostile, other);
    let lines = kill_lines(&r);
    eprintln!("{}", lines.join("\n"));
    let want = expected_amount(&r, player_xp, rating);
    assert!(r.server.client_notes.iter().any(|n| n.0 == tsl_combat::client_id(foe) && n.1 == 3 && n.2 == want), "the note {want}: {:?}", r.server.client_notes);
    assert!(xp_of(&r, party[0]) > player_xp);
    assert!(!r.server.party.calls.iter().any(|c| matches!(c, Call::KillMessage { .. })), "the message to a hostile killer's faction does not reach the player");
    assert!(lines[0].contains("not delivered"), "{lines:?}");
}

#[test]
fn a_scaled_creature_takes_the_autobalance_rating() {
    let Some((r, _lenient, foe)) = world() else { return };
    let party = r.server.party.creatures.clone();
    let player_xp = xp_of(&r, party[0]);
    let (hostile, _) = factions_of(&r);
    let autobalance = table(&r, "autobalance");
    let (set, crmod) = (1..autobalance.rows()).find_map(|row| autobalance.int_entry(row, b"CRMod").0.filter(|&m| m != 0).map(|m| (row, m))).expect("an autobalance row with a CRMod");
    // MultiplierSet and PCLevelAtSpawn: the rating is the level at spawn plus the row's CRMod, at least 0.
    for spawn in [0u8, 4, 9] {
        let rating = (spawn.max(1) as i32 + crmod).max(0);
        let mut again = world().unwrap();
        set_creature(&mut again.0, foe, |c| {
            c.multiplier_set = set as u8;
            c.pc_level_at_spawn = spawn;
        });
        kill_xp::award(&mut again.0, foe, hostile, party[1]);
        let want = expected_amount(&again.0, player_xp, rating);
        let notes: Vec<_> = again.0.server.client_notes.iter().map(|n| n.2).collect();
        eprintln!("set {set} (CRMod {crmod}), level at spawn {spawn}: rating {rating} -> {want}; {}", kill_lines(&again.0).join(" | "));
        assert_eq!(notes, vec![want], "the autobalance rating {rating}");
    }
}

/// `EffectDeath` applied through `ApplyEffectToObject` (the script's way, not an attack): the death effect's handler
/// is the same one, and its call of comes when the effect's third integer is 0.
fn script_death(r: &mut Runner, caller: u32, victim: u32, third: i32) {
    use tsl_sim::script::Lenient;
    let mut observer = Lenient::new(&r.scripts.defs);
    let effect = match tsl_sim::script_ai::answer(r, &mut observer, caller, "EffectDeath", &[Value::Int(0), Value::Int(1), Value::Int(third)]) {
        Some(tsl_sim::script::Answer::Push(v)) => v.into_iter().next().unwrap(),
        other => panic!("EffectDeath: {other:?}"),
    };
    let done = tsl_sim::script_ai::answer(r, &mut observer, caller, "ApplyEffectToObject", &[Value::Int(0), effect, Value::Object(victim), Value::Float(0.0)]);
    assert!(matches!(done, Some(tsl_sim::script::Answer::Push(_))), "ApplyEffectToObject: {done:?}");
}

#[test]
fn a_script_s_death_effect_gives_the_experience_game_gives() {
    let Some((mut r, _lenient, foe)) = world() else { return };
    let party = r.server.party.creatures.clone();
    let player_xp = xp_of(&r, party[0]);
    let rating = f32::from_bits(r.creature_of(foe).unwrap().data.stats.challenge_rating) as i32;
    set_creature(&mut r, foe, |c| c.multiplier_set = 0);
    script_death(&mut r, party[1], foe, 0);
    assert_eq!(r.creature_of(foe).unwrap().data.object.current_hp as i32, -11, "dead");
    let lines = kill_lines(&r);
    eprintln!("{}", lines.join("\n"));
    assert_eq!(lines.len(), 1, "{lines:?}");
    let want = expected_amount(&r, player_xp, rating);
    assert_eq!(xp_of(&r, party[0]) - player_xp, want as u32);
}

#[test]
fn a_death_effect_with_its_third_integer_set_gives_none() {
    let Some((mut r, _lenient, foe)) = world() else { return };
    let party = r.server.party.creatures.clone();
    let before: Vec<u32> = party.iter().map(|&m| xp_of(&r, m)).collect();
    script_death(&mut r, party[1], foe, 1);
    assert_eq!(r.creature_of(foe).unwrap().data.object.current_hp as i32, -11, "dead");
    assert!(kill_lines(&r).is_empty());
    assert_eq!(before, party.iter().map(|&m| xp_of(&r, m)).collect::<Vec<_>>());
}

#[test]
fn two_creatures_killed_at_once_each_give_their_own() {
    let Some((mut r, _lenient, foe)) = world() else { return };
    let party = r.server.party.creatures.clone();
    let area = r.server.area.as_ref().unwrap();
    let (hostile, _) = factions_of(&r);
    let other = area.list.iter().map(|o| o.0).find(|&id| id != foe && area.creature(ObjectId(id)).is_some_and(|c| !party.contains(&id) && c.data.stats.faction == hostile && c.data.object.current_hp > 0)).expect("another hostile creature");
    set_creature(&mut r, foe, |c| c.multiplier_set = 0);
    set_creature(&mut r, other, |c| c.multiplier_set = 0);
    let player_xp = xp_of(&r, party[0]);
    let (r1, r2) = (f32::from_bits(r.creature_of(foe).unwrap().data.stats.challenge_rating) as i32, f32::from_bits(r.creature_of(other).unwrap().data.stats.challenge_rating) as i32);
    script_death(&mut r, party[1], foe, 0);
    script_death(&mut r, party[1], other, 0);
    let lines = kill_lines(&r);
    eprintln!("{}", lines.join("\n"));
    assert_eq!(lines.len(), 2);
    let want = expected_amount(&r, player_xp, r1) + expected_amount(&r, player_xp, r2);
    assert_eq!(xp_of(&r, party[0]) - player_xp, want as u32, "ratings {r1} and {r2}");
}

#[test]
fn a_creature_of_rating_zero_takes_the_first_column() {
    let Some((mut r, _lenient, foe)) = world() else { return };
    let party = r.server.party.creatures.clone();
    let player_xp = xp_of(&r, party[0]);
    set_creature(&mut r, foe, |c| {
        c.multiplier_set = 0;
        c.stats.challenge_rating = 0f32.to_bits();
    });
    script_death(&mut r, party[1], foe, 0);
    let want = expected_amount(&r, player_xp, 0);
    eprintln!("{}", kill_lines(&r).join("\n"));
    assert_eq!(xp_of(&r, party[0]) - player_xp, want as u32);
}
