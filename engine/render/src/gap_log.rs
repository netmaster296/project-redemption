//! Log lines for tools/playthrough.py: where the viewer and the simulation part.
//! Log only: nothing here changes what redemption does.
//!
//! * Each frame (`frame`): an object the simulation made or destroyed that the scene did not follow
//! (creatures, doors, placeables: what the scene draws), and the creature the simulation's player
//! controls changing (SwitchPlayerCharacter, SetPartyLeader, the client's change of character), which
//! the viewer follows (control_follows_party.rs).
//! * At the end of a drive (`report`): the simulation's `not_modelled`-style counts, whole, and
//! what the scene still lacks or still shows.
//!
//! The lines start `ui: sim ` and are parsed by tools/playthrough.py: change them together.
//!
//! Under `--client messages` the scene follows the simulation through its client (playsim.rs): an object the
//! simulation makes is drawn once its 'A' comes (the update after the player's creature perceives it), one it
//! destroys leaves once its 'D' and the fade the client's handler gives it have run. So the made and destroyed lines
//! wait for the client (at most CLIENT_WAIT_MS of game time) and say what it did and how long it took: scene
//! instance: Some(n) when the client drew it, still shown: None when the client let it go, else the instance as
//! it is when the wait ran out (or at a module change, or at the end of the drive), with why.

use std::cell::RefCell;
use std::collections::BTreeMap;

use tsl_sim::Thing;
use tsl_world::ObjectId;

use crate::playsim::PlaySim;

/// The simulation's objects of the kinds the scene draws, as the last frame saw them.
#[derive(Default)]
struct Seen {
    module: String,
    objects: BTreeMap<u32, (&'static str, String)>,
    lead: u32,
    made: u32,
    destroyed: u32,
    switches: u32,
    /// `--client messages`: the made and destroyed objects whose line waits for the client.
    made_waiting: Vec<Waiting>,
    gone_waiting: Vec<Waiting>,
}

/// An object made or destroyed in the simulation, its line waiting for the client (`--client messages`).
struct Waiting {
    id: u32,
    kind: &'static str,
    tag: String,
    /// The world time (ms) the simulation made or destroyed it.
    since: u64,
}

/// The longest wait for the client, in game milliseconds: an 'A' comes at the update (every 200 ms) after the player's
/// creature perceives the object (its list's full update every 200 ms), a DestroyObject's 'D' at the next update, and
/// its fade runs about 2 s before the client deletes the object (render_client.rs).
const CLIENT_WAIT_MS: u64 = 5000;

/// The made line of a waiting object, if it is due (the client drew it, the wait ran out, or `why` ends it).
fn made_line(sim: &PlaySim, w: &Waiting, now: u64, why: Option<&str>) -> Option<String> {
    let waited = now.saturating_sub(w.since);
    let instance = sim.instance_of_object(w.id);
    let tail = match (instance, why) {
        (Some(_), _) => format!("the client's 'A' drew it {waited} ms after the simulation made it"),
        (None, Some(why)) => format!("not drawn by the client {waited} ms after the simulation made it: {why}"),
        (None, None) if waited >= CLIENT_WAIT_MS => format!("not drawn by the client {waited} ms after the simulation made it ({})", client_holds(sim, w.id)),
        (None, None) => return None,
    };
    Some(format!("ui: sim object made: {} {:#x} \"{}\" (scene instance: {instance:?}); {tail}", w.kind, w.id, w.tag))
}

/// The destroyed line of a waiting object, if it is due (the client let it go, the wait ran out, or `why` ends it).
fn gone_line(sim: &PlaySim, w: &Waiting, now: u64, why: Option<&str>) -> Option<String> {
    let waited = now.saturating_sub(w.since);
    let instance = sim.instance_of_object(w.id);
    let tail = match (instance, why) {
        (None, _) => format!("the client let it go {waited} ms after the simulation destroyed it"),
        // A dead creature's 'D' put it into the client area's ring of four: the game's client draws the
        // corpse until the ring retires it (tools/playthrough.py counts it apart, `objects_destroyed_kept_as_corpse`).
        (Some(_), _) if sim.client_corpse(w.id) => format!("kept as a corpse by the client's ring of four {waited} ms after the simulation destroyed it ({})", client_holds(sim, w.id)),
        (Some(_), Some(why)) => format!("still drawn by the client {waited} ms after the simulation destroyed it: {why} ({})", client_holds(sim, w.id)),
        (Some(_), None) if waited >= CLIENT_WAIT_MS => format!("still drawn by the client {waited} ms after the simulation destroyed it ({})", client_holds(sim, w.id)),
        (Some(_), None) => return None,
    };
    Some(format!("ui: sim object destroyed: {} {:#x} \"{}\" (scene instance still shown: {instance:?}); {tail}", w.kind, w.id, w.tag))
}

/// What the client holds of an object, for the lines above: its instance, its alpha and fade (CSWCObject's fade state
/// the one desired, the fade lock ), or that it holds none.
fn client_holds(sim: &PlaySim, id: u32) -> String {
    match sim.client.as_ref().and_then(|s| s.rc.objects.get(&id)) {
        Some(o) => format!(
            "the client holds it: instance {:?}, alpha {:.2}, fade state {} desired {}, fade lock {}",
            o.instance, o.block.alpha, o.block.fade_state, o.block.fade_desired, o.block.fade_locked
        ),
        None => "the client does not hold it".to_string(),
    }
}

/// The waiting lines that are due (all of them with `why`), printed.
fn settle(sim: &PlaySim, seen: &mut Seen, now: u64, why: Option<&str>) {
    seen.made_waiting.retain(|w| match made_line(sim, w, now, why) {
        Some(line) => {
            println!("{line}");
            false
        }
        None => true,
    });
    seen.gone_waiting.retain(|w| match gone_line(sim, w, now, why) {
        Some(line) => {
            println!("{line}");
            false
        }
        None => true,
    });
}

thread_local! {
    static SEEN: RefCell<Option<Seen>> = const { RefCell::new(None) };
}

fn kind_of(thing: &Thing) -> Option<&'static str> {
    match thing {
        Thing::Creature(_) => Some("creature"),
        Thing::Door(_) => Some("door"),
        Thing::Placeable(_) => Some("placeable"),
        _ => None,
    }
}

fn tag_of(sim: &PlaySim, id: u32) -> String {
    tsl_sim::dialogue::tag_of(&sim.runner, id).map(|t| String::from_utf8_lossy(&t).into_owned()).unwrap_or_default()
}

fn now(sim: &PlaySim) -> BTreeMap<u32, (&'static str, String)> {
    let Some(area) = sim.runner.server.area.as_ref() else { return BTreeMap::new() };
    area.list.iter().filter_map(|&id| area.get(id).and_then(kind_of).map(|k| (id.0, (k, tag_of(sim, id.0))))).collect()
}

/// One frame's differences, printed.
pub fn frame(sim: &PlaySim) {
    let module = sim.runner.server.module.name.to_ascii_lowercase();
    let lead = sim.runner.server.party.controlled_creature();
    let objects = now(sim);
    SEEN.with(|cell| {
        let mut cell = cell.borrow_mut();
        let Some(seen) = cell.as_mut() else {
            *cell = Some(Seen { module, objects, lead, ..Seen::default() });
            return;
        };
        let client = sim.client.is_some();
        let now = sim.world_ms();
        if seen.module != module {
            if client {
                settle(sim, seen, now, Some("the module changed"));
            }
            println!("ui: sim module changed {} -> {module}: {} objects now (the baseline for made and destroyed starts again)", seen.module, objects.len());
            seen.module = module;
            seen.objects = objects;
            seen.lead = lead;
            return;
        }
        for (id, (kind, tag)) in &objects {
            if !seen.objects.contains_key(id) {
                seen.made += 1;
                if client {
                    seen.made_waiting.push(Waiting { id: *id, kind, tag: tag.clone(), since: now });
                } else {
                    println!("ui: sim object made: {kind} {id:#x} \"{tag}\" (scene instance: {:?})", sim.instance_of_object(*id));
                }
            }
        }
        let mut gone = Vec::new();
        for (id, (kind, tag)) in &seen.objects {
            if !objects.contains_key(id) {
                seen.destroyed += 1;
                if client {
                    gone.push(Waiting { id: *id, kind, tag: tag.clone(), since: now });
                } else {
                    println!("ui: sim object destroyed: {kind} {id:#x} \"{tag}\" (scene instance still shown: {:?})", sim.instance_of_object(*id));
                }
            }
        }
        if client {
            // An object destroyed before its made line came out: that line first.
            let destroyed: Vec<u32> = gone.iter().map(|w| w.id).collect();
            seen.made_waiting.retain(|w| {
                if !destroyed.contains(&w.id) {
                    return true;
                }
                if let Some(line) = made_line(sim, w, now, Some("the simulation destroyed it first")) {
                    println!("{line}");
                }
                false
            });
            seen.gone_waiting.extend(gone);
            settle(sim, seen, now, None);
        }
        if seen.lead != lead {
            seen.switches += 1;
            println!(
                "ui: sim player creature changed {:#x} -> {lead:#x} \"{}\" (the viewer drives scene instance {:?} and the creature {:#x})",
                seen.lead,
                tag_of(sim, lead),
                sim.pc_instance,
                sim.pc
            );
        }
        seen.objects = objects;
        seen.lead = lead;
    });
}

/// The end of a drive: the simulation's counts and what the scene lacks.
pub fn report(sim: &PlaySim) {
    // `--client messages`: the lines still waiting for the client, as things stand.
    if sim.client.is_some() {
        let now = sim.world_ms();
        SEEN.with(|c| {
            if let Some(seen) = c.borrow_mut().as_mut() {
                settle(sim, seen, now, Some("the drive ended"));
            }
        });
    }
    let s = &sim.runner.stats;
    println!("ui: sim stats: {} runs, {} calls", s.runs, s.calls);
    println!(
        "ui: sim stats: the pathfinder: {} steps, {} ended in no path, {} path points' links worked out and {} asked for again, {} ms",
        s.path_steps,
        s.path_steps_failed,
        s.path_links_computed,
        s.path_links_replayed,
        s.path_micros / 1000
    );
    for (name, n) in &s.not_modelled {
        println!("ui: sim gap: not_modelled {name} x{n}");
    }
    for (name, n) in &s.engine_not_modelled {
        println!("ui: sim gap: engine_not_modelled {name} x{n}");
    }
    for (name, n) in &s.unplanned_actions {
        println!("ui: sim gap: unplanned_action {name} x{n}");
    }
    for (kind, n) in &s.actions_not_modelled {
        println!("ui: sim gap: action_not_modelled {kind:#x} x{n}");
    }
    for (name, n) in &s.missing_scripts {
        println!("ui: sim gap: missing_script {name} x{n}");
    }
    for (code, n) in &s.errors {
        let which = s.error_scripts.get(code).map(|names| format!(" ({})", names.join(", "))).unwrap_or_default();
        println!("ui: sim gap: script_error {code} x{n}{which}");
    }
    let objects = now(sim);
    let mut lacking = Vec::new();
    let mut by_kind: BTreeMap<&str, (u32, u32)> = BTreeMap::new();
    for (id, (kind, tag)) in &objects {
        let entry = by_kind.entry(kind).or_default();
        entry.0 += 1;
        if sim.instance_of_object(*id).is_none() {
            entry.1 += 1;
            lacking.push(format!("{kind} {id:#x} \"{tag}\""));
        }
    }
    for (kind, (all, none)) in &by_kind {
        println!("ui: sim gap: {kind}s in the simulation {all}, without a scene instance {none}");
    }
    for l in lacking.iter().take(40) {
        println!("ui: sim gap: no scene instance: {l}");
    }
    let (made, destroyed, switches) = SEEN.with(|c| c.borrow().as_ref().map_or((0, 0, 0), |s| (s.made, s.destroyed, s.switches)));
    println!("ui: sim gap: objects made {made}, destroyed {destroyed}, player creature changes {switches} since the run began");
    let area = sim.runner.server.area.as_ref();
    // A corpse the client's ring keeps is the game's client's own, not a gap: counted apart.
    let (kept, gone): (Vec<u32>, Vec<u32>) = sim.followed_ids().into_iter().filter(|id| area.is_none_or(|a| a.get(ObjectId(*id)).is_none())).partition(|&id| sim.client_corpse(id));
    let (gone, kept) = (gone.len(), kept.len());
    println!("ui: sim gap: scene instances whose simulation object is gone {gone}; corpses the client's ring of four keeps {kept}");
    let p = &sim.runner.server.presentation;
    if p.move_to_module != 0 {
        println!("ui: sim gap: StartNewModule pending (nothing carries it out): module \"{}\" waypoint \"{}\"", p.module, p.waypoint);
    }
    let lead = sim.runner.server.party.controlled_creature();
    println!("ui: sim gap: player creature {:#x} (the viewer's {:#x}, scene instance {:?})", lead, sim.pc, sim.pc_instance);
}
