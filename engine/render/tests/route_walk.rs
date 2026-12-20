//! --play's G over a real area (TSL_DIR, or the Steam install; skipped without one): routes the
//! server's pathfinder plans (tsl-sim's path requests, among the area's doors, placeables and
//! creatures) from the module's entry point to its waypoints, walked by the player controller
//! frame by frame. A route ends at its waypoint unless a door or creature stops the walk (the
//! player would open the door with E); the player never leaves the walkmesh.

use std::path::PathBuf;

use glam::Vec3;
use tsl_render::area::Area;
use tsl_render::player::{Moved, PlayerController, Route, World};
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};

const DT: f32 = 1.0 / 30.0;
const MODULE: &str = "203tel";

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
fn routes_to_waypoints_are_walked() {
    let Some(root) = install() else { return };
    let mut res = Resources::new(&root, Some(MODULE), DEFAULT_TEXTURE_PACK).unwrap();
    let mut area = Area::load(&mut res, MODULE, true).unwrap();
    let sim = area.sim.take().expect("the area's objects placed");
    let points = res.read(&area.name, "pth").ok().flatten().and_then(|pth| tsl_sim::path::PathPoints::parse(&pth)).unwrap_or_default();
    assert!(!points.points.is_empty(), "{MODULE} has path points");
    let mut paths = tsl_sim::path::Paths::new(points);
    let world = World::Sim(Box::new(sim));
    let (entry, _) = area.entry.expect("an entry point");
    let template = PlayerController::new(Vec3::from(entry), 0.0);
    let walker = tsl_walkmesh::Walker::new(tsl_walkmesh::NO_OBJECT, template.radius, template.radius, template.height);
    let World::Sim(sim) = &world else { unreachable!() };
    let waypoints = sim.things().filter(|t| matches!(t, tsl_sim::Thing::Waypoint(_))).count();
    let (mut planned, mut arrived, mut near, mut stopped, mut frames_total) = (0, 0, 0, 0, 0);
    let mut after = usize::MAX;
    for _ in 0..waypoints.min(12) {
        let mut player = template.clone();
        player.settle(&world.walking(&walker));
        let Some((mut route, tag, goal)) = Route::to_next_waypoint(world.ground(None), &mut paths, &walker, player.pos, &mut after) else { break };
        planned += 1;
        let last = *route.points.last().expect("a point");
        let mut frames = 0;
        loop {
            let moved = player.follow(&world.walking(&walker), &mut route, true, DT);
            frames += 1;
            let World::Sim(sim) = &world else { unreachable!() };
            assert!(sim.walkmesh.position_walkable(player.pos.to_array()).unwrap(), "{tag}: left the walkable faces at {}", player.pos);
            match moved {
                Moved::Idle => {
                    arrived += 1;
                    assert_eq!(player.pos.truncate(), last, "{tag}: the route's end");
                    // The pathfinder moves a goal no creature fits at to the nearest spot one
                    // does (ComputeSafeLocation, within 2), or ends at the furthest point
                    // along the line when nothing reaches it.
                    if player.pos.truncate().distance(goal.truncate()) < 3.0 {
                        near += 1;
                    }
                    break;
                }
                Moved::Blocked => {
                    stopped += 1;
                    break;
                }
                _ => assert!(frames < 30 * 120, "{tag}: still walking after two minutes"),
            }
        }
        frames_total += frames;
    }
    eprintln!("{MODULE}: {waypoints} waypoints, {planned} routes planned, {arrived} walked to the end ({near} within 3 of the waypoint), {stopped} stopped by a door or creature, {frames_total} frames");
    assert!(near > 0, "no route walked to its waypoint");
}
