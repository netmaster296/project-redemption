//! Exhaustive headless full-game simulator (`redemption --audit-world`).
//!
//! Simulates EVERY loading zone, EVERY cutscene, EVERY dialogue (multi-branch + static structural
//! asset checks for plot-gated nodes), and EVERY in-combat dialogue/cutscene across all modules of
//! a KOTOR II installation without opening a window or audio hardware device.
//!
//! Usage:
//! redemption --audit-world [--game DIR] [--phase all|loading|cutscenes|dialogues|combat]
//! [--max-turns N] [--verbose|-v] [MODULE ...]

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use tsl_audio::mixer::Mixer;
use tsl_dialogue::model::{Dlg, NoAlienVoice};
use tsl_formats::ResType;
use tsl_nwscript::vm::Value;
use tsl_sim::Thing;
use tsl_sim::cutscene::{Fade, snapshot_ms};
use tsl_sim::dialogue::{self, GuiArrival, Note, VoiceEvent};
use tsl_sim::dialogue_walk::{self, Began};
use tsl_sim::events::{ScriptEvent, script_event};
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_sim::subarea::{Crossing, Mover};
use tsl_sim::transition::{Destination, Link};
use tsl_world::ObjectId;
use tsl_world::gff::File as GffFile;

use crate::lipsync::Lips;
use crate::ui_audio;

const USAGE: &str = "\
usage: redemption --audit-world [--game DIR] [--phase all|loading|cutscenes|dialogues|combat] [--max-turns N] [--verbose] [MODULE ...]

Headlessly simulates every loading zone, cutscene, dialogue, and in-combat dialogue/cutscene
across all modules (or the specified MODULE names) in the KOTOR II installation.";

#[derive(Clone, Copy, PartialEq, Eq)]
struct Phases {
    loading: bool,
    cutscenes: bool,
    dialogues: bool,
    combat: bool,
}

impl Phases {
    fn all() -> Self {
        Self { loading: true, cutscenes: true, dialogues: true, combat: true }
    }
}

#[derive(Default)]
struct Report {
    // Module inventory
    modules_ok: usize,
    modules_failed: usize,

    // Phase 1: Loading zones
    loading_triggers_tested: usize,
    loading_doors_tested: usize,
    loading_script_dests_tested: usize,
    loading_transitions_ok: usize,
    loading_missing_dest_module: Vec<String>,
    loading_missing_waypoint: Vec<String>,
    loading_load_failures: Vec<String>,
    loading_bad_walkmesh: Vec<String>,
    loading_gui_busy_bypasses: Vec<String>,
    loading_dialog_fade_panel_resets: Vec<String>,
    loading_black_screens: Vec<String>,
    loading_input_locks: Vec<String>,
    loading_gui_state_leaks: Vec<String>,
    loading_no_transition_fired: Vec<String>,
    loading_same_track_handoffs: usize,
    loading_diff_track_handoffs: usize,

    // Phase 2: Cutscenes (entry, triggers, placeables, doors, movies)
    entry_cutscenes_triggered: usize,
    floor_triggers_tested: usize,
    floor_triggers_started_scene: usize,
    placeables_tested: usize,
    placeables_started_scene: usize,
    doors_dlg_tested: usize,
    movies_checked: usize,
    movies_missing: Vec<String>,
    cutscene_global_fade_stucks: Vec<String>,
    cutscene_input_locks: Vec<String>,

    // Phase 3: Dialogues (multi-branch + static structural/asset audit)
    dlgs_audited: usize,
    dlg_walks: usize,
    dlg_conversations: usize,
    dlg_one_liners: usize,
    dlg_gated: usize,
    dlg_not_started: usize,
    dlg_entries_stepped: usize,
    dlg_replies_picked: usize,
    dlg_looped: usize,
    dlg_module_changes: usize,
    dlg_static_nodes_checked: usize,
    dlg_static_bounds_errors: Vec<String>,
    dlg_missing_camera_models: Vec<String>,
    dlg_missing_placed_cameras: Vec<String>,
    dlg_missing_scripts: Vec<String>,

    // Audio & LIP checks
    voice_ok: usize,
    voice_missing_file: usize,
    voice_errors: Vec<String>,
    lip_ok: usize,
    lip_parse_errors: Vec<String>,

    // Phase 4: In-combat dialogues & cutscenes
    combat_candidates_tested: usize,
    combat_min1hp_tested: usize,
    combat_min1hp_violations: Vec<String>,
    combat_dialogues_triggered: usize,
    combat_ondeath_dialogues: usize,
    combat_wave_clears_tested: usize,
    combat_wave_dialogues: usize,
    combat_damage_during_dialogue: Vec<String>,
    combat_not_halted_after_surrender: Vec<String>,
    combat_probe_failures: Vec<String>,

    // Shared runtime invariants across all phases
    problems: Vec<String>,
    fade_stucks: Vec<String>,
    gui_state_leaks: Vec<String>,
    stalls: Vec<String>,
    not_modelled: BTreeMap<String, usize>,
    actions_not_modelled: BTreeMap<u32, usize>,
    unplanned_actions: BTreeMap<String, usize>,
    discovered_transitions: BTreeSet<(String, String, String)>,
}

#[derive(Default)]
struct HeadlessVoice {
    remaining_ms: u32,
}

impl HeadlessVoice {
    fn drain_events(
        &mut self,
        runner: &mut Runner,
        lips: &Lips,
        ctx: &str,
        tested_voices: &mut HashSet<String>,
        tested_lips: &mut HashSet<String>,
        report: &mut Report,
    ) {
        for ev in runner.server.dialogue.take_voice_events() {
            match ev {
                VoiceEvent::Start { entry, resref: vo, .. } => {
                    if vo.is_empty() {
                        self.remaining_ms = 0;
                        runner.server.dialogue.client.voice_playing = false;
                        continue;
                    }
                    let key = vo.to_ascii_lowercase();
                    if tested_lips.insert(key.clone()) {
                        if lips.load(&vo).is_some() {
                            report.lip_ok += 1;
                        }
                    }
                    let exists = ui_audio::with(|a| a.voice_exists(&vo)).unwrap_or(false);
                    if !exists {
                        if tested_voices.insert(key) {
                            report.voice_missing_file += 1;
                        }
                        self.remaining_ms = 0;
                        runner.server.dialogue.client.voice_playing = false;
                        continue;
                    }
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
                                report.voice_ok += 1;
                            }
                            self.remaining_ms = ms;
                            runner.server.dialogue.client.voice_playing = true;
                        }
                        Some((ms, playing, depth)) => {
                            if first_seen {
                                report.voice_ok += 1;
                                report.voice_errors.push(format!(
                                    "{ctx} E{entry}: voice {vo:?} failed playback (ms={ms:?}, playing={playing}, pause_depth={depth})"
                                ));
                            }
                            self.remaining_ms = 0;
                            runner.server.dialogue.client.voice_playing = false;
                        }
                        None => {
                            if first_seen {
                                report.voice_errors.push(format!("{ctx} E{entry}: ui_audio inactive for {vo:?}"));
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

fn cstr_trim(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}

fn is_real_script(bytes: &[u8]) -> bool {
    let s = cstr_trim(bytes);
    !s.is_empty() && !s.eq_ignore_ascii_case("default")
}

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

fn module_exists(game: &Path, module: &str) -> bool {
    let dir = game.join("Modules");
    let Ok(rd) = std::fs::read_dir(&dir) else { return false };
    let want_mod = format!("{module}.mod").to_ascii_lowercase();
    let want_rim = format!("{module}.rim").to_ascii_lowercase();
    rd.flatten().any(|e| {
        let n = e.file_name().to_string_lossy().to_ascii_lowercase();
        n == want_mod || n == want_rim
    })
}

fn movie_exists(game: &Path, name: &str) -> bool {
    if name.is_empty() {
        return true;
    }
    let dir = game.join("Movies");
    let Ok(rd) = std::fs::read_dir(&dir) else { return false };
    let want = format!("{}.bik", name.trim()).to_ascii_lowercase();
    rd.flatten().any(|e| e.file_name().to_string_lossy().to_ascii_lowercase() == want)
}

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

fn drain_movies(game: &Path, runner: &mut Runner, ctx: &str, checked_movies: &mut HashSet<String>, report: &mut Report) {
    let server = &mut runner.server;
    while let Some(req) = server.movies.take() {
        for m in &req.movies {
            let key = m.to_ascii_lowercase();
            if checked_movies.insert(key) {
                report.movies_checked += 1;
                if !movie_exists(game, m) {
                    report.movies_missing.push(format!("{ctx}: missing movie {m:?}"));
                }
            }
        }
        let Server { movies, clock, .. } = &mut *server;
        movies.finish(req.source, 0, clock);
    }
}

fn harvest_stats(runner: &mut Runner, lenient: &Lenient, report: &mut Report) {
    for (k, &v) in &lenient.answered {
        *report.not_modelled.entry(k.clone()).or_default() += v as usize;
    }
    for (k, &v) in &runner.stats.not_modelled {
        *report.not_modelled.entry(k.to_string()).or_default() += v as usize;
    }
    for (&k, &v) in &runner.stats.actions_not_modelled {
        *report.actions_not_modelled.entry(k).or_default() += v as usize;
    }
    for (k, &v) in &runner.stats.unplanned_actions {
        *report.unplanned_actions.entry(k.to_string()).or_default() += v as usize;
    }
    runner.stats.not_modelled.clear();
    runner.stats.actions_not_modelled.clear();
    runner.stats.unplanned_actions.clear();
}

fn step_frame_all(runner: &mut Runner, lenient: &mut Lenient, game: &Path, ctx: &str, us: u64, checked_movies: &mut HashSet<String>, report: &mut Report) {
    let dt = us as f32 / 1_000_000.0;
    runner.frame(us, lenient);
    runner.server.cutscene.dialog_fade.advance(dt);
    let snap = snapshot_ms(&runner.server.clock);
    runner.server.cutscene.fade.update(snap, false);
    drain_movies(game, runner, ctx, checked_movies, report);
}

fn inspect_gui_feed_live(runner: &mut Runner, ctx: &str, report: &mut Report) {
    let arrivals: Vec<GuiArrival> = runner.server.dialogue.gui_feed.as_mut().map(|q| q.drain(..).collect()).unwrap_or_default();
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
                        report.dlg_missing_placed_cameras.push(format!("{ctx} E{entry}: placed camera id {cam_id} not in area CameraList"));
                    }
                }
                if gui.fade_type != 0 && !verify_fade(gui.fade_type, gui.fade_color, gui.fade_delay, gui.fade_length) {
                    report.fade_stucks.push(format!(
                        "{ctx} E{entry}: fade type {} delay {} len {} never completes",
                        gui.fade_type,
                        f32::from_bits(gui.fade_delay),
                        f32::from_bits(gui.fade_length)
                    ));
                }
            }
            GuiArrival::Replies { .. } => {
                if !has_entry_after_replies && !runner.server.cutscene.dialog_fade.is_done() {
                    report.fade_stucks.push(format!("{ctx}: dialog_fade still active when RepliesGui sent"));
                }
            }
            GuiArrival::LockDialog { .. }
            | GuiArrival::SetFacing { .. }
            | GuiArrival::PlaceableCamera { .. }
            | GuiArrival::VideoEffect(_) => {}
        }
    }
}

#[derive(Clone, Copy)]
enum BranchPolicy {
    First,
    Last,
    Middle(usize),
}

impl BranchPolicy {
    fn pick(&self, live: &[u32]) -> u32 {
        if live.is_empty() {
            return u32::MAX;
        }
        match *self {
            BranchPolicy::First => live[0],
            BranchPolicy::Last => *live.last().unwrap(),
            BranchPolicy::Middle(idx) => live[idx.min(live.len() - 1)],
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn advance_with_audio(
    runner: &mut Runner,
    lenient: &mut Lenient,
    voice: &mut HeadlessVoice,
    lips: &Lips,
    game: &Path,
    ctx: &str,
    skip: bool,
    limit_ms: u32,
    tested_voices: &mut HashSet<String>,
    tested_lips: &mut HashSet<String>,
    checked_movies: &mut HashSet<String>,
    report: &mut Report,
) -> u32 {
    let mut elapsed = 0;
    loop {
        voice.drain_events(runner, lips, ctx, tested_voices, tested_lips, report);
        inspect_gui_feed_live(runner, ctx, report);
        let Some(owner) = dialogue::running(runner) else {
            dialogue::update(runner, lenient);
            voice.drain_events(runner, lips, ctx, tested_voices, tested_lips, report);
            inspect_gui_feed_live(runner, ctx, report);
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
        voice.drain_events(runner, lips, ctx, tested_voices, tested_lips, report);
        inspect_gui_feed_live(runner, ctx, report);
        if !runner.transitions.is_empty() {
            return elapsed;
        }
        let done_or_offered = dialogue::running(runner).is_none_or(|o| {
            runner.server.dialogue.owned(o).is_some_and(|d| d.replies.is_some())
                && runner.server.dialogue.object(o).pending == 0
        });
        if done_or_offered {
            dialogue::update(runner, lenient);
            voice.drain_events(runner, lips, ctx, tested_voices, tested_lips, report);
            inspect_gui_feed_live(runner, ctx, report);
            return elapsed;
        }
        if elapsed >= limit_ms {
            return elapsed;
        }
        step_frame_all(runner, lenient, game, ctx, 100_000, checked_movies, report);
        voice.advance_ms(runner, 100);
        elapsed += 100;
        if !runner.transitions.is_empty() {
            return elapsed;
        }
    }
}

/// Runs an already-running conversation (e.g. triggered by OnEnter, a trigger, placeable, or combat)
/// to completion, checking dialogue state invariants, combat-damage-during-dialogue, fades, movies,
/// gui_state, and input_active.
struct ActiveOutcome {
    module_changed: Option<Destination>,
    entries: usize,
    replies: usize,
}

#[allow(clippy::too_many_arguments)]
fn drive_active_conversation(
    runner: &mut Runner,
    lenient: &mut Lenient,
    lips: &Lips,
    game: &Path,
    module: &str,
    ctx: &str,
    policy: BranchPolicy,
    max_turns: u32,
    check_combat_damage: bool,
    tested_voices: &mut HashSet<String>,
    tested_lips: &mut HashSet<String>,
    checked_movies: &mut HashSet<String>,
    report: &mut Report,
) -> ActiveOutcome {
    let Some(owner) = dialogue::running(runner) else {
        return ActiveOutcome { module_changed: None, entries: 0, replies: 0 };
    };
    let mut voice = HeadlessVoice::default();
    let handle = runner.server.dialogue.object(owner).dialog;
    let pc = dialogue::player_creature(runner);
    let rules_max_hp = |r: &mut Runner, id: u32| -> Option<i32> {
        match r.engine_call("GetMaxHitPoints", &[Value::Object(id)], id) {
            tsl_sim::script::Answer::Push(vals) => match vals.first() {
                Some(Value::Int(hp)) if *hp > 0 => Some(*hp),
                _ => None,
            },
            _ => None,
        }
    };
    let pc_hp_start = runner.creature_of(pc).map(|c| c.data.object.current_hp as i32);
    let pc_rules_max = rules_max_hp(runner, pc);
    let owner_hp_start = runner.creature_of(owner).map(|c| c.data.object.current_hp as i32);
    let owner_rules_max = rules_max_hp(runner, owner);
    let problems_before = runner.server.dialogue.stats.problems;
    let mut problems = Vec::new();
    let mut entries = Vec::new();
    let mut replies = 0usize;
    let mut looped = false;
    let mut stalled: Option<String> = None;
    let mut module_changed: Option<Destination> = None;
    let mut damage_noted = false;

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
            lips,
            game,
            ctx,
            true,
            dialogue_walk::STALL_MS,
            tested_voices,
            tested_lips,
            checked_movies,
            report,
        );
        if check_combat_damage && !damage_noted {
            if let (Some(before), Some((now, cur_max))) = (
                pc_hp_start,
                runner.creature_of(pc).map(|c| (c.data.object.current_hp as i32, c.data.object.max_hp as i32)),
            ) {
                // Ignore a heal/attribute recalc clamping HP down to the creature's real or rules max HP
                // (e.g. `262tel`'s `k_262_ud` calling `EffectHeal` on an artificially 2000-HP audit PC).
                let is_heal_clamp = now == cur_max || pc_rules_max.is_some_and(|rm| now == rm);
                if now < before && !is_heal_clamp {
                    report.combat_damage_during_dialogue.push(format!("{ctx}: PC took combat damage during dialogue ({before} -> {now} HP, max={cur_max})"));
                    damage_noted = true;
                }
            }
            if !damage_noted
                && let (Some(before), Some((now, cur_max))) = (
                    owner_hp_start,
                    runner.creature_of(owner).map(|c| (c.data.object.current_hp as i32, c.data.object.max_hp as i32)),
                )
            {
                let is_heal_clamp = now == cur_max || owner_rules_max.is_some_and(|rm| now == rm);
                if now < before && !is_heal_clamp {
                    report.combat_damage_during_dialogue.push(format!("{ctx}: speaker took combat damage during dialogue ({before} -> {now} HP, max={cur_max})"));
                    damage_noted = true;
                }
            }
        }
        if let Some(d) = runner.transitions.drain(..).next_back() {
            runner.server.presentation.module_change = 0;
            report.discovered_transitions.insert((module.to_string(), d.module.clone(), cstr_trim(&d.tag)));
            module_changed = Some(d);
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
                // Unskippable cinematic lines (e.g. 104per/harbcs, 154har/sion_cut) can legitimately
                // hold `before_end=true` for 25-45 s; allow up to 40 s extra when actively counting down.
                let why_check = dialogue::delay_why(runner, lenient, owner);
                if why_check.is_some_and(|w| w.before_end && w.skippable == 0) {
                    let extra = advance_with_audio(
                        runner,
                        lenient,
                        &mut voice,
                        lips,
                        game,
                        ctx,
                        true,
                        40_000,
                        tested_voices,
                        tested_lips,
                        checked_movies,
                        report,
                    );
                    if extra < 40_000 || dialogue::running(runner) != Some(owner) {
                        continue;
                    }
                }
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
        let link = policy.pick(&live);
        replies += 1;
        dialogue::reply(runner, lenient, owner, dialogue::PLAYER, link);
        dialogue_walk::check(runner, owner, handle, &mut problems);
    }

    dialogue::update(runner, lenient);
    voice.drain_events(runner, lips, ctx, tested_voices, tested_lips, report);
    inspect_gui_feed_live(runner, ctx, report);
    // Give post-conversation FadeIn / DelayCommand / chained follow-up conversation grace (up to
    // 2 s baseline, or up to 8 s if a SetGlobalFadeIn is actively fading back to clear) so normal
    // fade-ins and chained conversations (e.g. Peragus hololog `medoff` -> `medlog`) settle cleanly.
    let mut chained_started = false;
    if module_changed.is_none() && !looped && stalled.is_none() {
        for step in 0..80 {
            step_frame_all(runner, lenient, game, ctx, 100_000, checked_movies, report);
            dialogue::update(runner, lenient);
            if !runner.transitions.is_empty() {
                let d = runner.transitions.drain(..).next_back().unwrap();
                runner.server.presentation.module_change = 0;
                report.discovered_transitions.insert((module.to_string(), d.module.clone(), cstr_trim(&d.tag)));
                module_changed = Some(d);
                break;
            }
            if let Some(new_owner) = dialogue::running(runner)
                && (new_owner != owner || runner.server.dialogue.object(new_owner).dialog != handle)
            {
                chained_started = true;
                break;
            }
            let fading_in = runner.server.cutscene.fade.fade_in == 1 && !runner.server.cutscene.fade.is_done();
            if step >= 19 && !fading_in {
                break;
            }
        }
    }
    if chained_started && !ctx.contains(" -> chained") {
        let ended = runner.server.dialogue.object(owner).dialog != handle;
        if ended && runner.server.dialogue.dialogs.contains_key(&handle) {
            problems.push("the conversation ended but its dialogue wasn't freed".to_string());
        }
        if runner.server.dialogue.stats.problems != problems_before {
            for n in &runner.server.dialogue.notes {
                if let Note::Problem(p) = n {
                    problems.push(p.clone());
                }
            }
        }
        runner.server.dialogue.take_notes();
        for p in problems {
            report.problems.push(format!("{ctx}: {p}"));
        }
        let chained = drive_active_conversation(
            runner,
            lenient,
            lips,
            game,
            module,
            &format!("{ctx} -> chained"),
            policy,
            max_turns,
            check_combat_damage,
            tested_voices,
            tested_lips,
            checked_movies,
            report,
        );
        return ActiveOutcome {
            module_changed: chained.module_changed,
            entries: entries.len() + chained.entries,
            replies: replies + chained.replies,
        };
    }

    let ended = runner.server.dialogue.object(owner).dialog == 0;
    if ended && runner.server.dialogue.dialogs.contains_key(&handle) {
        problems.push("the conversation ended but its dialogue wasn't freed".to_string());
    }
    if !ended && !looped && stalled.is_none() && module_changed.is_none() && problems.is_empty() && dialogue::running(runner) != Some(owner) {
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
    voice.drain_events(runner, lips, ctx, tested_voices, tested_lips, report);
    inspect_gui_feed_live(runner, ctx, report);
    runner.server.dialogue.take_notes();

    if !runner.server.cutscene.dialog_fade.is_done() {
        report.fade_stucks.push(format!("{ctx}: dialog_fade still active after conversation closed"));
        runner.server.cutscene.dialog_panel_alpha_reset();
    }
    if module_changed.is_none() {
        if runner.server.dialogue.gui_state != 0 {
            report.gui_state_leaks.push(format!("{ctx}: gui_state={} after conversation", runner.server.dialogue.gui_state));
        }
        if !runner.server.cutscene.input_active {
            report.cutscene_input_locks.push(format!("{ctx}: cutscene.input_active=false after conversation"));
        }
        if runner.server.cutscene.fade.alpha > 0.05 || runner.server.cutscene.fade_until_script || runner.server.cutscene.hold_world_fade {
            report.cutscene_global_fade_stucks.push(format!(
                "{ctx}: global fade stuck after conversation (alpha={:.2}, fade_until_script={}, hold_world_fade={}, script_fade_out={})",
                runner.server.cutscene.fade.alpha,
                runner.server.cutscene.fade_until_script,
                runner.server.cutscene.hold_world_fade,
                runner.server.cutscene.script_fade_out,
            ));
        }
    }
    for p in problems {
        report.problems.push(format!("{ctx}: {p}"));
    }
    if let Some(why) = stalled {
        report.stalls.push(format!("{ctx}: {why}"));
    }
    if looped {
        report.dlg_looped += 1;
    }

    ActiveOutcome { module_changed, entries: entries.len(), replies }
}

/// Clears leftover OnEnter cutscenes, delayed `DelayCommand`/`AssignCommand` script situations,
/// and queued NPC actions after `run_load` so isolated loading-zone, trigger, placeable, dialogue,
/// and combat tests do not collide with the module's initial entry cutscene (which is already
/// audited live in Phase 1 arrival checks and Phase 2A `<OnEnter>`).
fn clear_on_enter_leftovers(runner: &mut Runner, lenient: &mut Lenient) {
    runner.server.events.events.retain(|ev| !matches!(ev.data, tsl_sim::events::Data::Situation(_)));
    let ids: Vec<u32> = runner.server.area.as_ref().map(|a| a.list.iter().map(|id| id.0).collect()).unwrap_or_default();
    for id in ids {
        runner.clear_all_actions(id, true);
    }
    dialogue_walk::finish_all(runner, lenient);
    runner.server.dialogue.gui_state = 0;
    runner.server.cutscene.fade = Fade::default();
    runner.server.cutscene.fade_until_script = false;
    runner.server.cutscene.hold_world_fade = false;
    runner.server.cutscene.script_fade_out = false;
    runner.server.cutscene.input_active = true;
    runner.transitions.clear();
    runner.server.presentation.module_change = 0;
    runner.server.dialogue.take_notes();
}

fn new_module_runner(game: &Path, module: &str, bic: &[u8], defs: &tsl_nwscript::nss::Definitions) -> Result<Runner, String> {
    let server = Server::new_game(game, module, bic, 0)?;
    let mut runner = Runner::new(server, defs.clone());
    runner.server.dialogue.gui_feed = Some(Default::default());
    runner.server.cutscene.dialog_fade_panel = true;
    runner.server.dialogue.voice_exists = Some(std::rc::Rc::new(|resref: &str| {
        ui_audio::with(|a| a.voice_exists(resref)).unwrap_or(false)
    }));
    runner.enable_encounters();
    Ok(runner)
}

/// Computes an interior point and an exterior point for a trigger polygon, for stepping the PC across it.
fn trigger_entry_points(t: &tsl_world::Trigger) -> Option<([f32; 3], [f32; 3])> {
    let mut pts: Vec<[f32; 3]> = Vec::new();
    for idx in &t.indices {
        let Some(i) = idx else { continue };
        let Some(p) = t.points.get(*i as usize) else { continue };
        let v = p.map(f32::from_bits);
        if v.iter().all(|c| c.is_finite()) {
            pts.push(v);
        }
    }
    if pts.is_empty() {
        for p in &t.points {
            let v = p.map(f32::from_bits);
            if v.iter().all(|c| c.is_finite()) {
                pts.push(v);
            }
        }
    }
    if pts.is_empty() {
        let p = t.object.position();
        if p.iter().all(|c| c.is_finite()) {
            return Some(([p[0] + 50.0, p[1] + 50.0, p[2]], p));
        }
        return None;
    }
    let n = pts.len() as f32;
    let mut c = [0.0f32; 3];
    for p in &pts {
        c[0] += p[0];
        c[1] += p[1];
        c[2] += p[2];
    }
    c = [c[0] / n, c[1] / n, c[2] / n];
    // Pick a point well outside the bounding box so update_subareas_on_move_to crosses the perimeter.
    let mut max_r = 1.0f32;
    for p in &pts {
        let dx = p[0] - c[0];
        let dy = p[1] - c[1];
        max_r = max_r.max((dx * dx + dy * dy).sqrt());
    }
    let outside = [c[0] + max_r + 10.0, c[1] + max_r + 10.0, c[2]];
    Some((outside, c))
}

fn step_pc_into_point(runner: &mut Runner, from: [f32; 3], to: [f32; 3], transitions: bool) -> bool {
    let pc = dialogue::player_creature(runner);
    if pc == tsl_dialogue::model::INVALID_OBJECT {
        return false;
    }
    let trap_r = runner.server.rules.rule_tables.as_ref().map(|_| 1.0f32).unwrap_or(1.0f32);
    let subareas_before = runner.server.state(pc).map(|s| s.subareas.clone()).unwrap_or_default();
    let mover = Mover { id: ObjectId(pc), subareas: &subareas_before, party: true, leader: true };
    let moved = match runner.server.area.as_mut() {
        Some(area) => {
            if let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(pc)) {
                c.data.object.set_position(to.map(f32::to_bits), false);
            }
            area.update_subareas_on_move_to(&mover, from, to, Crossing::Walked, transitions, trap_r).ok()
        }
        None => None,
    };
    if let Some(m) = moved {
        if let Some(new_subs) = m.subareas {
            runner.server.state_mut(pc).subareas = new_subs;
        }
        runner.post_subarea_events(&m.events);
        !m.events.is_empty()
    } else {
        false
    }
}

/// Simulates PlayUi's `after_loading` (with `load_fades = true`) + arrival cutscene + fade/input/gui checks.
#[allow(clippy::too_many_arguments)]
fn verify_arrival_after_loading(
    runner: &mut Runner,
    lenient: &mut Lenient,
    game: &Path,
    dst: &str,
    ctx: &str,
    max_turns: u32,
    tested_voices: &mut HashSet<String>,
    tested_lips: &mut HashSet<String>,
    checked_movies: &mut HashSet<String>,
    report: &mut Report,
) {
    // Check whether dialog_fade_panel survived the module transition!
    if !runner.server.cutscene.dialog_fade_panel {
        report.loading_dialog_fade_panel_resets.push(format!("{ctx}: cutscene.dialog_fade_panel reset to false after entering {dst}"));
        // Re-enable for the rest of this check so we still audit the arrival cutscene accurately.
        runner.server.cutscene.dialog_fade_panel = true;
    }

    // Re-register encounters & run_load just like PlaySim::enter_at.
    runner.enable_encounters();
    tsl_sim::load::run_load(runner, 0, lenient);
    drain_movies(game, runner, ctx, checked_movies, report);

    // Mirror PlayUi::after_loading with load_fades = true (play_ui.rs:4863-4889).
    {
        let hide = crate::loadbar::HIDE_FADE;
        let Server { cutscene, clock, dialogue, .. } = &mut runner.server;
        cutscene.start_global_fade(clock, i32::from(hide.fade_in), hide.wait, hide.length, [0.0; 3]);
        let held = cutscene.hold_world_fade
            || cutscene.fade_until_script
            || cutscene.script_fade_out
            || !dialogue.dialogs.is_empty()
            || dialogue.gui_state != 0;
        if held {
            cutscene.hold_world_fade = true;
        } else {
            let fi = crate::loadbar::FADE_IN;
            cutscene.start_global_fade(clock, i32::from(fi.fade_in), fi.wait, fi.length, [0.0; 3]);
        }
        cutscene.frame(clock, 0.0, false);
    }

    // Step up to 120 frames (4.0 s) so FADE_IN completes and delayed OnEnter cutscenes
    // (such as `410dxn`'s `DelayCommand(3.0, ...)` -> `ActionStartConversation("xarga")`) trigger.
    for _ in 0..120 {
        step_frame_all(runner, lenient, game, ctx, 33_333, checked_movies, report);
        dialogue::update(runner, lenient);
        if dialogue::running(runner).is_some() {
            break;
        }
    }

    // If an entry cutscene/dialogue started on arrival, walk it to completion!
    if dialogue::running(runner).is_some() {
        let lips = Lips::new(game, dst);
        let outcome = drive_active_conversation(
            runner,
            lenient,
            &lips,
            game,
            dst,
            &format!("{ctx} (arrival cutscene)"),
            BranchPolicy::First,
            max_turns,
            false,
            tested_voices,
            tested_lips,
            checked_movies,
            report,
        );
        if outcome.module_changed.is_some() {
            return;
        }
    }

    // If world fade was held for a cutscene that finished without SetGlobalFadeIn, mimic PlayUi releasing hold_world_fade.
    if runner.server.cutscene.hold_world_fade && dialogue::running(runner).is_none() && runner.server.dialogue.gui_state == 0 {
        let Server { cutscene, clock, .. } = &mut runner.server;
        if cutscene.take_world_fade(clock) {
            let fi = crate::loadbar::FADE_IN;
            cutscene.start_global_fade(clock, i32::from(fi.fade_in), fi.wait, fi.length, [0.0; 3]);
        }
    }
    // Step an extra 2.5 s so FADE_IN settles to 0.0.
    for _ in 0..25 {
        step_frame_all(runner, lenient, game, ctx, 100_000, checked_movies, report);
    }

    // Check walkmesh validity of arrived PC.
    let pc = dialogue::player_creature(runner);
    if let Some(area) = runner.server.area.as_ref()
        && let Some(c) = area.creature(ObjectId(pc))
    {
        let p = c.data.object.position();
        let valid = p.iter().all(|v| v.is_finite()) && area.walkmesh.room_at(p, None).is_ok_and(|f| f.room.is_some());
        if !valid {
            report.loading_bad_walkmesh.push(format!("{ctx}: arrived PC at ({:.2}, {:.2}, {:.2}) has no walkmesh room in {dst}", p[0], p[1], p[2]));
        }
    }

    // Verify no stuck black screen, input lock, or gui_state leak after load!
    if runner.server.cutscene.fade.alpha > 0.05 || runner.server.cutscene.fade_until_script {
        report.loading_black_screens.push(format!(
            "{ctx}: black screen after entering {dst} (alpha={:.2}, fade_until_script={}, hold_world_fade={}, script_fade_out={})",
            runner.server.cutscene.fade.alpha,
            runner.server.cutscene.fade_until_script,
            runner.server.cutscene.hold_world_fade,
            runner.server.cutscene.script_fade_out,
        ));
    }
    if !runner.server.cutscene.input_active {
        report.loading_input_locks.push(format!("{ctx}: input_active=false after entering {dst}"));
    }
    if runner.server.dialogue.gui_state != 0 {
        report.loading_gui_state_leaks.push(format!("{ctx}: gui_state={} after entering {dst}", runner.server.dialogue.gui_state));
    }
}

fn area_day_music(runner: &Runner) -> Option<i32> {
    let data = tsl_audio::area::AreaData::load(&runner.server.resman, &runner.server.module.name, None);
    Some(data.props.music_day)
}

#[allow(clippy::too_many_arguments)]
fn test_destination_load(
    runner: &mut Runner,
    lenient: &mut Lenient,
    game: &Path,
    src_music: Option<i32>,
    dst: &Destination,
    ctx: &str,
    max_turns: u32,
    tested_voices: &mut HashSet<String>,
    tested_lips: &mut HashSet<String>,
    checked_movies: &mut HashSet<String>,
    report: &mut Report,
) {
    if !module_exists(game, &dst.module) {
        report.loading_missing_dest_module.push(format!("{ctx}: destination module {:?} does not exist", dst.module));
        return;
    }
    let wp_opt = if dst.tag.is_empty() { None } else { Some(dst.tag.as_slice()) };
    if let Err(e) = runner.server.enter_module_without_save(&dst.module, wp_opt) {
        report.loading_load_failures.push(format!("{ctx}: enter_module_without_save({:?}) failed: {e}", dst.module));
        return;
    }
    if let Some(wp) = wp_opt {
        let wp_found = runner.server.area.as_ref().is_some_and(|a| {
            a.objects.values().any(|t| matches!(t, Thing::Waypoint(_)) && t.object().tag.eq_ignore_ascii_case(wp))
        });
        if !wp_found {
            report.loading_missing_waypoint.push(format!("{ctx}: waypoint {:?} not found in {:?} (fell back to entry point)", cstr_trim(wp), dst.module));
        }
    }
    let dst_music = area_day_music(runner);
    if src_music.is_some() && src_music == dst_music {
        report.loading_same_track_handoffs += 1;
    } else {
        report.loading_diff_track_handoffs += 1;
    }
    verify_arrival_after_loading(runner, lenient, game, &dst.module, ctx, max_turns, tested_voices, tested_lips, checked_movies, report);
    report.loading_transitions_ok += 1;
}

/// Phase 1: Every loading zone trigger and linked door in `module`.
#[allow(clippy::too_many_arguments)]
fn audit_loading_zones(
    game: &Path,
    module: &str,
    bic: &[u8],
    defs: &tsl_nwscript::nss::Definitions,
    max_turns: u32,
    tested_voices: &mut HashSet<String>,
    tested_lips: &mut HashSet<String>,
    checked_movies: &mut HashSet<String>,
    report: &mut Report,
) {
    let Ok(base) = new_module_runner(game, module, bic, defs) else { return };
    let Some(area) = base.server.area.as_ref() else { return };

    struct TransTrig {
        id: u32,
        tag: String,
        dst: Destination,
        pts: Option<([f32; 3], [f32; 3])>,
    }
    struct TransDoor {
        id: u32,
        tag: String,
        dst: Destination,
    }
    let mut triggers = Vec::new();
    let mut doors = Vec::new();
    for (&oid, thing) in &area.objects {
        match thing {
            Thing::Trigger(t) => {
                let link = Link::trigger(t);
                if link.transition
                    && let Some(dst) = Destination::of(link.linked_to, link.linked_to_module)
                {
                    triggers.push(TransTrig {
                        id: oid.0,
                        tag: cstr_trim(&t.object.tag),
                        dst,
                        pts: trigger_entry_points(t),
                    });
                }
            }
            Thing::Door(d) => {
                let link = Link::door(d);
                if link.transition
                    && let Some(dst) = Destination::of(link.linked_to, link.linked_to_module)
                {
                    doors.push(TransDoor {
                        id: oid.0,
                        tag: cstr_trim(&d.object.tag),
                        dst,
                    });
                }
            }
            _ => {}
        }
    }
    triggers.sort_by_key(|t| t.id);
    doors.sort_by_key(|d| d.id);
    drop(base);

    // Test every transition trigger.
    for tr in &triggers {
        report.loading_triggers_tested += 1;
        let ctx = format!("{module}/trigger:{:?}->{}:{}", tr.tag, tr.dst.module, cstr_trim(&tr.dst.tag));

        // 1A. GuiBusy guard test (first trigger per module is plenty, or every trigger — it's super fast!).
        if let Ok(mut r) = new_module_runner(game, module, bic, defs) {
            let mut lenient = Lenient::new(defs);
            tsl_sim::load::run_load(&mut r, 0, &mut lenient);
            clear_on_enter_leftovers(&mut r, &mut lenient);
            r.server.dialogue.gui_state = 1; // GUI/dialogue active!
            if let Some((from, to)) = tr.pts {
                step_pc_into_point(&mut r, from, to, false);
            }
            for _ in 0..7 {
                step_frame_all(&mut r, &mut lenient, game, &ctx, 100_000, checked_movies, report);
            }
            if !r.transitions.is_empty() {
                report.loading_gui_busy_bypasses.push(format!("{ctx}: transition fired while gui_state=1 (GuiBusy bypassed)"));
            }
        }

        // 1B. Live transition trigger -> 500 ms pending -> StartNewModule -> full module load & arrival check.
        let Ok(mut r) = new_module_runner(game, module, bic, defs) else { continue };
        let mut lenient = Lenient::new(defs);
        tsl_sim::load::run_load(&mut r, 0, &mut lenient);
        clear_on_enter_leftovers(&mut r, &mut lenient);
        let src_music = area_day_music(&r);

        let moved = if let Some((from, to)) = tr.pts {
            step_pc_into_point(&mut r, from, to, false)
        } else {
            false
        };
        if !moved {
            // Fallback direct trigger enter event if polygon was degenerate.
            let pc = dialogue::player_creature(&r);
            r.signal(pc, tr.id, ScriptEvent { objects: vec![pc], ..ScriptEvent::new(script_event::ENTERED) });
        }
        for _ in 0..8 {
            step_frame_all(&mut r, &mut lenient, game, &ctx, 100_000, checked_movies, report);
            if !r.transitions.is_empty() {
                break;
            }
        }
        let fired = r.transitions.drain(..).next_back();
        let dst = match fired {
            Some(d) => d,
            None => {
                if module_exists(game, &tr.dst.module) {
                    report.loading_no_transition_fired.push(format!("{ctx}: stepping into transition trigger did not emit Destination"));
                }
                tr.dst.clone()
            }
        };
        test_destination_load(&mut r, &mut lenient, game, src_music, &dst, &ctx, max_turns, tested_voices, tested_lips, checked_movies, report);
        harvest_stats(&mut r, &lenient, report);
    }

    // Test every linked transition door.
    for dr in &doors {
        report.loading_doors_tested += 1;
        let ctx = format!("{module}/door:{:?}->{}:{}", dr.tag, dr.dst.module, cstr_trim(&dr.dst.tag));

        // 1C. GuiBusy guard test on door click.
        if let Ok(mut r) = new_module_runner(game, module, bic, defs) {
            let mut lenient = Lenient::new(defs);
            tsl_sim::load::run_load(&mut r, 0, &mut lenient);
            clear_on_enter_leftovers(&mut r, &mut lenient);
            if let Some(area) = r.server.area.as_mut()
                && let Some(Thing::Door(d)) = area.objects.get_mut(&ObjectId(dr.id))
            {
                d.locked = 0;
                d.open_state = 1;
            }
            r.server.dialogue.gui_state = 1;
            let pc = dialogue::player_creature(&r);
            r.signal(pc, dr.id, ScriptEvent { objects: vec![pc], ..ScriptEvent::new(script_event::CLICKED) });
            for _ in 0..7 {
                step_frame_all(&mut r, &mut lenient, game, &ctx, 100_000, checked_movies, report);
            }
            if !r.transitions.is_empty() {
                report.loading_gui_busy_bypasses.push(format!("{ctx}: door transition fired while gui_state=1 (GuiBusy bypassed)"));
            }
        }

        // 1D. Live door transition -> 500 ms -> StartNewModule -> arrival load & checks.
        let Ok(mut r) = new_module_runner(game, module, bic, defs) else { continue };
        let mut lenient = Lenient::new(defs);
        tsl_sim::load::run_load(&mut r, 0, &mut lenient);
        clear_on_enter_leftovers(&mut r, &mut lenient);
        let src_music = area_day_music(&r);
        if let Some(area) = r.server.area.as_mut()
            && let Some(Thing::Door(d)) = area.objects.get_mut(&ObjectId(dr.id))
        {
            d.locked = 0;
            d.open_state = 1;
        }
        let pc = dialogue::player_creature(&r);
        r.signal(pc, dr.id, ScriptEvent { objects: vec![pc], ..ScriptEvent::new(script_event::CLICKED) });
        for _ in 0..8 {
            step_frame_all(&mut r, &mut lenient, game, &ctx, 100_000, checked_movies, report);
            if !r.transitions.is_empty() {
                break;
            }
        }
        let fired = r.transitions.drain(..).next_back();
        let dst = match fired {
            Some(d) => d,
            None => {
                if module_exists(game, &dr.dst.module) {
                    report.loading_no_transition_fired.push(format!("{ctx}: clicking open transition door did not emit Destination"));
                }
                dr.dst.clone()
            }
        };
        test_destination_load(&mut r, &mut lenient, game, src_music, &dst, &ctx, max_turns, tested_voices, tested_lips, checked_movies, report);
        harvest_stats(&mut r, &lenient, report);
    }
}

/// Phase 2: Every entry cutscene, floor trigger cutscene, interactive placeable, and dialogue door in `module`.
#[allow(clippy::too_many_arguments)]
fn audit_cutscenes(
    game: &Path,
    module: &str,
    bic: &[u8],
    defs: &tsl_nwscript::nss::Definitions,
    max_turns: u32,
    tested_voices: &mut HashSet<String>,
    tested_lips: &mut HashSet<String>,
    checked_movies: &mut HashSet<String>,
    report: &mut Report,
) {
    let lips = Lips::new(game, module);

    // 2A. Module-entry cutscene audit (with full invariant checks — no silent gui_state clear!).
    let mut runner = match new_module_runner(game, module, bic, defs) {
        Ok(r) => r,
        Err(_) => return,
    };
    let mut lenient = Lenient::new(defs);
    let entry_ctx = format!("{module}/<OnEnter>");
    tsl_sim::load::run_load(&mut runner, 0, &mut lenient);
    drain_movies(game, &mut runner, &entry_ctx, checked_movies, report);
    for _ in 0..120 {
        step_frame_all(&mut runner, &mut lenient, game, &entry_ctx, 33_333, checked_movies, report);
        dialogue::update(&mut runner, &mut lenient);
        if dialogue::running(&runner).is_some() || !runner.transitions.is_empty() {
            break;
        }
    }
    if dialogue::running(&runner).is_some() {
        report.entry_cutscenes_triggered += 1;
        drive_active_conversation(
            &mut runner,
            &mut lenient,
            &lips,
            game,
            module,
            &entry_ctx,
            BranchPolicy::First,
            max_turns,
            false,
            tested_voices,
            tested_lips,
            checked_movies,
            report,
        );
    } else if !runner.transitions.is_empty() {
        for d in runner.transitions.drain(..) {
            report.discovered_transitions.insert((module.to_string(), d.module, cstr_trim(&d.tag)));
        }
    } else {
        // Check if OnEnter left a stuck fade or gui_state without starting a dialogue!
        for _ in 0..30 {
            step_frame_all(&mut runner, &mut lenient, game, &entry_ctx, 100_000, checked_movies, report);
        }
        if runner.server.dialogue.gui_state != 0 {
            report.gui_state_leaks.push(format!("{entry_ctx}: gui_state={} leaked without active conversation", runner.server.dialogue.gui_state));
        }
        if runner.server.cutscene.fade.alpha > 0.05 || runner.server.cutscene.fade_until_script {
            report.cutscene_global_fade_stucks.push(format!(
                "{entry_ctx}: global fade stuck without conversation (alpha={:.2}, fade_until_script={})",
                runner.server.cutscene.fade.alpha, runner.server.cutscene.fade_until_script
            ));
        }
        if !runner.server.cutscene.input_active {
            report.cutscene_input_locks.push(format!("{entry_ctx}: input_active=false without conversation"));
        }
    }
    harvest_stats(&mut runner, &lenient, report);

    // Collect non-transition cutscene triggers, interactive placeables, and dialogue doors.
    struct FloorTrig {
        id: u32,
        tag: String,
        script: String,
        pts: Option<([f32; 3], [f32; 3])>,
    }
    struct PlcItem {
        id: u32,
        tag: String,
        has_used: bool,
        conv: String,
    }
    struct DoorDlg {
        id: u32,
        tag: String,
        conv: String,
    }
    let mut triggers = Vec::new();
    let mut placeables = Vec::new();
    let mut doors = Vec::new();
    if let Some(area) = runner.server.area.as_ref() {
        for (&oid, thing) in &area.objects {
            match thing {
                Thing::Trigger(t) if t.is_transition == 0 && t.is_trap == 0 && is_real_script(&t.scripts[1]) => {
                    triggers.push(FloorTrig {
                        id: oid.0,
                        tag: cstr_trim(&t.object.tag),
                        script: cstr_trim(&t.scripts[1]),
                        pts: trigger_entry_points(t),
                    });
                }
                Thing::Placeable(p) => {
                    let has_used = is_real_script(&p.scripts[12]);
                    let conv = cstr_trim(&p.conversation);
                    if has_used || !conv.is_empty() {
                        placeables.push(PlcItem { id: oid.0, tag: cstr_trim(&p.object.tag), has_used, conv });
                    }
                }
                Thing::Door(d) => {
                    let conv = cstr_trim(&d.conversation);
                    if !conv.is_empty() {
                        doors.push(DoorDlg { id: oid.0, tag: cstr_trim(&d.object.tag), conv });
                    }
                }
                _ => {}
            }
        }
    }
    triggers.sort_by_key(|t| t.id);
    placeables.sort_by_key(|p| p.id);
    doors.sort_by_key(|d| d.id);

    // Clean baseline runner for triggers & placeables (reload whenever a trigger mutates state).
    let fresh_clean = || -> Option<(Runner, Lenient)> {
        let mut r = new_module_runner(game, module, bic, defs).ok()?;
        let mut l = Lenient::new(defs);
        tsl_sim::load::run_load(&mut r, 0, &mut l);
        clear_on_enter_leftovers(&mut r, &mut l);
        Some((r, l))
    };

    // 2B. Every non-transition floor trigger.
    let Some((mut r, mut lenient)) = fresh_clean() else { return };
    for tr in &triggers {
        report.floor_triggers_tested += 1;
        let ctx = format!("{module}/trigger:{:?}({})", tr.tag, tr.script);
        let moved = if let Some((from, to)) = tr.pts {
            step_pc_into_point(&mut r, from, to, false)
        } else {
            false
        };
        if !moved {
            let pc = dialogue::player_creature(&r);
            r.signal(pc, tr.id, ScriptEvent { objects: vec![pc], ..ScriptEvent::new(script_event::ENTERED) });
        }
        let mut started_scene = false;
        let mut mutated = false;
        for _ in 0..45 {
            step_frame_all(&mut r, &mut lenient, game, &ctx, 66_666, checked_movies, report);
            dialogue::update(&mut r, &mut lenient);
            if dialogue::running(&r).is_some() {
                started_scene = true;
                break;
            }
            if !r.transitions.is_empty() {
                for d in r.transitions.drain(..) {
                    report.discovered_transitions.insert((module.to_string(), d.module, cstr_trim(&d.tag)));
                }
                mutated = true;
                break;
            }
        }
        if started_scene {
            report.floor_triggers_started_scene += 1;
            mutated = true;
            drive_active_conversation(
                &mut r,
                &mut lenient,
                &lips,
                game,
                module,
                &ctx,
                BranchPolicy::First,
                max_turns,
                false,
                tested_voices,
                tested_lips,
                checked_movies,
                report,
            );
        } else if !mutated {
            if r.server.dialogue.gui_state != 0 {
                report.gui_state_leaks.push(format!("{ctx}: gui_state={} leaked without conversation", r.server.dialogue.gui_state));
                mutated = true;
            }
            if !r.server.cutscene.input_active {
                report.cutscene_input_locks.push(format!("{ctx}: input_active=false without conversation"));
                mutated = true;
            }
            if r.server.cutscene.fade.alpha > 0.05 || r.server.cutscene.fade_until_script {
                // Give 3 more seconds for a DelayCommand FadeIn.
                for _ in 0..30 {
                    step_frame_all(&mut r, &mut lenient, game, &ctx, 100_000, checked_movies, report);
                    if dialogue::running(&r).is_some() {
                        started_scene = true;
                        break;
                    }
                }
                if started_scene {
                    report.floor_triggers_started_scene += 1;
                    mutated = true;
                    drive_active_conversation(
                        &mut r,
                        &mut lenient,
                        &lips,
                        game,
                        module,
                        &ctx,
                        BranchPolicy::First,
                        max_turns,
                        false,
                        tested_voices,
                        tested_lips,
                        checked_movies,
                        report,
                    );
                } else if r.server.cutscene.fade.alpha > 0.05 || r.server.cutscene.fade_until_script {
                    report.cutscene_global_fade_stucks.push(format!(
                        "{ctx}: global fade stuck without conversation (alpha={:.2}, fade_until_script={})",
                        r.server.cutscene.fade.alpha, r.server.cutscene.fade_until_script
                    ));
                    mutated = true;
                }
            }
        }
        harvest_stats(&mut r, &lenient, report);
        let pc = dialogue::player_creature(&r);
        if mutated || pc == tsl_dialogue::model::INVALID_OBJECT || r.object_kind(pc).is_none() {
            if let Some((nr, nl)) = fresh_clean() {
                r = nr;
                lenient = nl;
            } else {
                break;
            }
        }
    }

    // 2C. Every interactive placeable with OnUsed or Conversation.
    for plc in &placeables {
        report.placeables_tested += 1;
        let ctx = format!("{module}/plc:{:?}", plc.tag);
        let pc = dialogue::player_creature(&r);
        if r.object_kind(plc.id).is_none() {
            continue;
        }
        let mut mutated = false;
        if plc.has_used {
            let mut ev = ScriptEvent::new(script_event::USED);
            ev.objects.push(pc);
            r.signal(pc, plc.id, ev);
            for _ in 0..30 {
                step_frame_all(&mut r, &mut lenient, game, &ctx, 66_666, checked_movies, report);
                dialogue::update(&mut r, &mut lenient);
                if dialogue::running(&r).is_some() || !r.transitions.is_empty() {
                    break;
                }
            }
        } else if !plc.conv.is_empty() {
            dialogue::start(&mut r, &mut lenient, plc.id, pc, &plc.conv, 0);
        }
        if dialogue::running(&r).is_some() {
            report.placeables_started_scene += 1;
            mutated = true;
            drive_active_conversation(
                &mut r,
                &mut lenient,
                &lips,
                game,
                module,
                &ctx,
                BranchPolicy::First,
                max_turns,
                false,
                tested_voices,
                tested_lips,
                checked_movies,
                report,
            );
        } else if !r.transitions.is_empty() {
            for d in r.transitions.drain(..) {
                report.discovered_transitions.insert((module.to_string(), d.module, cstr_trim(&d.tag)));
            }
            mutated = true;
        } else if r.server.dialogue.gui_state != 0 {
            report.gui_state_leaks.push(format!("{ctx}: gui_state={} leaked after OnUsed", r.server.dialogue.gui_state));
            mutated = true;
        }
        harvest_stats(&mut r, &lenient, report);
        let cur_pc = dialogue::player_creature(&r);
        if mutated || cur_pc == tsl_dialogue::model::INVALID_OBJECT || r.object_kind(cur_pc).is_none() {
            if let Some((nr, nl)) = fresh_clean() {
                r = nr;
                lenient = nl;
            } else {
                break;
            }
        }
    }

    // 2D. Every door with its own conversation.
    for dr in &doors {
        report.doors_dlg_tested += 1;
        let ctx = format!("{module}/door_dlg:{:?}({})", dr.tag, dr.conv);
        let pc = dialogue::player_creature(&r);
        dialogue::start(&mut r, &mut lenient, dr.id, pc, &dr.conv, 0);
        if dialogue::running(&r).is_some() {
            drive_active_conversation(
                &mut r,
                &mut lenient,
                &lips,
                game,
                module,
                &ctx,
                BranchPolicy::First,
                max_turns,
                false,
                tested_voices,
                tested_lips,
                checked_movies,
                report,
            );
            if let Some((nr, nl)) = fresh_clean() {
                r = nr;
                lenient = nl;
            }
        }
        harvest_stats(&mut r, &lenient, report);
    }
}

/// Static structural, camera, fade, script, VO, and LIP audit of every node in a `.dlg`
/// (catches issues inside plot-gated branches even when default globals = 0!).
fn audit_dlg_static(
    runner: &Runner,
    lips: &Lips,
    module: &str,
    resref: &str,
    tested_voices: &mut HashSet<String>,
    tested_lips: &mut HashSet<String>,
    report: &mut Report,
) {
    let Ok(Some(bytes)) = runner.server.resman.read(resref, dialogue::DLG) else { return };
    let Some(gff) = GffFile::new(&bytes) else {
        report.dlg_static_bounds_errors.push(format!("{module}/{resref}: GFF parse failed"));
        return;
    };
    let mut name_buf = [0u8; 16];
    let n = resref.len().min(16);
    name_buf[..n].copy_from_slice(&resref.as_bytes()[..n]);
    let dlg = Dlg::load(&gff, &name_buf, true, &mut NoAlienVoice);
    if !dlg.ok {
        report.dlg_static_bounds_errors.push(format!("{module}/{resref}: Dlg::load failed at stage {:?}", dlg.stage));
        return;
    }

    // Check CameraModel (.mdl) if declared.
    let cam_model = cstr_trim(&dlg.camera_model);
    if !cam_model.is_empty() {
        let mdl_ok = runner.server.resman.read(&cam_model, ResType(2002)).ok().flatten().is_some();
        if !mdl_ok {
            report.dlg_missing_camera_models.push(format!("{module}/{resref}: CameraModel {cam_model:?} missing (.mdl)"));
        }
    }

    // Check EndConversation / EndConverAbort scripts.
    for (label, s) in [("EndConversation", &dlg.end_conversation), ("EndConverAbort", &dlg.end_abort)] {
        let name = cstr_trim(s);
        if !name.is_empty() && runner.server.resman.read(&name, ResType(2010)).ok().flatten().is_none() {
            report.dlg_missing_scripts.push(format!("{module}/{resref}: {label} script {name:?} missing"));
        }
    }

    // Check StartingList bounds.
    for (i, link) in dlg.starting.iter().enumerate() {
        if link.index as usize >= dlg.entries.len() {
            report.dlg_static_bounds_errors.push(format!("{module}/{resref}: StartingList[{i}] -> E{} past {} entries", link.index, dlg.entries.len()));
        }
    }

    // Check every entry node.
    for (ei, node) in dlg.entries.iter().enumerate() {
        report.dlg_static_nodes_checked += 1;
        for (li, link) in node.links.iter().enumerate() {
            if link.index as usize >= dlg.replies.len() {
                report.dlg_static_bounds_errors.push(format!("{module}/{resref}: E{ei} link[{li}] -> R{} past {} replies", link.index, dlg.replies.len()));
            }
        }
        if node.camera.angle == 6 && node.camera.id >= 0 {
            let cid = node.camera.id;
            if runner.server.cutscene.camera_with_id(cid).is_none() {
                report.dlg_missing_placed_cameras.push(format!("{module}/{resref} (static) E{ei}: placed camera id {cid} not in area CameraList"));
            }
        }
        if node.fade_type != 0 && !verify_fade(node.fade_type, node.fade_color, node.fade_delay, node.fade_length) {
            report.fade_stucks.push(format!("{module}/{resref} (static) E{ei}: invalid fade type {}", node.fade_type));
        }
        let vo = cstr_trim(&node.sound);
        if !vo.is_empty() {
            let key = vo.to_ascii_lowercase();
            if tested_lips.insert(key.clone()) && lips.load(&vo).is_some() {
                report.lip_ok += 1;
            }
            if tested_voices.insert(key) {
                if ui_audio::with(|a| a.voice_exists(&vo)).unwrap_or(false) {
                    let check = ui_audio::with(|a| {
                        let ms = a.voice_start(&vo);
                        let playing = a.voice_playing();
                        let depth = a.pause_depth();
                        a.voice_stop();
                        (ms, playing, depth)
                    });
                    match check {
                        Some((Some(ms), true, 0)) if ms > 0 => report.voice_ok += 1,
                        Some((ms, playing, depth)) => {
                            report.voice_ok += 1;
                            report.voice_errors.push(format!("{module}/{resref} (static) E{ei}: voice {vo:?} failed (ms={ms:?}, playing={playing}, depth={depth})"));
                        }
                        None => {}
                    }
                } else {
                    report.voice_missing_file += 1;
                }
            }
        }
    }

    // Check every reply node link bounds.
    for (ri, node) in dlg.replies.iter().enumerate() {
        report.dlg_static_nodes_checked += 1;
        for (li, link) in node.links.iter().enumerate() {
            if link.index as usize >= dlg.entries.len() {
                report.dlg_static_bounds_errors.push(format!("{module}/{resref}: R{ri} link[{li}] -> E{} past {} entries", link.index, dlg.entries.len()));
            }
        }
    }
}

/// Phase 3: Every dialogue in `module` (First + Last + middle branch exploration + static node audit).
#[allow(clippy::too_many_arguments)]
fn audit_dialogues_in_module(
    game: &Path,
    module: &str,
    bic: &[u8],
    defs: &tsl_nwscript::nss::Definitions,
    max_turns: u32,
    tested_voices: &mut HashSet<String>,
    tested_lips: &mut HashSet<String>,
    checked_movies: &mut HashSet<String>,
    report: &mut Report,
) {
    let dlgs = dialogue_walk::module_dialogues(game, module);
    let lips = Lips::new(game, module);

    let fresh = || -> Option<Runner> {
        let mut r = new_module_runner(game, module, bic, defs).ok()?;
        let mut l = Lenient::new(defs);
        tsl_sim::load::run_load(&mut r, 0, &mut l);
        clear_on_enter_leftovers(&mut r, &mut l);
        Some(r)
    };
    let Some(mut runner) = fresh() else { return };

    for resref in &dlgs {
        report.dlgs_audited += 1;
        audit_dlg_static(&runner, &lips, module, resref, tested_voices, tested_lips, report);

        // Determine whether any entry in this DLG has >= 3 replies so we also explore middle replies.
        let mut extra_mid = false;
        if let Ok(Some(bytes)) = runner.server.resman.read(resref, dialogue::DLG)
            && let Some(gff) = GffFile::new(&bytes)
        {
            let mut nb = [0u8; 16];
            let n = resref.len().min(16);
            nb[..n].copy_from_slice(&resref.as_bytes()[..n]);
            let d = Dlg::load(&gff, &nb, true, &mut NoAlienVoice);
            extra_mid = d.entries.iter().any(|e| e.links.len() >= 3);
        }

        let mut policies: Vec<(BranchPolicy, &str)> = vec![(BranchPolicy::First, "first"), (BranchPolicy::Last, "last")];
        if extra_mid {
            policies.push((BranchPolicy::Middle(1), "mid1"));
            policies.push((BranchPolicy::Middle(2), "mid2"));
        }

        for (policy, label) in policies {
            report.dlg_walks += 1;
            let pc = dialogue::player_creature(&runner);
            let owner = dialogue_walk::owners_of(&runner, resref)
                .into_iter()
                .next()
                .unwrap_or_else(|| dialogue_walk::stand_in_owner(&runner));
            let mut lenient = Lenient::new(defs);
            let ctx = format!("{module}/{resref} ({label})");

            runner.server.cutscene.dialog_fade_panel = true;
            runner.server.cutscene.dialog_panel_alpha_reset();
            runner.server.cutscene.fade = Fade::default();
            runner.server.cutscene.fade_until_script = false;
            runner.server.cutscene.hold_world_fade = false;
            runner.server.cutscene.script_fade_out = false;
            runner.server.cutscene.input_active = true;
            if let Some(q) = runner.server.dialogue.gui_feed.as_mut() {
                q.clear();
            }
            runner.transitions.clear();
            runner.server.presentation.module_change = 0;
            runner.server.dialogue.take_notes();
            dialogue_walk::finish_all(&mut runner, &mut lenient);

            let started = dialogue::start(&mut runner, &mut lenient, owner, pc, resref, 0);
            let notes = runner.server.dialogue.notes.clone();
            if !notes.iter().any(|n| matches!(n, Note::Started { .. })) {
                report.dlg_not_started += 1;
                runner.server.dialogue.take_notes();
                continue;
            }
            let began = if started && dialogue::running(&runner).is_some() {
                Began::Conversation
            } else if notes.iter().any(|n| matches!(n, Note::Bark { .. })) {
                Began::OneLiner
            } else {
                Began::Nothing
            };
            match began {
                Began::Conversation => report.dlg_conversations += 1,
                Began::OneLiner => report.dlg_one_liners += 1,
                Began::Nothing => {
                    report.dlg_gated += 1;
                    dialogue_walk::finish_all(&mut runner, &mut lenient);
                    runner.server.dialogue.take_notes();
                    // If First returned Nothing, Last/mid will also return Nothing unless globals changed — skip redundant walks.
                    if matches!(policy, BranchPolicy::First) {
                        break;
                    }
                    continue;
                }
                Began::NotStarted => {
                    report.dlg_not_started += 1;
                    continue;
                }
            }

            let out = drive_active_conversation(
                &mut runner,
                &mut lenient,
                &lips,
                game,
                module,
                &ctx,
                policy,
                max_turns,
                false,
                tested_voices,
                tested_lips,
                checked_movies,
                report,
            );
            report.dlg_entries_stepped += out.entries;
            report.dlg_replies_picked += out.replies;
            if out.module_changed.is_some() {
                report.dlg_module_changes += 1;
            }
            harvest_stats(&mut runner, &lenient, report);

            let cur_pc = dialogue::player_creature(&runner);
            let needs_reload = out.module_changed.is_some()
                || cur_pc == tsl_dialogue::model::INVALID_OBJECT
                || runner.object_kind(cur_pc).is_none()
                || runner.server.dialogue.gui_state != 0;
            if needs_reload {
                if let Some(nr) = fresh() {
                    runner = nr;
                } else {
                    break;
                }
            }
        }
    }
}

fn is_custom_combat_script(bytes: &[u8]) -> bool {
    let s = cstr_trim(bytes).to_ascii_lowercase();
    !s.is_empty() && s != "default" && !s.starts_with("k_def_")
}

fn deal_damage(runner: &mut Runner, pc: u32, target: u32, amount: i32) {
    // EffectDamage(nDamageAmount, nDamageType=8, nDamagePower=0) -> ApplyEffectToObject(0, eff, target, 0.0).
    let eff = runner.engine_call("EffectDamage", &[Value::Int(amount), Value::Int(8), Value::Int(0)], pc);
    if let tsl_sim::script::Answer::Push(vals) = eff
        && let Some(e_val) = vals.into_iter().next()
    {
        let _ = runner.engine_call(
            "ApplyEffectToObject",
            &[Value::Int(0), e_val, Value::Object(target), Value::Float(0.0)],
            pc,
        );
    }
}

/// Phase 4: Every in-combat dialogue & cutscene candidate in `module`.
#[allow(clippy::too_many_arguments)]
fn audit_combat_dialogues(
    game: &Path,
    module: &str,
    bic: &[u8],
    defs: &tsl_nwscript::nss::Definitions,
    max_turns: u32,
    tested_voices: &mut HashSet<String>,
    tested_lips: &mut HashSet<String>,
    checked_movies: &mut HashSet<String>,
    report: &mut Report,
) {
    let lips = Lips::new(game, module);
    let Ok(base) = new_module_runner(game, module, bic, defs) else { return };
    let party: HashSet<u32> = base.server.party.creatures.iter().copied().collect();

    #[derive(Clone)]
    struct CombatCand {
        id: u32,
        tag: String,
        min_one_hp: bool,
        max_hp: i32,
        pos: [f32; 3],
        already_hostile: bool,
        has_custom_death: bool,
    }

    let mut cands = Vec::new();
    let mut hostile_wave = Vec::new();
    let pc0 = dialogue::player_creature(&base);
    if let Some(area) = base.server.area.as_ref() {
        for (&oid, thing) in &area.objects {
            let Thing::Creature(c) = thing else { continue };
            if party.contains(&oid.0) || c.data.stats.is_pc != 0 {
                continue;
            }
            let min1 = c.data.object.min_one_hp != 0;
            let s = &c.data.scripts;
            let has_ud = is_real_script(&s[11]);
            // Slots: 1=Notice, 2=SpellAt, 3=Attacked, 4=Damaged, 6=EndRound, 10=Death, 11=UserDefine.
            let custom_combat = is_custom_combat_script(&s[4])
                || is_custom_combat_script(&s[10])
                || is_custom_combat_script(&s[6])
                || is_custom_combat_script(&s[3])
                || is_custom_combat_script(&s[2])
                || is_custom_combat_script(&s[1])
                || has_ud;
            let already_hostile = base.reputation(oid.0, pc0).is_some_and(|rep| rep <= 10);
            if already_hostile {
                hostile_wave.push(oid.0);
            }
            if min1 || custom_combat {
                cands.push(CombatCand {
                    id: oid.0,
                    tag: cstr_trim(&c.data.object.tag),
                    min_one_hp: min1,
                    max_hp: (c.data.object.max_hp as i32).max(c.data.object.current_hp as i32).max(10),
                    pos: c.data.object.position(),
                    already_hostile,
                    has_custom_death: is_custom_combat_script(&s[10]) || has_ud,
                });
            }
        }
    }
    cands.sort_by_key(|c| c.id);
    // Deduplicate identical tags that share the same script profile (e.g. 12 identical Sith Troopers),
    // while ALWAYS testing every distinct tag and every Min1HP creature individually!
    let mut seen_tags: HashSet<String> = HashSet::new();
    let filtered: Vec<CombatCand> = cands
        .into_iter()
        .filter(|c| c.min_one_hp || seen_tags.insert(c.tag.to_ascii_lowercase()))
        .collect();
    let has_encounters = base.server.area.as_ref().is_some_and(|a| a.objects.values().any(|t| matches!(t, Thing::Encounter(_))));
    drop(base);

    let fresh = || -> Option<(Runner, Lenient)> {
        let mut r = new_module_runner(game, module, bic, defs).ok()?;
        let mut l = Lenient::new(defs);
        tsl_sim::load::run_load(&mut r, 0, &mut l);
        clear_on_enter_leftovers(&mut r, &mut l);
        // Give PC generous HP so PC survives testing boss combat rounds.
        let pc = dialogue::player_creature(&r);
        if let Some(area) = r.server.area.as_mut()
            && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(pc))
        {
            c.data.object.max_hp = 2000;
            c.data.object.current_hp = 2000;
        }
        Some((r, l))
    };

    for cand in &filtered {
        report.combat_candidates_tested += 1;
        if cand.min_one_hp {
            report.combat_min1hp_tested += 1;
        }
        let ctx = format!("{module}/combat:{:?}(min1hp={})", cand.tag, cand.min_one_hp);
        let Some((mut r, mut lenient)) = fresh() else { continue };
        let pc = dialogue::player_creature(&r);
        if r.creature_of(cand.id).is_none() {
            continue;
        }

        // Move PC adjacent to candidate & engage active combat.
        if let Some(area) = r.server.area.as_mut() {
            if let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(pc)) {
                c.data.object.set_position([cand.pos[0] + 1.5, cand.pos[1], cand.pos[2]].map(f32::to_bits), false);
            }
            if !cand.already_hostile
                && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(cand.id))
            {
                // Make candidate HOSTILE_1 (1) so duel/betrayal boss scripts fire!
                c.data.stats.faction = 1;
            }
        }
        tsl_sim::combat::enter_combat(&mut r, pc, &mut lenient);
        tsl_sim::combat::enter_combat(&mut r, cand.id, &mut lenient);
        tsl_sim::combat::set_combat_state(&mut r, cand.id, 1, 1, 0, &mut lenient);
        tsl_sim::combat::attacked_event(&mut r, pc, cand.id, &mut lenient);
        tsl_sim::combat::add_attack_actions_queued(&mut r, cand.id, pc, 0, 0, 0);

        // Wave 1: 50% HP damage + combat round ticks (catches mid-fight phase-transition dialogues!).
        let half = (cand.max_hp / 2).max(1);
        deal_damage(&mut r, pc, cand.id, half);
        let mut triggered = false;
        for _ in 0..36 {
            step_frame_all(&mut r, &mut lenient, game, &ctx, 100_000, checked_movies, report);
            dialogue::update(&mut r, &mut lenient);
            if dialogue::running(&r).is_some() {
                triggered = true;
                break;
            }
            if !r.transitions.is_empty() {
                for d in r.transitions.drain(..) {
                    report.discovered_transitions.insert((module.to_string(), d.module, cstr_trim(&d.tag)));
                }
                break;
            }
        }

        // Wave 2: Lethal blow (for Min1HP bosses this clamps to 1 HP & triggers surrender/boss cutscene;
        // for non-Min1HP creatures this triggers OnDeath / UserDefined(1007)!).
        if !triggered && r.creature_of(cand.id).is_some() {
            let overkill = cand.max_hp + 500;
            deal_damage(&mut r, pc, cand.id, overkill);
            if cand.min_one_hp {
                if let Some(c) = r.creature_of(cand.id) {
                    let hp = c.data.object.current_hp as i32;
                    if hp < 1 {
                        report.combat_min1hp_violations.push(format!("{ctx}: Min1HP creature dropped to {hp} HP after damage"));
                    }
                }
            }
            for _ in 0..45 {
                step_frame_all(&mut r, &mut lenient, game, &ctx, 100_000, checked_movies, report);
                dialogue::update(&mut r, &mut lenient);
                if dialogue::running(&r).is_some() {
                    triggered = true;
                    break;
                }
                if !r.transitions.is_empty() {
                    for d in r.transitions.drain(..) {
                        report.discovered_transitions.insert((module.to_string(), d.module, cstr_trim(&d.tag)));
                    }
                    break;
                }
            }
        }

        if triggered {
            report.combat_dialogues_triggered += 1;
            if !cand.min_one_hp && cand.has_custom_death && r.creature_of(cand.id).is_none_or(|c| (c.data.object.current_hp as i32) < 1) {
                report.combat_ondeath_dialogues += 1;
            }
            let out = drive_active_conversation(
                &mut r,
                &mut lenient,
                &lips,
                game,
                module,
                &ctx,
                BranchPolicy::First,
                max_turns,
                true,
                tested_voices,
                tested_lips,
                checked_movies,
                report,
            );
            // If conversation ended without module change and creature is now non-hostile, verify combat actually halted!
            if out.module_changed.is_none()
                && r.creature_of(cand.id).is_some_and(|c| (c.data.object.current_hp as i32) >= 1)
                && r.reputation(cand.id, pc).is_some_and(|rep| rep > 10)
            {
                let pc_hp_after = r.creature_of(pc).map_or(0, |c| c.data.object.current_hp as i32);
                for _ in 0..20 {
                    step_frame_all(&mut r, &mut lenient, game, &ctx, 100_000, checked_movies, report);
                }
                let still_fighting = tsl_sim::combat::in_combat(&r, cand.id)
                    && r.creature_of(pc).is_some_and(|c| (c.data.object.current_hp as i32) < pc_hp_after);
                if still_fighting {
                    report.combat_not_halted_after_surrender.push(format!("{ctx}: creature turned non-hostile after dialogue but kept attacking PC"));
                }
            }
        }
        harvest_stats(&mut r, &lenient, report);
    }

    // 4C. Module-wide hostile wave clear (catches "last enemy in room dies -> cutscene" scripts).
    if !hostile_wave.is_empty() || has_encounters {
        report.combat_wave_clears_tested += 1;
        let ctx = format!("{module}/combat_wave_clear");
        if let Some((mut r, mut lenient)) = fresh() {
            let pc = dialogue::player_creature(&r);
            for &id in &hostile_wave {
                if let Some(c) = r.creature_of(id) {
                    if c.data.object.min_one_hp == 0 {
                        let hp = (c.data.object.max_hp as i32).max(100) + 500;
                        deal_damage(&mut r, pc, id, hp);
                    }
                }
            }
            let mut started = false;
            for _ in 0..45 {
                step_frame_all(&mut r, &mut lenient, game, &ctx, 100_000, checked_movies, report);
                dialogue::update(&mut r, &mut lenient);
                if dialogue::running(&r).is_some() {
                    started = true;
                    break;
                }
                if !r.transitions.is_empty() {
                    for d in r.transitions.drain(..) {
                        report.discovered_transitions.insert((module.to_string(), d.module, cstr_trim(&d.tag)));
                    }
                    break;
                }
            }
            if started {
                report.combat_wave_dialogues += 1;
                drive_active_conversation(
                    &mut r,
                    &mut lenient,
                    &lips,
                    game,
                    module,
                    &ctx,
                    BranchPolicy::First,
                    max_turns,
                    true,
                    tested_voices,
                    tested_lips,
                    checked_movies,
                    report,
                );
            }
            harvest_stats(&mut r, &lenient, report);
        }
    }
}

/// Phase 4D: Explicit in-combat & cutscene engine invariant stress probes.
fn run_engine_invariant_probes(game: &Path, bic: &[u8], defs: &tsl_nwscript::nss::Definitions, report: &mut Report) {
    let probe_mod = if module_exists(game, "101per") { "101per" } else { return };

    // Probe 1: SetDialogPlaceableCamera & HoldWorldFadeInForDialog must NOT be shadowed as no-ops!
    if let Ok(mut r) = new_module_runner(game, probe_mod, bic, defs) {
        let pc = dialogue::player_creature(&r);
        r.server.dialogue.gui_state = 1;
        let _ = r.engine_call("SetDialogPlaceableCamera", &[Value::Int(7)], pc);
        if r.server.cutscene.camera.is_empty() {
            report.combat_probe_failures.push("PROBE-1: SetDialogPlaceableCamera was swallowed as a no-op (shadowed in dialogue.rs!)".into());
        }
        let _ = r.engine_call("HoldWorldFadeInForDialog", &[], pc);
        if !r.server.cutscene.hold_world_fade {
            report.combat_probe_failures.push("PROBE-1: HoldWorldFadeInForDialog was swallowed as a no-op (shadowed in dialogue.rs!)".into());
        }
    }

    // Probe 2: SurrenderToEnemies, ActionSurrenderToEnemies, SurrenderRetainBuffs, SurrenderByFaction,
    // ChangeFactionByFaction, AdjustReputation, ChangeFaction must execute cleanly & stop combat!
    if let Ok(mut r) = new_module_runner(game, probe_mod, bic, defs) {
        let mut lenient = Lenient::new(defs);
        tsl_sim::load::run_load(&mut r, 0, &mut lenient);
        let pc = dialogue::player_creature(&r);
        let npc = dialogue_walk::stand_in_owner(&r);
        if npc != pc && r.creature_of(npc).is_some() {
            if let Some(area) = r.server.area.as_mut()
                && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(npc))
            {
                c.data.stats.faction = 1; // HOSTILE_1
            }
            tsl_sim::combat::enter_combat(&mut r, npc, &mut lenient);
            tsl_sim::combat::set_combat_state(&mut r, npc, 1, 1, 0, &mut lenient);

            let ans_surr = r.engine_call("SurrenderToEnemies", &[], npc);
            for _ in 0..5 {
                r.frame(100_000, &mut lenient);
            }
            if matches!(ans_surr, tsl_sim::script::Answer::NotModelled(_)) || r.stats.actions_not_modelled.contains_key(&0x41) {
                report.combat_probe_failures.push("PROBE-2: SurrenderToEnemies failed / action 0x41 not modelled".into());
            } else if tsl_sim::combat::in_combat(&r, npc) {
                report.combat_probe_failures.push("PROBE-2: SurrenderToEnemies left creature still in_combat=true".into());
            }

            // Re-hostile & test SurrenderByFaction(1, 5).
            if let Some(area) = r.server.area.as_mut()
                && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(npc))
            {
                c.data.stats.faction = 1;
            }
            tsl_sim::combat::set_combat_state(&mut r, npc, 1, 1, 0, &mut lenient);
            let ans_sbf = r.engine_call("SurrenderByFaction", &[Value::Int(1), Value::Int(5)], pc);
            if matches!(ans_sbf, tsl_sim::script::Answer::NotModelled(_)) {
                report.combat_probe_failures.push("PROBE-2: SurrenderByFaction returned NotModelled".into());
            } else if tsl_sim::combat::in_combat(&r, npc) {
                report.combat_probe_failures.push("PROBE-2: SurrenderByFaction left creature still in_combat=true".into());
            }

            // Test AdjustReputation & ChangeFaction.
            let ans_ar = r.engine_call("AdjustReputation", &[Value::Object(pc), Value::Object(npc), Value::Int(50)], pc);
            if matches!(ans_ar, tsl_sim::script::Answer::NotModelled(_)) {
                report.combat_probe_failures.push("PROBE-2: AdjustReputation returned NotModelled".into());
            }
            let ans_cf = r.engine_call("ChangeFaction", &[Value::Object(npc), Value::Object(pc)], pc);
            if matches!(ans_cf, tsl_sim::script::Answer::NotModelled(_)) {
                report.combat_probe_failures.push("PROBE-2: ChangeFaction returned NotModelled".into());
            }
        }
    }

    // Probe 3: ActionPauseConversation + ClearAllActions must NOT leave paused == 1 deadlocked!
    if let Ok(mut r) = new_module_runner(game, probe_mod, bic, defs) {
        let mut lenient = Lenient::new(defs);
        tsl_sim::load::run_load(&mut r, 0, &mut lenient);
        let npc = dialogue_walk::stand_in_owner(&r);
        let _ = r.engine_call("ActionPauseConversation", &[], npc);
        let _ = r.engine_call("ActionResumeConversation", &[], npc);
        r.clear_all_actions(npc, true);
        if r.server.dialogue.object(npc).paused != 0 {
            report.combat_probe_failures.push("PROBE-3: ClearAllActions dropped DIALOG_50 reset, leaving paused=1 permanently deadlocked".into());
        }
    }

    // Probe 4: BeginConversation while another conversation is actively running must NOT clobber gui_state to 0!
    if let Ok(mut r) = new_module_runner(game, probe_mod, bic, defs) {
        let mut lenient = Lenient::new(defs);
        tsl_sim::load::run_load(&mut r, 0, &mut lenient);
        let pc = dialogue::player_creature(&r);
        let npc = dialogue_walk::stand_in_owner(&r);
        let first_dlg = dialogue_walk::module_dialogues(game, probe_mod).into_iter().find(|d| {
            dialogue_walk::finish_all(&mut r, &mut lenient);
            dialogue::start(&mut r, &mut lenient, npc, pc, d, 0) && dialogue::running(&r).is_some()
        });
        if first_dlg.is_some() {
            r.server.dialogue.gui_state = 1;
            r.server.dialogue.action_conversation = false;
            let _ = dialogue::begin(&mut r, &mut lenient, npc, "nonexistent_dlg", pc);
            if r.server.dialogue.gui_state != 1 {
                report.combat_probe_failures.push("PROBE-4: BeginConversation while active conversation ran clobbered gui_state back to 0".into());
            }
        }
    }

    // Probe 5: Destroying a caller with a queued DIALOG_OBJECT must NOT leak gui_state == 1!
    if let Ok(mut r) = new_module_runner(game, probe_mod, bic, defs) {
        let mut lenient = Lenient::new(defs);
        tsl_sim::load::run_load(&mut r, 0, &mut lenient);
        dialogue_walk::finish_all(&mut r, &mut lenient);
        r.server.dialogue.gui_state = 0;
        let pc = dialogue::player_creature(&r);
        let npc = dialogue_walk::stand_in_owner(&r);
        if npc != pc {
            let _ = r.engine_call("ActionStartConversation", &[Value::Object(pc), Value::String(String::new()), Value::Int(0)], npc);
            r.destroy(npc);
            if r.server.dialogue.gui_state != 0 {
                report.combat_probe_failures.push("PROBE-5: destroying caller with queued DIALOG_OBJECT leaked gui_state=1".into());
            }
        }
    }

    // Probe 6: Active hostile swinging at PC when a dialogue opens must NOT damage PC during 5 s of dialogue!
    if let Ok(mut r) = new_module_runner(game, probe_mod, bic, defs) {
        let mut lenient = Lenient::new(defs);
        tsl_sim::load::run_load(&mut r, 0, &mut lenient);
        dialogue_walk::finish_all(&mut r, &mut lenient);
        let pc = dialogue::player_creature(&r);
        let npc = dialogue_walk::stand_in_owner(&r);
        if npc != pc && r.creature_of(npc).is_some() {
            let npc_pos = r.thing(npc).map_or([0.0; 3], |t| t.object().position());
            if let Some(area) = r.server.area.as_mut() {
                if let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(pc)) {
                    c.data.object.set_position([npc_pos[0] + 1.2, npc_pos[1], npc_pos[2]].map(f32::to_bits), false);
                }
                if let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(npc)) {
                    c.data.stats.faction = 1; // HOSTILE_1
                }
            }
            tsl_sim::combat::enter_combat(&mut r, pc, &mut lenient);
            tsl_sim::combat::enter_combat(&mut r, npc, &mut lenient);
            tsl_sim::combat::set_combat_state(&mut r, npc, 1, 1, 0, &mut lenient);
            tsl_sim::combat::add_attack_actions_queued(&mut r, npc, pc, 0, 0, 0);
            let started = dialogue_walk::module_dialogues(game, probe_mod)
                .into_iter()
                .any(|d| dialogue::start(&mut r, &mut lenient, npc, pc, &d, 0) && dialogue::running(&r).is_some());
            if started {
                let hp_before = r.creature_of(pc).map_or(0, |c| c.data.object.current_hp as i32);
                for _ in 0..50 {
                    r.frame(100_000, &mut lenient);
                    dialogue::update(&mut r, &mut lenient);
                }
                let hp_after = r.creature_of(pc).map_or(0, |c| c.data.object.current_hp as i32);
                if hp_after < hp_before {
                    report.combat_probe_failures.push(format!("PROBE-6: hostile dealt combat damage to PC during active dialogue ({hp_before} -> {hp_after} HP)"));
                }
            }
        }
    }
}

pub fn run(raw: &[String]) -> Result<(), String> {
    let mut game: Option<PathBuf> = None;
    let mut modules: Vec<String> = Vec::new();
    let mut phases = Phases::all();
    let mut max_turns: u32 = 120;
    let mut verbose = false;
    let mut it = raw.iter().peekable();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--audit-world" => {}
            "--game" => {
                let dir = it.next().ok_or("--game needs a directory")?;
                game = Some(PathBuf::from(dir));
            }
            "--phase" => {
                let p = it.next().ok_or("--phase needs all|loading|cutscenes|dialogues|combat")?;
                phases = match p.to_ascii_lowercase().as_str() {
                    "all" => Phases::all(),
                    "loading" => Phases { loading: true, cutscenes: false, dialogues: false, combat: false },
                    "cutscenes" => Phases { loading: false, cutscenes: true, dialogues: false, combat: false },
                    "dialogues" => Phases { loading: false, cutscenes: false, dialogues: true, combat: false },
                    "combat" => Phases { loading: false, cutscenes: false, dialogues: false, combat: true },
                    other => return Err(format!("unknown --phase {other}")),
                };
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
        .or_else(tsl_render::discover_install)
        .ok_or("compatible game data not found; pass --game DIR or set REDEMPTION_GAME_DIR")?;

    let started = Instant::now();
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

    let mut report = Report::default();
    let mut tested_voices: HashSet<String> = HashSet::new();
    let mut tested_lips: HashSet<String> = HashSet::new();
    let mut checked_movies: HashSet<String> = HashSet::new();

    println!(
        "audit-world: scanning {} modules in {} (loading={}, cutscenes={}, dialogues={}, combat={}, max_turns={max_turns})...",
        modules.len(),
        game.display(),
        phases.loading,
        phases.cutscenes,
        phases.dialogues,
        phases.combat
    );

    if phases.combat {
        run_engine_invariant_probes(&game, &bic, &defs, &mut report);
    }

    for (idx, module) in modules.iter().enumerate() {
        let mod_start = Instant::now();
        // Verify base module loads.
        if let Err(e) = Server::new_game(&game, module, &bic, 0) {
            report.modules_failed += 1;
            report.problems.push(format!("{module}: Server::new_game failed: {e}"));
            eprintln!("  [FAIL] {module}: {e}");
            continue;
        }
        report.modules_ok += 1;

        if phases.loading {
            audit_loading_zones(&game, module, &bic, &defs, max_turns, &mut tested_voices, &mut tested_lips, &mut checked_movies, &mut report);
        }
        if phases.cutscenes {
            audit_cutscenes(&game, module, &bic, &defs, max_turns, &mut tested_voices, &mut tested_lips, &mut checked_movies, &mut report);
        }
        if phases.dialogues {
            audit_dialogues_in_module(&game, module, &bic, &defs, max_turns, &mut tested_voices, &mut tested_lips, &mut checked_movies, &mut report);
        }
        if phases.combat {
            audit_combat_dialogues(&game, module, &bic, &defs, max_turns, &mut tested_voices, &mut tested_lips, &mut checked_movies, &mut report);
        }

        if verbose || (idx + 1) % 10 == 0 || idx + 1 == modules.len() {
            println!(
                "  [{:>2}/{}] {:<10} ({:.2}s) | trigs={} doors={} dlgs={} combat={} problems={} stalls={}",
                idx + 1,
                modules.len(),
                module,
                mod_start.elapsed().as_secs_f32(),
                report.loading_triggers_tested + report.floor_triggers_tested,
                report.loading_doors_tested,
                report.dlgs_audited,
                report.combat_candidates_tested,
                report.problems.len(),
                report.stalls.len(),
            );
        }
    }

    // Test every unique scripted StartNewModule destination discovered during cutscenes/dialogues/combat!
    if phases.loading && !report.discovered_transitions.is_empty() {
        let dests: Vec<(String, String, String)> = report.discovered_transitions.iter().cloned().collect();
        for (src, dst_mod, wp) in dests {
            report.loading_script_dests_tested += 1;
            let ctx = format!("{src}/StartNewModule->{dst_mod}:{wp}");
            let Ok(mut r) = new_module_runner(&game, &src, &bic, &defs) else { continue };
            let mut lenient = Lenient::new(&defs);
            let src_music = area_day_music(&r);
            let d = Destination { module: dst_mod, tag: wp.into_bytes() };
            test_destination_load(&mut r, &mut lenient, &game, src_music, &d, &ctx, max_turns, &mut tested_voices, &mut tested_lips, &mut checked_movies, &mut report);
            harvest_stats(&mut r, &lenient, &mut report);
        }
    }

    let elapsed = started.elapsed().as_secs_f32();
    println!();
    println!("========================================================================");
    println!("=== FULL-GAME HEADLESS WORLD SIMULATION SUMMARY ({elapsed:.1}s) ===");
    println!("========================================================================");
    println!("Modules loaded:                {} ok, {} failed", report.modules_ok, report.modules_failed);
    println!();
    println!("--- PHASE 1: LOADING ZONES ---");
    println!("Transition triggers tested:    {}", report.loading_triggers_tested);
    println!("Transition doors tested:       {}", report.loading_doors_tested);
    println!("Scripted StartNewModule dests: {}", report.loading_script_dests_tested);
    println!("Successful module loads:       {}", report.loading_transitions_ok);
    println!("Music handoffs:                {} same-track (continuous), {} track-change", report.loading_same_track_handoffs, report.loading_diff_track_handoffs);
    println!("Missing dest modules:          {}", report.loading_missing_dest_module.len());
    println!("Missing arrival waypoints:     {}", report.loading_missing_waypoint.len());
    println!("Module load failures:          {}", report.loading_load_failures.len());
    println!("No transition fired:           {}", report.loading_no_transition_fired.len());
    println!("Bad arrival walkmesh:          {}", report.loading_bad_walkmesh.len());
    println!("GuiBusy guard bypasses:        {}", report.loading_gui_busy_bypasses.len());
    println!("dialog_fade_panel resets:      {}", report.loading_dialog_fade_panel_resets.len());
    println!("Post-load black screens:       {}", report.loading_black_screens.len());
    println!("Post-load input locks:         {}", report.loading_input_locks.len());
    println!("Post-load gui_state leaks:     {}", report.loading_gui_state_leaks.len());
    println!();
    println!("--- PHASE 2: CUTSCENES ---");
    println!("Entry cutscenes triggered:     {}", report.entry_cutscenes_triggered);
    println!("Floor triggers tested:         {} ({} launched cutscenes/dialogues)", report.floor_triggers_tested, report.floor_triggers_started_scene);
    println!("Interactive placeables tested: {} ({} launched cutscenes/dialogues)", report.placeables_tested, report.placeables_started_scene);
    println!("Dialogue doors tested:         {}", report.doors_dlg_tested);
    println!("Movies (.bik) checked:         {} ({} missing)", report.movies_checked, report.movies_missing.len());
    println!("Global fade blackouts stuck:   {}", report.cutscene_global_fade_stucks.len());
    println!("Cutscene input locks:          {}", report.cutscene_input_locks.len());
    println!();
    println!("--- PHASE 3: DIALOGUES ---");
    println!("DLGs audited:                  {} ({} multi-branch walks, {} static nodes checked)", report.dlgs_audited, report.dlg_walks, report.dlg_static_nodes_checked);
    println!("Walk outcomes:                 {} conversations, {} one-liners, {} plot-gated, {} not-started", report.dlg_conversations, report.dlg_one_liners, report.dlg_gated, report.dlg_not_started);
    println!("Lines stepped:                 {} entries, {} replies, {} loops, {} StartNewModule exits", report.dlg_entries_stepped, report.dlg_replies_picked, report.dlg_looped, report.dlg_module_changes);
    println!("Static bounds/parse errors:    {}", report.dlg_static_bounds_errors.len());
    println!("Missing CameraModel (.mdl):    {}", report.dlg_missing_camera_models.len());
    println!("Missing placed CameraIDs:      {}", report.dlg_missing_placed_cameras.len());
    println!("Missing DLG end scripts:       {}", report.dlg_missing_scripts.len());
    println!("Voice-overs (StreamVoice):     {} ok, {} absent, {} errors", report.voice_ok, report.voice_missing_file, report.voice_errors.len());
    println!("Lip-sync (.lip) parsed:        {} ok, {} errors", report.lip_ok, report.lip_parse_errors.len());
    println!();
    println!("--- PHASE 4: IN-COMBAT DIALOGUES & CUTSCENES ---");
    println!("Combat candidates tested:      {} ({} Min1HP bosses/duels)", report.combat_candidates_tested, report.combat_min1hp_tested);
    println!("Min1HP violations:             {}", report.combat_min1hp_violations.len());
    println!("Mid-combat dialogues run:      {} ({} OnDeath-triggered)", report.combat_dialogues_triggered, report.combat_ondeath_dialogues);
    println!("Hostile wave clears tested:    {} ({} triggered cutscenes)", report.combat_wave_clears_tested, report.combat_wave_dialogues);
    println!("Combat damage during dialogue: {}", report.combat_damage_during_dialogue.len());
    println!("Combat not halted post-surr:   {}", report.combat_not_halted_after_surrender.len());
    println!("Invariant probe failures:      {}", report.combat_probe_failures.len());
    println!();
    println!("--- SHARED RUNTIME INVARIANTS ---");
    println!("Engine problems:               {}", report.problems.len());
    println!("Dialog fade stucks:            {}", report.fade_stucks.len());
    println!("GUI state leaks:               {}", report.gui_state_leaks.len());
    println!("Non-transition stalls:         {}", report.stalls.len());

    let print_list = |title: &str, items: &[String], cap: usize| {
        if items.is_empty() {
            return;
        }
        println!("\n--- {title} ({}) ---", items.len());
        for s in items.iter().take(cap) {
            println!("  {s}");
        }
        if items.len() > cap {
            println!("  ... and {} more", items.len() - cap);
        }
    };

    print_list("INVARIANT PROBE FAILURES", &report.combat_probe_failures, 50);
    print_list("ENGINE PROBLEMS", &report.problems, 80);
    print_list("GUI STATE LEAKS", &report.gui_state_leaks, 60);
    print_list("POST-LOAD GUI STATE LEAKS", &report.loading_gui_state_leaks, 40);
    print_list("DIALOG FADE STUCKS", &report.fade_stucks, 40);
    print_list("CUTSCENE GLOBAL FADE STUCKS", &report.cutscene_global_fade_stucks, 40);
    print_list("CUTSCENE INPUT LOCKS", &report.cutscene_input_locks, 40);
    print_list("POST-LOAD BLACK SCREENS", &report.loading_black_screens, 40);
    print_list("POST-LOAD INPUT LOCKS", &report.loading_input_locks, 40);
    print_list("LOADING GUIBUSY BYPASSES", &report.loading_gui_busy_bypasses, 20);
    print_list("DIALOG_FADE_PANEL RESETS", &report.loading_dialog_fade_panel_resets, 20);
    print_list("LOADING MODULE FAILURES", &report.loading_load_failures, 40);
    print_list("LOADING MISSING DEST MODULES", &report.loading_missing_dest_module, 40);
    print_list("LOADING NO TRANSITION FIRED", &report.loading_no_transition_fired, 40);
    print_list("LOADING BAD WALKMESH", &report.loading_bad_walkmesh, 40);
    print_list("MISSING MOVIES", &report.movies_missing, 40);
    print_list("MIN1HP VIOLATIONS", &report.combat_min1hp_violations, 40);
    print_list("COMBAT DAMAGE DURING DIALOGUE", &report.combat_damage_during_dialogue, 40);
    print_list("COMBAT NOT HALTED AFTER SURRENDER", &report.combat_not_halted_after_surrender, 40);
    print_list("VOICE ERRORS", &report.voice_errors, 40);
    print_list("DLG STATIC BOUNDS ERRORS", &report.dlg_static_bounds_errors, 40);
    print_list("MISSING CAMERA MODELS", &report.dlg_missing_camera_models, 40);
    print_list("NON-TRANSITION STALLS", &report.stalls, 100);

    if !report.not_modelled.is_empty() {
        let mut ranked: Vec<(&String, &usize)> = report.not_modelled.iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        println!("\n--- TOP NOT_MODELLED ROUTINES/REASONS ({} unique) ---", ranked.len());
        for (k, v) in ranked.iter().take(40) {
            println!("  {:>7}  {k}", v);
        }
    }
    if !report.actions_not_modelled.is_empty() {
        println!("\n--- ACTIONS NOT MODELLED ---");
        for (k, v) in &report.actions_not_modelled {
            println!("  {:>7}  action {k:#x}", v);
        }
    }
    if !report.unplanned_actions.is_empty() {
        let mut ranked: Vec<(&String, &usize)> = report.unplanned_actions.iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        println!("\n--- TOP UNPLANNED ACTIONS ({} unique) ---", ranked.len());
        for (k, v) in ranked.iter().take(30) {
            println!("  {:>7}  {k}", v);
        }
    }

    let hard_failures = report.modules_failed
        + report.problems.len()
        + report.fade_stucks.len()
        + report.gui_state_leaks.len()
        + report.loading_gui_state_leaks.len()
        + report.loading_load_failures.len()
        + report.loading_gui_busy_bypasses.len()
        + report.loading_dialog_fade_panel_resets.len()
        + report.loading_black_screens.len()
        + report.loading_input_locks.len()
        + report.cutscene_global_fade_stucks.len()
        + report.cutscene_input_locks.len()
        + report.voice_errors.len()
        + report.combat_min1hp_violations.len()
        + report.combat_damage_during_dialogue.len()
        + report.combat_not_halted_after_surrender.len()
        + report.combat_probe_failures.len();

    if hard_failures > 0 {
        return Err(format!("audit-world found {hard_failures} hard failure(s) and {} stall(s)", report.stalls.len()));
    }
    Ok(())
}
