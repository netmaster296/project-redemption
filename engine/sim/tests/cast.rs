//! A cast in the simulation: ActionUseTalentOnObject with a Force power puts a
//! spell action in the caster's round; the combat action turns it into the cast's nodes; the
//! cast action conjures, pays and sends the impact; AI event 8 runs k_sp1_generic as the caster
//! whose effects land on the target (needs the install and the arena save; skipped without
//! them).

use std::collections::BTreeMap;
use std::path::PathBuf;

use tsl_combat::cast::field as spell_field;
use tsl_nwscript::vm::{Value, VmError};
use tsl_sim::script::{Answer, ENGINE_TALENT, Engine, Lenient, Observer, RunInfo, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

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

/// Lenient, recording the scripts that ran (with their object) and the calls made.
struct Recorder {
    lenient: Lenient,
    runs: Vec<(String, u32)>,
    calls: BTreeMap<String, u64>,
    answers: Vec<(String, Vec<Value>)>,
}

impl Observer for Recorder {
    fn run_started(&mut self, run: &RunInfo) {
        self.runs.push((run.script.clone(), run.self_object));
    }
    fn run_ended(&mut self, _run: &RunInfo, _result: &Result<(), VmError>) {}
    fn call(&mut self, routine: u16, name: &str, args: &[Value], ours: Answer) -> Answer {
        *self.calls.entry(name.to_string()).or_default() += 1;
        if let Answer::Push(v) = &ours
            && matches!(name, "GetSpellId" | "GetSpellTargetObject" | "GetSpellSaveDC" | "ResistForce")
        {
            self.answers.push((name.to_string(), v.clone()));
        }
        self.lenient.call(routine, name, args, ours)
    }
}

/// The power cast (TSL_CAST_POWER overrides): Force Choke, a single target's power whose
/// k_sp1_generic branch asks ResistForce and GetSpellSaveDC and applies damage. (Lightning, 35,
/// finds its targets with GetFirstObjectInShape, which the simulation doesn't model yet.)
fn power() -> i32 {
    std::env::var("TSL_CAST_POWER").ok().and_then(|v| v.parse().ok()).unwrap_or(CHOKE)
}

const CHOKE: i32 = 9;

#[test]
fn a_force_power_runs_its_script_and_lands_its_effects() {
    cast(power());
}

/// Lightning (35) finds its targets with GetFirstObjectInShape (a spell cone from the caster).
#[test]
fn lightning_finds_its_targets_with_the_shape_search() {
    if let Some(calls) = cast(35) {
        assert!(calls.get("GetFirstObjectInShape").copied().unwrap_or(0) > 0, "the shape search ran: {calls:?}");
    }
}

/// The party save (301NAR-party; TSL_PARTY_SAVE overrides): the Exile casts, the creature the
/// save holds, not one the arena spawned.
fn party_places() -> Option<(PathBuf, PathBuf)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_PARTY_SAVE", "__REDEMPTION_TEST_SAVES__/301NAR-party");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or party save; skipped");
        return None;
    }
    Some((game, save))
}

/// The same cast from the party save's player: the standalone path (AddCastSpellActions from a script
/// and from the round, AIActionCastSpell, the impact, k_sp1_generic) on a creature loaded from a
/// real save, the one the runtime spell_casts shadow compares with the game.
#[test]
fn the_party_saves_exile_casts_a_force_power() {
    if let Some(calls) = cast_from(party_places(), power()) {
        assert!(calls.get("GetSpellId").copied().unwrap_or(0) > 0, "the impact script asked for the spell: {calls:?}");
    }
}

fn cast(power: i32) -> Option<BTreeMap<String, u64>> {
    cast_from(places(), power)
}

#[test]
fn a_cast_at_a_target_that_moved_keeps_the_point_its_action_carried() {
    let Some(mut s) = scene(places()) else { return };
    let action = use_talent(&mut s, CHOKE);
    let then = action.position;
    // The target steps 1.5 m aside before the round turns the action into the cast's nodes.
    let moved = [f32::from_bits(then[0]), f32::from_bits(then[1]) + 1.5, f32::from_bits(then[2])];
    s.r.set_position(s.target, moved);
    for _ in 0..300 {
        s.r.frame(33_000, &mut s.rec);
        if let Some(n) = s.r.server.state(s.player).and_then(|st| st.actions.nodes.iter().find(|n| n.kind == 0xf)) {
            assert_eq!(n.object(5), s.target);
            assert_eq!([n.word(6), n.word(7), n.word(8)], then, "the cast node carries the round action's point, not the target's new one {moved:?}");
            return;
        }
    }
    panic!("the cast action was never queued");
}

/// The save loaded and its first events run; the player (the party's first creature) 4 m from
/// the nearest creature outside the party, which is made hostile and seen; Force points to spend.
struct Scene {
    r: Runner,
    rec: Recorder,
    player: u32,
    target: u32,
}

fn scene(where_: Option<(PathBuf, PathBuf)>) -> Option<Scene> {
    let (game, save) = where_?;
    let server = Server::load_save(&game, &save).unwrap();
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(server, defs);
    let mut rec = Recorder { lenient: Lenient::new(&r.scripts.defs), runs: Vec::new(), calls: BTreeMap::new(), answers: Vec::new() };
    r.queue_load_events();
    r.run_due_events(&mut rec);
    tsl_sim::load::leader_change_begins(&mut r);
    tsl_sim::load::leader_set(&mut r);
    let player = r.server.party.creatures[0];
    let party = r.server.party.creatures.clone();
    let area = r.server.area.as_ref().expect("an area");
    let at = r.creature_of(player).expect("the player").data.object.position.map(f32::from_bits);
    let mut others: Vec<(u32, f32)> = area
        .list
        .iter()
        .filter_map(|id| area.creature(*id).map(|c| (id.0, c.data.object.position.map(f32::from_bits), c.data.object.current_hp)))
        .filter(|(id, _, hp)| !party.contains(id) && *hp > 0)
        .map(|(id, p, _)| (id, (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2)))
        .collect();
    others.sort_by(|a, b| a.1.total_cmp(&b.1));
    let target = others.first().expect("a creature outside the party").0;
    // The target hostile, the player 4 m away with Force points to spend; the player sees the
    // target (its visible list's entry).
    if let Some(area) = r.server.area.as_mut()
        && let Some(tsl_sim::area::Thing::Creature(c)) = area.objects.get_mut(&ObjectId(target))
    {
        c.data.stats.faction = 1;
    }
    let target_at = r.creature_of(target).unwrap().data.object.position.map(f32::from_bits);
    r.set_position(player, [target_at[0] + 4.0, target_at[1], target_at[2]]);
    if let Some(area) = r.server.area.as_mut()
        && let Some(tsl_sim::area::Thing::Creature(c)) = area.objects.get_mut(&ObjectId(player))
    {
        c.data.stats.rules.current_force_points = 100;
    }
    r.server.state_mut(player).perception.add(target, true, true, 0, false);
    Some(Scene { r, rec, player, target })
}

/// ActionUseTalentOnObject(power, the target) from the player: the spell action it put in the
/// player's round (its arguments).
fn use_talent(s: &mut Scene, power: i32) -> tsl_combat::cast::CastParams {
    let h = s.r.new_engine(Engine::Talent { kind: 0, id: power, item: 0x7f00_0000, property: -1, class: 0, caster_level: 0xff, meta: 0xff });
    let called = s.r.action_call(s.player, "ActionUseTalentOnObject", &[Value::Engine(ENGINE_TALENT, h), Value::Object(s.target)], None);
    eprintln!("ActionUseTalentOnObject: {called:?}");
    let round = s.r.creature_of(s.player).unwrap().data.combat_round.actions.clone();
    let cast = round.iter().find(|a| a.kind == 9 && a.spell == power as u32).and_then(|a| a.cast);
    cast.unwrap_or_else(|| panic!("the spell action in the round: {round:?}"))
}

fn cast_from(where_: Option<(PathBuf, PathBuf)>, power: i32) -> Option<BTreeMap<String, u64>> {
    let mut s = scene(where_)?;
    let (player, target) = (s.player, s.target);
    let points = |r: &Runner| r.creature_of(player).unwrap().data.stats.rules.current_force_points;
    let effects = |r: &Runner| r.creature_of(target).unwrap().data.effects.len();
    let hp = |r: &Runner| r.creature_of(target).unwrap().data.object.current_hp as i32;
    let (points_before, effects_before, hp_before) = (points(&s.r), effects(&s.r), hp(&s.r));
    use_talent(&mut s, power);
    let Scene { mut r, mut rec, .. } = s;

    let mut cast_seen = false;
    for frame in 0..300 {
        r.frame(33_000, &mut rec);
        if r.server.state(player).is_some_and(|s| s.actions.nodes.iter().any(|n| n.kind == 0xf)) {
            cast_seen = true;
        }
        if frame % 30 == 0 {
            let s = r.server.state(player).unwrap();
            eprintln!("t={}s queue {:?} fp {} target hp {} effects {}", frame / 30, s.actions.nodes.iter().map(|n| n.kind).collect::<Vec<_>>(), points(&r), hp(&r), effects(&r));
        }
        if rec.runs.iter().any(|(s, o)| s == "k_sp1_generic" && *o == player) && frame > 60 {
            break;
        }
    }
    assert!(cast_seen, "the cast action was never queued");
    assert!(rec.runs.iter().any(|(s, o)| s == "k_sp1_generic" && *o == player), "k_sp1_generic never ran as the caster: {:?}", rec.runs.iter().rev().take(20).collect::<Vec<_>>());
    let spell = tsl_sim::combat::field(&r, player, spell_field::SPELL);
    assert_eq!(spell, power as u32, "the caster's spell field");
    assert_eq!(tsl_sim::combat::field(&r, player, spell_field::TARGET), target, "the caster's target field");
    eprintln!("answers {:?}", rec.answers);
    assert!(rec.answers.iter().any(|(n, v)| n == "GetSpellId" && v == &vec![Value::Int(power)]), "GetSpellId answered the power");
    assert!(points(&r) < points_before, "Force points paid: {points_before} -> {}", points(&r));
    assert!(rec.calls.get("ApplyEffectToObject").copied().unwrap_or(0) > 0, "the script applied its effects: {:?}", rec.calls);
    assert!(hp(&r) < hp_before || effects(&r) > effects_before, "the target took the power: hp {hp_before} -> {}, effects {effects_before} -> {}", hp(&r), effects(&r));
    Some(rec.calls)
}
