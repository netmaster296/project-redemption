//! tsl-sim's conversations from the command line.
//!
//! cargo run --release -p tsl-sim --example dialogue -- walk SAVE [first|last] [DLG...]
//! loads the save, runs its load for 2 s of game time, then walks every DLG of the
//! module's archives (or those named) with the reply policy, printing each walk
//!
//! The player talking to an object (reply numbers from stdin) is `redemption --talk TAG`.
//! The game folder is REDEMPTION_GAME_DIR / TSL_GAME_DIR.

use std::path::{Path, PathBuf};

use tsl_sim::dialogue_walk::{self, Began, Policy};
use tsl_sim::script::{Quiet, Runner};
use tsl_sim::server::Server;

fn game_dir() -> PathBuf {
    std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("walk") if args.len() >= 2 => walk(&game_dir(), Path::new(&args[1]), &args[2..]),
        _ => Err("usage: dialogue walk SAVE [first|last] [DLG...]".to_string()),
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

/// DIALOGUE_TRACE: every script run printed to stderr as it starts (to see what a load does).
struct Trace;

impl tsl_sim::script::Observer for Trace {
    fn run_started(&mut self, run: &tsl_sim::script::RunInfo) {
        eprintln!("{}{} for {:#x}{}", "  ".repeat(run.depth as usize), run.script, run.self_object, if run.start != 0 { " (resumed)" } else { "" });
    }
    fn call(&mut self, _routine: u16, name: &str, args: &[tsl_nwscript::vm::Value], ours: tsl_sim::script::Answer) -> tsl_sim::script::Answer {
        eprintln!("    {name}{args:?} -> {ours:?}");
        ours
    }
}

fn runner(game: &Path, save: &Path) -> Result<Runner, String> {
    let server = Server::load_save(game, save)?;
    let defs = tsl_sim::script::definitions(game)?;
    let mut r = Runner::new(server, defs);
    // DIALOGUE_LOAD_MS: how much game time the load runs (default 2 s).
    let ms = std::env::var("DIALOGUE_LOAD_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(2000);
    if std::env::var_os("DIALOGUE_TRACE").is_some() {
        tsl_sim::load::run_load(&mut r, ms, &mut Trace);
    } else {
        tsl_sim::load::run_load(&mut r, ms, &mut Quiet);
    }
    Ok(r)
}

fn walk(game: &Path, save: &Path, rest: &[String]) -> Result<(), String> {
    let mut r = runner(game, save)?;
    let policy = if rest.first().is_some_and(|p| p == "last") { Policy::Last } else { Policy::First };
    let named: Vec<String> = rest.iter().filter(|a| *a != "first" && *a != "last").map(|a| a.to_ascii_lowercase()).collect();
    let module = r.server.module.name.clone();
    let names = if named.is_empty() { dialogue_walk::module_dialogues(game, &module) } else { named };
    let pc = tsl_sim::dialogue::player_creature(&r);
    println!("{module}: {} dialogues, player {pc:#x}, policy {policy:?}", names.len());
    let (mut ran, mut problems) = (0, 0);
    for name in &names {
        let owners = dialogue_walk::owners_of(&r, name);
        let owner = owners.first().copied().unwrap_or_else(|| dialogue_walk::stand_in_owner(&r));
        let w = dialogue_walk::walk(&mut r, &mut Quiet, name, owner, pc, policy, 120);
        ran += (w.began == Began::Conversation) as u32;
        problems += w.problems.len();
        let scripts = w.scripts().count();
        println!(
            "{name:<18} owner {owner:#x}{} {:?}: {} entries {:?}, picks {:?}, {scripts} scripts{}{}",
            if owners.is_empty() { " (stand-in)" } else { "" },
            w.began,
            w.entries.len(),
            &w.entries[..w.entries.len().min(12)],
            &w.picks[..w.picks.len().min(12)],
            if w.ended { ", ended" } else { "" },
            if w.looped { ", looped" } else { "" },
        );
        if let Some(why) = &w.stalled {
            println!("    stalled: {why}");
        }
        for p in &w.problems {
            println!("    problem: {p}");
        }
        if std::env::var_os("DIALOGUE_NOTES").is_some() {
            for n in &w.notes {
                println!("    {n:?}");
            }
        }
    }
    println!("{module}: {} dialogues, {ran} conversations ran, {problems} problems; not modelled: {:?}", names.len(), r.stats.not_modelled);
    Ok(())
}
