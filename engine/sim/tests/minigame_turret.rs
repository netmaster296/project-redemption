//! * A module whose area holds a "MiniGame" struct gets SetInputClass(1, 1) once it has loaded, any other SetInputClass(0, 1):
//! the module's own scripts run after it (107PER's a_106per_cut ends the game with SetInputClass(0) in its second branch).
//! * A bullet that meets a creature in 107PER's turret posts the script event 0xb (user defined) to it with the bullet's
//! damage as the event number (AddEventDeltaTime(0, 0, object, object, 10, event)): the trooper's OnUserDefined script
//! k_sith_damage, applies it as EffectDamage, and the death runs a_sith_death, which counts it in 107PER_MG_DEAD.
//!
//! Needs the install; skipped without it.

use std::path::{Path, PathBuf};

use tsl_formats::ResType;
use tsl_nwscript::commands::globals::Kind;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::chargen::{Character, Rand, Tables};

fn game() -> Option<PathBuf> {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
    if !game.join("chitin.key").exists() {
        eprintln!("no install; skipped");
        return None;
    }
    Some(game)
}

fn bic(game: &Path) -> Vec<u8> {
    let res = tsl_sim::lifecycle::base_resources(game).unwrap();
    let t = Tables::load(|name| res.read(name, ResType(2017)).ok().flatten()).expect("the tables");
    let mut c = Character::class_selection(&t, &mut Rand(11)).remove(4);
    c.quick(&t);
    c.set_name(b"Meetra Surik").unwrap();
    c.bic(&t)
}

/// A new game's character in `module`, loaded as the viewer loads it, with a few frames run.
fn load(game: &Path, module: &str) -> (Runner, Lenient) {
    let defs = tsl_sim::script::definitions(game).unwrap();
    let mut r = Runner::new(Server::new_game(game, module, &bic(game), 0).expect("the module starts"), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    for _ in 0..3 {
        r.frame(33_333, &mut lenient);
    }
    (r, lenient)
}

/// What a_hangar_timer does for each trooper: CreateObject(OBJECT_TYPE_CREATURE, "g_sithtroop008", WP_TARGET_ENTER's location).
fn make_trooper(r: &mut Runner) -> u32 {
    use tsl_nwscript::commands::INVALID;
    use tsl_nwscript::vm::Value;
    use tsl_sim::script::Answer;
    let Answer::Push(w) = r.engine_call("GetWaypointByTag", &[Value::String("WP_TARGET_ENTER".into())], INVALID) else { panic!("GetWaypointByTag") };
    let Answer::Push(l) = r.engine_call("GetLocation", &[w[0].clone()], INVALID) else { panic!("GetLocation") };
    match r.engine_call("CreateObject", &[Value::Int(1), Value::String("g_sithtroop008".into()), l[0].clone(), Value::Int(0)], INVALID) {
        Answer::Push(v) => match v.as_slice() {
            [Value::Object(o)] => *o,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// MainLoop's SetInputClass(1, 1) for an area with a minigame and SetInputClass(0, 1) for any other.
#[test]
fn the_load_sets_the_input_class_by_the_areas_minigame() {
    let Some(game) = game() else { return };
    let (r, _) = load(&game, "107per");
    assert_eq!(r.server.area_header.has_mini_game, 1, "107PER's ARE holds a MiniGame struct (Type 2, the turret)");
    assert_eq!(r.server.cutscene.input_class, 1, "SetInputClass(1, 1): a_106per_cut's first branch does not touch it");
    let (r, _) = load(&game, "001ebo");
    assert_eq!(r.server.area_header.has_mini_game, 0);
    assert_eq!(r.server.cutscene.input_class, 0);
}

/// A bullet's damage event kills a trooper through the game's own scripts: k_sith_damage (OnUserDefined) applies the event
/// number as damage, the death runs a_sith_death.
#[test]
fn a_bullets_damage_event_runs_the_troopers_scripts() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = load(&game, "107per");
    let trooper = make_trooper(&mut r);
    for _ in 0..3 {
        r.frame(33_333, &mut lenient);
    }
    let hp = |r: &Runner| r.creature_of(trooper).map(|c| c.data.object.current_hp as i32);
    let before = hp(&r).expect("the trooper is there");
    assert!(before > 0, "a g_sithtroop008 has 50 hit points");
    let dead_before = r.server.globals.get(b"107PER_MG_DEAD", Kind::Number);
    let pc = r.server.party.controlled_creature();
    let xp_before = r.creature_of(pc).expect("the PC").data.stats.experience;
    // The bullet's Damage in the area's MiniGame struct: 300.
    r.signal_bullet_damage(trooper, 300);
    for _ in 0..5 {
        r.frame(33_333, &mut lenient);
    }
    assert!(hp(&r).is_none_or(|h| h <= 0), "k_sith_damage's EffectDamage(300) killed it (hit points {:?}, were {before})", hp(&r));
    assert_eq!(r.server.globals.get(b"107PER_MG_DEAD", Kind::Number), dead_before + 1, "a_sith_death counted it");
    let xp_after = r.creature_of(pc).expect("the PC").data.stats.experience;
    assert!(xp_after > xp_before, "killing a turret trooper must award kill XP ({xp_before} -> {xp_after})");
    assert!(
        r.server.party.calls.iter().any(|c| matches!(c, tsl_sim::party_world::Call::KillMessage { recipient, creature, xp } if *recipient == pc && *creature == trooper && *xp > 0)),
        "turret kill XP must deliver KillMessage attributed to the PC even beyond 30 m"
    );
}
