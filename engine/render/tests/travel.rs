//! --play's subareas and transitions over 203TEL (TSL_DIR, or the Steam install; skipped
//! without one): the player running frame by frame onto the transition trigger to 204TEL
//! enters it, the transition starts, and half a second later it
//! goes to 204tel's waypoint "from_203tel".

use std::path::PathBuf;

use glam::Vec3;
use tsl_render::area::Area;
use tsl_render::player::{TRANSITION_DELAY, Travel};
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};
use tsl_sim::Thing;

fn install() -> Option<PathBuf> {
    let dir = std::env::var_os("TSL_DIR").map(PathBuf::from).or_else(tsl_render::steam_install)?;
    if dir.join("chitin.key").is_file() {
        Some(dir)
    } else {
        eprintln!("no KOTOR II install (set TSL_DIR): skipped");
        None
    }
}

#[test]
fn walking_onto_the_trigger_to_204tel_goes_there() {
    let Some(root) = install() else { return };
    let mut res = Resources::new(&root, Some("203tel"), DEFAULT_TEXTURE_PACK).unwrap();
    let mut area = Area::load(&mut res, "203tel", true).unwrap();
    let rules = tsl_render::area::world_rules(&res);
    let mut sim = area.sim.take().expect("203tel's simulation");
    let (trigger, centre) = sim
        .things()
        .find_map(|t| match t {
            Thing::Trigger(t) if t.object.tag == b"to_204tel" => {
                let corners: Vec<[f32; 3]> = t.indices.iter().map(|i| t.points[i.unwrap() as usize].map(f32::from_bits)).collect();
                let n = corners.len() as f32;
                Some((t.object.id, corners.iter().fold(Vec3::ZERO, |s, c| s + Vec3::from(*c) / n)))
            }
            _ => None,
        })
        .unwrap();
    let mut travel = Travel::new(tsl_sim::trigger::trap_radius(&rules));
    // From a few metres east of it, in steps of a frame at a run.
    let mut at = centre + Vec3::new(6.0, 0.0, 0.0);
    let mut time = 0.0;
    let step = Vec3::new(-5.4 / 30.0, 0.0, 0.0);
    let mut destination = None;
    while destination.is_none() && time < 10.0 {
        let next = if at.x > centre.x { at + step } else { at };
        time += 1.0 / 30.0;
        destination = travel.after_step(&mut sim, at, next, time);
        at = next;
    }
    assert!(travel.subareas.contains(&trigger), "{:?}", travel.subareas);
    let destination = destination.expect("the transition went");
    assert_eq!((destination.module.as_str(), destination.tag.as_slice()), ("204tel", &b"from_203tel"[..]));
    assert!(time >= TRANSITION_DELAY, "{time}");
    assert!(!travel.pending.pending);
}
