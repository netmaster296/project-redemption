//! The player controller over 101PER's real walkmesh (TSL_DIR, or the Steam install; skipped
//! without one). The module's entry point (where the test save's player stands too) is inside
//! the kolto tank the Exile wakes up in: its floor is an island of walkmesh (room 65's faces 13
//! and 14, about 2.2 m by 1.4 m) that non-walkable faces close on the south and west, with no
//! walkmesh beyond its north and east edges. Open floor in the medical bay, outside the tank,
//! shows the player walking.

use std::path::PathBuf;

use glam::Vec3;
use tsl_render::area::Area;
use tsl_render::player::{MoveInput, Moved, PlayerController, Walkmesh};
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};
use tsl_walkmesh::DirectLine;

const DT: f32 = 1.0 / 30.0;
const RUN: MoveInput = MoveInput { forward: 1.0, strafe: 0.0, run: true };
/// Open floor in the medical bay, outside the tank.
const MEDICAL_BAY: [f32; 3] = [-4.65, 18.5, 9.05];

fn install() -> Option<PathBuf> {
    let dir = std::env::var_os("TSL_DIR").map(PathBuf::from).or_else(tsl_render::steam_install)?;
    if dir.join("chitin.key").is_file() {
        Some(dir)
    } else {
        eprintln!("no KOTOR II install (set TSL_DIR): skipped");
        None
    }
}

/// 101PER's walkmesh, its entry point, and a player made from a player character's appearance.
fn load() -> Option<(tsl_walkmesh::Area, Vec3, PlayerController)> {
    let root = install()?;
    let mut res = Resources::new(&root, Some("101per"), DEFAULT_TEXTURE_PACK).unwrap();
    let area = Area::load(&mut res, "101per", false).unwrap();
    let walk = tsl_render::walk::load(&mut res, &area.layout).unwrap();
    let appearance = res.table("appearance").unwrap();
    let speeds = res.table("creaturespeed").unwrap();
    let row = (0..appearance.rows()).find(|&r| appearance.get(r, "label") == Some("P_MAL_A_MED_01")).unwrap();
    let player = PlayerController::new(Vec3::ZERO, 0.0).with_appearance(&appearance, &speeds, row);
    let (entry, _) = area.entry.unwrap();
    Some((walk, Vec3::from(entry), player))
}

fn placed(template: &PlayerController, walk: &tsl_walkmesh::Area, at: Vec3) -> PlayerController {
    let mut player = PlayerController { pos: at, ..template.clone() };
    player.settle(walk);
    player
}

#[test]
fn eight_directions_stay_on_walkable_faces() {
    let Some((walk, entry, template)) = load() else { return };
    assert_eq!((template.radius, template.walk_speed, template.run_speed), (0.35, 1.7, 5.4));
    for (start, open) in [(entry, false), (Vec3::from(MEDICAL_BAY), true)] {
        for direction in 0..8 {
            let yaw = direction as f32 * 45.0;
            let mut player = placed(&template, &walk, start);
            let mut walked = 0;
            for step in 0..200 {
                let (before, hint) = (player.pos, player.room_hint);
                let moved = player.step(&walk, RUN, yaw, DT);
                let at = format!("from {start} at yaw {yaw}, step {step}: {moved:?} to {}", player.pos);
                assert!(walk.position_walkable(player.pos.to_array()).unwrap(), "left the walkable faces {at}");
                match moved {
                    Moved::Walked | Moved::Slid => {
                        walked += 1;
                        let (z, _) = tsl_walkmesh::compute_height(&walk, player.pos.to_array(), true, hint).unwrap();
                        assert_eq!(player.pos.z.to_bits(), z.to_bits(), "{at}");
                    }
                    Moved::Blocked => assert_eq!(player.pos, before, "{at}"),
                    Moved::Idle => panic!("idle with input {at}"),
                }
            }
            if open {
                assert!(walked >= 10, "the medical bay floor let only {walked} steps through at yaw {yaw}");
            }
        }
    }
}

/// Running west from the entry stops at the tank's west wall, about 0.7 m out; the next step is
/// refused (TestDirectLine: a non-walkable face within the player's radius).
#[test]
fn the_tanks_west_wall_refuses_a_step() {
    let Some((walk, entry, template)) = load() else { return };
    let mut player = placed(&template, &walk, entry);
    for _ in 0..60 {
        player.step(&walk, RUN, 180.0, DT);
    }
    assert!((0.8..1.0).contains(&player.pos.x) && player.pos.y == entry.y, "{}", player.pos);
    let into = player.pos - Vec3::new(0.2, 0.0, 0.0);
    assert_eq!(Walkmesh::test_direct_line(&walk, player.pos, into, player.radius, player.height), Some(DirectLine::Blocked));
    let before = player.pos;
    assert_eq!(player.step(&walk, RUN, 180.0, DT), Moved::Blocked);
    assert_eq!(player.pos, before);
}

/// The same inputs from the same place end at the same bits, walkmesh loaded twice.
#[test]
fn same_inputs_same_positions() {
    let run = || {
        let (walk, _, template) = load()?;
        let mut player = placed(&template, &walk, Vec3::from(MEDICAL_BAY));
        let mut trail = Vec::new();
        for frame in 0..600u32 {
            let input = MoveInput {
                forward: [1.0, 0.5, 0.0, -1.0][(frame / 50 % 4) as usize],
                strafe: [0.0, 1.0, -0.5][(frame / 70 % 3) as usize],
                run: frame / 90 % 2 == 0,
            };
            let yaw = (frame * 7 % 360) as f32;
            player.step(&walk, input, yaw, DT);
            trail.push((player.pos.to_array().map(f32::to_bits), player.facing.to_bits()));
        }
        Some((player.pos, trail))
    };
    let Some((first, trail)) = run() else { return };
    let (second, again) = run().unwrap();
    assert_eq!(first.to_array().map(f32::to_bits), second.to_array().map(f32::to_bits));
    assert_eq!(trail, again);
    assert!(first.distance(Vec3::from(MEDICAL_BAY)) > 0.5, "the scripted walk went nowhere: {first}");
}
