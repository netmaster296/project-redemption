//! Encounters (tsl-encounter over the simulation) on the 151HAR test save: the player is put into
//! an encounter's shape, the encounter starts, picks its creatures, and one comes into the area
//! each frame at its spawn points; their deaths count it down to exhaustion. Needs the install and
//! the save (skipped without them).

use std::path::PathBuf;

use tsl_sim::Thing;
use tsl_sim::encounters::CREATURE_ENCOUNTER;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner(save: &str) -> Option<(Runner, Lenient)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join(save);
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or {save:?}; skipped");
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some((r, lenient))
}

fn encounter(r: &Runner, id: u32) -> tsl_world::Encounter {
    match r.server.area.as_ref().unwrap().get(ObjectId(id)) {
        Some(Thing::Encounter(e)) => (**e).clone(),
        _ => panic!("no encounter {id:#x}"),
    }
}

fn encounters(r: &Runner) -> Vec<u32> {
    let mut v: Vec<u32> = r.server.area.as_ref().unwrap().objects.iter().filter(|(_, t)| matches!(t, Thing::Encounter(_))).map(|(i, _)| i.0).collect();
    v.sort_unstable();
    v
}

fn spawned_by(r: &Runner, enc: u32) -> Vec<u32> {
    let mut v: Vec<u32> = r.server.area.as_ref().unwrap().objects.keys().map(|i| i.0).filter(|&i| tsl_sim::combat::field(r, i, CREATURE_ENCOUNTER) == enc).collect();
    v.sort_unstable();
    v
}

#[test]
fn walking_into_an_encounter_spawns_its_creatures() {
    let Some((mut r, mut lenient)) = runner("151HAR") else { return };
    r.enable_encounters();
    let ids = encounters(&r);
    assert!(!ids.is_empty(), "151HAR has encounters");
    let player = r.server.party.creatures[0];
    let id = ids[0];
    let e = encounter(&r, id);
    assert_eq!((e.active, e.started, e.number_spawned), (1, 0, 0));
    assert_eq!(r.reputation(id, player).map(|v| v <= 10), Some(true), "the encounter is hostile to the player");
    // Centre of the shape.
    let [x0, x1, y0, y1] = e.bounds.map(f32::from_bits);
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let z = r.thing(player).unwrap().object().position()[2];
    assert!(tsl_encounter::in_polygon(&e, cx, cy), "the centre is inside the shape");
    let before = spawned_by(&r, id).len();
    assert_eq!(before, 0);
    assert!(r.jump_to(player, [cx, cy, z], 5.0, false));
    for _ in 0..90 {
        r.frame(33_333, &mut lenient);
    }
    let e = encounter(&r, id);
    let made = spawned_by(&r, id);
    eprintln!("started {} spawned {} made {made:?} left in list {:?}", e.started, e.number_spawned, r.server.state(id).and_then(|s| s.encounter.as_ref()).map(|rt| rt.spawn_list.len()));
    assert_eq!(e.started, 1);
    // RecCreatures = MaxCreatures = 4 and the list holds one kind: four creatures, one per frame.
    assert_eq!(e.number_spawned, 4);
    assert_eq!(made.len(), 4);
    let rt = r.server.state(id).and_then(|s| s.encounter.clone()).unwrap();
    assert!(rt.spawn_list.is_empty());
    assert!(rt.inside.contains(&player));
    // Each stands within reach of one of the spawn points (20 m search).
    let points: Vec<[f32; 4]> = e.spawn_points.iter().map(|p| p.map(f32::from_bits)).collect();
    for &c in &made {
        let p = r.thing(c).unwrap().object().position();
        assert!(points.iter().any(|q| ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt() < 22.0), "{c:#x} at {p:?} is near a spawn point {points:?}");
    }
    // They die one by one: the count falls, the last posts OnExhausted and turns the encounter off.
    for (n, &c) in made.iter().enumerate() {
        r.encounter_creature_gone(id, &mut lenient);
        let e = encounter(&r, id);
        assert_eq!(e.number_spawned as usize, 3 - n, "after {c:#x}");
    }
    let e = encounter(&r, id);
    assert_eq!((e.active, e.started), (0, 0));
}

#[test]
fn encounters_stay_off_unless_enabled() {
    let Some((mut r, mut lenient)) = runner("151HAR") else { return };
    let ids = encounters(&r);
    let player = r.server.party.creatures[0];
    let e = encounter(&r, ids[0]);
    let [x0, x1, y0, y1] = e.bounds.map(f32::from_bits);
    let z = r.thing(player).unwrap().object().position()[2];
    r.jump_to(player, [(x0 + x1) / 2.0, (y0 + y1) / 2.0, z], 5.0, false);
    for _ in 0..60 {
        r.frame(33_333, &mut lenient);
    }
    assert_eq!(encounter(&r, ids[0]).started, 0);
    assert!(spawned_by(&r, ids[0]).is_empty());
}

#[test]
fn without_spawn_points_they_come_out_of_sight() {
    let Some((mut r, mut lenient)) = runner("151HAR") else { return };
    r.enable_encounters();
    let id = encounters(&r)[0];
    let player = r.server.party.creatures[0];
    if let Some(Thing::Encounter(e)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(id)) {
        e.spawn_points.clear();
    }
    let e = encounter(&r, id);
    let [x0, x1, y0, y1] = e.bounds.map(f32::from_bits);
    let z = r.thing(player).unwrap().object().position()[2];
    r.jump_to(player, [(x0 + x1) / 2.0, (y0 + y1) / 2.0, z], 5.0, false);
    for _ in 0..90 {
        r.frame(33_333, &mut lenient);
    }
    let e = encounter(&r, id);
    let made = spawned_by(&r, id);
    eprintln!("started {} spawned {} made {made:?}", e.started, e.number_spawned);
    assert_eq!((e.started, e.number_spawned as usize), (1, made.len()));
    // Whatever ComputeNonVisibleLocation found, it is within its 20 m ring of the encounter.
    let at = e.object.position();
    for &c in &made {
        let p = r.thing(c).unwrap().object().position();
        assert!(((p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2)).sqrt() < 30.0, "{c:#x} at {p:?}, the encounter at {at:?}");
    }
}

/// is the same function as the subarea code's polygon test (a
/// trigger's): tsl-encounter's copy answers as tsl-sim's over every encounter of every module and a
/// grid of points around it.
#[test]
fn the_polygon_test_is_the_subarea_codes() {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    if !game.join("chitin.key").exists() {
        return;
    }
    let mut checked = 0;
    for m in ["103per", "151har", "152har", "204tel", "209tel", "231tel", "303nar", "351nar", "402dxn", "504ond", "506ond"] {
        let Ok(server) = Server::load_module(&game, m) else { continue };
        let Some(area) = server.area.as_ref() else { continue };
        for t in area.objects.values() {
            let Thing::Encounter(e) = t else { continue };
            let corner = |k: usize| -> tsl_walkmesh::Checked<[f32; 3]> {
                let i = e.indices.get(k).copied().flatten().ok_or(tsl_walkmesh::Bad)? as usize;
                Ok(e.points.get(i).ok_or(tsl_walkmesh::Bad)?.map(f32::from_bits))
            };
            let [x0, x1, y0, y1] = e.bounds.map(f32::from_bits);
            for i in -6..=26 {
                for j in -6..=26 {
                    let (x, y) = (x0 + (x1 - x0) * i as f32 / 20.0, y0 + (y1 - y0) * j as f32 / 20.0);
                    let theirs = tsl_sim::subarea::in_polygon(e.indices.len(), corner, x, y).unwrap();
                    assert_eq!(tsl_encounter::in_polygon(e, x, y), theirs, "{m} {:#x} at ({x}, {y})", e.object.id.0);
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 1000, "{checked} points");
}

#[test]
fn an_encounter_leaves_the_area_joins_it_again_and_is_destroyed() {
    let Some((mut r, _)) = runner("151HAR") else { return };
    r.enable_encounters();
    let id = encounters(&r)[0];
    let oid = ObjectId(id);
    fn area(r: &Runner) -> &tsl_sim::server::SimArea {
        r.server.area.as_ref().unwrap()
    }
    let at = encounter(&r, id).object.position();
    assert!(area(&r).list.contains(&oid) && area(&r).subareas.contains(&oid));
    r.encounter_leaves_area(id);
    assert!(!area(&r).list.contains(&oid) && !area(&r).subareas.contains(&oid), "out of both lists");
    let e = encounter(&r, id);
    assert_eq!(e.object.position(), [0.0; 3], "RemoveFromArea's SetPosition(0, 0, 0)");
    assert_eq!(e.object.area.0, 0x7f00_0000);
    r.encounter_joins_area(id, at, 0).unwrap();
    assert!(area(&r).list.contains(&oid) && area(&r).subareas.contains(&oid));
    assert_eq!(encounter(&r, id).object.position(), at);
    assert_eq!(area(&r).subareas.iter().filter(|&&o| o == oid).count(), 1, "appended once");
    // Sorted by x as AddObjectToArea leaves it.
    let xs: Vec<f32> = area(&r).list.iter().filter_map(|i| area(&r).objects.get(i)).map(|t| t.object().position()[0]).collect();
    assert!(xs.windows(2).all(|p| p[0] <= p[1]), "{xs:?}");
    let freed = r.destroy_encounter(id);
    use tsl_encounter::life::Freed;
    assert_eq!(freed.first(), Some(&Freed::Creatures));
    assert!(freed.contains(&Freed::InsideList) && freed.contains(&Freed::Points) && freed.contains(&Freed::Indices));
    assert!(!area(&r).list.contains(&oid) && !area(&r).objects.contains_key(&oid) && !r.server.ai.levels.contains_key(&id));
}
