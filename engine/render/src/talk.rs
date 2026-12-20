//! `redemption --talk TAG [--window]`: a conversation with the object tagged TAG, run by
//! tsl-sim's dialogue code (the DLG as the game loads it, the conditionals and scripts
//! through the script host, the lines timed as the server times them) on the module a save
//! holds or a module's templates.
//!
//! In the terminal each line is printed as the server sends it (the speaker's name, then the
//! text), the replies offered are numbered and a number is read from stdin (Enter continues a
//! line without replies, q ends the conversation). With `--window` the game's own
//! conversation window (gui_dialog.rs) shows the lines and takes the pick instead. Who picks
//! is this file's: tsl-sim's `dialogue::reply` takes the player and the link.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use tsl_sim::dialogue::{self, Note, PLAYER};
use tsl_sim::script::{Quiet, Runner};
use tsl_sim::server::Server;
use tsl_sim::Thing;
use tsl_world::ObjectId;

use crate::gui_dialog::{self, Node};

pub struct Options {
    pub game: PathBuf,
    pub save: Option<PathBuf>,
    pub module: Option<String>,
    pub tag: String,
    pub window: bool,
    /// --sound: the voice-over of each line (the window plays it; the terminal names the file).
    pub sound: bool,
    pub width: u32,
    pub height: u32,
}

/// Game time a line may take before the conversation is shown as waiting (ms): the longest
/// lines read in under a minute.
const WAIT_MS: u32 = 60_000;

/// The conversation as the terminal or the window drives it.
struct Talk {
    runner: Runner,
    owner: u32,
    /// The live reply links offered, in the order shown (the pick's index maps to one).
    links: Vec<u32>,
    /// Replies (or a continue) were offered for the line shown; false while the server
    /// waits (a delay, a pause).
    offered: bool,
    /// The install, to name each line's voice-over and lip file (the terminal with --sound).
    voice_info: Option<(PathBuf, String)>,
}

/// What a line's voice-over is, for the terminal: the file the dialogue window would play, how
/// long it lasts and the lip file's keys.
fn voice_line(game: &Path, module: &str, resref: &str) -> String {
    if resref.is_empty() {
        return "  (no voice-over)".into();
    }
    match crate::ui_audio::voice_file(game, resref) {
        Some((path, ms)) => {
            let lip = crate::lipsync::lip_summary(game, module, resref);
            format!("  (voice-over {resref}: {:.2} s, {}{lip})", ms as f64 / 1000.0, path.display())
        }
        None => format!("  (voice-over {resref}: no StreamVoice file; the line is timed by its text)"),
    }
}

impl Talk {
    /// Runs the conversation on until something is offered, it ends, or it waits; prints what
    /// happened.
    fn settle(&mut self) {
        self.runner.server.dialogue.take_notes();
        dialogue::advance(&mut self.runner, &mut Quiet, false, WAIT_MS);
        let notes = self.runner.server.dialogue.take_notes();
        for n in notes {
            match n {
                Note::Entry { speaker, text, entry, .. } => {
                    let name = dialogue::display_name(&mut self.runner, speaker);
                    println!("{name}: {}", if text.trim().is_empty() { "..." } else { text.trim() });
                    if let Some((game, module)) = &self.voice_info {
                        let resref = dialogue::entry_voice(&self.runner, self.owner, entry);
                        println!("{}", voice_line(game, module, &resref));
                    }
                }
                Note::Bark { entry, .. } => println!("(a one-liner: entry {entry} barked)"),
                Note::Journal { quest, entry } => println!("  [journal: {} {entry}]", String::from_utf8_lossy(&quest)),
                Note::PlotXp { plot, percent } => println!("  [plot {plot} XP {}%]", f32::from_bits(percent)),
                Note::Ended { resref, .. } => println!("({resref} ends)"),
                Note::Problem(p) => println!("problem: {p}"),
                _ => {}
            }
        }
        self.offered = self.running() && self.runner.server.dialogue.owned(self.owner).is_some_and(|d| d.replies.is_some());
    }

    fn running(&self) -> bool {
        dialogue::running(&self.runner) == Some(self.owner)
    }

    /// What the window shows now: the line up and the live replies.
    fn node(&mut self) -> Option<Node> {
        if !self.running() {
            return None;
        }
        let view = dialogue::view(&mut self.runner)?;
        let (speaker, entry) = match &view.entry {
            Some((_, speaker, _, _, text)) => (dialogue::display_name(&mut self.runner, *speaker), text.clone()),
            None => (String::new(), String::new()),
        };
        let voice = view.entry.as_ref().map(|e| dialogue::entry_voice(&self.runner, self.owner, e.0)).unwrap_or_default();
        self.links = view.replies.iter().filter(|r| r.3).map(|r| r.0).collect();
        let replies = view.replies.iter().filter(|r| r.3).map(|r| r.2.clone()).collect();
        Some(Node { speaker, entry, replies, voice })
    }

    /// The pick: reply `i` of those shown (past them, or with none: the continue), then on to
    /// the next line. None once the conversation is over.
    fn pick(&mut self, i: usize) -> Option<Node> {
        if !self.running() {
            return None;
        }
        if self.offered {
            let link = self.links.get(i).copied().unwrap_or(u32::MAX);
            dialogue::reply(&mut self.runner, &mut Quiet, self.owner, PLAYER, link);
        }
        self.settle();
        self.node()
    }
}

/// The object tagged `tag` in the area: a creature, placeable or door first, else anything.
fn find(runner: &Runner, tag: &str) -> Result<u32, String> {
    let area = runner.server.area.as_ref().ok_or("no area loaded")?;
    let tagged = |id: &ObjectId| area.get(*id).is_some_and(|t| t.object().tag.eq_ignore_ascii_case(tag.as_bytes()));
    let talkers = |id: &ObjectId| matches!(area.get(*id), Some(Thing::Creature(_) | Thing::Placeable(_) | Thing::Door(_)));
    if let Some(id) = area.list.iter().find(|id| tagged(id) && talkers(id)).or_else(|| area.list.iter().find(|id| tagged(id))) {
        return Ok(id.0);
    }
    let mut with: Vec<String> = area
        .list
        .iter()
        .filter(|id| dialogue::own_conversation(runner, id.0).is_some_and(|c| !c.is_empty()))
        .filter_map(|id| area.get(*id).map(|t| String::from_utf8_lossy(&t.object().tag).into_owned()))
        .collect();
    with.sort();
    with.dedup();
    Err(format!("no object tagged {tag:?} in the area; objects with a conversation of their own: {}", with.join(", ")))
}

pub fn run(o: Options) -> Result<(), String> {
    let server = match (&o.save, &o.module) {
        (Some(save), _) => Server::load_save(&o.game, save)?,
        (None, Some(module)) => Server::load_module(&o.game, module)?,
        _ => return Err("--talk needs a MODULE or --save".into()),
    };
    let defs = tsl_sim::script::definitions(&o.game)?;
    let mut runner = Runner::new(server, defs);
    tsl_sim::load::run_load(&mut runner, 2000, &mut Quiet);
    let pc = dialogue::player_creature(&runner);
    let target = find(&runner, &o.tag)?;
    let own = dialogue::own_conversation(&runner, target).unwrap_or_default();
    let (target_name, pc_name) = (dialogue::display_name(&mut runner, target), dialogue::display_name(&mut runner, pc));
    println!(
        "{}: {target_name} ({target:#x}, conversation {}) and {pc_name} ({pc:#x})",
        runner.server.module.name,
        if own.is_empty() { "none of its own".to_string() } else { own },
    );
    let module_name = runner.server.module.name.to_ascii_lowercase();
    let mut talk = Talk { runner, owner: 0, links: Vec::new(), offered: false, voice_info: (o.sound && !o.window).then(|| (o.game.clone(), module_name)) };
    dialogue::talk(&mut talk.runner, &mut Quiet, pc, target, "", true);
    let Some(owner) = dialogue::running(&talk.runner) else {
        talk.settle();
        println!("(nothing to say)");
        return Ok(());
    };
    talk.owner = owner;
    talk.settle();
    if o.window {
        if o.sound
            && let Err(e) = crate::ui_audio::install(&o.game, None)
        {
            eprintln!("warning: --sound: {e}; staying silent");
        }
        window(talk, &o.game, o.width, o.height)
    } else {
        terminal(talk)
    }
}

/// The terminal: replies numbered, the pick read from stdin.
fn terminal(mut talk: Talk) -> Result<(), String> {
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines();
    while let Some(node) = talk.node() {
        let view = dialogue::view(&mut talk.runner);
        if talk.offered {
            if node.replies.is_empty() {
                println!("  [Enter] continue");
            }
            for (i, r) in node.replies.iter().enumerate() {
                // A reply without text: the window shows it as a line to click through.
                println!("  {}. {}", i + 1, if r.trim().is_empty() { "[continue]" } else { r });
            }
            if let Some(v) = &view {
                for r in v.replies.iter().filter(|r| !r.3) {
                    println!("  -. {} (not available)", r.2);
                }
            }
        } else {
            println!("  (the server waits: [Enter] goes on, q ends it)");
        }
        print!("> ");
        std::io::stdout().flush().map_err(|e| e.to_string())?;
        let Some(Ok(line)) = lines.next() else { break };
        let line = line.trim();
        if line.eq_ignore_ascii_case("q") || line.eq_ignore_ascii_case("quit") {
            break;
        }
        let i = match line.parse::<usize>() {
            Ok(n) if n >= 1 && n <= node.replies.len() => n - 1,
            Ok(_) => {
                println!("pick 1 to {}", node.replies.len());
                continue;
            }
            Err(_) if line.is_empty() && node.replies.is_empty() => 0,
            Err(_) => {
                println!("a reply number, or q");
                continue;
            }
        };
        if talk.pick(i).is_none() {
            break;
        }
    }
    if talk.running() {
        tsl_sim::dialogue_walk::finish_all(&mut talk.runner, &mut Quiet);
        println!("(left the conversation)");
    } else {
        println!("(the conversation is over)");
    }
    Ok(())
}

/// The game's conversation window, each pick handed to the simulation.
fn window(mut talk: Talk, game: &Path, width: u32, height: u32) -> Result<(), String> {
    let Some(first) = talk.node() else {
        println!("(the conversation is over)");
        return Ok(());
    };
    let pc = dialogue::player_creature(&talk.runner);
    let mut player = gui_dialog::Player::default();
    if let Some((first_name, last_name, female)) = dialogue::creature_names(&mut talk.runner, pc) {
        player.first_name = first_name;
        player.last_name = last_name;
        player.female = female;
    }
    gui_dialog::run_conversation(game, width, height, player, first, Box::new(move |i| talk.pick(i)))
}
