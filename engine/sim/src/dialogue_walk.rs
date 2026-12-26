//! Walking conversations with a fixed reply policy, checking each step against what the game
//! can hold: a conversation started on an owner, each line
//! advanced (delays skipped forward), a reply picked (the first live one, or the last), until
//! it ends; after every step the conversation must be in a state the game's own code could be
//! in.
//!
//! What counts as a state the game can't reach (each is a `Problem`): an entry or reply index
//! past its array (a link Index equal to its list's length loads, and the game then reads past
//! the array), a reply offered that isn't one of the shown entry's links, a pending entry past
//! the entries, a finished conversation whose dialogue the owner still holds after DeleteDialog
//! ran, the player list or PC speaker naming objects that don't exist, nested steps that recurse
//! without end. Conversations that go round (a reply leading back) stop after `max_turns` and
//! are counted, not failed.

use std::collections::BTreeSet;

use tsl_dialogue::flow::{Field, LinkAt, NodeAt, Nodes};
use tsl_dialogue::model::INVALID_OBJECT;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::dialogue::{self, Note, PLAYER};
use crate::script::{Observer, Runner};

/// Game time without anything offered that makes a walk stalled.
pub const STALL_MS: u32 = 20_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    /// The first live reply each time.
    First,
    /// The last live reply each time.
    Last,
}

/// How a walk began.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Began {
    /// A conversation ran.
    Conversation,
    /// GetStartingEntry barked a one-liner.
    OneLiner,
    /// No starting entry passed (or its speaker isn't there).
    Nothing,
    /// The DLG doesn't load, or the owner holds a conversation already.
    NotStarted,
}

#[derive(Clone, Debug)]
pub struct Walk {
    pub resref: String,
    pub owner: u32,
    pub began: Began,
    /// The entries shown, in order.
    pub entries: Vec<u32>,
    /// The reply links picked.
    pub picks: Vec<u32>,
    /// It ended (the owner's dialogue deleted) within the turns.
    pub ended: bool,
    /// It was still going after the turns (a reply leads back).
    pub looped: bool,
    /// It stopped moving: nothing offered for 20 s of game time (why), or a script of it started a
    /// module change (StartNewModule, MainLoop's module change handed the move over: the game
    /// leaves the module, the conversation with it; the walk stays and the move is dropped).
    pub stalled: Option<String>,
    pub problems: Vec<String>,
    pub notes: Vec<Note>,
}

impl Walk {
    pub fn scripts(&self) -> impl Iterator<Item = &Note> {
        self.notes.iter().filter(|n| matches!(n, Note::Script { .. }))
    }
}

/// The objects in the area whose own conversation is `resref` (creatures, placeables, doors).
pub fn owners_of(runner: &Runner, resref: &str) -> Vec<u32> {
    let Some(area) = runner.server.area.as_ref() else { return Vec::new() };
    area.list.iter().map(|id| id.0).filter(|&id| dialogue::own_conversation(runner, id).is_some_and(|c| c.eq_ignore_ascii_case(resref))).collect()
}

/// An owner for a DLG no object holds (one a script starts): the first living creature of the area
/// outside the party, else the first placeable, else the first non-party creature, else the player.
pub fn stand_in_owner(runner: &Runner) -> u32 {
    let pc = dialogue::player_creature(runner);
    let Some(area) = runner.server.area.as_ref() else { return pc };
    let party = &runner.server.party.creatures;
    let first = |want: &dyn Fn(u32, &Thing) -> bool| {
        area.list.iter().map(|id| id.0).find(|&id| !party.contains(&id) && area.get(ObjectId(id)).is_some_and(|t| want(id, t)))
    };
    first(&|id, t| matches!(t, Thing::Creature(_)) && !runner.dead_or_dying(id))
        .or_else(|| first(&|_, t| matches!(t, Thing::Placeable(_))))
        .or_else(|| first(&|_, t| matches!(t, Thing::Creature(_))))
        .unwrap_or(pc)
}

/// The checks after each step: the states the game's code can't be in.
pub fn check(runner: &Runner, owner: u32, handle: u32, problems: &mut Vec<String>) {
    let d = &runner.server.dialogue;
    let o = d.object(owner);
    let Some(dialog) = d.dialogs.get(&handle) else {
        if o.dialog == handle && handle != 0 {
            problems.push(format!("owner holds conversation {handle} which is gone"));
        }
        return;
    };
    let dlg = &dialog.dlg;
    if let Some(s) = &dialog.shown
        && s.entry >= dlg.entries.len() as u32
    {
        problems.push(format!("entry {} shown, past the {} entries (the game reads past its array)", s.entry, dlg.entries.len()));
    }
    if let Some(r) = &dialog.replies {
        let count = dlg.link_count(NodeAt::Entry(r.entry));
        for &link in &r.links {
            if link < 0 {
                continue;
            }
            if link as u32 >= count {
                problems.push(format!("reply link {link} offered for entry {} with {count} links", r.entry));
            } else {
                let reply = dlg.link_index(LinkAt::Entry(r.entry, link as u32));
                if reply >= dlg.replies.len() as u32 {
                    problems.push(format!("entry {} link {link} leads to reply {reply}, past the {} replies", r.entry, dlg.replies.len()));
                }
            }
        }
    }
    if o.pending != 0 && o.pending_entry != u32::MAX && o.pending_entry >= dlg.entries.len() as u32 {
        problems.push(format!("pending entry {} past the {} entries", o.pending_entry, dlg.entries.len()));
    }
    for p in &dialog.players {
        if runner.object_kind(p.object).is_none() {
            problems.push(format!("player {} speaks through {:#x}, which doesn't exist", p.player, p.object));
        }
    }
    let pc = dialog.get(Field::PcSpeaker);
    if pc != INVALID_OBJECT && runner.object_kind(pc).is_none() {
        problems.push(format!("PC speaker {pc:#x} doesn't exist"));
    }
}

/// Walks the DLG `resref` owned by `owner`, the player `pc` speaking.
pub fn walk(runner: &mut Runner, observer: &mut dyn Observer, resref: &str, owner: u32, pc: u32, policy: Policy, max_turns: u32) -> Walk {
    runner.server.dialogue.take_notes();
    let problems_before = runner.server.dialogue.stats.problems;
    let mut w = Walk { resref: resref.to_string(), owner, began: Began::NotStarted, entries: Vec::new(), picks: Vec::new(), ended: false, looped: false, stalled: None, problems: Vec::new(), notes: Vec::new() };
    // Whatever ran before is over.
    finish_all(runner, observer);
    let started = dialogue::start(runner, observer, owner, pc, resref, 0);
    let handle = runner.server.dialogue.object(owner).dialog;
    let notes = runner.server.dialogue.notes.clone();
    if !notes.iter().any(|n| matches!(n, Note::Started { .. })) {
        w.notes = runner.server.dialogue.take_notes();
        return w;
    }
    w.began = if started && dialogue::running(runner).is_some() {
        Began::Conversation
    } else if notes.iter().any(|n| matches!(n, Note::Bark { .. })) {
        Began::OneLiner
    } else {
        Began::Nothing
    };
    check(runner, owner, handle, &mut w.problems);
    let mut turns = 0;
    while dialogue::running(runner) == Some(owner) {
        if turns >= max_turns {
            w.looped = true;
            break;
        }
        turns += 1;
        let waited = dialogue::advance(runner, observer, true, STALL_MS);
        if let Some(d) = runner.transitions.drain(..).next_back() {
            // The game would leave the module here (module_change.rs); the walk doesn't.
            runner.server.presentation.module_change = 0;
            w.stalled = Some(format!("a module change to {} started (StartNewModule): the conversation ends with the module", d.module));
            break;
        }
        check(runner, owner, handle, &mut w.problems);
        let Some(view) = dialogue::view(runner) else { break };
        if view.owner != owner {
            break;
        }
        if let Some((entry, ..)) = view.entry
            && w.entries.last() != Some(&entry)
        {
            w.entries.push(entry);
        }
        let offered = runner.server.dialogue.owned(owner).and_then(|d| d.replies.clone());
        let Some(offered) = offered else {
            if waited >= STALL_MS {
                // Nothing to pick and nothing moving: the game would wait too (a pause that
                // only a script, an action or a trigger the simulation doesn't run lifts).
                let o = runner.server.dialogue.object(owner);
                w.stalled = Some(if o.paused != 0 {
                    "paused, nothing resumes it".to_string()
                } else if o.pending != 0 {
                    format!("entry {} waits to go out", o.pending_entry as i32)
                } else {
                    "a line shown, no replies sent".to_string()
                });
                break;
            }
            continue;
        };
        let live: Vec<u32> = offered.links.iter().take(offered.active as usize).filter(|&&l| l >= 0).map(|&l| l as u32).collect();
        let link = match policy {
            Policy::First => live.first(),
            Policy::Last => live.last(),
        }
        .copied()
        .unwrap_or(u32::MAX);
        w.picks.push(link);
        dialogue::reply(runner, observer, owner, PLAYER, link);
        check(runner, owner, handle, &mut w.problems);
    }
    // The client's main loop deletes what finished.
    dialogue::update(runner, observer);
    w.ended = runner.server.dialogue.object(owner).dialog == 0;
    if w.ended && runner.server.dialogue.dialogs.contains_key(&handle) {
        w.problems.push("the conversation ended but its dialogue wasn't freed".to_string());
    }
    if !w.ended && !w.looped && w.stalled.is_none() && w.problems.is_empty() && dialogue::running(runner) != Some(owner) {
        w.problems.push("the conversation stopped running but its owner still holds it".to_string());
    }
    if runner.server.dialogue.stats.problems != problems_before {
        for n in &runner.server.dialogue.notes {
            if let Note::Problem(p) = n {
                w.problems.push(p.clone());
            }
        }
    }
    finish_all(runner, observer);
    w.notes = runner.server.dialogue.take_notes();
    w
}

/// Ends every conversation still running (StopDialog on each owner) and lets the main loop
/// delete them.
pub fn finish_all(runner: &mut Runner, observer: &mut dyn Observer) {
    let owners: BTreeSet<u32> = runner.server.dialogue.objects.iter().filter(|(_, o)| o.dialog != 0).map(|(&id, _)| id).collect();
    for owner in owners {
        let mut h = dialogue::SimHost { runner: &mut *runner, observer: &mut *observer, obj: owner, dialog: 0 };
        tsl_dialogue::flow::stop_dialog(&mut h);
    }
    dialogue::update(runner, observer);
    // Anyone still pointing at an owner whose conversation is gone lets go.
    let stale: Vec<u32> = runner
        .server
        .dialogue
        .objects
        .iter()
        .filter(|(_, o)| o.conversation != INVALID_OBJECT)
        .map(|(&id, _)| id)
        .collect();
    for id in stale {
        let owner = runner.server.dialogue.object(id).conversation;
        if runner.server.dialogue.object(owner).dialog == 0 {
            runner.server.dialogue.object_mut(id).conversation = INVALID_OBJECT;
        }
    }
    runner.server.dialogue.gui_owner = 0;
}

/// The DLGs of a module's own archives (Modules/<module>_dlg.erf,.mod,.rim, _s.rim), as the
/// DLL's self-test lists them.
pub fn module_dialogues(game: &std::path::Path, module: &str) -> Vec<String> {
    let mut out = BTreeSet::new();
    let dir = game.join("Modules");
    for name in [format!("{module}_dlg.erf"), format!("{module}.mod"), format!("{module}.rim"), format!("{module}_s.rim")] {
        let Ok(archive) = tsl_formats::Archive::open(dir.join(&name)) else { continue };
        for e in archive.entries.iter().filter(|e| e.restype == dialogue::DLG) {
            out.insert(e.resref.as_str().to_ascii_lowercase());
        }
    }
    out.into_iter().collect()
}
