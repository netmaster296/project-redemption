use super::*;
use tsl_world::ObjectId;
use tsl_world::encounter::EncounterCreature;

/// A shape the way LoadEncounterGeometry leaves it: the corners, indices 0..n, the bounding box.
fn shaped(corners: &[[f32; 2]], z: f32) -> Encounter {
    let mut e = Encounter::new(ObjectId(0x77), &tsl_world::NoRules);
    e.points = corners.iter().map(|c| [c[0].to_bits(), c[1].to_bits(), z.to_bits()]).collect();
    e.indices = (0..corners.len() as u32).map(Some).collect();
    let xs = corners.iter().map(|c| c[0]);
    let ys = corners.iter().map(|c| c[1]);
    e.bounds = [xs.clone().fold(f32::MAX, f32::min), xs.fold(f32::MIN, f32::max), ys.clone().fold(f32::MAX, f32::min), ys.fold(f32::MIN, f32::max)].map(f32::to_bits);
    e.creatures = vec![EncounterCreature { resref: *b"g_rakghoul\0\0\0\0\0\0", cr: 1.0f32.to_bits(), single_spawn: 0, guaranteed: 0 }];
    e
}

/// 151HAR's first assspawn shape: x 19.1 to 22.9, y 111.5 to 117.0.
fn hawk() -> Encounter {
    shaped(&[[19.1, 111.5], [22.9, 111.5], [22.9, 117.0], [19.1, 117.0]], 1.5)
}

#[test]
fn the_target_is_inside_the_shape_with_room_to_spare() {
    let e = hawk();
    let [x, y, z] = interior_point(&e).unwrap();
    assert!(in_polygon(&e, x, y));
    for (dx, dy) in [(MARGIN, 0.0), (-MARGIN, 0.0), (0.0, MARGIN), (0.0, -MARGIN)] {
        assert!(in_polygon(&e, x + dx, y + dy), "{x} {y} + ({dx}, {dy})");
    }
    // The middle of the box (21.0, 114.25), found on the 0.25 grid that starts at the box's corner.
    assert!((x - 21.0).abs() <= STEP && (y - 114.25).abs() <= STEP, "{x} {y}");
    assert_eq!(z, 1.5);
}

#[test]
fn a_thin_shape_gets_its_inside_without_the_margin() {
    // 1 m wide: no point has 0.75 m on both sides, so any inside point does.
    let e = shaped(&[[0.0, 0.0], [1.0, 0.0], [1.0, 10.0], [0.0, 10.0]], 0.0);
    let [x, y, _] = interior_point(&e).unwrap();
    assert!(in_polygon(&e, x, y));
    assert!((y - 5.0).abs() <= STEP);
}

#[test]
fn a_concave_shape_is_not_judged_by_its_box() {
    // An L: the middle of its box (5, 5) is outside it.
    let e = shaped(&[[0.0, 0.0], [10.0, 0.0], [10.0, 3.0], [3.0, 3.0], [3.0, 10.0], [0.0, 10.0]], 0.0);
    assert!(!in_polygon(&e, 5.0, 5.0));
    let [x, y, _] = interior_point(&e).unwrap();
    assert!(in_polygon(&e, x, y));
}

#[test]
fn no_shape_no_target() {
    let mut e = hawk();
    e.points.clear();
    e.indices.clear();
    assert_eq!(interior_point(&e), None);
    let mut e = hawk();
    e.bounds = [5.0f32, 1.0, 5.0, 1.0].map(f32::to_bits);
    assert_eq!(interior_point(&e), None, "a box that is not one");
}

#[test]
fn eligible_means_on_unstarted_and_unspent_with_creatures() {
    assert!(eligible(&hawk()));
    let changes: [fn(&mut Encounter); 5] = [|e| e.active = 0, |e| e.started = 1, |e| e.number_spawned = 1, |e| e.creatures.clear(), |e| e.max_creatures = 0];
    for change in changes {
        let mut e = hawk();
        change(&mut e);
        assert!(!eligible(&e));
    }
}

fn shift(x: f32, y: f32, e: &mut Encounter) {
    for p in e.points.iter_mut() {
        p[0] = (f32::from_bits(p[0]) + x).to_bits();
        p[1] = (f32::from_bits(p[1]) + y).to_bits();
    }
    let [x0, x1, y0, y1] = e.bounds.map(f32::from_bits);
    e.bounds = [x0 + x, x1 + x, y0 + y, y1 + y].map(f32::to_bits);
}

#[test]
fn the_nearest_hostile_eligible_encounter_is_picked() {
    let near = hawk();
    let mut far = hawk();
    shift(100.0, 0.0, &mut far);
    let mut spent = hawk();
    spent.number_spawned = 2;
    let mut friendly = hawk();
    shift(1.0, 0.0, &mut friendly);
    let from = [20.0, 112.0, 0.0];
    let entries = [
        Entry { id: 4, e: &far, hostile: true },
        Entry { id: 3, e: &spent, hostile: true },
        Entry { id: 2, e: &friendly, hostile: false },
        Entry { id: 1, e: &near, hostile: true },
    ];
    let t = pick(from, &entries).unwrap();
    assert_eq!(t.id, 1, "the friendly one is nearer but does not take the leader for an enemy, the spent one is out");
    assert!(in_polygon(&near, t.at[0], t.at[1]));
    // Only a friendly one left: it is still the target (the log says it is not hostile).
    assert_eq!(pick(from, &entries[2..3]).map(|t| t.id), Some(2));
    assert_eq!(pick(from, &entries[1..2]), None);
    assert_eq!(pick(from, &[]), None);
}

fn spawned(tag: &str, x: f32, y: f32) -> Spawned {
    Spawned { tag: tag.as_bytes().to_vec(), at: [x, y, 0.0] }
}

fn run(e: &Encounter, left: usize, made: &[Spawned]) -> Result<String, String> {
    judge(&Outcome { e, spawn_left: left, spawned: made, allowed: &[b"G_RAKGHOUL".to_vec()] })
}

#[test]
fn the_judge_holds_expected_rules() {
    let mut e = hawk();
    e.started = 1;
    e.rec_creatures = 2;
    e.max_creatures = 4;
    e.object.set_position([21.0, 114.0, 0.0].map(f32::to_bits), false);
    let ok = [spawned("g_rakghoul", 20.0, 113.0), spawned("G_RAKGHOUL", 25.0, 118.0)];
    assert!(run(&e, 0, &ok).is_ok());
    assert!(run(&e, 1, &ok).unwrap_err().contains("still in the spawn list"));
    assert!(run(&e, 0, &[]).unwrap_err().contains("started and spawned nothing"));
    e.started = 0;
    assert!(run(&e, 0, &[]).unwrap_err().contains("never started"));
    e.started = 1;
    let five: Vec<Spawned> = (0..5).map(|_| spawned("g_rakghoul", 21.0, 114.0)).collect();
    assert!(run(&e, 0, &five).unwrap_err().contains("MaxCreatures"));
    assert!(run(&e, 0, &[spawned("sith_soldier", 21.0, 114.0)]).unwrap_err().contains("not from the creature list"));
    // Without spawn points a creature is placed near the encounter (30 m) and no farther.
    assert!(run(&e, 0, &[spawned("g_rakghoul", 21.0 + 30.0, 114.0)]).is_ok());
    assert!(run(&e, 0, &[spawned("g_rakghoul", 21.0 + 40.0, 114.0)]).unwrap_err().contains("out of reach"));
    // With spawn points, within 20 m of one of them (or still near the encounter, the fallback).
    e.spawn_points = vec![[100.0f32.to_bits(), 100.0f32.to_bits(), 0, 0]];
    assert!(run(&e, 0, &[spawned("g_rakghoul", 100.0 + 19.0, 100.0)]).is_ok());
    assert!(run(&e, 0, &[spawned("g_rakghoul", 21.0, 114.0)]).is_ok(), "no room at the point: near the encounter");
    assert!(run(&e, 0, &[spawned("g_rakghoul", 60.0, 60.0)]).is_err());
}
