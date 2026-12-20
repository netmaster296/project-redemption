//! G's route and the creatures it meets (round 6, fix6-dispatched-ids-and-reply-choice), over the 101PER test save as --play
//! --scripts --client match loads it: the player walks in --play's own copy of the area, whose creatures are numbered of their
//! own, and the simulation (the server) has its own numbers (walking 0x9f is sim 0xa1: p1.log of fix5-fight-102per-103per).
//!
//! the engine has one world. WalkUpdateLocationDistance asks for the creature a refused step meets, then
//! GetCreatureByGameObjectID of its id; a creature it finds none of ends the walk. Each test names the game's rule
//! it stands for. Every one needs the install and <test-saves> and passes silently without them (as the
//! other sessions' tests do).

use glam::{Vec2, Vec3};
use tsl_render::overlay::Overlay;
use tsl_render::player::{Bump, Route, World};
use tsl_walkmesh::walk::walk_field;
use tsl_world::ObjectId;

use super::conversation_window_tests::{Session, session};

/// A creature of the simulation other than the player, with the instance the scene shows it by.
fn some_creature(s: &Session, skip: usize) -> (u32, usize) {
    let pc = s.ui.sim.pc;
    let mut found: Vec<(u32, usize)> = s.ui.sim.instances.iter().map(|(&id, &i)| (id, i)).filter(|&(id, _)| id != pc && s.ui.sim.runner.creature_of(id).is_some()).collect();
    found.sort_unstable();
    found.get(skip).copied().expect("a creature the scene shows")
}

/// The creature put in the player's own faction (STANDARD_FACTION_FRIENDLY_1, 2): PlotPathAroundCreature walks round a creature
/// that is no enemy (CAvoidCreature's begin: a hostile creature in the way is a failed path, k_def_pathfail01 runs, and the
/// walker has no way round it).
fn friendly(s: &mut Session, id: u32) {
    let pc = s.ui.sim.pc;
    tsl_sim::script_misc::answer(&mut s.ui.sim.runner, &mut tsl_sim::script::Quiet, pc, "ChangeToStandardFaction", &[super::Value::Object(id), super::Value::Int(2)]);
    assert!(s.ui.sim.runner.reputation(id, pc).is_some_and(|r| r > 10), "{id:#x} is no enemy of the player");
}

/// The walking world's copy of the simulation creature `sim_id` numbered `new` in the walking world (the scene's instance and
/// the walking copy both carry it), as the walking world numbers a creature the simulation numbers otherwise.
fn renumber(s: &mut Session, sim_id: u32, new: u32) {
    let instance = s.ui.sim.instance_of(sim_id).expect("the simulation's creature has a scene instance");
    crate::walk_creatures::mirror(&s.ui.sim, &s.scene, &mut s.play);
    let mine = s.scene.instances[instance].placed.object.expect("the instance names the walking world's creature");
    let World::Sim(walk) = &mut s.play.world else { panic!("the walking world is --play's own copy") };
    let mut thing = walk.objects.remove(&mine).expect("the walking world has the creature");
    let tsl_sim::Thing::Creature(c) = &mut thing else { panic!("a creature") };
    c.data.object.id = ObjectId(new);
    walk.objects.insert(ObjectId(new), thing);
    walk.list.retain(|o| *o != mine);
    walk.add_to_list(ObjectId(new));
    s.scene.instances[instance].placed.object = Some(ObjectId(new));
}

/// An id no creature of either world has.
fn fresh_id(s: &Session) -> u32 {
    let sim = s.ui.sim.runner.server.area.as_ref().unwrap().list.iter().map(|o| o.0).max().unwrap_or(0);
    let World::Sim(walk) = &s.play.world else { panic!() };
    let walking = walk.list.iter().map(|o| o.0).max().unwrap_or(0);
    sim.max(walking) + 1
}

/// A route from where the player stands to a point of the walkmesh 5 to 15 m away that the pathfinder reaches, whose first
/// point is more than 3 m off: a first leg that is a real walk. The save's own spot is in a closed part of the module (the
/// pathfinder will not cross a closed door: it answers a half-metre stub), so the player is put at one of the open floors the
/// drive's walk crosses (tools/playthrough.py's fights in 101PER) when the spot he stands on has none.
fn route(s: &mut Session) -> Route {
    // The planner's walker, as the drive's `goto=` makes it: the player's radius and height, the personal space 0.5 the path
    // test plans with.
    let walker = tsl_walkmesh::Walker::new(s.play.walker.id, s.play.player.radius, 0.5, s.play.player.height);
    let spots = [None, Some(Vec3::new(68.0, -40.0, 9.05)), Some(Vec3::new(74.0, -30.0, 9.05)), Some(Vec3::new(68.5, -47.6, 9.05)), Some(Vec3::new(-8.9, -1.3, 9.06))];
    for spot in spots {
        if let Some(at) = spot {
            s.play.player.pos = at;
        }
        let World::Sim(walk) = &s.play.world else { panic!("the walking world is --play's own copy") };
        let from = s.play.player.pos;
        for reach in [8.0f32, 6.0, 10.0, 12.0, 5.0, 15.0] {
            for k in 0..16 {
                let angle = k as f32 * std::f32::consts::TAU / 16.0;
                let goal = from + Vec3::new(angle.cos(), angle.sin(), 0.0) * reach;
                if let Some(route) = Route::plan(walk, &mut s.play.paths, &walker, from, goal)
                    && route.points.first().is_some_and(|p| p.distance(from.truncate()) > 3.0)
                {
                    return route;
                }
            }
        }
    }
    panic!("a point 5 to 15 m from the player that the pathfinder reaches with a first leg longer than 3 m");
}

/// One frame of the overlay (the bumps, the dispatched), as the window runs it.
fn frame(s: &mut Session) {
    s.ui.frame(1.0 / 30.0, &mut s.scene, Some(&mut s.play), false);
}

/// The walk's way round the simulation's creature `sim_id`: the route's first leg with the creature put on it (the point
/// `fraction` of the way, `aside` metres to the side) and the walking world naming it `walking`; the route and the walk's
/// dispatched request after one frame.
fn meet(s: &mut Session, sim_id: u32, walking: u32, fraction: f32, aside: f32) {
    s.play.route = Some(route(s));
    let from = s.play.player.pos;
    let first = s.play.route.as_ref().unwrap().points[0];
    let way = (first - from.truncate()).normalize();
    let at = from.truncate() + (first - from.truncate()) * fraction + Vec2::new(-way.y, way.x) * aside;
    s.ui.sim.runner.set_position(sim_id, [at.x, at.y, from.z]);
    crate::walk_creatures::mirror(&s.ui.sim, &s.scene, &mut s.play);
    s.play.route_detour = Some(walking);
    frame(s);
}

/// `sim_creature_met`: the simulation's id of the creature the walking world names. Fails on a lookup that carries the walking
/// id over unchanged (what the dispatched did before round 6: the walking 0x9f was looked up as the simulation's 0x9f).
#[test]
fn a_creature_the_walk_meets_is_named_by_the_simulations_id_when_the_walking_copy_numbers_it_otherwise() {
    let Some(mut s) = session("detour-ids") else { return };
    let (id, _) = some_creature(&s, 0);
    crate::walk_creatures::mirror(&s.ui.sim, &s.scene, &mut s.play);
    let met = |s: &Session, walking: u32, server: bool| crate::walk_creatures::sim_creature_met(&s.ui.sim, &s.scene, server, walking);
    let instance = s.ui.sim.instance_of(id).unwrap();
    let mine = s.scene.instances[instance].placed.object.unwrap().0;
    assert_eq!(met(&s, mine, false), Some(id), "the walking world's own id of the creature");
    // The walking world numbers it otherwise (the ids offset: walking 0x9f = sim 0xa1).
    let new = fresh_id(&s);
    renumber(&mut s, id, new);
    assert_eq!(met(&s, new, false), Some(id), "named by the renumbered id");
    assert!(s.ui.sim.runner.creature_of(new).is_none(), "the walking id is no creature of the simulation: a raw lookup finds none");
    assert_eq!(met(&s, new + 1, false), None, "an id the scene carries for nothing has no counterpart");
    // The id the simulation gave the creature is the walking world's id of nothing now.
    assert_eq!(met(&s, id, false), None, "the simulation's own id is not a walking id of the creature once the walking world numbers it otherwise");
    // `World::Server` (--client messages): the walk is on the server's own area, the id already is the simulation's.
    assert_eq!(met(&s, id, true), Some(id));
    assert_eq!(met(&s, new, true), None);
}

#[test]
fn a_walking_id_the_simulation_has_no_creature_for_ends_the_walk() {
    let Some(mut s) = session("detour-none") else { return };
    let (id, _) = some_creature(&s, 0);
    friendly(&mut s, id);
    let new = fresh_id(&s);
    renumber(&mut s, id, new);
    // The walking id `id` is now the walking world's id of nothing (unless another copy carries it), and the simulation's id of
    // the creature.
    assert_eq!(crate::walk_creatures::sim_creature_met(&s.ui.sim, &s.scene, false, id), None, "no copy of the walking world carries {id:#x}");
    // Wherever on the first leg the creature stands (the same spots where the next test finds a way round it), the walk ends.
    for fraction in [0.5f32, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8] {
        for aside in [0.0f32, 0.3, -0.3] {
            meet(&mut s, id, id, fraction, aside);
            assert!(s.play.route.is_none(), "the walk ends: the walking world's {id:#x} has no creature of the simulation (at {fraction} / {aside})");
            assert!(s.play.route_detour.is_none(), "the overlay took the request");
        }
    }
}

/// The same walk met through the walking world's own number of the creature: the creature is resolved, walked round
#[test]
fn a_walking_id_the_simulation_has_a_creature_for_is_walked_round_and_the_route_goes_on() {
    let Some(mut s) = session("detour-round") else { return };
    let (id, _) = some_creature(&s, 0);
    friendly(&mut s, id);
    let new = fresh_id(&s);
    renumber(&mut s, id, new);
    // Put it on the first leg where PlotPathAroundCreature finds a way round (it answers 0 on some spots).
    let mut went_on = None;
    for fraction in [0.5f32, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8] {
        for aside in [0.0f32, 0.3, -0.3] {
            meet(&mut s, id, new, fraction, aside);
            if let Some(route) = &s.play.route {
                went_on = Some((fraction, aside, route.request.as_ref().map(|r| (r.info.u(walk_field::AVOIDED), r.info.u(walk_field::BLOCKED)))));
                break;
            }
            // (No way round there: the walk ended; put the creature back out of the way for the next try.)
        }
        if went_on.is_some() {
            break;
        }
    }
    let (fraction, aside, request) = went_on.expect("PlotPathAroundCreature finds a way round the creature somewhere on the first leg");
    assert_eq!(request, Some((id, 1)), "the creature walked round is the simulation's {id:#x} (not the walking world's {new:#x}), counted once; found at {fraction} / {aside}");
}

#[test]
fn the_walks_own_target_is_not_walked_round() {
    let Some(mut s) = session("detour-target") else { return };
    let (id, _) = some_creature(&s, 0);
    friendly(&mut s, id);
    let pc = s.ui.sim.pc;
    let mut ended = 0;
    for target in [Some(id), None] {
        let mut r = route(&mut s);
        let from = s.play.player.pos;
        let first = r.points[0];
        let at = from.truncate() + (first - from.truncate()) * 0.5;
        s.ui.sim.runner.set_position(id, [at.x, at.y, from.z]);
        if let Some(request) = r.request.as_mut() {
            request.info.set(walk_field::TARGET, target.unwrap_or(tsl_walkmesh::walk::INVALID));
        }
        s.ui.sim.sync_player(from, s.play.player.facing);
        let answer = r.walk_round(&mut s.ui.sim.runner, pc, Some(id), &mut s.ui.sim.lenient);
        match target {
            Some(_) => {
                let why = answer.expect_err("the walk's own target is in the way: the walk stops");
                assert!(why.contains("own target"), "{why}");
                ended += 1;
            }
            None => {
                // Not the target: the walk goes on to the rest of tests (the way round, which may or may not exist here).
                if let Err(why) = answer {
                    assert!(!why.contains("own target"), "{why}");
                }
            }
        }
    }
    assert_eq!(ended, 1);
}

/// order: counted and more than 5 gives up BEFORE the target and the creature are looked at.
#[test]
fn the_walk_counts_its_blocked_steps_before_it_looks_for_the_creature() {
    let Some(mut s) = session("detour-count") else { return };
    let pc = s.ui.sim.pc;
    let mut r = route(&mut s);
    r.request.as_mut().unwrap().info.set(walk_field::BLOCKED, 5);
    let why = r.walk_round(&mut s.ui.sim.runner, pc, None, &mut s.ui.sim.lenient).expect_err("a sixth refusal ends the walk");
    assert!(why.contains("6 times"), "{why}");
    let mut r = route(&mut s);
    let why = r.walk_round(&mut s.ui.sim.runner, pc, None, &mut s.ui.sim.lenient).expect_err("no creature, the walk ends");
    assert!(why.contains("GetCreatureByGameObjectID gives 0"), "{why}");
    assert_eq!(r.request.as_ref().map(|q| q.info.u(walk_field::BLOCKED)), None, "(the request is dropped with the walk)");
}

/// : BumpFriends answers nonzero and the creature test, asked again of the same step, is
/// clear: the step is taken, not refused: `Bump::line_clear`. A creature still in the line: refused.
#[test]
fn a_bump_that_clears_the_line_takes_the_step() {
    let Some(mut s) = session("detour-bump-clear") else { return };
    let (id, _) = some_creature(&s, 0);
    crate::walk_creatures::mirror(&s.ui.sim, &s.scene, &mut s.play);
    let instance = s.ui.sim.instance_of(id).unwrap();
    let mine = s.scene.instances[instance].placed.object.unwrap();
    let from = s.play.player.pos;
    let start = Vec3::new(from.x, from.y, from.z);
    // The creature at the step's end: the line is not clear. Then moved a long way off (as a bump that puts it aside does).
    let end = start + Vec3::new(0.2, 0.0, 0.0);
    let World::Sim(walk) = &mut s.play.world else { panic!() };
    walk.set_position(mine, [end.x, end.y, end.z].map(f32::to_bits), true);
    let bump = Bump { friend: mine.0, from: end, to: start };
    let area = s.ui.sim.runner.server.area.as_ref();
    assert!(!bump.line_clear(&s.play.world.ground(area).walking(&s.play.walker)), "the creature stands on the step: the retest is not clear");
    let World::Sim(walk) = &mut s.play.world else { panic!() };
    walk.set_position(mine, [end.x + 30.0, end.y, end.z].map(f32::to_bits), true);
    let area = s.ui.sim.runner.server.area.as_ref();
    assert!(bump.line_clear(&s.play.world.ground(area).walking(&s.play.walker)), "put aside: the retest is clear, the step is taken");
}

#[test]
fn a_bump_that_clears_the_line_takes_the_step_with_no_way_round() {
    let Some(mut s) = session("detour-bump-order") else { return };
    let (member, _) = some_creature(&s, 0);
    let new = fresh_id(&s);
    renumber(&mut s, member, new);
    // The creature is one of the party: the leader bumps it.
    if let Some(tsl_sim::Thing::Creature(c)) = s.ui.sim.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(member))) {
        c.data.party_member = 1;
    }
    let blocked = |s: &Session| s.play.route.as_ref().and_then(|r| r.request.as_ref()).map(|q| q.info.u(walk_field::BLOCKED));
    for (aside, clears) in [(0.0f32, false), (6.0, true)] {
        s.play.route = Some(route(&mut s));
        let from = s.play.player.pos;
        let first = s.play.route.as_ref().unwrap().points[0];
        let way = (first - from.truncate()).normalize();
        let end = from + way.extend(0.0) * 0.2;
        // The creature on the step's end, or 6 m to its side (what a bump that put it aside leaves).
        let at = end.truncate() + Vec2::new(-way.y, way.x) * aside;
        s.ui.sim.runner.set_position(member, [at.x, at.y, from.z]);
        crate::walk_creatures::mirror(&s.ui.sim, &s.scene, &mut s.play);
        s.play.route_detour = Some(new);
        s.play.player.bumps.push(Bump { friend: new, from: end, to: from });
        let before = s.ui.sim.runner.server.state(member).map_or(0, |st| st.actions.nodes.len());
        frame(&mut s);
        let queued = s.ui.sim.runner.server.state(member).map_or(0, |st| st.actions.nodes.len()) > before;
        // (The second pass finds the move the first queued still at its head: BumpFriends does not queue another.)
        assert!(queued || clears, "BumpFriends bumped the party member: a move is queued for it (aside {aside})");
        assert!(s.play.route_detour.is_none() && s.play.player.bumps.is_empty(), "the frame took the step's records");
        if clears {
            assert_eq!(blocked(&s), Some(0), "the line tested clear after the bump: the step is taken, nothing counted, no way round (the route goes on)");
        } else {
            // Still in the line: the way round is asked; no way round ends the walk, which is no route at all.
            assert!(s.play.route.is_none() || blocked(&s) == Some(1), "the creature still in the line is walked round: {:?}", blocked(&s));
        }
    }
}

/// BumpFriends answers 0 for a creature the leader may not bump (anyone but a party member or a creature with an
/// owner): nothing is queued, the line is not tested again, and the walk goes round the creature.
#[test]
fn a_creature_the_leader_may_not_bump_is_walked_round_with_no_bump() {
    let Some(mut s) = session("detour-bump-none") else { return };
    let (droid, _) = some_creature(&s, 1);
    friendly(&mut s, droid);
    let new = fresh_id(&s);
    renumber(&mut s, droid, new);
    s.play.route = Some(route(&mut s));
    let from = s.play.player.pos;
    let first = s.play.route.as_ref().unwrap().points[0];
    let way = (first - from.truncate()).normalize();
    let end = from + way.extend(0.0) * 0.2;
    s.ui.sim.runner.set_position(droid, [end.x, end.y, from.z]);
    crate::walk_creatures::mirror(&s.ui.sim, &s.scene, &mut s.play);
    s.play.route_detour = Some(new);
    s.play.player.bumps.push(Bump { friend: new, from: end, to: from });
    let before = s.ui.sim.runner.server.state(droid).map_or(0, |st| st.actions.nodes.len());
    frame(&mut s);
    assert_eq!(s.ui.sim.runner.server.state(droid).map_or(0, |st| st.actions.nodes.len()), before, "nothing queued: BumpFriends answered 0");
    let blocked = s.play.route.as_ref().and_then(|r| r.request.as_ref()).map(|q| q.info.u(walk_field::BLOCKED));
    assert!(s.play.route.is_none() || blocked == Some(1), "walked round (counted once) or no way round: {blocked:?}");
}
