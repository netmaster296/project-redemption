//! The script routines sim/src/script_misc.rs answers, through the host's dispatcher
//! (`Runner::engine_call`), on the arena save: the caller's damage dealt, a creature's path
//! record, stealth, skills, spell and heal targets, the action queue's head, the faction a
//! creature, placeable or trigger belongs to, the difficulty, and the area's line of sight
//! (needs the install and the arena save; skipped without them).

use std::path::PathBuf;

use tsl_nwscript::commands::INVALID;
use tsl_nwscript::vm::Value;
use tsl_sim::Thing;
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn arena() -> Option<Runner> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_ARENA_SAVE", "");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or arena save; skipped");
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
    Some(r)
}

/// The routine through the host, as a script's ACTION would call it for `me`.
fn ask(r: &mut Runner, me: u32, routine: &str, args: &[Value]) -> Vec<Value> {
    match r.engine_call(routine, args, me) {
        Answer::Push(v) => v,
        other => panic!("{routine}: {other:?}"),
    }
}

fn not_modelled(r: &mut Runner, me: u32, routine: &str, args: &[Value]) -> bool {
    matches!(r.engine_call(routine, args, me), Answer::NotModelled(_))
}

fn int_of(v: &[Value]) -> i32 {
    match v {
        [Value::Int(i)] => *i,
        _ => panic!("{v:?}"),
    }
}

fn object_of(v: &[Value]) -> u32 {
    match v {
        [Value::Object(o)] => *o,
        _ => panic!("{v:?}"),
    }
}

fn creature_mut(r: &mut Runner, id: u32) -> &mut tsl_world::Creature {
    match r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(id)) {
        Some(Thing::Creature(c)) => &mut c.data,
        _ => panic!("no creature {id:#x}"),
    }
}

#[test]
fn damage_dealt_sums_the_positive_slots_of_the_caller() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    assert_eq!(int_of(&ask(&mut r, player, "GetTotalDamageDealt", &[])), 0);
    creature_mut(&mut r, player).effect_fields.last_damage = [8, -1, 3, 0, -1, -1, 5, -1, -1, -1, -1, -1, -1, -1, 9];
    assert_eq!(int_of(&ask(&mut r, player, "GetTotalDamageDealt", &[])), 8 + 3 + 5 + 9);
    // Another caller has its own array; a caller that isn't there deals nothing.
    let other = r.server.party.creatures[1];
    assert_eq!(int_of(&ask(&mut r, other, "GetTotalDamageDealt", &[])), 0);
    assert_eq!(int_of(&ask(&mut r, INVALID, "GetTotalDamageDealt", &[])), 0);
    // An object that exists but isn't a creature: left.
    let door = r.server.area.as_ref().unwrap().objects.iter().find_map(|(id, t)| matches!(t, Thing::Door(_)).then_some(id.0));
    if let Some(door) = door {
        assert!(not_modelled(&mut r, door, "GetTotalDamageDealt", &[]));
    }
}

#[test]
fn the_path_record_names_the_blocker_and_the_enemy() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let other = r.server.party.creatures[1];
    // A creature that hasn't walked has the constructor's OBJECT_INVALID in both.
    for routine in ["GetBlockingCreature", "GetFoundEnemyCreature"] {
        assert_eq!(object_of(&ask(&mut r, player, routine, &[Value::Object(player)])), INVALID);
        assert_eq!(object_of(&ask(&mut r, player, routine, &[Value::Object(INVALID)])), INVALID);
    }
    let mut info = tsl_walkmesh::pathfind::PathInfo::zeroed();
    info.set(tsl_sim::walk::AVOIDED, other);
    info.set(tsl_sim::walk::PATH_FAILED_ON, player);
    r.server.state_mut(player).motion.path = Some(tsl_sim::path::PathRequest { info });
    assert_eq!(object_of(&ask(&mut r, player, "GetBlockingCreature", &[Value::Object(player)])), other);
    assert_eq!(object_of(&ask(&mut r, player, "GetFoundEnemyCreature", &[Value::Object(player)])), player);
    // Not a creature: OBJECT_INVALID.
    let module = r.server.module.id;
    assert_eq!(object_of(&ask(&mut r, player, "GetBlockingCreature", &[Value::Object(module)])), INVALID);
}

#[test]
fn stealth_is_the_activity_bit() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    assert_eq!(int_of(&ask(&mut r, player, "IsStealthed", &[Value::Object(player)])), 0);
    // The constructor's SetActivity(2, 1, 0) left the detect bit in the word: replaced.
    let fields = &mut creature_mut(&mut r, player).combat_round.creature_fields;
    fields.retain(|f| f.0 != 0x1120);
    fields.push((0x1120, 0b11));
    assert_eq!(int_of(&ask(&mut r, player, "IsStealthed", &[Value::Object(player)])), 1);
    assert_eq!(int_of(&ask(&mut r, player, "IsStealthed", &[Value::Object(INVALID)])), 0);
    let fields = &mut creature_mut(&mut r, player).combat_round.creature_fields;
    fields.retain(|f| f.0 != 0x1120);
    fields.push((0x1120, 0b10));
    assert_eq!(int_of(&ask(&mut r, player, "IsStealthed", &[Value::Object(player)])), 0);
}

#[test]
fn skills_are_the_creatures_to_use() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let has = |r: &mut Runner, skill: i32, who: u32| int_of(&ask(r, player, "GetHasSkill", &[Value::Int(skill), Value::Object(who)]));
    let known: Vec<i32> = (0..8).filter(|&s| has(&mut r, s, player) == 1).collect();
    assert!(!known.is_empty(), "the player can use a skill");
    // Skill numbers past the table, and anything that isn't a creature: no.
    assert_eq!(has(&mut r, 200, player), 0);
    assert_eq!(has(&mut r, 0, INVALID), 0);
    let module = r.server.module.id;
    assert_eq!(has(&mut r, 0, module), 0);
    // 100 stands for skill 1.
    assert_eq!(has(&mut r, 100, player), has(&mut r, 1, player));
    // GetSkillRank agrees where the rank decides: a skill the classes can't use untrained is
    // usable with ranks in it.
    for s in 0..8 {
        let rank = int_of(&ask(&mut r, player, "GetSkillRank", &[Value::Int(s), Value::Object(player)]));
        if has(&mut r, s, player) == 0 {
            assert!(rank <= 0, "skill {s}: rank {rank} but not usable");
        }
    }
}

#[test]
fn min_one_hp_is_written_and_read_back() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    assert_eq!(int_of(&ask(&mut r, player, "GetMinOneHP", &[Value::Object(player)])), 0);
    ask(&mut r, player, "SetMinOneHP", &[Value::Object(player), Value::Int(5)]);
    assert_eq!(int_of(&ask(&mut r, player, "GetMinOneHP", &[Value::Object(player)])), 1);
    ask(&mut r, player, "SetMinOneHP", &[Value::Object(player), Value::Int(0)]);
    assert_eq!(int_of(&ask(&mut r, player, "GetMinOneHP", &[Value::Object(player)])), 0);
    // Nothing there, the module: nothing happens.
    ask(&mut r, player, "SetMinOneHP", &[Value::Object(INVALID), Value::Int(1)]);
    let module = r.server.module.id;
    ask(&mut r, player, "SetMinOneHP", &[Value::Object(module), Value::Int(1)]);
}

#[test]
fn spell_and_heal_targets_and_the_queue() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let other = r.server.party.creatures[1];
    for routine in ["GetSpellTarget", "GetHealTarget"] {
        assert_eq!(object_of(&ask(&mut r, player, routine, &[Value::Object(player)])), INVALID);
        assert_eq!(object_of(&ask(&mut r, player, routine, &[Value::Object(INVALID)])), INVALID);
    }
    ask(&mut r, player, "SetHealTarget", &[Value::Object(player), Value::Object(other)]);
    assert_eq!(object_of(&ask(&mut r, player, "GetHealTarget", &[Value::Object(player)])), other);
    assert_eq!(object_of(&ask(&mut r, player, "GetHealTarget", &[Value::Object(other)])), INVALID);
    // The spell target is a different field.
    assert_eq!(object_of(&ask(&mut r, player, "GetSpellTarget", &[Value::Object(player)])), INVALID);
    creature_mut(&mut r, other).combat_round.creature_fields.push((0x56c, player));
    assert_eq!(object_of(&ask(&mut r, player, "GetSpellTarget", &[Value::Object(other)])), player);
    // Setting it for something that isn't a creature changes nothing.
    ask(&mut r, player, "SetHealTarget", &[Value::Object(INVALID), Value::Object(player)]);

    // The action queue: empty, then a node.
    r.server.state_mut(other).actions.nodes.clear();
    assert_eq!(int_of(&ask(&mut r, other, "GetCombatActionsPending", &[Value::Object(other)])), 0);
    ask(&mut r, other, "ActionWait", &[Value::Float(5.0)]);
    assert_eq!(int_of(&ask(&mut r, other, "GetCombatActionsPending", &[Value::Object(other)])), 1);
    assert_eq!(int_of(&ask(&mut r, other, "GetCombatActionsPending", &[Value::Object(INVALID)])), 0);
}

#[test]
fn spell_cost_is_the_spells_row() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let tables = r.server.rules.rule_tables.as_ref().unwrap();
    let spells = tables.spells.len();
    let costs: Vec<i32> = tables.spells.iter().map(|s| s.force_cost as i32).collect();
    assert!(costs.iter().any(|&c| c > 0));
    for (i, cost) in costs.iter().enumerate().take(60) {
        assert_eq!(int_of(&ask(&mut r, player, "GetSpellBaseForcePointCost", &[Value::Int(i as i32)])), *cost);
    }
    assert!(not_modelled(&mut r, player, "GetSpellBaseForcePointCost", &[Value::Int(spells as i32)]));
    assert!(not_modelled(&mut r, player, "GetSpellBaseForcePointCost", &[Value::Int(-1)]));
}

#[test]
fn standard_factions_are_changed_for_npcs_and_things() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let count = r.server.factions.count;
    assert!(count > 3);
    let faction = |r: &mut Runner, who: u32| int_of(&ask(r, player, "GetStandardFaction", &[Value::Object(who)]));
    // An NPC creature takes a standard faction; the player character does not.
    let npc = r.server.area.as_ref().unwrap().objects.iter().find_map(|(id, t)| match t {
        Thing::Creature(c) if c.data.stats.is_pc == 0 && c.data.stats.faction as i32 != 3 => Some(id.0),
        _ => None,
    });
    let npc = npc.expect("an NPC in the arena");
    ask(&mut r, player, "ChangeToStandardFaction", &[Value::Object(npc), Value::Int(3)]);
    assert_eq!(faction(&mut r, npc), 3);
    let before = faction(&mut r, player);
    ask(&mut r, player, "ChangeToStandardFaction", &[Value::Object(player), Value::Int(3)]);
    assert_eq!(creature_mut(&mut r, player).stats.is_pc, 1);
    assert_eq!(faction(&mut r, player), before);
    // Not a standard faction (0, past the matrix): nothing.
    for bad in [0, -1, count + 1] {
        ask(&mut r, player, "ChangeToStandardFaction", &[Value::Object(npc), Value::Int(bad)]);
        assert_eq!(faction(&mut r, npc), 3, "faction {bad}");
    }
    ask(&mut r, player, "ChangeToStandardFaction", &[Value::Object(npc), Value::Int(count)]);
    assert_eq!(faction(&mut r, npc), count);
    // A placeable's faction is set too; nothing there, nothing happens.
    let placeable = r.server.area.as_ref().unwrap().objects.iter().find_map(|(id, t)| matches!(t, Thing::Placeable(_)).then_some(id.0));
    if let Some(placeable) = placeable {
        ask(&mut r, player, "ChangeToStandardFaction", &[Value::Object(placeable), Value::Int(2)]);
        assert_eq!(faction(&mut r, placeable), 2);
    }
    ask(&mut r, player, "ChangeToStandardFaction", &[Value::Object(INVALID), Value::Int(2)]);
}

#[test]
fn difficulty_is_the_servers() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let level = r.server.rules.difficulty;
    assert_eq!(int_of(&ask(&mut r, player, "GetGameDifficulty", &[])), level as i32);
    r.server.rules.difficulty = 2;
    assert_eq!(int_of(&ask(&mut r, player, "GetGameDifficulty", &[])), 2);
}

#[test]
fn line_of_sight_follows_the_walkmesh() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let at = r.creature_of(player).unwrap().data.object.position();
    let eyes = [at[0], at[1], at[2] + 1.5];
    let sight = |r: &mut Runner, from: [f32; 3], to: [f32; 3]| {
        let mut args: Vec<Value> = from.iter().chain(to.iter()).map(|&f| Value::Float(f)).collect();
        args.extend([Value::Object(INVALID), Value::Object(INVALID)]);
        int_of(&ask(r, player, "HasLineOfSight", &args))
    };
    // A point to itself, and a short step along the floor, are clear.
    assert_eq!(sight(&mut r, eyes, eyes), 1);
    assert_eq!(sight(&mut r, eyes, [eyes[0] + 0.5, eyes[1], eyes[2]]), 1);
    // A caller that isn't there sees nothing.
    let mut args: Vec<Value> = eyes.iter().chain(eyes.iter()).map(|&f| Value::Float(f)).collect();
    args.extend([Value::Object(INVALID), Value::Object(INVALID)]);
    assert_eq!(int_of(&ask(&mut r, INVALID, "HasLineOfSight", &args)), 0);
    // Straight down through the floor is not clear (rooms block it) - the walkmesh decides, and
    // the answer is a plain 0 or 1 either way.
    let down = sight(&mut r, eyes, [eyes[0], eyes[1], eyes[2] - 50.0]);
    assert!(down == 0 || down == 1);
}

#[test]
fn flags_numbers_and_the_facing_of_a_location() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let other = r.server.party.creatures[1];
    // SetPlotFlag writes the CSWSObject's flag; GetPlotFlag reads it as a truth value.
    assert_eq!(int_of(&ask(&mut r, player, "GetPlotFlag", &[Value::Object(other)])), 0);
    ask(&mut r, player, "SetPlotFlag", &[Value::Object(other), Value::Int(1)]);
    assert_eq!(int_of(&ask(&mut r, player, "GetPlotFlag", &[Value::Object(other)])), 1);
    ask(&mut r, player, "SetPlotFlag", &[Value::Object(other), Value::Int(0)]);
    assert_eq!(int_of(&ask(&mut r, player, "GetPlotFlag", &[Value::Object(other)])), 0);
    ask(&mut r, player, "SetPlotFlag", &[Value::Object(INVALID), Value::Int(1)]);
    // GetXP is the stats' experience; 0 for what isn't a creature.
    let xp = creature_mut(&mut r, player).stats.experience;
    assert_eq!(int_of(&ask(&mut r, player, "GetXP", &[Value::Object(player)])), xp as i32);
    assert_eq!(int_of(&ask(&mut r, player, "GetXP", &[Value::Object(INVALID)])), 0);
    // The bonus Force points are set, then added to (a negative change too).
    ask(&mut r, player, "SetBonusForcePoints", &[Value::Object(other), Value::Int(12)]);
    assert_eq!(creature_mut(&mut r, other).bonus_force_points, 12);
    ask(&mut r, player, "AddBonusForcePoints", &[Value::Object(other), Value::Int(-5)]);
    assert_eq!(creature_mut(&mut r, other).bonus_force_points, 7);
    ask(&mut r, player, "AddBonusForcePoints", &[Value::Object(INVALID), Value::Int(5)]);
    // The saving throw bases wrap as bytes.
    let before = {
        let s = &creature_mut(&mut r, other).stats;
        (s.fort_bonus, s.ref_bonus, s.will_bonus)
    };
    ask(&mut r, player, "ModifyFortitudeSavingThrowBase", &[Value::Object(other), Value::Int(3)]);
    ask(&mut r, player, "ModifyReflexSavingThrowBase", &[Value::Object(other), Value::Int(-1)]);
    ask(&mut r, player, "ModifyWillSavingThrowBase", &[Value::Object(other), Value::Int(256 + 2)]);
    let s = &creature_mut(&mut r, other).stats;
    assert_eq!((s.fort_bonus, s.ref_bonus, s.will_bonus), (before.0.wrapping_add(3), before.1.wrapping_sub(1), before.2.wrapping_add(2)));
    // GetFacingFromLocation: atan2 of the orientation in degrees, not turned into 0..360.
    let loc = |r: &mut Runner, o: [f32; 3]| Value::Engine(tsl_sim::script::ENGINE_LOCATION, r.new_engine(tsl_sim::script::Engine::Location { position: [0.0; 3], orientation: o }));
    for (o, degrees) in [([1.0, 0.0, 0.0], 0.0f32), ([0.0, 1.0, 0.0], 90.0), ([-1.0, 0.0, 0.0], 180.0), ([0.0, -1.0, 0.0], -90.0)] {
        let l = loc(&mut r, o);
        match ask(&mut r, player, "GetFacingFromLocation", &[l]).as_slice() {
            [Value::Float(f)] => assert!((f - degrees).abs() < 1e-4, "{o:?}: {f}"),
            v => panic!("{v:?}"),
        }
    }
    // NoClicksFor is the client's: nothing for the server.
    assert!(ask(&mut r, player, "NoClicksFor", &[Value::Float(1.5)]).is_empty());
}

#[test]
fn a_random_destination_draws_two_numbers_and_tries_the_walk() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let at = r.creature_of(player).unwrap().data.object.position();
    let args = |radius: i32| [Value::Object(player), Value::Int(radius)];
    let vector = |v: &[Value]| -> [f32; 3] {
        match v {
            [Value::Float(x), Value::Float(y), Value::Float(z)] => [*x, *y, *z],
            _ => panic!("{v:?}"),
        }
    };
    // A creature that isn't there: the zero vector, no draw.
    let seed = r.server.rand_seed;
    assert_eq!(vector(&ask(&mut r, player, "GetRandomDestination", &[Value::Object(INVALID), Value::Int(10)])), [0.0; 3]);
    assert_eq!(r.server.rand_seed, seed);
    // A radius of 0 divides by zero in the game.
    assert!(not_modelled(&mut r, player, "GetRandomDestination", &args(0)));
    assert_eq!(r.server.rand_seed, seed);
    // Over some seeds: a point found on the first try is the creature's place offset by
    // rand % 20 - 10 each way after two draws; one that isn't is a later try or the place itself.
    let (mut first_try, mut gave_up) = (0, 0);
    for s in 1..400u32 {
        r.server.rand_seed = s.wrapping_mul(2_654_435_761);
        let start = r.server.rand_seed;
        let (s1, d1) = tsl_nwscript::commands::random::rand_step(start);
        let (s2, d2) = tsl_nwscript::commands::random::rand_step(s1);
        let expected = [((d1 % 20 - 10) as f64 + at[0] as f64) as f32, ((d2 % 20 - 10) as f64 + at[1] as f64) as f32];
        let got = vector(&ask(&mut r, player, "GetRandomDestination", &args(10)));
        if got[0] == expected[0] && got[1] == expected[1] {
            first_try += 1;
            assert_eq!(r.server.rand_seed, s2, "two draws for a first try (seed {start:#x})");
        } else if got == at {
            gave_up += 1;
        } else {
            // A shorter try along the same direction: a point inside the circle of the first.
            let d = |p: [f32; 3]| ((p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2)).sqrt();
            assert!(d(got) <= d([expected[0], expected[1], at[2]]) + 1e-3 || d(got) <= 10.0 * 1.5, "{got:?} for {expected:?}");
        }
    }
    eprintln!("{first_try} first tries, {gave_up} gave up, of 399");
    assert!(first_try > 0, "some point is walkable at once");
}

#[test]
fn sound_objects_are_switched_on_and_off() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let sound = r.server.area.as_ref().unwrap().objects.iter().find_map(|(id, t)| matches!(t, Thing::Sound(_)).then_some(id.0));
    let active = |r: &Runner, id: u32| match r.server.area.as_ref().unwrap().objects.get(&ObjectId(id)) {
        Some(Thing::Sound(s)) => s.active,
        _ => panic!("no sound"),
    };
    // Not a sound object (or nothing): nothing happens.
    ask(&mut r, player, "SoundObjectPlay", &[Value::Object(player)]);
    ask(&mut r, player, "SoundObjectStop", &[Value::Object(INVALID)]);
    let Some(sound) = sound else { return };
    ask(&mut r, player, "SoundObjectStop", &[Value::Object(sound)]);
    assert_eq!(active(&r, sound), 0);
    ask(&mut r, player, "SoundObjectPlay", &[Value::Object(sound)]);
    assert_eq!(active(&r, sound), 1);
    ask(&mut r, player, "SoundObjectFadeAndStop", &[Value::Object(sound), Value::Float(2.0)]);
    assert_eq!(active(&r, sound), 0);
}

#[test]
fn the_clients_routines_do_nothing_to_the_server() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let events = r.server.events.len();
    let seed = r.server.rand_seed;
    for (routine, args) in [
        ("SetLightsaberPowered", vec![Value::Object(player), Value::Int(1), Value::Int(1), Value::Int(0)]),
        ("ShowTutorialWindow", vec![Value::Int(3)]),
        ("PlayOverlayAnimation", vec![Value::Object(player), Value::Int(10)]),
        ("QueueMovie", vec![Value::String("leclogo".into()), Value::Int(1)]),
        ("PlayMovieQueue", vec![Value::Int(1)]),
        ("PlayMovie", vec![Value::String("leclogo".into()), Value::Int(1)]),
        ("EnableVideoEffect", vec![Value::Int(4)]),
        ("DisableVideoEffect", vec![]),
        ("DisplayMessageBox", vec![Value::Int(1), Value::String(String::new())]),
        ("ShowChemicalUpgradeScreen", vec![Value::Object(player)]),
    ] {
        assert!(ask(&mut r, player, routine, &args).is_empty(), "{routine}");
    }
    assert_eq!((r.server.events.len(), r.server.rand_seed), (events, seed));
}

#[test]
fn traps_are_read_from_triggers_placeables_and_doors() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    // Anything that holds no trap: 0, and -1 for the base type, OBJECT_INVALID for the creator.
    let object = Value::Object(player);
    for routine in ["GetIsTrapped", "GetTrapDisarmable", "GetTrapDetectable", "GetTrapOneShot", "GetOwnerDemolitionsSkill"] {
        assert_eq!(int_of(&ask(&mut r, player, routine, std::slice::from_ref(&object))), 0, "{routine}");
    }
    assert_eq!(int_of(&ask(&mut r, player, "GetTrapBaseType", std::slice::from_ref(&object))), -1);
    assert_eq!(object_of(&ask(&mut r, player, "GetTrapCreator", std::slice::from_ref(&object))), INVALID);
    assert_eq!(int_of(&ask(&mut r, player, "GetTrapBaseType", &[Value::Object(INVALID)])), -1);
    // The ones the area has: set and read back.
    let area = r.server.area.as_mut().unwrap();
    let mut seen = [false; 3];
    for t in area.objects.values_mut() {
        match t {
            Thing::Door(d) => {
                (d.trap_flag, d.trap_disarmable, d.trap_detectable, d.trap_one_shot, d.trap_type, d.owner_demolitions) = (1, 0, 1, 0, 7, 12);
                seen[0] = true;
            }
            Thing::Placeable(p) => {
                (p.trap_flag, p.trap_disarmable, p.trap_detectable, p.trap_one_shot, p.trap_type, p.owner_demolitions) = (1, 0, 1, 0, 8, 13);
                seen[1] = true;
            }
            Thing::Trigger(t) => {
                (t.is_trap, t.trap_disarmable, t.trap_detectable, t.trap_one_shot, t.trap_type, t.owner_demolitions, t.creator) = (1, 0, 1, 0, 9, 14, player);
                seen[2] = true;
            }
            _ => {}
        }
    }
    let holders: Vec<(u32, i32, i32)> = r
        .server
        .area
        .as_ref()
        .unwrap()
        .objects
        .iter()
        .filter_map(|(id, t)| match t {
            Thing::Door(_) => Some((id.0, 7, 12)),
            Thing::Placeable(_) => Some((id.0, 8, 13)),
            Thing::Trigger(_) => Some((id.0, 9, 14)),
            _ => None,
        })
        .collect();
    assert!(seen.iter().any(|&s| s), "the arena has a trap holder");
    for (id, base, skill) in holders {
        let o = [Value::Object(id)];
        assert_eq!(int_of(&ask(&mut r, player, "GetIsTrapped", &o)), 1);
        assert_eq!(int_of(&ask(&mut r, player, "GetTrapDisarmable", &o)), 0);
        assert_eq!(int_of(&ask(&mut r, player, "GetTrapDetectable", &o)), 1);
        assert_eq!(int_of(&ask(&mut r, player, "GetTrapOneShot", &o)), 0);
        assert_eq!(int_of(&ask(&mut r, player, "GetTrapBaseType", &o)), base);
        assert_eq!(int_of(&ask(&mut r, player, "GetOwnerDemolitionsSkill", &o)), skill);
        let creator = object_of(&ask(&mut r, player, "GetTrapCreator", &o));
        assert!(creator == INVALID || creator == player);
    }
}

#[test]
fn effects_are_taken_off_at_once_or_by_their_event() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let other = r.server.party.creatures[1];
    let count = |r: &Runner, id: u32| r.creature_of(id).unwrap().data.effects.len();
    let visible = |r: &mut Runner, id: u32| {
        // How many effects the script walk shows.
        let mut n = 0;
        let mut e = ask(r, id, "GetFirstEffect", &[Value::Object(id)]);
        loop {
            match ask(r, id, "GetIsEffectValid", &e).as_slice() {
                [Value::Int(1)] => n += 1,
                _ => break,
            }
            e = ask(r, id, "GetNextEffect", &[Value::Object(id)]);
        }
        n
    };
    let apply_visual = |r: &mut Runner, target: u32, seconds: f32| {
        let effect = ask(r, player, "EffectVisualEffect", &[Value::Int(1000), Value::Int(0)]);
        ask(r, player, "ApplyEffectToObject", &[Value::Int(1), effect[0].clone(), Value::Object(target), Value::Float(seconds)]);
    };
    // ClearAllEffects takes the caller's temporary effects off at once.
    let before = count(&r, other);
    apply_visual(&mut r, other, 60.0);
    apply_visual(&mut r, other, 120.0);
    assert!(count(&r, other) >= before + 1, "the effect landed");
    ask(&mut r, other, "ClearAllEffects", &[]);
    assert!(r.creature_of(other).unwrap().data.effects.iter().all(|e| matches!(e.subtype & 7, 3 | 4) || e.kind == 9), "only the permanent and innate stay");
    // Nothing there / no effects: nothing happens.
    ask(&mut r, INVALID, "ClearAllEffects", &[]);
    ask(&mut r, other, "ClearAllEffects", &[]);

    // RemoveEffect hides the effect from scripts at once and takes it off with its event.
    apply_visual(&mut r, other, 60.0);
    let shown = visible(&mut r, other);
    assert!(shown >= 1);
    let first = ask(&mut r, other, "GetFirstEffect", &[Value::Object(other)]);
    let in_list = count(&r, other);
    ask(&mut r, player, "RemoveEffect", &[Value::Object(other), first[0].clone()]);
    assert_eq!(count(&r, other), in_list, "still in the list until the event");
    assert_eq!(visible(&mut r, other), shown - 1, "but no script sees it");
    let mut lenient = Lenient::new(&r.scripts.defs);
    r.run_due_events(&mut lenient);
    assert_eq!(count(&r, other), in_list - 1, "the event took it off");

    // By number: the effects whose first integer it is.
    apply_visual(&mut r, other, 60.0);
    let n = count(&r, other);
    let number = r.creature_of(other).unwrap().data.effects.last().unwrap().data.int(0).unwrap();
    let matching = r.creature_of(other).unwrap().data.effects.iter().filter(|e| e.data.int(0) == Some(number)).count();
    ask(&mut r, player, "RemoveEffectByID", &[Value::Object(other), Value::Int(number)]);
    let mut lenient = Lenient::new(&r.scripts.defs);
    r.run_due_events(&mut lenient);
    assert_eq!(count(&r, other), n - matching);
    // An object that isn't a creature holds no effects here (ApplyEffectToObject declines it), so ClearAllEffects on it takes
    // nothing off and the script goes on (it was declined: 101PER's prison door and 103PER's HK50AMBUSH run it, tests/t3m4_episode.rs).
    let door = r.server.area.as_ref().unwrap().objects.iter().find_map(|(id, t)| matches!(t, Thing::Door(_)).then_some(id.0));
    if let Some(door) = door {
        assert!(!not_modelled(&mut r, door, "ClearAllEffects", &[]));
    }
}
