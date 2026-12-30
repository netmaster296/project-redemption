//! The player's walking world and the simulation's creatures.
//!
//! `--play` walks the player in its own copy of the area (`Play::world`, the SimArea redemption area loader builds: doors
//! placeables and creatures in the way, with ids of its own). The simulation (`PlaySim`) is the server: it moves the party
//! members (the follow walk, tsl-sim's walk/follow.rs), the creatures its scripts send walking, kills them. The doors of
//! the walking copy follow the simulation's (`PlayInput::mirror_doors`); its creatures stood where the area loaded them for
//! good, so the player's step met the creature a follower had walked away from (and Kreia where a bump had moved her
//! from). `mirror` puts each creature the scene shows where the simulation has it, as the game's step
//! asks TestDirectLine of the server's one area; `bumps` hands the
//! creatures the step met to the simulation (CSWSCreature::BumpFriends, which that step calls on a creature in its way).

use glam::Vec3;
use tsl_world::ObjectId;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use tsl_render::player::World;
use tsl_render::scene::Scene;
use tsl_render::window::Play;

use crate::playsim::PlaySim;

thread_local! {
    /// The line last said about each creature the step met, and the frame (the count of `bumps` calls) it was last asked in: a
    /// step pressed against a creature asks every frame, and says its line once for that encounter; a later one (the keys let
    /// go and pressed again, another frame between) says it again.
    static SAID: RefCell<HashMap<u32, (String, u64)>> = RefCell::new(HashMap::new());
    /// The frames `bumps` has been called for.
    static FRAMES: Cell<u64> = const { Cell::new(0) };
}

/// `line` for `friend`, unless it is the line last said for it in the frame before this one or in this one.
fn said(friend: u32, line: String) -> Option<String> {
    let now = FRAMES.with(Cell::get);
    SAID.with(|s| {
        let mut said = s.borrow_mut();
        let again = said.get(&friend).is_some_and(|(last, frame)| *last == line && frame.saturating_add(1) >= now);
        said.insert(friend, (line.clone(), now));
        (!again).then_some(line)
    })
}

/// The walking world's id of the creature a scene instance shows, if the walking copy has it.
fn walking_id(scene: &Scene, instance: usize) -> Option<ObjectId> {
    scene.instances.get(instance)?.placed.object
}

/// The simulation's creatures (their positions, hit points and the flag the creature test passes over) put on the walking
/// world's copies, the area's list kept in x order. The player's own creature is the viewer's. How many creatures moved.
pub fn mirror(sim: &PlaySim, scene: &Scene, play: &mut Play) -> usize {
    let Some(area) = sim.runner.server.area.as_ref() else { return 0 };
    // The party's formation (CSWParty's offsets, which a walk's TestAndResetPath mirrors and a module change keeps): the next
    // module's arrival places the scene's party members by it, as PositionParty places the simulation's (main.rs `travel_to`).
    play.party_formation = Some(sim.runner.server.party.formation.offsets);
    let World::Sim(walk) = &mut play.world else { return 0 };
    let mut moved = 0;
    // Remove the currently controlled player creature's own walking-world copy if it was previously
    // mirrored as a companion before a party-leader switch (e.g. Exile <-> Kreia in the menu/HUD).
    // Otherwise the newly controlled leader immediately collides with their own frozen ghost body!
    if let Some(pc_mine) = sim.pc_instance.and_then(|i| walking_id(scene, i))
        && walk.creature(pc_mine).is_some()
    {
        walk.list.retain(|&o| o != pc_mine);
        walk.objects.remove(&pc_mine);
        moved += 1;
    }
    // A creature the simulation no longer has (DestroyObject: a script's, an effect's) is out of the server's one area; its copy
    // in the walking world goes with it, or it would stand there for good as an unseen obstacle.
    for (&id, &instance) in &sim.instances {
        if id == sim.pc || area.creature(ObjectId(id)).is_some() {
            continue;
        }
        let Some(mine) = walking_id(scene, instance).filter(|&mine| walk.creature(mine).is_some()) else { continue };
        walk.list.retain(|&o| o != mine);
        walk.objects.remove(&mine);
        println!("ui: walking world: the simulation no longer has creature {id:#x}: its copy {:#x} is taken out of the player's walking world", mine.0);
        moved += 1;
    }
    // Prune stale `.git` creature ghosts left in `walk` after re-entering a previously visited module
    // (e.g. leaving Czerka `209tel` -> `202tel`/`203tel`): `Area::load` populates `walk` from the
    // base `.git`, while `PlaySim::rematch` hides destroyed/relocated `.git` bodies and never binds
    // them into `sim.instances`. Remove any hidden or unmatched `.git` creature copy from `walk` so
    // it can never linger as an invisible obstacle or phantom overlap at a doorway!
    let active_walking_ids: HashSet<ObjectId> = area
        .list
        .iter()
        .filter(|&&id| id.0 != sim.pc && area.creature(id).is_some())
        .filter_map(|&id| sim.instance_of(id.0).and_then(|i| walking_id(scene, i)))
        .collect();
    let stale_walk_creatures: Vec<ObjectId> = walk
        .objects
        .iter()
        .filter_map(|(&oid, thing)| matches!(thing, tsl_sim::Thing::Creature(_)).then_some(oid))
        .filter(|oid| !active_walking_ids.contains(oid))
        .filter(|&oid| {
            let matched_inst = scene
                .instances
                .iter()
                .enumerate()
                .find_map(|(i, inst)| (inst.placed.object == Some(oid)).then_some((i, inst)));
            match matched_inst {
                Some((i, inst)) => {
                    Some(i) == sim.pc_instance
                        || inst.hidden
                        || (!sim.instances.is_empty() && !sim.instances.values().any(|&si| si == i))
                }
                None => !sim.instances.is_empty(),
            }
        })
        .collect();
    for oid in stale_walk_creatures {
        walk.list.retain(|&o| o != oid);
        walk.objects.remove(&oid);
        moved += 1;
    }
    for &id in &area.list {
        let Some(c) = area.creature(id) else { continue };
        if id.0 == sim.pc {
            continue;
        }
        let Some(mine) = sim.instance_of(id.0).and_then(|i| walking_id(scene, i)) else { continue };
        let position = c.data.object.position();
        if walk.creature(mine).is_none() {
            // A creature the scene shows that the area's load did not place in the walking world (the save's party members
            // which `load_save_objects` adds to the scene alone): the walking world gets a copy of the simulation's, under
            // the id the scene names it by, so the player's step meets it as the game's does (a party member blocks the line
            // test as any creature does, and is bumped aside).
            if walk.objects.contains_key(&mine) {
                continue;
            }
            let mut data = c.data.clone();
            data.object.id = mine;
            walk.objects.insert(mine, tsl_sim::Thing::Creature(Box::new(tsl_sim::Creature { data, pathfind: c.pathfind })));
            walk.add_to_list(mine);
            println!("ui: walking world: the simulation's creature {} has no copy there: one is added as {:#x} (the player's step meets it)", crate::play_input::describe(sim, id.0), mine.0);
            moved += 1;
            continue;
        }
        let Some(copy) = walk.creature(mine) else { continue };
        if copy.data.object.position() != position {
            moved += 1;
        }
        // CSWSObject::SetPosition(point, 1, ...): the area's list kept in x order, which the creature test searches by.
        walk.set_position(mine, position.map(f32::to_bits), true);
        if let Some(tsl_sim::Thing::Creature(copy)) = walk.objects.get_mut(&mine) {
            copy.data.object.current_hp = c.data.object.current_hp;
            copy.data.object.bonus_hp = c.data.object.bonus_hp;
            copy.data.ignore_cre_path = c.data.ignore_cre_path;
        }
    }
    moved
}

/// The simulation's id of the creature the walking world's id `walking` names, None when the simulation's area has no such
/// creature. The walk meets creatures in the walking world, whose ids
/// are of their own and differ from the simulation's (walking 0x9f is sim 0xa1: p1.log of fix5-fight-102per-103per): under
/// `World::Sim` the id is found through the scene instance that carries it, as `mirror` matches the copies; under
/// `World::Server` (`--client messages`) the walk is on the server's own area and the id already is the simulation's.
/// the engine has one world: this is the viewer's plumbing, not an exe claim. Every id handed to the simulation by the walk's
/// bumps and dispatched goes through here, and nothing else in the viewer names a creature of the walking world by a number.
pub fn sim_creature_met(sim: &PlaySim, scene: &Scene, server_world: bool, walking: u32) -> Option<u32> {
    let area = sim.runner.server.area.as_ref()?;
    if server_world {
        return area.creature(ObjectId(walking)).map(|_| walking);
    }
    area.list.iter().find(|&&id| sim.instance_of(id.0).and_then(|i| walking_id(scene, i)) == Some(ObjectId(walking))).map(|id| id.0)
}

/// What `bumps` made of the player's last step.
#[derive(Debug, Default)]
pub struct Bumped {
    /// One line each: who, and what the bump did.
    pub lines: Vec<String>,
    /// The creatures (by the walking world's id) BumpFriends answered nonzero for AND whose step then tested clear
    /// (BumpFriends, then : NoCreaturesOnLine again; 1 sets its answer to 1, the step is
    /// taken): the route is not walked round for them.
    pub cleared: Vec<u32>,
}

/// The creatures the player's step met since the last call, answered by the simulation: BumpFriends(friend, from, to) on the
/// player's creature (`Runner::bump_friends`: lets the leader bump a party member, which gets a move out of the
/// way, or is put beside the line when the way is blocked). One line each: who, and what the bump did. The friend is named by
/// the walking world's id; the simulation's creature is the one whose scene instance carries it (`sim_creature_met`).
pub fn bumps(sim: &mut PlaySim, scene: &Scene, play: &mut Play) -> Bumped {
    FRAMES.with(|f| f.set(f.get() + 1));
    let taken = std::mem::take(&mut play.player.bumps);
    let mut lines = Vec::new();
    let mut cleared = Vec::new();
    // On the server's own area (`World::Server`) the creature met is the simulation's, by its id.
    let server = play.world.is_server();
    for b in taken {
        let found = sim_creature_met(sim, scene, server, b.friend);
        let Some(id) = found else {
            lines.extend(said(b.friend, format!("ui: bump: the player's step met creature {:#x} of the walking world, which the simulation has no creature for: nothing is bumped", b.friend)));
            continue;
        };
        let name = crate::play_input::describe(sim, id);
        let pc = sim.pc;
        let before = sim.position(id);
        // The route's refused step (the walk's dispatched is waiting on this creature): tests it again after a bump.
        let route_step = play.route_detour == Some(b.friend) && play.route.is_some();
        match sim.runner.bump_friends(pc, id, b.from.to_array(), b.to.to_array()) {
            Ok(true) => {
                let after = sim.position(id).unwrap_or(Vec3::ZERO);
                let how = if before.is_some_and(|p| p.distance(after) > 1e-4) { format!("put aside at {:.2},{:.2},{:.2}", after.x, after.y, after.z) } else { "told to step aside (a move queued)".to_string() };
                let mut line = format!("ui: bump: the player's step met {name}: BumpFriends bumps it: {how}");
                if route_step {
                    // : the creature test again, on the walking world as the simulation's bump left it.
                    mirror(sim, scene, play);
                    let clear = b.line_clear(&play.world.ground(sim.runner.server.area.as_ref()).walking(&play.walker));
                    if clear {
                        cleared.push(b.friend);
                    }
                    line.push_str(if clear { "the line tested again is clear: the route's step is taken, no way round it" } else { "the line tested again is not clear: the route's step stays refused and the way round it is asked" });
                }
                lines.extend(said(b.friend, line));
            }
            Ok(false) => lines.extend(said(b.friend, format!("ui: bump: the player's step met {name}: BumpFriends does not bump it: the step goes on as SetPrecalculatedPosition does, the line tested again, then the target slid along the creature's circle (a tangent) or the step refused when the six tries run out"))),
            Err(_) => lines.extend(said(b.friend, format!("ui: bump: the player's step met {name}: BumpFriends declined (this port cannot read what it needs)"))),
        }
    }
    Bumped { lines, cleared }
}
