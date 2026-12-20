//! Creatures walking, over installed modules: each module loaded from its templates, its load
//! run, then 20 s of frames (scripts, AI updates, action queues). Routines the simulation
//! doesn't model answer empty values (tsl-sim's Lenient) so the spawn and heartbeat scripts
//! that send creatures walking get that far.
//!
//! Every creature that walked must:
//! - end each move where the game's code ends it (`walk::Stop`): a move that arrived stands on
//! its path's last point (within a millimetre, seen from above);
//! - stay on the walkmesh: over a room, at the height of the face under it;
//! - not go faster than it can run (over the time since its last AI update);
//! - not stand stuck: a move to a point at the head of its queue for 10 s without moving
//! 10 cm is a walk that never ends.
//!
//! SIM_WALK_MODULES=all (or a comma-separated list) for other modules than the default set.
//! Without the install it passes without checking anything.

use std::collections::BTreeMap;
use std::path::Path;

use tsl_nwscript::commands::actions::kind;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };
/// Modules whose creatures walk from their templates' scripts.
const MODULES: [&str; 10] = ["002ebo", "101per", "201tel", "202tel", "203tel", "204tel", "301nar", "303nar", "601dan", "701kor"];
const SECONDS: u32 = 20;
const FRAME_US: u64 = 33_333;

#[derive(Default, Debug)]
struct Outcome {
    module: String,
    walkers: usize,
    moved: f32,
    stops: BTreeMap<String, u64>,
    failures: Vec<String>,
}

/// One module's walk, checked.
fn walk(game: &Path, module: &str) -> Result<Outcome, String> {
    let server = Server::load_module(game, module)?;
    let defs = tsl_sim::script::definitions(game)?;
    let mut r = Runner::new(server, defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    let mut out = Outcome { module: module.to_string(), ..Outcome::default() };
    let positions = |r: &Runner| -> BTreeMap<u32, [f32; 3]> {
        r.server.area.as_ref().map(|a| a.objects.iter().filter_map(|(id, t)| a.creature(*id).map(|_| (id.0, t.object().position()))).collect()).unwrap_or_default()
    };
    let start = positions(&r);
    let mut last = start.clone();
    // Per creature: how long a move has been at the head without it moving, and from where.
    let mut stuck: BTreeMap<u32, (u32, [f32; 3])> = BTreeMap::new();
    let mut walked: BTreeMap<u32, f32> = BTreeMap::new();
    let mut arrivals_seen: BTreeMap<u32, u64> = BTreeMap::new();
    let relocations = |r: &Runner, id: u32| r.server.state(id).map_or(0, |s| s.motion.relocations);
    let mut relocated: BTreeMap<u32, u32> = BTreeMap::new();
    for frame in 0..SECONDS * 30 {
        r.frame(FRAME_US, &mut lenient);
        let now = positions(&r);
        for (&id, &p) in &now {
            let Some(&before) = last.get(&id) else { continue };
            let step = tsl_nwscript::commands::distance(before, p);
            if step > 0.0 {
                *walked.entry(id).or_default() += step;
            }
            let st = r.server.state(id);
            // The pathfinder putting a creature on a safe spot near its start is a jump too.
            let moved_by_planner = relocated.insert(id, relocations(&r, id)).is_some_and(|before| before != relocations(&r, id));
            let jumped = moved_by_planner || st.is_some_and(|s| s.motion.stop == Some(tsl_sim::walk::Stop::Deadline));
            // A creature runs at most at its run rate (times the highest movement factor, 1.5)
            // over the time since its last AI update (an update that waits for an event's turn
            // covers more than a frame); jumps and placements aside.
            if let Some(s) = st
                && let Some(rates) = s.motion.rates
                && !jumped
                && step > 0.0
                && step > rates.run.max(rates.walk) * 1.5 * s.motion.elapsed as f32 / 1000.0 + 0.01
            {
                out.failures.push(format!("{module}: {id:#x} moved {step} in {} ms (run rate {})", s.motion.elapsed, rates.run));
            }
            // Stuck on a move.
            let moving = st.and_then(|s| s.actions.nodes.front()).is_some_and(|n| n.kind == kind::MOVE_TO_POINT);
            match stuck.get_mut(&id) {
                Some((frames, from)) if moving => {
                    if tsl_nwscript::commands::distance(*from, p) > 0.1 {
                        *frames = 0;
                        *from = p;
                    } else {
                        *frames += 1;
                        if *frames == 300 {
                            out.failures.push(format!("{module}: {id:#x} stuck on a move at {p:?} for 10 s (frame {frame})"));
                        }
                    }
                }
                _ if moving => {
                    stuck.insert(id, (0, p));
                }
                _ => {
                    stuck.remove(&id);
                }
            }
            // A move that arrived stands on its path's end.
            if let Some(s) = st
                && s.motion.stop == Some(tsl_sim::walk::Stop::Arrived)
                && let Some(error) = s.motion.arrival
            {
                let seen = arrivals_seen.entry(id).or_default();
                *seen += 1;
                if error > 0.001 {
                    out.failures.push(format!("{module}: {id:#x} arrived {error} from its path's end"));
                }
            }
        }
        last = now;
    }
    // On the walkmesh: over a room, at the height of the face under it.
    let area = r.server.area.as_ref().ok_or("no area")?;
    for (&id, &distance) in &walked {
        if distance < 0.5 {
            continue;
        }
        out.walkers += 1;
        out.moved += distance;
        let Some(c) = area.creature(ObjectId(id)) else { continue };
        let p = c.data.object.position();
        match tsl_walkmesh::compute_height(&area.walkmesh, p, true, None) {
            Ok((z, found)) if found.room.is_some() => {
                if (z - p[2]).abs() > 0.01 {
                    out.failures.push(format!("{module}: {id:#x} at {p:?} is {} above the walkmesh", p[2] - z));
                }
            }
            _ => out.failures.push(format!("{module}: {id:#x} walked off the walkmesh to {p:?}")),
        }
    }
    out.stops = r.stats.move_stops.clone();
    Ok(out)
}

#[test]
fn creatures_walk_to_their_ends_or_stop_where_the_game_stops_them() {
    let game = Path::new(INSTALL);
    if !game.join("chitin.key").exists() {
        eprintln!("no install at {INSTALL}: nothing checked");
        return;
    }
    let modules: Vec<String> = match std::env::var("SIM_WALK_MODULES") {
        Ok(list) if list == "all" => {
            let mut names: Vec<String> = std::fs::read_dir(game.join("modules"))
                .expect("modules")
                .filter_map(|e| e.ok()?.file_name().into_string().ok())
                .filter_map(|n| {
                    let n = n.to_ascii_lowercase();
                    let stem = n.split('.').next()?.to_string();
                    (n.ends_with(".rim") && !stem.ends_with("_s") || n.ends_with(".mod")).then_some(stem)
                })
                .collect();
            names.sort();
            names.dedup();
            names
        }
        Ok(list) => list.split(',').map(|s| s.trim().to_ascii_lowercase()).collect(),
        Err(_) => MODULES.iter().map(|s| s.to_string()).collect(),
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(modules.len().max(1));
    let chunks: Vec<Vec<String>> = (0..threads).map(|t| modules.iter().skip(t).step_by(threads).cloned().collect()).collect();
    let results: Vec<Result<Outcome, String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = chunks.iter().map(|chunk| scope.spawn(move || chunk.iter().map(|m| walk(game, m).map_err(|e| format!("{m}: {e}"))).collect::<Vec<_>>())).collect();
        handles.into_iter().flat_map(|h| h.join().expect("a module's walk panicked")).collect()
    });
    let mut failures = Vec::new();
    let mut totals: BTreeMap<String, u64> = BTreeMap::new();
    let (mut walkers, mut moved) = (0, 0.0);
    for result in results {
        match result {
            Ok(o) => {
                println!("{:8} {:3} walkers, {:7.1} m, moves ended {:?}", o.module, o.walkers, o.moved, o.stops);
                walkers += o.walkers;
                moved += o.moved;
                for (k, v) in o.stops {
                    *totals.entry(k).or_default() += v;
                }
                failures.extend(o.failures);
            }
            // A module the server can't load from its templates (no module.ifo and the like)
            // isn't a walk: noted.
            Err(e) => println!("not loaded: {e}"),
        }
    }
    println!("{walkers} creatures walked {moved:.0} m; moves ended {totals:?}");
    for f in &failures {
        println!("FAIL {f}");
    }
    assert!(failures.is_empty(), "{} failures", failures.len());
    assert!(walkers > 0, "nobody walked");
}

#[test]
fn a_creature_holds_the_animation_set_animation_stores() {
    let game = Path::new(INSTALL);
    if !game.join("chitin.key").exists() {
        eprintln!("no install at {INSTALL}: nothing checked");
        return;
    }
    let server = Server::load_module(game, "201tel").expect("201tel");
    let defs = tsl_sim::script::definitions(game).expect("definitions");
    let mut r = Runner::new(server, defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    let id = {
        let area = r.server.area.as_ref().expect("area");
        area.objects.iter().find_map(|(id, _)| area.creature(*id).map(|_| id.0)).expect("a creature")
    };
    let held = |r: &Runner| r.server.state(id).expect("state").motion.animation;
    let (ready, pause, walk, run) = (0x2710, 0x2711, 0x2712, 0x2714);
    // Out of combat PAUSE is stored as READY.
    r.set_animation(id, pause, &mut lenient);
    assert_eq!(held(&r), ready);
    r.set_animation(id, walk, &mut lenient);
    assert_eq!(held(&r), walk);
    r.set_animation(id, run, &mut lenient);
    assert_eq!(held(&r), run);
    // In combat READY is stored as PAUSE.
    {
        let Some(tsl_sim::area::Thing::Creature(c)) = r.server.area.as_mut().expect("area").objects.get_mut(&ObjectId(id)) else { panic!("not a creature") };
        c.data.combat_round.creature_fields.push((tsl_combat::creature_field::IN_COMBAT.0, 1));
    }
    r.set_animation(id, ready, &mut lenient);
    assert_eq!(held(&r), pause);
    r.set_animation(id, 0x2711, &mut lenient);
    assert_eq!(held(&r), pause);
    // A creature's form decides first, and the dead keep what they had.
    {
        let Some(tsl_sim::area::Thing::Creature(c)) = r.server.area.as_mut().expect("area").objects.get_mut(&ObjectId(id)) else { panic!("not a creature") };
        c.data.ambient_animation = 3;
    }
    r.set_animation(id, ready, &mut lenient);
    assert_eq!(held(&r), 0x2718);
    {
        let Some(tsl_sim::area::Thing::Creature(c)) = r.server.area.as_mut().expect("area").objects.get_mut(&ObjectId(id)) else { panic!("not a creature") };
        c.data.ambient_animation = 0;
        c.data.party_member = 0;
        c.data.object.current_hp = 0;
        c.data.object.bonus_hp = 0;
    }
    r.server.party.creatures.retain(|&c| c != id);
    r.set_animation(id, ready, &mut lenient);
    assert_eq!(held(&r), 0x2718, "a dead creature keeps its animation");
    r.set_animation(id, 0x2716, &mut lenient);
    assert_eq!(held(&r), 0x2716);
}
