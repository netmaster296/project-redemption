//! Headless full-game cutscene & dialogue audit (`redemption --audit-dialogues [--game DIR] [MODULE ...]`).
//!
//! Loads every module (or the listed modules) headlessly with null audio (`Mixer::new(48000)`),
//! verifies the load-screen audio pause-stack transition, runs `OnModuleLoad` / `OnEnter` entry
//! cutscenes, and walks every `.dlg` in every module with both `Policy::First` and `Policy::Last`
//! while driving realistic voice-over durations (matching `PlayUi::sound_step`) and live fade
//! checks, validating:
//! - Zero dialogue state-machine / array-bounds / handle-leak `Problem`s (`tsl_sim::dialogue_walk`).
//! - Zero leaked `dialogue.gui_state` locks between conversations.
//! - Zero stuck `dialog_fade` panels on `RepliesGui` or after `CloseDialog`.
//! - Zero leaked `ui_audio` pause-stack entries after simulated load-screen transitions.
//! - Every existing `StreamVoice` resref referenced by walked lines opens and plays unpaused.
//! - Placed camera references (`angle == 6`) verified against the area's `CameraList`.
//! - Detailed `DelayWhy` root-cause reporting for every non-transition stall.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use tsl_audio::mixer::Mixer;
use tsl_sim::cutscene::Fade;
use tsl_sim::dialogue::{self, GuiArrival, Note, VoiceEvent};
use tsl_sim::dialogue_walk::{self, Began, Policy};
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;

use crate::ui_audio;

const USAGE: &str = "\
usage: redemption --audit-dialogues [--game DIR] [--max-turns N] [--verbose] [MODULE ...]

Runs a headless cutscene, dialogue, fade, camera, and voice-over audit across all modules
(or the specified MODULE names) in the KOTOR II installation without opening a window or
audio hardware device.";

#[derive(Default)]
struct Totals {
    modules_ok: usize,
    modules_failed: usize,
    dlgs: usize,
    walks: usize,
    conversations: usize,
    one_liners: usize,
    nothing: usize,
    not_started: usize,
    entries: usize,
    replies: usize,
    looped: usize,
    module_changes: usize,
    stalls: Vec<String>,
    problems: Vec<String>,
    voice_checked: usize,
    voice_missing_file: usize,
    voice_decode_errors: Vec<String>,
    fade_stucks: Vec<String>,
    gui_state_leaks: Vec<String>,
    missing_cameras: Vec<String>,
}

/// Tracks simulated voice-over duration for a headless conversation walk (mirroring `PlayUi::sound_step`).
#[derive(Default)]
struct HeadlessVoice {
    remaining_ms: u32,
}

impl HeadlessVoice {
    fn reset(&mut self, runner: &mut Runner) {
        self.remaining_ms = 0;
        runner.server.dialogue.client.voice_playing = false;
        runner.server.dialogue.take_voice_events();
    }

    fn drain_events(
        &mut self,
        runner: &mut Runner,
        module: &str,
        resref: &str,
        policy_label: &str,
        tested_voices: &mut HashSet<String>,
        totals: &mut Totals,
    ) {
        for ev in runner.server.dialogue.take_voice_events() {
            match ev {
                VoiceEvent::Start { entry, resref: vo, .. } => {
                    if vo.is_empty() {
                        self.remaining_ms = 0;
                        runner.server.dialogue.client.voice_playing = false;
                        continue;
                    }
                    let exists = ui_audio::with(|a| a.voice_exists(&vo)).unwrap_or(false);
                    if !exists {
                        if tested_voices.insert(vo.to_ascii_lowercase()) {
                            totals.voice_missing_file += 1;
                        }
                        self.remaining_ms = 0;
                        runner.server.dialogue.client.voice_playing = false;
                        continue;
                    }
                    let key = vo.to_ascii_lowercase();
                    let first_seen = tested_voices.insert(key);
                    let check = ui_audio::with(|a| {
                        let ms = a.voice_start(&vo);
                        let playing = a.voice_playing();
                        let depth = a.pause_depth();
                        a.voice_stop();
                        (ms, playing, depth)
                    });
                    match check {
                        Some((Some(ms), true, 0)) if ms > 0 => {
                            if first_seen {
                                totals.voice_checked += 1;
                            }
                            self.remaining_ms = ms;
                            runner.server.dialogue.client.voice_playing = true;
                        }
                        Some((ms, playing, depth)) => {
                            if first_seen {
                                totals.voice_checked += 1;
                                totals.voice_decode_errors.push(format!(
                                    "{module}/{resref} ({policy_label}) E{entry}: voice {vo:?} failed playback (ms={ms:?}, playing={playing}, pause_depth={depth})"
                                ));
                            }
                            self.remaining_ms = 0;
                            runner.server.dialogue.client.voice_playing = false;
                        }
                        None => {
                            if first_seen {
                                totals.voice_decode_errors.push(format!("{module}/{resref} ({policy_label}) E{entry}: ui_audio inactive for {vo:?}"));
                            }
                            self.remaining_ms = 0;
                            runner.server.dialogue.client.voice_playing = false;
                        }
                    }
                }
                VoiceEvent::Stop => {
                    self.remaining_ms = 0;
                    runner.server.dialogue.client.voice_playing = false;
                }
            }
        }
    }

    fn advance_ms(&mut self, runner: &mut Runner, dt_ms: u32) {
        if self.remaining_ms > 0 {
            self.remaining_ms = self.remaining_ms.saturating_sub(dt_ms);
            if self.remaining_ms == 0 {
                runner.server.dialogue.client.voice_playing = false;
            }
        } else {
            runner.server.dialogue.client.voice_playing = false;
        }
    }
}

/// Discovers every unique module base name in `<game>/Modules/`.
fn discover_modules(game: &Path) -> Result<Vec<String>, String> {
    let dir = game.join("Modules");
    let entries = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut names = BTreeSet::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(fname) = path.file_name().and_then(|n| n.to_str()) else { continue };
        let lower = fname.to_ascii_lowercase();
        let base = if let Some(b) = lower.strip_suffix("_dlg.erf") {
            b
        } else if let Some(b) = lower.strip_suffix("_s.rim") {
            b
        } else if let Some(b) = lower.strip_suffix("_a.rim") {
            b
        } else if let Some(b) = lower.strip_suffix(".rim") {
            b
        } else if let Some(b) = lower.strip_suffix(".mod") {
            b
        } else {
            continue;
        };
        if !base.is_empty() {
            names.insert(base.to_string());
        }
    }
    Ok(names.into_iter().collect())
}

/// Simulates the real New Game -> ShowLoadScreen -> StartLoadMusic -> HideLoadScreen pause-stack
/// sequence on `ui_audio` and confirms `pause_depth == 0` afterwards (R2-22 regression check).
fn verify_pause_stack() -> Result<(), String> {
    ui_audio::with(|a| {
        a.pause_request(1, true);
        a.pause_request(4, true);
        a.pause_request(3, true);
    });
    ui_audio::load_screen_music_stop();
    let depth = ui_audio::with(|a| a.pause_depth()).unwrap_or(usize::MAX);
    if depth != 0 {
        return Err(format!("ui_audio pause stack leaked after load_screen_music_stop: depth={depth}"));
    }
    Ok(())
}

/// Verifies a dialog entry's fade completes cleanly within its declared delay + length.
fn verify_fade(fade_type: u8, color: [u32; 3], delay: u32, length: u32) -> bool {
    if fade_type == 0 {
        return true;
    }
    let d = f32::from_bits(delay);
    let l = f32::from_bits(length);
    if !d.is_finite() || !l.is_finite() || d < 0.0 || l < 0.0 {
        return false;
    }
    let fade_in = if fade_type == 4 || fade_type == 1 { 0 } else { 1 };
    let mut f = Fade::default();
    f.set(fade_in, d, l, color.map(f32::from_bits), 0);
    let total = (d + l).min(60.0) + 0.5;
    let steps = ((total / 0.05).ceil() as usize).max(2);
    for _ in 0..steps {
        f.advance(0.05);
        if f.is_done() {
            return true;
        }
    }
    f.is_done()
}

/// Checks Peragus placeable `SoundAppType` -> `placeableobjsnds.2da` rows so R2-38 container sounds
/// are verified directly against the install's 2DA tables.
fn report_peragus_placeable_sounds(runner: &Runner, module: &str) {
    if !matches!(module, "101per" | "102per" | "103per") {
        return;
    }
    let Some(area) = runner.server.area.as_ref() else { return };
    let read_2da = |name: &str| {
        runner
            .server
            .resman
            .read(name, tsl_formats::ResType(2017))
            .ok()
            .flatten()
            .and_then(|b| tsl_formats::twoda::TwoDA::parse(&b).ok())
    };
    let (Some(plcs), Some(snds)) = (read_2da("placeables"), read_2da("placeableobjsnds")) else { return };
    let mut seen = BTreeSet::new();
    for thing in area.objects.values() {
        let tsl_sim::Thing::Placeable(p) = thing else { continue };
        let tag = String::from_utf8_lossy(&p.object.tag).into_owned();
        let app = p.appearance as usize;
        let sat = plcs.get(app, "soundapptype").and_then(|v| v.trim().parse::<i32>().ok()).unwrap_or(-1);
        let opened = if sat >= 0 { snds.get(sat as usize, "opened").unwrap_or("").trim().to_string() } else { String::new() };
        let used = if sat >= 0 { snds.get(sat as usize, "used").unwrap_or("").trim().to_string() } else { String::new() };
        let key = (app, sat, opened.clone(), used.clone());
        if p.has_inventory != 0 && seen.insert(key) {
            println!("  [plc-sound] {module} sample tag={tag:?} app={app} SoundAppType={sat} Opened={opened:?} Used={used:?}");
        }
    }
}

/// Inspects live GUI arrivals emitted since the last step.
fn inspect_gui_feed_live(
    runner: &mut Runner,
    module: &str,
    resref: &str,
    policy_label: &str,
    totals: &mut Totals,
) {
    let arrivals: Vec<GuiArrival> = runner
        .server
        .dialogue
        .gui_feed
        .as_mut()
        .map(|q| q.drain(..).collect())
        .unwrap_or_default();
    let has_entry_after_replies = arrivals
        .iter()
        .rposition(|a| matches!(a, GuiArrival::Entry { .. }))
        .zip(arrivals.iter().rposition(|a| matches!(a, GuiArrival::Replies { .. })))
        .is_some_and(|(e, r)| e > r);
    for arr in arrivals {
        match arr {
            GuiArrival::Entry { entry, gui, .. } => {
                if gui.angle == 6 && gui.camera_id != u32::MAX {
                    let cam_id = gui.camera_id as i32;
                    if cam_id >= 0 && runner.server.cutscene.camera_with_id(cam_id).is_none() {
                        totals.missing_cameras.push(format!("{module}/{resref} ({policy_label}) E{entry}: placed camera id {cam_id} not in area CameraList"));
                    }
                }
                if gui.fade_type != 0 && !verify_fade(gui.fade_type, gui.fade_color, gui.fade_delay, gui.fade_length) {
                    totals.fade_stucks.push(format!(
                        "{module}/{resref} ({policy_label}) E{entry}: fade type {} delay {} len {} never completes",
                        gui.fade_type,
                        f32::from_bits(gui.fade_delay),
                        f32::from_bits(gui.fade_length)
                    ));
                }
            }
            GuiArrival::Replies { .. } => {
                // Only inspect live fade state if Replies is still the latest GUI event (no subsequent Entry started a new fade).
                if !has_entry_after_replies && !runner.server.cutscene.dialog_fade.is_done() {
                    totals.fade_stucks.push(format!("{module}/{resref} ({policy_label}): dialog_fade still active when RepliesGui sent"));
                }
            }
            GuiArrival::LockDialog { .. }
            | GuiArrival::SetFacing { .. }
            | GuiArrival::PlaceableCamera { .. }
            | GuiArrival::VideoEffect(_) => {}
        }
    }
}

/// Advances the active conversation with simulated voice playback + live GUI/fade inspection.
fn advance_with_audio(
    runner: &mut Runner,
    lenient: &mut Lenient,
    voice: &mut HeadlessVoice,
    module: &str,
    resref: &str,
    policy_label: &str,
    skip: bool,
    limit_ms: u32,
    tested_voices: &mut HashSet<String>,
    totals: &mut Totals,
) -> u32 {
    let mut elapsed = 0;
    loop {
        voice.drain_events(runner, module, resref, policy_label, tested_voices, totals);
        inspect_gui_feed_live(runner, module, resref, policy_label, totals);
        let Some(owner) = dialogue::running(runner) else {
            dialogue::update(runner, lenient);
            voice.drain_events(runner, module, resref, policy_label, tested_voices, totals);
            inspect_gui_feed_live(runner, module, resref, policy_label, totals);
            return elapsed;
        };
        let offered = runner.server.dialogue.owned(owner).is_some_and(|d| d.replies.is_some())
            && runner.server.dialogue.object(owner).pending == 0;
        if offered {
            return elapsed;
        }
        if skip {
            dialogue::skip(runner, owner);
        }
        dialogue::update(runner, lenient);
        voice.drain_events(runner, module, resref, policy_label, tested_voices, totals);
        inspect_gui_feed_live(runner, module, resref, policy_label, totals);
        let done_or_offered = dialogue::running(runner).is_none_or(|o| {
            runner.server.dialogue.owned(o).is_some_and(|d| d.replies.is_some())
                && runner.server.dialogue.object(o).pending == 0
        });
        if done_or_offered {
            dialogue::update(runner, lenient);
            voice.drain_events(runner, module, resref, policy_label, tested_voices, totals);
            inspect_gui_feed_live(runner, module, resref, policy_label, totals);
            return elapsed;
        }
        if elapsed >= limit_ms {
            return elapsed;
        }
        runner.frame(100_000, lenient);
        runner.server.cutscene.dialog_fade.advance(0.1);
        let snap = tsl_sim::cutscene::snapshot_ms(&runner.server.clock);
        runner.server.cutscene.fade.update(snap, false);
        voice.advance_ms(runner, 100);
        elapsed += 100;
    }
}

/// Loads a fresh module instance with the Jedi Exile BIC and runs OnModuleLoad + 60 opening frames.
fn load_fresh_module(
    game: &Path,
    module: &str,
    bic: &[u8],
    defs: &tsl_nwscript::nss::Definitions,
    tested_voices: &mut HashSet<String>,
    totals: &mut Totals,
    run_entry_audit: bool,
    max_turns: u32,
) -> Result<Runner, String> {
    let server = Server::new_game(game, module, bic, 0)?;
    let mut runner = Runner::new(server, defs.clone());
    runner.server.dialogue.gui_feed = Some(Default::default());
    runner.server.cutscene.dialog_fade_panel = true;
    runner.server.dialogue.voice_exists = Some(std::rc::Rc::new(|resref: &str| {
        ui_audio::with(|a| a.voice_exists(resref)).unwrap_or(false)
    }));
    let mut lenient = Lenient::new(&runner.scripts.defs);
    tsl_sim::load::run_load(&mut runner, 0, &mut lenient);
    let mut voice = HeadlessVoice::default();

    // Step 60 opening frames (2.0 s) to test automatic OnEnter / arrival cutscenes.
    for _ in 0..60 {
        runner.frame(33_333, &mut lenient);
        runner.server.cutscene.dialog_fade.advance(1.0 / 30.0);
        let snap = tsl_sim::cutscene::snapshot_ms(&runner.server.clock);
        runner.server.cutscene.fade.update(snap, false);
        voice.drain_events(&mut runner, module, "<OnEnter>", "entry", tested_voices, totals);
        voice.advance_ms(&mut runner, 33);
        if run_entry_audit {
            inspect_gui_feed_live(&mut runner, module, "<OnEnter>", "entry", totals);
        }
    }
    if run_entry_audit {
        if let Some(entry_owner) = dialogue::running(&runner) {
            for _ in 0..max_turns {
                advance_with_audio(
                    &mut runner,
                    &mut lenient,
                    &mut voice,
                    module,
                    "<OnEnter>",
                    "entry",
                    true,
                    dialogue_walk::STALL_MS,
                    tested_voices,
                    totals,
                );
                if !runner.transitions.is_empty() {
                    runner.transitions.clear();
                    runner.server.presentation.module_change = 0;
                    break;
                }
                if let Some(offered) = runner.server.dialogue.owned(entry_owner).and_then(|d| d.replies.clone()) {
                    let link = offered.links.iter().take(offered.active as usize).find(|&&l| l >= 0).map_or(u32::MAX, |&l| l as u32);
                    dialogue::reply(&mut runner, &mut lenient, entry_owner, dialogue::PLAYER, link);
                } else {
                    break;
                }
                if dialogue::running(&runner) != Some(entry_owner) {
                    break;
                }
            }
        }
        inspect_gui_feed_live(&mut runner, module, "<OnEnter>", "entry", totals);
    }
    dialogue_walk::finish_all(&mut runner, &mut lenient);
    runner.server.dialogue.gui_state = 0;
    voice.reset(&mut runner);
    if let Some(q) = runner.server.dialogue.gui_feed.as_mut() {
        q.clear();
    }
    runner.server.cutscene.dialog_panel_alpha_reset();
    runner.transitions.clear();
    runner.server.presentation.module_change = 0;
    Ok(runner)
}

/// Walks one DLG with full audio & fade instrumentation, returning whether the walk mutated
/// module-level lifetime state (StartNewModule or destroyed/missing PC) requiring a reload.
#[allow(clippy::too_many_arguments)]
fn walk_audited(
    runner: &mut Runner,
    lenient: &mut Lenient,
    module: &str,
    resref: &str,
    owner: u32,
    pc: u32,
    policy: Policy,
    label: &str,
    max_turns: u32,
    tested_voices: &mut HashSet<String>,
    totals: &mut Totals,
    mod_problems: &mut usize,
    mod_stalls: &mut usize,
) -> bool {
    let mut voice = HeadlessVoice::default();
    totals.walks += 1;
    runner.server.cutscene.dialog_fade_panel = true;
    runner.server.cutscene.dialog_panel_alpha_reset();
    voice.reset(runner);
    if let Some(q) = runner.server.dialogue.gui_feed.as_mut() {
        q.clear();
    }
    runner.transitions.clear();
    runner.server.presentation.module_change = 0;

    runner.server.dialogue.take_notes();
    let problems_before = runner.server.dialogue.stats.problems;
    dialogue_walk::finish_all(runner, lenient);

    let started = dialogue::start(runner, lenient, owner, pc, resref, 0);
    let handle = runner.server.dialogue.object(owner).dialog;
    let notes = runner.server.dialogue.notes.clone();
    let mut problems = Vec::new();
    let mut entries = Vec::new();
    let mut picks = Vec::new();
    let mut looped = false;
    let mut stalled: Option<String> = None;
    let mut module_changed = false;

    if !notes.iter().any(|n| matches!(n, Note::Started { .. })) {
        totals.not_started += 1;
        runner.server.dialogue.take_notes();
        return false;
    }

    let began = if started && dialogue::running(runner).is_some() {
        Began::Conversation
    } else if notes.iter().any(|n| matches!(n, Note::Bark { .. })) {
        Began::OneLiner
    } else {
        Began::Nothing
    };
    match began {
        Began::Conversation => totals.conversations += 1,
        Began::OneLiner => totals.one_liners += 1,
        Began::Nothing => totals.nothing += 1,
        Began::NotStarted => totals.not_started += 1,
    }
    dialogue_walk::check(runner, owner, handle, &mut problems);

    let mut turns = 0;
    while dialogue::running(runner) == Some(owner) {
        if turns >= max_turns {
            looped = true;
            break;
        }
        turns += 1;
        let waited = advance_with_audio(
            runner,
            lenient,
            &mut voice,
            module,
            resref,
            label,
            true,
            dialogue_walk::STALL_MS,
            tested_voices,
            totals,
        );
        if let Some(d) = runner.transitions.drain(..).next_back() {
            runner.server.presentation.module_change = 0;
            module_changed = true;
            stalled = Some(format!("StartNewModule({})", d.module));
            break;
        }
        dialogue_walk::check(runner, owner, handle, &mut problems);
        let Some(view) = dialogue::view(runner) else { break };
        if view.owner != owner {
            break;
        }
        if let Some((entry, ..)) = view.entry
            && entries.last() != Some(&entry)
        {
            entries.push(entry);
        }
        let offered = runner.server.dialogue.owned(owner).and_then(|d| d.replies.clone());
        let Some(offered) = offered else {
            if waited >= dialogue_walk::STALL_MS {
                let o = runner.server.dialogue.object(owner).clone();
                let why = dialogue::delay_why(runner, lenient, owner);
                let detail = match why {
                    Some(w) => format!(
                        "holding={} flags={:#x} skip={} skippable={} unskippable={} sound={:?} anim={:?} cam={:?} fade={:?} before_end={} voice_rem={}ms",
                        w.holding(), w.flags, w.skip, w.skippable, w.unskippable, w.sound, w.animation, w.camera, w.fade, w.before_end, voice.remaining_ms
                    ),
                    None => "no active dialog".to_string(),
                };
                stalled = Some(if o.paused != 0 {
                    format!("paused, nothing resumes it (entry {:?}; {detail})", entries.last())
                } else if o.pending != 0 {
                    format!("entry {} waits to go out ({detail})", o.pending_entry as i32)
                } else {
                    format!("a line shown, no replies sent ({detail})")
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
        picks.push(link);
        dialogue::reply(runner, lenient, owner, dialogue::PLAYER, link);
        dialogue_walk::check(runner, owner, handle, &mut problems);
    }

    dialogue::update(runner, lenient);
    voice.drain_events(runner, module, resref, label, tested_voices, totals);
    inspect_gui_feed_live(runner, module, resref, label, totals);

    let ended = runner.server.dialogue.object(owner).dialog == 0;
    if ended && runner.server.dialogue.dialogs.contains_key(&handle) {
        problems.push("the conversation ended but its dialogue wasn't freed".to_string());
    }
    if !ended && !looped && stalled.is_none() && problems.is_empty() && dialogue::running(runner) != Some(owner) {
        problems.push("the conversation stopped running but its owner still holds it".to_string());
    }
    if runner.server.dialogue.stats.problems != problems_before {
        for n in &runner.server.dialogue.notes {
            if let Note::Problem(p) = n {
                problems.push(p.clone());
            }
        }
    }
    dialogue_walk::finish_all(runner, lenient);
    voice.drain_events(runner, module, resref, label, tested_voices, totals);
    inspect_gui_feed_live(runner, module, resref, label, totals);
    let walk_notes = runner.server.dialogue.take_notes();
    if !problems.is_empty() {
        for n in &walk_notes {
            if let Note::Script { name, .. } = n {
                println!("    [prob-script] {module}/{resref} ({label}): ran script {name:?}");
            }
        }
    }

    totals.entries += entries.len();
    totals.replies += picks.len();
    if looped {
        totals.looped += 1;
    }

    if !runner.server.cutscene.dialog_fade.is_done() {
        totals.fade_stucks.push(format!("{module}/{resref} ({label}): dialog_fade still active after conversation closed"));
        runner.server.cutscene.dialog_panel_alpha_reset();
    }
    if runner.server.dialogue.gui_state != 0 {
        totals.gui_state_leaks.push(format!("{module}/{resref} ({label}): gui_state={} after walk", runner.server.dialogue.gui_state));
        runner.server.dialogue.gui_state = 0;
    }
    for p in &problems {
        *mod_problems += 1;
        totals.problems.push(format!("{module}/{resref} ({label}): {p}"));
    }
    if let Some(why) = stalled {
        if module_changed {
            totals.module_changes += 1;
        } else {
            *mod_stalls += 1;
            totals.stalls.push(format!("{module}/{resref} ({label}): {why}"));
        }
    }

    let cur_pc = dialogue::player_creature(runner);
    module_changed || cur_pc == tsl_dialogue::model::INVALID_OBJECT || runner.object_kind(cur_pc).is_none()
}

pub fn run(raw: &[String]) -> Result<(), String> {
    let mut game: Option<PathBuf> = None;
    let mut modules: Vec<String> = Vec::new();
    let mut max_turns: u32 = 120;
    let mut verbose = false;
    let mut it = raw.iter().peekable();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--audit-dialogues" => {}
            "--game" => {
                let dir = it.next().ok_or("--game needs a directory")?;
                game = Some(PathBuf::from(dir));
            }
            "--max-turns" => {
                let n = it.next().ok_or("--max-turns needs a number")?;
                max_turns = n.parse().map_err(|_| format!("--max-turns wants a number, got {n}"))?;
            }
            "--verbose" | "-v" => verbose = true,
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            other => {
                for m in other.split(',') {
                    let m = m.trim().to_ascii_lowercase();
                    if !m.is_empty() {
                        modules.push(m);
                    }
                }
            }
        }
    }
    let game = game
        .or_else(tsl_render::steam_install)
        .ok_or("compatible game data not found; pass --game DIR or set REDEMPTION_GAME_DIR")?;

    let started = Instant::now();
    // Install ui_audio in pure headless null-mixer mode (no hardware audio device touched).
    let mixer = Arc::new(Mutex::new(Mixer::new(48000)));
    ui_audio::install(&game, Some((mixer, true)))?;
    verify_pause_stack()?;

    let modules = if modules.is_empty() { discover_modules(&game)? } else { modules };
    let defs = tsl_sim::script::definitions(&game)?;
    let bic = {
        let res = tsl_render::resources::Resources::new(&game, None, "").map_err(|e| e.to_string())?;
        let tables = tsl_world::chargen::Tables::load(|name| res.read(name, "2da").ok().flatten())?;
        let mut rand = tsl_world::chargen::Rand(1);
        let mut ch = tsl_world::chargen::Character::class_selection(&tables, &mut rand).remove(0);
        ch.quick(&tables);
        ch.set_name(b"Exile");
        ch.bic(&tables)
    };
    let mut totals = Totals::default();
    let mut tested_voices: HashSet<String> = HashSet::new();

    println!("audit-dialogues: scanning {} modules in {} (max_turns={max_turns})...", modules.len(), game.display());

    for module in &modules {
        let mod_start = Instant::now();
        let mut runner = match load_fresh_module(&game, module, &bic, &defs, &mut tested_voices, &mut totals, true, max_turns) {
            Ok(r) => r,
            Err(e) => {
                totals.modules_failed += 1;
                eprintln!("  [FAIL] {module}: Server::new_game failed: {e}");
                totals.problems.push(format!("{module}: Server::new_game failed: {e}"));
                continue;
            }
        };
        if verbose {
            report_peragus_placeable_sounds(&runner, module);
        }

        let dlgs = dialogue_walk::module_dialogues(&game, module);
        let mut mod_problems = 0usize;
        let mut mod_stalls = 0usize;

        for resref in &dlgs {
            totals.dlgs += 1;
            for (policy, label) in [(Policy::First, "first"), (Policy::Last, "last")] {
                let pc = dialogue::player_creature(&runner);
                let owner = dialogue_walk::owners_of(&runner, resref)
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| dialogue_walk::stand_in_owner(&runner));
                let mut lenient = Lenient::new(&defs);
                let needs_reload = walk_audited(
                    &mut runner,
                    &mut lenient,
                    module,
                    resref,
                    owner,
                    pc,
                    policy,
                    label,
                    max_turns,
                    &mut tested_voices,
                    &mut totals,
                    &mut mod_problems,
                    &mut mod_stalls,
                );
                if needs_reload {
                    if let Ok(fresh) = load_fresh_module(&game, module, &bic, &defs, &mut tested_voices, &mut totals, false, max_turns) {
                        runner = fresh;
                    }
                }
            }
        }
        totals.modules_ok += 1;
        if verbose || mod_problems > 0 || mod_stalls > 0 {
            println!(
                "  {module:<12} {:>3} dlgs | problems={mod_problems} stalls={mod_stalls} ({:.2}s)",
                dlgs.len(),
                mod_start.elapsed().as_secs_f32()
            );
        }
    }

    let elapsed = started.elapsed().as_secs_f32();
    println!();
    println!("=== HEADLESS CUTSCENE & DIALOGUE AUDIT SUMMARY ({elapsed:.1}s) ===");
    println!("Modules loaded:      {} ok, {} failed", totals.modules_ok, totals.modules_failed);
    println!("Dialogues audited:   {} DLGs ({} First+Last walks)", totals.dlgs, totals.walks);
    println!(
        "Walk outcomes:       {} conversations, {} one-liners, {} gated/empty, {} not-started",
        totals.conversations, totals.one_liners, totals.nothing, totals.not_started
    );
    println!(
        "Lines stepped:       {} entries, {} replies picked, {} looping, {} StartNewModule exits",
        totals.entries, totals.replies, totals.looped, totals.module_changes
    );
    println!(
        "Voice-overs tested:  {} decoded+played cleanly, {} absent in StreamVoice, {} decode/play errors",
        totals.voice_checked,
        totals.voice_missing_file,
        totals.voice_decode_errors.len()
    );
    println!("Fade checks:         {} stuck fades", totals.fade_stucks.len());
    println!("GUI state leaks:     {}", totals.gui_state_leaks.len());
    println!("Placed camera warns: {}", totals.missing_cameras.len());
    println!("Engine problems:     {}", totals.problems.len());
    println!("Non-transition stalls: {}", totals.stalls.len());

    if !totals.problems.is_empty() {
        println!("\n--- ENGINE PROBLEMS ---");
        for p in &totals.problems {
            println!("  PROBLEM: {p}");
        }
    }
    if !totals.voice_decode_errors.is_empty() {
        println!("\n--- VOICE DECODE ERRORS ---");
        for e in &totals.voice_decode_errors {
            println!("  VOICE: {e}");
        }
    }
    if !totals.fade_stucks.is_empty() {
        println!("\n--- STUCK FADES ---");
        for f in &totals.fade_stucks {
            println!("  FADE: {f}");
        }
    }
    if !totals.gui_state_leaks.is_empty() {
        println!("\n--- GUI STATE LEAKS ---");
        for g in &totals.gui_state_leaks {
            println!("  GUI_STATE: {g}");
        }
    }
    if !totals.stalls.is_empty() {
        println!("\n--- STALLS ({}) ---", totals.stalls.len());
        for s in totals.stalls.iter().take(80) {
            println!("  STALL: {s}");
        }
        if totals.stalls.len() > 80 {
            println!("  ... and {} more", totals.stalls.len() - 80);
        }
    }
    if verbose && !totals.missing_cameras.is_empty() {
        println!("\n--- MISSING PLACED CAMERAS ({}) ---", totals.missing_cameras.len());
        for c in totals.missing_cameras.iter().take(40) {
            println!("  CAM: {c}");
        }
    }

    if !totals.problems.is_empty()
        || !totals.voice_decode_errors.is_empty()
        || !totals.fade_stucks.is_empty()
        || !totals.gui_state_leaks.is_empty()
    {
        return Err(format!(
            "audit failed: {} problems, {} voice errors, {} stuck fades, {} gui_state leaks",
            totals.problems.len(),
            totals.voice_decode_errors.len(),
            totals.fade_stucks.len(),
            totals.gui_state_leaks.len()
        ));
    }
    Ok(())
}
