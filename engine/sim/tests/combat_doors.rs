//! An attack on a door, and a fight's approach through one (101PER, the Peragus administration
//! level: needs the install and the 101PER test save; skipped without them).
//!
//! The medical bay door (MedBayDoor: HP 15, hardness 100, locked, OnMeleeAttacked a_plasmachk
//! OnOpen k_xp) is bashed with the plasma torch the way the player does it: the client's attack
//! message (6/2) on the door, 2.5 m away. What the engine does, each step pinned here:
//! - with a weapon that cuts no doors the hardness (a damage resistance effect of every type
//! CSWSDoor::PostProcess ) takes all of the damage and the door stands.
//!
//! A destroyed door or placeable leaves the area's static boxes (CSWArea::RemoveStaticBoundingBox
//! ), so a walk through the opened door is not stopped by its blocker for ever.

use std::path::PathBuf;

use tsl_combat::heads::HeadCalls;
use tsl_nwscript::vm::Value;
use tsl_rules::game_effect::GameEffect;
use tsl_sim::Thing;
use tsl_sim::actions::move_params;
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;
use tsl_sim::walk::{NEW, Stop};
use tsl_world::ObjectId;

const INVALID: u32 = 0x7f00_0000;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner() -> Option<(Runner, Lenient)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("101PER");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 101PER test save; skipped");
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some((r, lenient))
}

fn call(r: &mut Runner, name: &str, args: &[Value], me: u32) -> Vec<Value> {
    match r.engine_call(name, args, me) {
        Answer::Push(values) => values,
        other => panic!("{name}: {other:?}"),
    }
}

fn door_id(r: &Runner, tag: &str) -> u32 {
    r.server
        .area
        .as_ref()
        .unwrap()
        .things()
        .find_map(|t| match t {
            Thing::Door(d) if d.object.tag.eq_ignore_ascii_case(tag.as_bytes()) => Some(d.object.id.0),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no door {tag}"))
}

fn door(r: &Runner, id: u32) -> &tsl_world::Door {
    match r.server.area.as_ref().unwrap().get(ObjectId(id)) {
        Some(Thing::Door(d)) => d,
        _ => panic!("no door {id:#x}"),
    }
}

fn frames(r: &mut Runner, lenient: &mut Lenient, seconds: f32) {
    for _ in 0..(seconds * 30.0) as u32 {
        r.frame(33_333, lenient);
    }
}

/// 'p', the major, the minor, then the fields: the client's attack message 6/2 (the target's client
/// id, the feat).
fn attack_message(target: u32, feat: u16) -> Vec<u8> {
    let mut f = vec![b'p', 6, 2];
    f.extend_from_slice(&(target | 0x8000_0000).to_le_bytes());
    f.extend_from_slice(&feat.to_le_bytes());
    f
}

/// The player 2.5 m from the medical bay door on the side the walk to it arrives on (the scout's
/// run stood at -21.77, -6.64 after `goto`), facing it.
fn stand_by_the_medical_bay_door(r: &mut Runner, pc: u32) {
    r.set_position(pc, [-21.77, -6.64, 9.06]);
}

/// The plasma torch (the morgue corpse's item) made on the player and equipped in the right hand.
fn equip_the_plasma_torch(r: &mut Runner, lenient: &mut Lenient, pc: u32) -> u32 {
    let made = call(r, "CreateItemOnObject", &[Value::String("plasmatorch".into()), Value::Object(pc), Value::Int(1), Value::Int(0)], pc);
    let [Value::Object(torch)] = made.as_slice() else { panic!("CreateItemOnObject: {made:?}") };
    let torch = *torch;
    assert_ne!(torch, INVALID, "the plasma torch is made");
    call(r, "ActionEquipItem", &[Value::Object(torch), Value::Int(4), Value::Int(1)], pc);
    frames(r, lenient, 2.0);
    let held = r.creature_of(pc).unwrap().data.equipment.iter().any(|(slot, i)| *slot == 0x10 && i.object.id.0 == torch);
    assert!(held, "the plasma torch is in the right hand");
    torch
}

/// The text of the door's bark (strref 48325: "This door is too damaged to be bashed open with anything short
/// of a plasma torch.") when a_plasmachk said it, whoever it was over.
fn door_barked(r: &Runner) -> bool {
    r.server.barks.said.iter().any(|s| {
        let text = match s {
            tsl_sim::barks::Said::Bark { text, .. } | tsl_sim::barks::Said::Bubble { text, .. } => text,
            _ => return false,
        };
        String::from_utf8_lossy(text).contains("plasma torch")
    })
}

fn xp(r: &mut Runner, pc: u32) -> i32 {
    match call(r, "GetXP", &[Value::Object(pc)], pc).as_slice() {
        [Value::Int(x)] => *x,
        other => panic!("GetXP: {other:?}"),
    }
}

#[test]
fn the_plasma_torch_bashes_the_medical_bay_door_open() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let id = door_id(&r, "medbaydoor");
    {
        let d = door(&r, id);
        assert_eq!((d.object.current_hp, d.object.max_hp, d.hardness, d.locked, d.open_state), (15, 15, 100, 1, 0), "the door as its template has it");
    }
    let torch = equip_the_plasma_torch(&mut r, &mut lenient, pc);
    stand_by_the_medical_bay_door(&mut r, pc);
    let xp_before = xp(&mut r, pc);

    // The click on Bash: the client's attack message on the door.
    let out = r.handle_client_frame(1, pc, &attack_message(id, 0));
    assert_eq!(out.handled.as_ref().map(|h| h.ret), Ok(Some(1)), "{out:?}");
    assert!(r.server.state(pc).is_some_and(|s| s.actions.has(tsl_nwscript::commands::actions::kind::COMBAT)), "the combat action is queued");

    // The attack reaches the door, the round resolves and the door is damaged: within ten seconds.
    let mut opened_at = None;
    for second in 0..20 {
        frames(&mut r, &mut lenient, 0.5);
        if door(&r, id).open_state != 0 {
            opened_at = Some(second as f32 * 0.5);
            break;
        }
    }
    let opened_at = opened_at.expect("the door opens");
    let d = door(&r, id);
    assert_eq!((d.object.current_hp, d.object.plot, d.locked), (0, 1, 0), "the damage handler took the hit points, set the plot flag and cleared the lock");
    assert!(opened_at < 10.0, "opened after {opened_at} s");
    // OnOpen is the module's k_xp: 100 experience.
    assert_eq!(xp(&mut r, pc) - xp_before, 100, "k_xp's experience");
    // The door's OnMeleeAttacked (a_plasmachk) asked who attacked it, with which weapon and whether that
    // weapon cuts doors (item property 64): all answered, none left empty.
    for routine in ["GetLastAttacker", "GetLastWeaponUsed", "GetItemHasItemProperty"] {
        assert!(!lenient.answered.contains_key(routine), "{routine} was answered empty: {:?}", lenient.answered);
    }
    assert_eq!(call(&mut r, "GetLastAttacker", &[Value::Object(id)], id), [Value::Object(pc)], "the door's last attacker");
    assert_eq!(call(&mut r, "GetLastWeaponUsed", &[Value::Object(pc)], id), [Value::Object(torch)], "the weapon the player attacked with");
    assert_eq!(call(&mut r, "GetItemHasItemProperty", &[Value::Object(torch), Value::Int(64)], id), [Value::Int(1)], "the torch cuts doors");
    assert!(!door_barked(&r), "a_plasmachk: the torch cuts doors (item property 64), so the door does not say it is too damaged");
    // The attacker's actions were cleared with the door's death: the player stands.
    assert!(r.server.state(pc).is_some_and(|s| s.actions.nodes.is_empty()), "the player's queue is empty");
}

#[test]
fn a_weapon_that_cuts_no_doors_leaves_the_door_standing() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let id = door_id(&r, "medbaydoor");
    stand_by_the_medical_bay_door(&mut r, pc);
    // Bare hands: the hardness (a resistance of 100 to every damage type) takes all of the damage.
    r.handle_client_frame(1, pc, &attack_message(id, 0));
    frames(&mut r, &mut lenient, 12.0);
    // The attack ran (the door's last attacker is the player, whose hits the hardness took) and the door stands.
    assert_eq!(call(&mut r, "GetLastAttacker", &[Value::Object(id)], id), [Value::Object(pc)], "the player attacked the door");
    let d = door(&r, id);
    assert_eq!((d.object.current_hp, d.object.plot, d.locked, d.open_state), (15, 0, 1, 0), "the door stands, locked");
}

#[test]
fn the_door_script_barks_when_the_weapon_cuts_no_doors() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let id = door_id(&r, "medbaydoor");
    stand_by_the_medical_bay_door(&mut r, pc);
    r.handle_client_frame(1, pc, &attack_message(id, 0));
    frames(&mut r, &mut lenient, 12.0);
    // a_plasmachk: GetLastAttacker(OBJECT_SELF), GetLastWeaponUsed(it), GetItemHasItemProperty(it, 64), else
    // BarkString(OBJECT_SELF, 48325): the door's attacker is the player, who holds no weapon.
    assert_eq!(call(&mut r, "GetLastAttacker", &[Value::Object(id)], id), [Value::Object(pc)]);
    assert_eq!(call(&mut r, "GetLastWeaponUsed", &[Value::Object(pc)], id), [Value::Object(INVALID)], "no weapon in hand");
    assert_eq!(call(&mut r, "GetItemHasItemProperty", &[Value::Object(INVALID), Value::Int(64)], id), [Value::Int(0)], "no item, no property");
    assert!(door_barked(&r), "the door says it is too damaged to be bashed open with anything short of a plasma torch");
}

#[test]
fn a_destroyed_blocker_takes_its_static_box_out_of_the_area() {
    let Some((mut r, _)) = runner() else { return };
    let area = r.server.area.as_ref().unwrap();
    let blocker = area
        .things()
        .find_map(|t| match t {
            Thing::Placeable(p) if p.object.tag.eq_ignore_ascii_case(b"doorinvblk") => Some(p.object.id.0),
            _ => None,
        })
        .expect("a doorinvblk placeable");
    assert!(area.statics.iter().any(|b| b.id == blocker), "the blocker's box is registered when its AddToArea ran");
    let before = area.statics.len();
    r.destroy(blocker);
    let area = r.server.area.as_ref().unwrap();
    assert!(area.statics.iter().all(|b| b.id != blocker), "CSWSPlaceable::RemoveFromArea took the box (RemoveStaticBoundingBox)");
    assert_eq!(area.statics.len(), before - 1);
    assert!(!area.walkmeshes.contains_key(&ObjectId(blocker)), "its walkmesh left with the object");
}

#[test]
fn a_move_through_the_opened_door_is_not_blocked_by_its_destroyed_blocker() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let id = door_id(&r, "peragusdoor1");
    // PeragusDoor1 (the one at -19.2, -22.3) opened by its own OnOpen a_removedoorblk, which destroys the
    // invisible blocker standing in it; the player at the spot the scout's walk reached beside it.
    let area = r.server.area.as_ref().unwrap();
    let door1 = area
        .things()
        .filter_map(|t| match t {
            Thing::Door(d) if d.object.tag.eq_ignore_ascii_case(b"peragusdoor1") => Some((d.object.id.0, d.object.position())),
            _ => None,
        })
        .min_by(|a, b| {
            let d = |p: [f32; 3]| (p[0] + 19.2).powi(2) + (p[1] + 22.3).powi(2);
            d(a.1).total_cmp(&d(b.1))
        })
        .expect("PeragusDoor1");
    let _ = id;
    let (door1, _) = door1;
    r.set_position(pc, [-21.2, -20.9, 9.05]);
    r.door_event(door1, pc, true, &mut lenient);
    frames(&mut r, &mut lenient, 3.0);
    assert!(door(&r, door1).open_state != 0, "the door is open");
    let blockers = r.server.area.as_ref().unwrap().statics.iter().filter(|b| r.server.area.as_ref().unwrap().get(ObjectId(b.id)).is_none()).count();
    assert_eq!(blockers, 0, "no static box names an object that is gone");
    // The move through the door to the corridor beyond (the first droid stands at -14.5, -29.0).
    let goal = [-16.0, -27.0, 9.05];
    let area_id = r.server.area_id();
    r.add_move_to_front(pc, NEW, move_params(goal, area_id, INVALID, 1, 0.0, 0, 0.0, [0.0; 2], (0, 0)));
    let mut stops = Vec::new();
    for _ in 0..(20 * 30) {
        r.frame(33_333, &mut lenient);
        if let Some(stop) = r.server.state_mut(pc).motion.stop.take() {
            stops.push(stop);
        }
    }
    assert!(!stops.contains(&Stop::Blocked), "the walk ended Blocked: {stops:?}");
    let at = r.creature_of(pc).unwrap().data.object.position();
    let near = ((at[0] - goal[0]).powi(2) + (at[1] - goal[1]).powi(2)).sqrt();
    assert!(near < 1.5, "the player stands at {at:?}, {near} m from the goal ({stops:?})");
}

#[test]
fn a_fight_through_the_opened_door_walks_to_the_droid_and_kills_it() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    // The administration level's first droid, beyond PeragusDoor1 (the door at -19.2, -22.3).
    let area = r.server.area.as_ref().unwrap();
    let droid = area
        .things()
        .filter_map(|t| match t {
            Thing::Creature(c) if c.data.object.tag.eq_ignore_ascii_case(b"g_assassindrd01") => Some((c.data.object.id.0, c.data.object.position())),
            _ => None,
        })
        .min_by(|a, b| {
            let d = |p: [f32; 3]| (p[0] + 14.5).powi(2) + (p[1] + 29.0).powi(2);
            d(a.1).total_cmp(&d(b.1))
        })
        .expect("the first droid")
        .0;
    let door1 = area
        .things()
        .filter_map(|t| match t {
            Thing::Door(d) if d.object.tag.eq_ignore_ascii_case(b"peragusdoor1") => Some((d.object.id.0, d.object.position())),
            _ => None,
        })
        .min_by(|a, b| {
            let d = |p: [f32; 3]| (p[0] + 19.2).powi(2) + (p[1] + 22.3).powi(2);
            d(a.1).total_cmp(&d(b.1))
        })
        .expect("PeragusDoor1")
        .0;
    // The medical bay door's way is the player's: the scout's walk had opened it, and so does this (a bash is
    // the other test's). The player stands where the scout's FIGHT run began, the door beyond opened as the
    // module's own script does it.
    r.set_position(pc, [-27.2, -12.6, 9.06]);
    r.door_event(door1, pc, true, &mut lenient);
    frames(&mut r, &mut lenient, 2.0);
    assert!(door(&r, door1).open_state != 0, "PeragusDoor1 is open");
    let xp_before = xp(&mut r, pc);
    let hp_before = r.creature_of(pc).unwrap().data.object.current_hp as i32;

    let out = r.handle_client_frame(1, pc, &attack_message(droid, 8));
    assert_eq!(out.handled.as_ref().map(|h| h.ret), Ok(Some(1)), "{out:?}");
    let mut stops = Vec::new();
    let mut dead_at = None;
    for second in 0..80 {
        for _ in 0..30 {
            r.frame(33_333, &mut lenient);
            if let Some(stop) = r.server.state_mut(pc).motion.stop.take() {
                stops.push(stop);
            }
        }
        if r.creature_of(droid).is_none_or(|c| c.data.object.current_hp as i32 <= 0) {
            dead_at = Some(second);
            break;
        }
    }
    assert!(!stops.contains(&Stop::Blocked), "the approach ended Blocked beside the open door: {stops:?}");
    assert!(dead_at.is_some(), "the droid is not dead after 80 s (the player stands at {:?}, {} hp of {hp_before}; stops {stops:?})", r.creature_of(pc).unwrap().data.object.position(), r.creature_of(pc).unwrap().data.object.current_hp as i32);
    frames(&mut r, &mut lenient, 1.0);
    // The kill's experience (the kill_xp lift: "killed Damaged Mining Droid"; the amount is the player's level's).
    assert!(xp(&mut r, pc) > xp_before, "the kill gave no experience");
}

fn droid_id(r: &Runner) -> u32 {
    r.server
        .area
        .as_ref()
        .unwrap()
        .things()
        .find_map(|t| match t {
            Thing::Creature(c) if c.data.object.tag.eq_ignore_ascii_case(b"g_assassindrd01") => Some(c.data.object.id.0),
            _ => None,
        })
        .expect("a droid")
}

#[test]
fn a_live_world_answers_the_combat_records_the_constructors_leave() {
    let Some((mut r, _)) = runner() else { return };
    let droid = droid_id(&r);
    let routines: [(&str, Vec<Value>); 5] = [
        ("GetLastHostileActor", vec![Value::Object(droid)]),
        ("GetLastAttacker", vec![Value::Object(droid)]),
        ("GetLastDamager", vec![]),
        ("GetLastWeaponUsed", vec![Value::Object(droid)]),
        ("GetWasForcePowerSuccessful", vec![Value::Object(droid)]),
    ];
    // Replaying (the encounters off, no live world): not modelled, as before.
    for (name, args) in &routines {
        assert!(matches!(r.engine_call(name, args, droid), Answer::NotModelled(_)), "{name} is left to the game while replaying");
    }
    r.enable_encounters();
    for (name, args) in &routines {
        let want = if *name == "GetWasForcePowerSuccessful" { Value::Int(-1) } else { Value::Object(INVALID) };
        assert_eq!(r.engine_call(name, args, droid), Answer::Push(vec![want]), "{name} in a live world");
    }
}

/// After the bash the door's records are the ones the handlers wrote: the player is its last attacker and (the
/// damage event's script event 4) last damager.
#[test]
fn the_bashed_door_remembers_who_hurt_it() {
    let Some((mut r, mut lenient)) = runner() else { return };
    r.enable_encounters();
    let pc = r.server.party.creatures[0];
    let id = door_id(&r, "medbaydoor");
    equip_the_plasma_torch(&mut r, &mut lenient, pc);
    stand_by_the_medical_bay_door(&mut r, pc);
    r.handle_client_frame(1, pc, &attack_message(id, 0));
    frames(&mut r, &mut lenient, 8.0);
    assert_eq!(door(&r, id).object.current_hp, 0);
    assert_eq!(call(&mut r, "GetLastAttacker", &[Value::Object(id)], id), [Value::Object(pc)]);
    assert_eq!(call(&mut r, "GetLastDamager", &[], id), [Value::Object(pc)], "OnDamaged's event wrote");
    assert_eq!(call(&mut r, "GetLastHostileActor", &[Value::Object(id)], id), [Value::Object(INVALID)], "a plot door forgets its hostile actor");
}

/// What the scout's run met: a static box left in the area for an object that is gone (an id with no object is in
/// the way of every step) stops the walk through the opened door Blocked, ten times at one spot, and the log line
/// names the object that is in the way (the step test's report, asked again).
#[test]
fn a_stale_static_box_stops_the_walk_and_the_log_names_what_is_in_the_way() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let area = r.server.area.as_ref().unwrap();
    let door1 = area
        .things()
        .filter_map(|t| match t {
            Thing::Door(d) if d.object.tag.eq_ignore_ascii_case(b"peragusdoor1") => Some((d.object.id.0, d.object.position())),
            _ => None,
        })
        .min_by(|a, b| {
            let d = |p: [f32; 3]| (p[0] + 19.2).powi(2) + (p[1] + 22.3).powi(2);
            d(a.1).total_cmp(&d(b.1))
        })
        .expect("PeragusDoor1")
        .0;
    // The blocker in that doorway and its box, kept to put back as a stale one once the door's OnOpen has destroyed it.
    let blocker = area
        .things()
        .filter_map(|t| match t {
            Thing::Placeable(p) if p.object.tag.eq_ignore_ascii_case(b"doorinvblk") => Some((p.object.id.0, p.object.position())),
            _ => None,
        })
        .min_by(|a, b| {
            let d = |p: [f32; 3]| (p[0] + 19.2).powi(2) + (p[1] + 22.3).powi(2);
            d(a.1).total_cmp(&d(b.1))
        })
        .expect("its blocker")
        .0;
    let stale = *area.statics.iter().find(|b| b.id == blocker).expect("the blocker's box");
    r.set_position(pc, [-21.2, -20.9, 9.05]);
    r.door_event(door1, pc, true, &mut lenient);
    frames(&mut r, &mut lenient, 3.0);
    assert!(r.thing(blocker).is_none(), "a_removedoorblk destroyed the blocker");
    // The box the old build left behind.
    r.server.area.as_mut().unwrap().statics.push(stale);
    let area_id = r.server.area_id();
    r.add_move_to_front(pc, NEW, move_params([-16.0, -27.0, 9.05], area_id, INVALID, 1, 0.0, 0, 0.0, [0.0; 2], (0, 0)));
    let mut stops = Vec::new();
    for _ in 0..(10 * 30) {
        r.frame(33_333, &mut lenient);
        if let Some(stop) = r.server.state_mut(pc).motion.stop.take() {
            stops.push(stop);
        }
    }
    assert!(stops.contains(&Stop::Blocked), "the stale box stops the walk: {stops:?}");
    let named = format!("[in the way: {blocker:#x}");
    assert!(r.server.presentation.log.iter().any(|l| l.contains("ended Blocked") && l.contains(&named)), "the log names {named}: {:?}", r.server.presentation.log.iter().filter(|l| l.contains("Blocked")).collect::<Vec<_>>());
}

/// An instant damage effect (type 38, the 22 integers an attack's delivery gives it: the 15 damage slots, 15
/// = 1, 16 the delay, 17 the flags, 19 whether the damage is worked out, 21 no message) of `total` from `creator`.
fn damage_effect(creator: u32, total: i32, worked_out: i32) -> GameEffect {
    let mut e = GameEffect::new(0x7000_0000_0000_0001, 1);
    e.kind = tsl_combat::deliver::EFFECT_DAMAGE;
    e.creator = creator;
    e.count = 22;
    let mut ints = vec![0i32; 22];
    ints[0] = total;
    ints[14] = total;
    ints[15] = 1;
    ints[0x11] = 1;
    ints[0x13] = worked_out;
    ints[0x15] = 1;
    e.ints = Some(ints);
    e
}

/// The events queued for an object, by kind.
fn queued(r: &Runner, object: u32, kind: u32) -> Vec<tsl_sim::events::Event> {
    r.server.events.events.iter().filter(|e| e.object == object && e.kind == kind).cloned().collect()
}

const CLOSED: u32 = 0x2726;
const DAMAGED: u32 = 0x271e;
const EVENT_PLAY_ANIMATION: u32 = 9;
const EVENT_SIGNAL: u32 = 10;

#[test]
fn a_damage_that_is_worked_out_leaves_the_doors_animation_alone() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let id = door_id(&r, "medbaydoor");
    assert_eq!(door(&r, id).object.animation, CLOSED, "the closed door's animation");
    tsl_sim::combat::apply_effect_event(&mut r, pc, id, damage_effect(pc, 3, 1), &mut lenient);
    let d = door(&r, id);
    assert_eq!((d.object.current_hp, d.object.animation), (12, CLOSED), "the hit points went, the animation did not");
    assert!(queued(&r, id, EVENT_PLAY_ANIMATION).is_empty(), "no event plays an animation back: {:?}", r.server.events.events);
    let signals = queued(&r, id, EVENT_SIGNAL);
    assert_eq!(signals.len(), 1, "OnDamaged is signalled once");
    let tsl_sim::events::Data::Script(e) = &signals[0].data else { panic!("a script event: {:?}", signals[0].data) };
    assert_eq!((e.kind, e.integers.clone()), (4, vec![3]), "script event 4 (OnDamaged) with the damage as its integer 0");
    assert_eq!(signals[0].caller, pc, "from the creator");
}

/// The same handler for a damage not yet worked out (a script's EffectDamage): its immunity, resistance and
/// reduction first, then the closed door shows 0x271e until the event plays 0x2726 back. (A door with a hardness
/// resists it with the message the engine builds with an unset integer, : left to the game, said in the log.)
#[test]
fn a_damage_not_worked_out_sets_the_animation_and_queues_it_back() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let id = door_id(&r, "medbaydoor");
    if let Some(Thing::Door(d)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(id)) {
        d.hardness = 0;
    }
    tsl_sim::combat::apply_effect_event(&mut r, pc, id, damage_effect(pc, 3, 0), &mut lenient);
    let d = door(&r, id);
    assert_eq!((d.object.current_hp, d.object.animation), (12, DAMAGED), "the damage went in; the door shows 0x271e");
    let played = queued(&r, id, EVENT_PLAY_ANIMATION);
    assert_eq!(played.len(), 1, "one event plays the animation back: {:?}", r.server.events.events);
    assert_eq!(played[0].data, tsl_sim::events::Data::Int(CLOSED), "the animation it was given");
    assert_eq!(played[0].caller, pc);
}

/// A door's hardness resists a damage not yet worked out with a message the engine builds around an unset integer
/// : not standalone, so the damage is left to the game and the log says so.
#[test]
fn a_hardness_that_resists_a_damage_not_worked_out_is_left_and_said() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let id = door_id(&r, "medbaydoor");
    tsl_sim::combat::apply_effect_event(&mut r, pc, id, damage_effect(pc, 3, 0), &mut lenient);
    assert_eq!(door(&r, id).object.current_hp, 15, "nothing was done");
    assert!(r.server.presentation.log.iter().any(|l| l.contains("was not applied") && l.contains("medbaydoor")), "the log says why: {:?}", r.server.presentation.log.iter().rev().take(3).collect::<Vec<_>>());
}

/// After the bash opens the door the door stays in an open animation: no event plays the closed one back over it.
#[test]
fn the_bashed_door_is_not_shown_closed_again() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let id = door_id(&r, "medbaydoor");
    equip_the_plasma_torch(&mut r, &mut lenient, pc);
    stand_by_the_medical_bay_door(&mut r, pc);
    r.handle_client_frame(1, pc, &attack_message(id, 0));
    frames(&mut r, &mut lenient, 8.0);
    let d = door(&r, id);
    assert_ne!(d.open_state, 0, "the door is open");
    assert_ne!(d.object.animation, CLOSED, "no PLAY_ANIMATION of the closed animation over the open door");
    assert!(queued(&r, id, EVENT_PLAY_ANIMATION).is_empty());
}

/// CSWSCombatRound::AddAttackAction asks the door's GetCurrentHitPoints(0) (dispatch table 0x9c: the hit
/// points plus the bonus), not the field alone: a door with its hit points gone but a bonus left is a target.
#[test]
fn a_door_with_bonus_hit_points_is_a_target() {
    let Some((mut r, _)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let id = door_id(&r, "medbaydoor");
    stand_by_the_medical_bay_door(&mut r, pc);
    if let Some(Thing::Door(d)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(id)) {
        d.object.current_hp = 0;
        d.object.bonus_hp = 5;
    }
    let out = r.handle_client_frame(1, pc, &attack_message(id, 0));
    assert_eq!(out.handled.as_ref().map(|h| h.ret), Ok(Some(1)), "{out:?}");
    let queued_attack = r.creature_of(pc).unwrap().data.combat_round.actions.iter().any(|a| a.target == id);
    assert!(queued_attack, "the round holds an attack action on the door: {:?}", r.creature_of(pc).unwrap().data.combat_round.actions);
}

#[test]
fn the_heads_door_range_reads_the_walkers_pathing_record() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let id = door_id(&r, "medbaydoor");
    stand_by_the_medical_bay_door(&mut r, pc);
    let radius = r.creature_of(pc).unwrap().pathfind.radius;
    // The record an earlier attack on this door left: the door the goal, 7.5 the goal range.
    let mut info = tsl_walkmesh::pathfind::PathInfo::zeroed();
    info.set_f(tsl_walkmesh::pathfind::field::RADIUS, radius);
    info.set(0x38, id);
    info.set_f(0x0c, 7.5);
    r.server.state_mut(pc).motion.path = Some(tsl_sim::path::PathRequest { info });
    let ranges = tsl_sim::combat::with_head_view_doors(&mut r, &mut lenient, pc, None, &[id], |v| {
        let stored = v.use_range(ObjectId(pc), id, [0.0; 3], 1, 0).map(|(range, _)| range);
        // The head's first writes.
        v.set_pathing_goal_range(ObjectId(pc), 0.0).unwrap();
        v.set_pathing_goal(ObjectId(pc), INVALID).unwrap();
        let no_goal = v.use_range(ObjectId(pc), id, [0.0; 3], 1, 0).map(|(range, _)| range);
        v.set_pathing_goal(ObjectId(pc), id).unwrap();
        let reset = v.use_range(ObjectId(pc), id, [0.0; 3], 1, 0).map(|(range, _)| range);
        (stored, no_goal, reset)
    })
    .expect("a head view");
    assert_eq!(ranges.0, Ok(radius + 7.5), "the door is the record's goal: the radius plus the record's goal range");
    assert_eq!(ranges.2, Ok(radius + 0.0), "after the head's own writes: the radius plus the 0 it wrote");
    assert_eq!(ranges.1, Ok(radius + 0.75), "no goal: not the goal's range, the radius plus 0.75");
}

/// The first droid of the administration level and the PeragusDoor1 between the player and it.
fn droid_and_door1(r: &Runner) -> (u32, u32) {
    let area = r.server.area.as_ref().unwrap();
    let near = |tag: &[u8], at: [f32; 2]| {
        area.things()
            .filter_map(|t| match t {
                Thing::Creature(c) if c.data.object.tag.eq_ignore_ascii_case(tag) => Some((c.data.object.id.0, c.data.object.position())),
                Thing::Door(d) if d.object.tag.eq_ignore_ascii_case(tag) => Some((d.object.id.0, d.object.position())),
                _ => None,
            })
            .min_by(|a, b| {
                let d = |p: [f32; 3]| (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2);
                d(a.1).total_cmp(&d(b.1))
            })
            .expect("the object")
            .0
    };
    (near(b"g_assassindrd01", [-14.5, -29.0]), near(b"peragusdoor1", [-19.2, -22.3]))
}

#[test]
fn a_click_on_the_door_ends_an_attack_that_found_no_path() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let (droid, door1) = droid_and_door1(&r);
    r.set_position(pc, [-21.2, -20.9, 9.05]);
    assert_eq!(door(&r, door1).open_state, 0, "PeragusDoor1 is closed");
    let out = r.handle_client_frame(1, pc, &attack_message(droid, 8));
    assert_eq!(out.handled.as_ref().map(|h| h.ret), Ok(Some(1)), "{out:?}");
    frames(&mut r, &mut lenient, 8.0);
    let alive = r.creature_of(droid).is_some_and(|c| c.data.object.current_hp as i32 > 0);
    assert!(alive, "the droid beyond the closed door is not reached");
    assert!(
        r.server.presentation.log.iter().any(|l| l.contains("found no path")),
        "the log says the walk found no path: {:?}",
        r.server.presentation.log.iter().rev().take(4).collect::<Vec<_>>()
    );
    // The queue is the attack's: a combat action and the move or check the head put in front of it.
    let kinds: Vec<u32> = r.server.state(pc).unwrap().actions.nodes.iter().map(|n| n.kind).collect();
    assert!(kinds.contains(&tsl_nwscript::commands::actions::kind::COMBAT), "the combat action is still queued: {kinds:#x?}");

    // The click on the door.
    let message = tsl_net::toserver::client::open_door(door1 | 0x8000_0000, tsl_net::toserver::client::DOOR_OPEN);
    let out = r.handle_client_frame(1, pc, &message);
    assert_eq!(out.handled.as_ref().map(|h| h.ret), Ok(Some(1)), "{out:?}");
    let kinds: Vec<u32> = r.server.state(pc).unwrap().actions.nodes.iter().map(|n| n.kind).collect();
    assert_eq!(kinds, [tsl_nwscript::commands::actions::kind::OPEN_DOOR], "the fight's queue was cleared and only the open-door action is queued");
    frames(&mut r, &mut lenient, 8.0);
    assert_ne!(door(&r, door1).open_state, 0, "the door opens");
}

/// A queued use is not a fight (the AI state is 0x1a, not below 10): a click on a door behind it queues behind it, and
/// the log says the queue was kept.
#[test]
fn a_click_behind_a_queued_use_keeps_the_queue_and_says_so() {
    let Some((mut r, _)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let (_, door1) = droid_and_door1(&r);
    let medbay = door_id(&r, "medbaydoor");
    r.queue_mut(pc).add(tsl_nwscript::commands::actions::kind::USE_OBJECT, 0xffff, vec![tsl_sim::actions::Param::Object(medbay)]);
    let message = tsl_net::toserver::client::open_door(door1 | 0x8000_0000, tsl_net::toserver::client::DOOR_OPEN);
    let out = r.handle_client_frame(1, pc, &message);
    assert_eq!(out.handled.as_ref().map(|h| h.ret), Ok(Some(1)), "{out:?}");
    let kinds: Vec<u32> = r.server.state(pc).unwrap().actions.nodes.iter().map(|n| n.kind).collect();
    assert!(kinds.ends_with(&[tsl_nwscript::commands::actions::kind::USE_OBJECT, tsl_nwscript::commands::actions::kind::OPEN_DOOR]), "the open-door action waits behind the use: {kinds:#x?}");
    assert!(r.server.presentation.log.iter().any(|l| l.contains("ActionManager(2)") && l.contains("keeps its queue")), "the log says why: {:?}", r.server.presentation.log.iter().rev().take(3).collect::<Vec<_>>());
}

#[test]
fn the_attacker_is_locked_on_the_door_it_bashes() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let id = door_id(&r, "medbaydoor");
    let lock = tsl_combat::CreatureField(0x104c, 4);
    assert_eq!(tsl_sim::combat::field(&r, pc, lock), 0, "no lock before the attack");
    stand_by_the_medical_bay_door(&mut r, pc);
    r.handle_client_frame(1, pc, &attack_message(id, 0));
    frames(&mut r, &mut lenient, 5.0);
    assert_eq!(tsl_sim::combat::field(&r, pc, lock), id, "the player's names the door");
}

/// The target menu offers Bash on a door that has opened since: AddAttackAction takes no open door
/// and the combat action ends at once - the log says so instead of nothing.
#[test]
fn an_attack_on_an_open_door_says_why_nothing_starts() {
    let Some((mut r, _)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let id = door_id(&r, "medbaydoor");
    if let Some(Thing::Door(d)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(id)) {
        d.open_state = 2;
    }
    stand_by_the_medical_bay_door(&mut r, pc);
    let out = r.handle_client_frame(1, pc, &attack_message(id, 0));
    assert_eq!(out.handled.as_ref().map(|h| h.ret), Ok(Some(1)), "{out:?}");
    assert!(r.creature_of(pc).unwrap().data.combat_round.actions.iter().all(|a| a.target != id), "no round action on the open door");
    let said = r.server.presentation.log.iter().any(|l| l.contains("put no action in its combat round") && l.contains("the door is open"));
    assert!(said, "the log says why: {:?}", r.server.presentation.log.iter().rev().take(4).collect::<Vec<_>>());
}

/// Lenient, remembering the scripts that were run (name, object).
struct Recording {
    inner: Lenient,
    ran: Vec<(String, u32)>,
}

impl tsl_sim::script::Observer for Recording {
    fn run_started(&mut self, run: &tsl_sim::script::RunInfo) {
        self.ran.push((run.script.clone(), run.self_object));
    }
    fn call(&mut self, routine: u16, name: &str, args: &[Value], ours: Answer) -> Answer {
        self.inner.call(routine, name, args, ours)
    }
}

/// AIUpdate: a creature in combat whose countdown has run out runs its
/// script of slot 6 (ScriptEndRound: the player's k_hen_combend01, the droids' k_def_combend01, which run k_ai_master)
/// unless it is dead: every 3 s while the fight goes on. the standalone flow is there and off by default (`Runner::combat_script`):
/// with it off the call is counted as not modelled, with the reason.
#[test]
fn the_combat_script_runs_every_three_seconds_of_combat_when_it_is_on() {
    for on in [false, true] {
        let Some((mut r, lenient)) = runner() else { return };
        let mut rec = Recording { inner: lenient, ran: Vec::new() };
        if on {
            r.enable_combat_script();
        }
        let pc = r.server.party.creatures[0];
        let (droid, door1) = droid_and_door1(&r);
        r.set_position(pc, [-27.2, -12.6, 9.06]);
        r.door_event(door1, pc, true, &mut rec);
        for _ in 0..60 {
            r.frame(33_333, &mut rec);
        }
        r.handle_client_frame(1, pc, &attack_message(droid, 8));
        for _ in 0..(12 * 30) {
            r.frame(33_333, &mut rec);
        }
        let ends = rec.ran.iter().filter(|(name, who)| name == "k_hen_combend01" && *who == pc).count();
        let counted = r.stats.engine_not_modelled.iter().find(|(k, _)| k.contains("the combat script (ScriptEndRound every 3 s")).map(|(_, n)| *n);
        if on {
            assert!(ends >= 1, "the player's end-of-round script ran {ends} times in 12 s of combat: {:?}", rec.ran.iter().filter(|(n, _)| n.contains("combend")).collect::<Vec<_>>());
            assert_eq!(counted, None, "no longer counted as not modelled");
        } else {
            assert_eq!(ends, 0, "off: no end-of-round script");
            assert!(counted.is_some_and(|n| n > 0), "off: counted as not modelled: {:?}", r.stats.engine_not_modelled);
        }
    }
}

/// CSWSCreature::ClearAction ends by letting go of a lock it finds (SetLockOrientationToObject(OBJECT_INVALID, 0)):
/// the door's death clears the attacker's actions (ClearAllActions(1)), so the player is locked on nothing after it.
#[test]
fn the_lock_is_let_go_when_the_attack_ends() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let id = door_id(&r, "medbaydoor");
    equip_the_plasma_torch(&mut r, &mut lenient, pc);
    stand_by_the_medical_bay_door(&mut r, pc);
    r.handle_client_frame(1, pc, &attack_message(id, 0));
    let lock = tsl_combat::CreatureField(0x104c, 4);
    let mut locked = false;
    for _ in 0..(8 * 30) {
        r.frame(33_333, &mut lenient);
        locked |= tsl_sim::combat::field(&r, pc, lock) == id;
    }
    assert!(locked, "the player was locked on the door while the attack ran");
    assert_ne!(door(&r, id).open_state, 0, "the door is open");
    assert!(matches!(tsl_sim::combat::field(&r, pc, lock), 0 | INVALID), "after the attack ended the lock is let go: {:#x}", tsl_sim::combat::field(&r, pc, lock));
    assert!(r.orientation_lock(pc).is_none(), "the viewer's accessor says none");
}
