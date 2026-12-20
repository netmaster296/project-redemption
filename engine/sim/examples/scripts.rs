//! tsl-sim's scripts from the command line.
//!
//! cargo run --release -p tsl-sim --example scripts -- load SAVE
//! load a saved game into the server and summarize what scripts see
//! ... order SAVE LOG [RUNS]
//! the simulation's own order of the load's top-level runs (10 s of game time) next to
//! the recording's first RUNS
//! ... walks SAVE|MODULE [SECONDS]
//! run the load and then frames for SECONDS (20) of game time: each creature that had
//! actions, where it started and ended, and what it is doing
//! ... replay SAVE LOG [RUNS] [scripts|routines|movement]
//! replay a recorded session (scriptlogs/session-*.log) that loaded SAVE, module by
//! module (the warps from its netlog), at most RUNS runs per module
//!
//! The game folder is TSL_GAME_DIR or the Steam install.

use std::path::{Path, PathBuf};

use tsl_sim::server::Server;

fn game_dir() -> PathBuf {
    std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("load") if args.len() == 2 => load(&game_dir(), Path::new(&args[1])),
        Some("enter") if args.len() == 3 => enter(&game_dir(), Path::new(&args[1]), &args[2]),
        Some("replay") if args.len() >= 3 => replay(&game_dir(), Path::new(&args[1]), Path::new(&args[2]), args.get(3).and_then(|n| n.parse().ok()), &args[3.min(args.len())..]),
        Some("walks") if args.len() >= 2 => walks(&game_dir(), &args[1], args.get(2).and_then(|n| n.parse().ok()).unwrap_or(20)),
        Some("order") if args.len() >= 3 => order(&game_dir(), Path::new(&args[1]), Path::new(&args[2]), args.get(3).and_then(|n| n.parse().ok()).unwrap_or(400)),
        _ => Err("usage: scripts load SAVE | walks SAVE|MODULE [SECONDS] | replay SAVE LOG [RUNS] [scripts|routines|movement] | order SAVE LOG [RUNS]".to_string()),
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn load(game: &Path, save: &Path) -> Result<(), String> {
    let server = Server::load_save(game, save)?;
    println!("module {} (tag {:?}), area {:#x}", server.module.name, String::from_utf8_lossy(&server.module.tag), server.area_id());
    println!("module scripts: {:?}", server.module.scripts.iter().map(|s| String::from_utf8_lossy(s).to_string()).collect::<Vec<_>>());
    println!("area scripts: {:?}", server.area_header.scripts.iter().map(|s| String::from_utf8_lossy(s).to_string()).collect::<Vec<_>>());
    let area = server.area.as_ref().ok_or("no area")?;
    println!("{} objects in the area, {} tags, {} party items, counters {:x?}", area.list.len(), server.module.tags.entries.len(), server.party.items.len(), server.ids);
    println!("party: {:x?} (npcs {:?})", server.party.creatures, server.party.npcs);
    println!("world time {:?}, events {}", server.clock.world_time(), server.events.len());
    for e in &server.events.events {
        println!("  event {:?}", (e.day, e.time, e.caller, e.object, e.kind));
        if let tsl_sim::events::Data::Situation(s) = &e.data {
            let code = s.code.as_deref().unwrap_or(&[]);
            println!("    {} resume {} code {} bytes, fnv {:016x}, starts {:02x?}", s.script, s.action.resume_at, code.len(), tsl_nwscript::scriptlog::code_hash(code), &code[..code.len().min(16)]);
        }
    }
    for tag in ["med_bin", "workbench", "g_i_medeqpmnt01", "g_i_drdrepeqp001", "tr_journal"] {
        let id = tsl_nwscript::commands::tags::object_by_tag(&server.module.tags, tag.as_bytes(), 0);
        println!("tag {tag}: {id:x?}");
    }
    for (i, item) in server.party.items.iter().enumerate() {
        let tag = String::from_utf8_lossy(&item.object.tag);
        if ["g_i_medeqpmnt01", "g_i_drdrepeqp001"].contains(&tag.as_ref()) || i < 2 || i + 1 == server.party.items.len() {
            println!("party item {i}: {:#x} {tag}", item.object.id.0);
        }
    }
    if let Some(area) = &server.area {
        for id in &server.party.creatures {
            if let Some(tsl_sim::Thing::Creature(c)) = area.get(tsl_world::ObjectId(*id)) {
                let eq: Vec<String> = c.data.equipment.iter().map(|(slot, i)| format!("{slot}:{:#x}", i.object.id.0)).collect();
                let inv: Vec<String> = c.data.inventory.iter().map(|i| format!("{:#x}", i.object.id.0)).collect();
                println!("creature {id:#x} {:?}: equipment {eq:?} inventory {inv:?}", String::from_utf8_lossy(&c.data.object.tag));
            }
        }
    }
    for w in server.warnings.iter().take(10) {
        println!("warning: {w}");
    }
    Ok(())
}

fn replay(game: &Path, save: &Path, log: &Path, limit: Option<usize>, extra: &[String]) -> Result<(), String> {
    let defs = tsl_sim::script::definitions(game)?;
    let session = tsl_sim::replay::Session::open(log)?;
    let movement = extra.iter().any(|e| e == "movement");
    let report = tsl_sim::replay::replay_with(game, save, &session, &defs, limit, movement)?;
    let mut out = String::new();
    report.print(&mut out).map_err(|e| e.to_string())?;
    if extra.iter().any(|e| e == "scripts") {
        report.print_scripts(&mut out).map_err(|e| e.to_string())?;
    }
    if extra.iter().any(|e| e == "routines") {
        report.print_routines(&mut out).map_err(|e| e.to_string())?;
    }
    print!("{out}");
    Ok(())
}

fn order(game: &Path, save: &Path, log: &Path, runs: usize) -> Result<(), String> {
    let defs = tsl_sim::script::definitions(game)?;
    let session = tsl_sim::replay::Session::open(log)?;
    let ours = tsl_sim::replay::own_order(game, save, &defs, 10_000)?;
    let theirs = tsl_sim::replay::recorded_order(&session, 0, runs);
    let (prefix, found) = tsl_sim::replay::compare_order(&ours, &theirs);
    println!("the recording's first {} runs: the simulation's own load matches the first {prefix} in order, and has {found} of them in order", theirs.len());
    // Side by side from where they part (the recording left, the simulation right).
    for i in prefix.saturating_sub(3)..ours.len().max(theirs.len()).min(prefix + 50) {
        let show = |v: &[(String, u32)]| v.get(i).map_or(String::new(), |(s, o)| format!("{s} {o:#x}"));
        println!("  {:>3}  {:<36} {}", i, show(&theirs), show(&ours));
    }
    Ok(())
}

fn enter(game: &Path, save: &Path, module: &str) -> Result<(), String> {
    let mut server = Server::load_save(game, save)?;
    server.enter_module(save, module)?;
    let area = server.area.as_ref().ok_or("no area")?;
    println!("{module}: {:?}, area {:#x}, {} objects, counters {:x?}", server.load, server.area_id(), area.list.len(), server.ids);
    println!("made {} objects in the GIT, last {:x?}", server.made.len(), server.made.last());
    println!("party {:x?}", server.party.creatures);
    for id in &server.party.creatures {
        if let Some(c) = area.creature(tsl_world::ObjectId(*id)) {
            let eq: Vec<u32> = c.data.equipment.iter().map(|(_, i)| i.object.id.0).collect();
            let inv: Vec<u32> = c.data.inventory.iter().map(|i| i.object.id.0).collect();
            println!("  {id:#x} {:?}: equipment {eq:x?}, {} in inventory {:x?}", String::from_utf8_lossy(&c.data.object.tag), inv.len(), inv.first());
        }
    }
    println!("party items {} first {:x?}", server.party.items.len(), server.party.items.first().map(|i| i.object.id.0));
    for w in server.warnings.iter().take(20) {
        println!("warning: {w}");
    }
    Ok(())
}

fn walks(game: &Path, what: &str, seconds: u32) -> Result<(), String> {
    use tsl_sim::script::Runner;
    let path = Path::new(what);
    let server = if path.is_dir() { Server::load_save(game, path)? } else { Server::load_module(game, what)? };
    let defs = tsl_sim::script::definitions(game)?;
    let mut r = Runner::new(server, defs);
    let start: std::collections::BTreeMap<u32, [f32; 3]> = r
        .server
        .area
        .as_ref()
        .map(|a| a.objects.iter().filter_map(|(id, t)| a.creature(*id).map(|_| (id.0, t.object().position()))).collect())
        .unwrap_or_default();
    let mut seen: std::collections::BTreeMap<u32, Vec<u32>> = Default::default();
    let mut lenient = tsl_sim::script::Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    for _ in 0..seconds * 30 {
        r.frame(33_333, &mut lenient);
        if let Ok(tag) = std::env::var("WALK_TRACE") {
            let area = r.server.area.as_ref().ok_or("no area")?;
            for (id, st) in &r.server.states {
                let Some(c) = area.creature(tsl_world::ObjectId(*id)) else { continue };
                if c.data.object.tag != tag.as_bytes() {
                    continue;
                }
                let p = c.data.object.position();
                let path = st.motion.path.as_ref().map(|p| (p.done(), p.waypoints().len(), p.info.u(0x9c), p.info.v(0x5c)));
                println!("    {:#x} at ({:.2}, {:.2}, {:.2}) stop {:?} queue {:?} path {:?}", id, p[0], p[1], p[2], st.motion.stop, st.actions.nodes.iter().map(|n| (n.kind, n.params.iter().map(|p| p.word()).collect::<Vec<_>>())).collect::<Vec<_>>(), path);
            }
        }
        for (id, st) in &r.server.states {
            if let Some(n) = st.actions.nodes.front() {
                let kinds = seen.entry(*id).or_default();
                if kinds.last() != Some(&n.kind) {
                    kinds.push(n.kind);
                }
            }
        }
    }
    if let Ok(pair) = std::env::var("WALK_RANGE") {
        let (a, b) = pair.split_once(',').ok_or("WALK_RANGE=creature,target")?;
        let (a, b) = (u32::from_str_radix(a, 16).map_err(|e| e.to_string())?, u32::from_str_radix(b, 16).map_err(|e| e.to_string())?);
        let thing = r.thing(b).map(|t| (tsl_sim::host::thing_kind(t), t.object().position()));
        println!("target {b:#x}: {thing:?}; use range {:?}; in range {}", r.use_range(a, b), r.in_use_range(a, b, 0.0));
        let at = r.thing(a).map(|t| t.object().position()).unwrap();
        if let Some((point, _)) = r.use_range(a, b) {
            let area = r.server.area.as_ref().unwrap();
            println!("from {at:?}: los {:?}", area.walkmesh.clear_line_of_sight([at[0], at[1], at[2] + 1.5], [point[0], point[1], point[2] + 1.5]));
        }
    }
    let area = r.server.area.as_ref().ok_or("no area")?;
    println!("module {}: {} s", r.server.module.name, seconds);
    for (id, kinds) in &seen {
        let Some(c) = area.creature(tsl_world::ObjectId(*id)) else { continue };
        let from = start.get(id).copied().unwrap_or([0.0; 3]);
        let to = c.data.object.position();
        let moved = tsl_nwscript::commands::distance(from, to);
        let st = &r.server.states[id];
        println!(
            "  {:#x} {:<20} moved {:6.2}  ({:.2}, {:.2}) -> ({:.2}, {:.2})  kinds {:x?}  now {:x?} state {}",
            id,
            String::from_utf8_lossy(&c.data.object.tag),
            moved,
            from[0],
            from[1],
            to[0],
            to[1],
            kinds,
            st.actions.nodes.iter().map(|n| n.kind).collect::<Vec<_>>(),
            st.motion.movement_state
        );
    }
    println!("moves ended: {:?}", r.stats.move_stops);
    println!("actions not modelled: {:x?}", r.stats.actions_not_modelled);
    println!("Action* calls not planned: {:?}", r.stats.unplanned_actions);
    println!("routines not modelled (answered empty): {:?}", lenient.answered);
    Ok(())
}
