//! The script routines that reach the client, run by tsl-nwscript's `commands::presentation`
//! : the handler's pops and conditions are the
//! lift's; what it asks of the client or the server comes here as a [`Request`].
//!
//! The simulation has no client, so a request does what the server half does (the dialog state, the
//! custom tokens, a waypoint's map pin, a door closed, the store's markups, the module change flag
//! the movie lists) and is then kept for a viewer to take (`take_requests`): the screens, sounds and
//! effects redemption has built act on it, and what it has not (`redemption` logs it) is listed in
//! . The list is capped (a headless run that never takes them keeps the last
//! [`KEEP`]).

use std::collections::{HashMap, HashSet};

use tsl_nwscript::commands::presentation::{self as lift, Args, Presentation, Request};
use tsl_nwscript::commands::{INVALID, kind};
use tsl_nwscript::vm::Value;

use crate::area::Thing;
use crate::script::{Answer, Observer, Runner};

/// How many requests are kept for a viewer that does not take them.
pub const KEEP: usize = 4096;

/// What the routines left for the viewer and the server's part of them.
#[derive(Clone, Debug, Default)]
pub struct Presented {
    /// Requests since the viewer last took them, oldest first.
    pub requests: Vec<Request>,
    /// The in-game GUI's dialog state when each of `requests` was made, in the same order: the handlers that call
    /// the client in-process read it there and then (DisplayMessageBox's and DisplayDatapad's SetPausedByCombat
    /// PauseGame's).
    pub request_states: Vec<u32>,
    /// Objects whose rendering EnableRendering turned off.
    pub hidden: HashSet<u32>,
    /// SetAreaFogColor's packed colors, by area object.
    pub fog: HashMap<u32, u32>,
    /// StartNewModule's flag, the module and the waypoint
    /// it stored; a transition's second event sets them too (event_handlers.rs).
    /// MainLoop carries the change out (module_change.rs).
    pub move_to_module: u32,
    pub module: String,
    pub waypoint: String,
    /// : a module change in progress (StartNewModule sets it, LoadModuleFinish clears it:
    /// the next module's server starts with it 0).
    pub module_change: u32,
    /// The module change's decisions, one line each (module_change.rs), for a viewer to print.
    pub log: Vec<String>,
    /// The modules DoModuleEnterSaveCleanup removed the state of (lower case): kept the
    /// leaving module's state before the cleanup ran, so the move drops it again once it has kept it
    /// (`Server::enter_module_from`).
    pub dropped_on_enter: Vec<String>,
    /// SetAreaTransitionBMP's pictures, by id.
    pub transition_bmp: HashMap<i32, String>,
    /// PauseGame's last value (CClientExoApp::SetPausedByCombat).
    pub paused: i32,
    pub tutorials: Vec<TutorialAsked>,
    /// The play-sound action's messages since the viewer last took them (`take_sounds`): (the object that plays it, the
    /// sound's name), each sent to a player in reach.
    pub sounds: Vec<(u32, Vec<u8>)>,
    /// StartNewModule called the in-game GUI's CloseDialog since the viewer last took it
    /// (`take_close_dialog`): it does so before it looks for the module, so a change that finds none asks it too.
    pub close_dialog_asked: bool,
    /// What the sound objects' setters sent the client since the viewer last took it (`take_sound_traffic`).
    pub sound_traffic: Vec<SoundTraffic>,
    /// The trap triggers a door's or placeable's handler deleted since the viewer last took them
    /// (`take_trap_triggers_deleted`).
    pub trap_triggers_deleted: Vec<TrapTriggerDeleted>,
    /// True while endgame or scripted credits are actively playing (IsCreditSequenceInProgress).
    pub credits_in_progress: bool,
    /// Battle Circle forfeit flags set by `SetForfeitConditions`.
    pub forfeit_conditions: i32,
    /// Most recent Battle Circle violation code for `GetLastForfeitViolation`.
    pub last_forfeit_violation: i32,
    /// Set by `DisableMap(nFlag)` (e.g. Nar Shaddaa Jekk'Jekk Tarr 305nar).
    pub map_disabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrapTriggerDeleted {
    pub trigger: u32,
    /// SetFadeOutTime's value: the 'D' record's BYTE.
    pub mode: u32,
    /// The trigger's trap type.
    pub trap_type: u8,
    /// The trigger's position.
    pub position: [f32; 3],
}

/// A trap trigger's deletion kept for the viewer (capped at [`KEEP`]).
pub fn trap_trigger_deleted(r: &mut Runner, d: TrapTriggerDeleted) {
    let list = &mut r.server.presentation.trap_triggers_deleted;
    if list.len() >= KEEP {
        list.remove(0);
    }
    list.push(d);
}

/// The trap triggers deleted since the last call.
pub fn take_trap_triggers_deleted(r: &mut Runner) -> Vec<TrapTriggerDeleted> {
    std::mem::take(&mut r.server.presentation.trap_triggers_deleted)
}

/// One line in the presentation log about a trap.
pub fn traps_log(r: &mut Runner, line: String) {
    let log = &mut r.server.presentation.log;
    if log.len() >= crate::module_change::KEEP {
        log.remove(0);
    }
    log.push(format!("traps: {line}"));
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SoundTraffic {
    /// SendServerToPlayerMessage of a writer's frame ('P', major, minor, body).
    Frame(Vec<u8>),
    FadeAndStop { sound: u32, argument: u32 },
    Volume { sound: u32, volume: u32 },
    PitchVariance { sound: u32, bits: u32 },
    FixedVariance { sound: u32, bits: u32 },
}

/// The simulation's one client as a sound object's setters see it: the player (its creature in the area) on the player
/// list, the frames and the client calls kept for the viewer. (does the client have the sound object) is
/// answered yes: the viewer, which holds the client's sound objects, says when it has none.
pub struct SoundClients<'a> {
    /// The player's creature and its area's id (None: no player creature in an area: the list is empty).
    pub player: Option<(u32, u32)>,
    pub sound: u32,
    pub out: &'a mut Vec<SoundTraffic>,
}

impl SoundClients<'_> {
    fn keep(&mut self, t: SoundTraffic) {
        if self.out.len() >= KEEP {
            self.out.remove(0);
        }
        self.out.push(t);
    }
}

impl tsl_world::area_objects_life::Players for SoundClients<'_> {
    fn sws_message(&mut self) -> bool {
        true
    }
    fn player_list(&mut self) -> Option<Vec<tsl_world::area_objects_life::Player>> {
        Some(self.player.iter().map(|&(id, area)| tsl_world::area_objects_life::Player { id, creature: true, area: Some(tsl_world::ObjectId(area)) }).collect())
    }
    fn send(&mut self, _player: u32, frame: Vec<u8>) {
        self.keep(SoundTraffic::Frame(frame));
    }
}

impl tsl_world::area_objects_life::ClientSound for SoundClients<'_> {
    fn client_sound(&mut self) -> bool {
        true
    }
    fn client_fade_and_stop(&mut self, argument: u32) {
        let sound = self.sound;
        self.keep(SoundTraffic::FadeAndStop { sound, argument });
    }
    fn client_volume(&mut self, volume: u32) {
        let sound = self.sound;
        self.keep(SoundTraffic::Volume { sound, volume });
    }
    fn client_pitch_variance(&mut self, bits: u32) {
        let sound = self.sound;
        self.keep(SoundTraffic::PitchVariance { sound, bits });
    }
    fn client_fixed_variance(&mut self, bits: u32) {
        let sound = self.sound;
        self.keep(SoundTraffic::FixedVariance { sound, bits });
    }
}

/// The sound objects' client traffic since the last call.
pub fn take_sound_traffic(r: &mut Runner) -> Vec<SoundTraffic> {
    std::mem::take(&mut r.server.presentation.sound_traffic)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TutorialAsked {
    /// The int the script passed.
    pub number: i32,
    /// CGuiInGame (the dialog state) at the call.
    pub dialog_state: u32,
}

/// Pushes a presentation request directly from engine subsystems (e.g. battle music from
/// creature excitement timers) while keeping `requests` and `request_states` in lockstep.
pub fn push_request(runner: &mut Runner, request: Request) {
    let state = runner.server.dialogue.gui_state;
    let p = &mut runner.server.presentation;
    if p.requests.len() >= KEEP {
        p.requests.remove(0);
        if !p.request_states.is_empty() {
            p.request_states.remove(0);
        }
    }
    p.requests.push(request);
    p.request_states.push(state);
}

/// The play-sound action's 9/7 message to `player`: kept for the
/// viewer (the simulation's one client).
pub fn sound_message(r: &mut Runner, _player: u32, id: u32, sound: Vec<u8>) {
    let list = &mut r.server.presentation.sounds;
    if list.len() >= KEEP {
        list.remove(0);
    }
    list.push((id, sound));
}

/// StartNewModule's CloseDialog asked since the last call (`Presented::close_dialog_asked`), for the viewer's window.
pub fn take_close_dialog(r: &mut Runner) -> bool {
    std::mem::take(&mut r.server.presentation.close_dialog_asked)
}

/// The play-sound messages since the last call.
pub fn take_sounds(r: &mut Runner) -> Vec<(u32, Vec<u8>)> {
    std::mem::take(&mut r.server.presentation.sounds)
}

/// The tutorial windows asked for since the last call.
pub fn take_tutorials(r: &mut Runner) -> Vec<TutorialAsked> {
    std::mem::take(&mut r.server.presentation.tutorials)
}

/// A line for a viewer's log when redemption has neither a screen nor an effect for the request (the
/// ones whose server half is all there is, and the screens and movies it plays, give None).
pub fn unshown(request: &Request) -> Option<String> {
    match request {
        Request::GalaxyMap { .. }
        | Request::UpgradeScreen { .. }
        | Request::ChemicalScreen { .. }
        | Request::OpenStore { .. }
        | Request::PlayMovie { .. }
        | Request::QueueMovie { .. }
        | Request::PlayMovieQueue { .. }
        | Request::ClearInputEvents
        | Request::ResetDriveAcceleration
        | Request::SoundEngineMode { .. }
        | Request::HideLoadScreen
        | Request::GlobalDialogState { .. }
        | Request::CustomToken { .. }
        | Request::StartNewModule { .. }
        | Request::StartGlobalFade
        | Request::MapPinEnabled { .. }
        | Request::DoorClosed { .. }
        | Request::VideoEffect { .. }
        | Request::VideoEffectOff
        | Request::TutorialWindow { .. }
        | Request::MessageBox { .. }
        | Request::Datapad { .. }
        | Request::Rendering { .. }
        | Request::LockOrientationInDialog { .. }
        | Request::LockHeadFollowInDialog { .. }
        | Request::OverlayAnimation { .. }
        | Request::PlaySoundAction { .. }
        | Request::OneLiner { .. }
        | Request::RevealWholeMap
        | Request::RevealMapPoint { .. }
        | Request::EndGame { .. }
        | Request::CreditSequence { .. } => None,
        other => Some(format!("presentation request, no screen or effect in redemption yet: {other:?}")),
    }
}

/// An area sound's switch a script made (the music, the battle music, the ambience on or off).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AreaSwitch {
    Music(bool),
    Battle(bool),
    Ambience(bool),
}

/// The request as a switch of the area's sound, for a viewer with the audio model (tsl-audio's
/// `AmbientSound`): MusicBackgroundPlay/Stop, MusicBattlePlay/Stop, AmbientSoundPlay/Stop. The other
/// area sound calls (the tracks, the delay, the volumes) have no model call yet.
pub fn area_switch(request: &Request) -> Option<AreaSwitch> {
    use tsl_nwscript::commands::presentation::{AmbientOp, MusicOp};
    Some(match request {
        Request::Music { op: MusicOp::BackgroundPlaying(on), .. } => AreaSwitch::Music(*on),
        Request::Music { op: MusicOp::BattlePlaying(on), .. } => AreaSwitch::Battle(*on),
        Request::Ambient { op: AmbientOp::Playing(on), .. } => AreaSwitch::Ambience(*on),
        _ => return None,
    })
}

/// The requests since the last call.
pub fn take_requests(r: &mut Runner) -> Vec<Request> {
    r.server.presentation.request_states.clear();
    std::mem::take(&mut r.server.presentation.requests)
}

/// The requests since the last call, each with the in-game GUI's dialog state at the call.
pub fn take_requests_with_dialog_state(r: &mut Runner) -> Vec<(Request, u32)> {
    let p = &mut r.server.presentation;
    let states = std::mem::take(&mut p.request_states);
    let requests = std::mem::take(&mut p.requests);
    let at = |i: usize| states.get(i).copied().unwrap_or(0);
    requests.into_iter().enumerate().map(|(i, q)| (q, at(i))).collect()
}

#[cfg(test)]
fn name_of(routine: u16) -> &'static str {
    tsl_nwscript::routine_names::NAMES.get(routine as usize).copied().unwrap_or("")
}

/// The routine number of an engine function's name.
pub fn routine_of(name: &str) -> Option<u16> {
    static TABLE: std::sync::OnceLock<HashMap<&'static str, u16>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| tsl_nwscript::routine_names::NAMES.iter().enumerate().map(|(i, &n)| (n, i as u16)).collect()).get(name).copied()
}

/// The routines this module answers by name (the others are the other modules').
fn mine(routine: u16) -> bool {
    // SoundObjectFadeAndStop is script_misc's (it keeps the sound object's flag); the
    // conversations' lifts run from dialogue.rs (their own environments). OpenStore (items.rs)
    // and SpeakOneLinerConversation (barks.rs) come here through `run` from their modules.
    lift::handler_of(routine).is_some() && !matches!(routine, 204 | 255 | 745)
}

/// The script routines of the lift, for the host: None for any other.
pub fn answer(runner: &mut Runner, observer: &mut dyn Observer, me: u32, name: &str, a: &[Value]) -> Option<Answer> {
    let routine = routine_of(name)?;
    if !mine(routine) {
        return None;
    }
    Some(run(runner, observer, me, routine, a))
}

/// Run the lift's handler of `routine` for `me` with the arguments `a`.
pub fn run(runner: &mut Runner, observer: &mut dyn Observer, me: u32, routine: u16, a: &[Value]) -> Answer {
    let done = {
        let mut env = Env { runner: &mut *runner, observer: &mut *observer, me };
        lift::run(routine, a.len() as i32, &mut Args::new(a), &mut env)
    };
    let Some(done) = done else { return Answer::NotModelled("not a routine of the presentation lift") };
    if done.code != 0 {
        // StartCreditSequence's NWScript prototype passes only 1 int (`int nDisableControl`),
        // whereas the engine's handler pops a second trailing string from the stack frame below.
        // Emit Request::CreditSequence cleanly on 1-arg calls so scripts can roll credits.
        if routine == 518
            && let Some(Value::Int(flag)) = a.first()
        {
            let text = match a.get(1) {
                Some(Value::String(s)) => s.clone(),
                _ => String::new(),
            };
            let c = if *flag != 0 { -1.0 } else { 0.0 };
            let req = Request::CreditSequence { color: [c, c, c], text };
            let mut env = Env { runner: &mut *runner, observer: &mut *observer, me };
            env.request(req);
            return Answer::Push(Vec::new());
        }
        return Answer::Fail(done.code);
    }
    Answer::Push(done.push.into_iter().collect())
}

struct Env<'a> {
    runner: &'a mut Runner,
    #[allow(dead_code)]
    observer: &'a mut dyn Observer,
    me: u32,
}

impl Env<'_> {
    fn thing(&self, id: u32) -> Option<&Thing> {
        self.runner.thing(id)
    }
}

impl Presentation for Env<'_> {
    fn caller(&mut self) -> Option<u32> {
        self.runner.object_kind(self.me).map(|_| self.me)
    }
    fn caller_raw(&mut self) -> u32 {
        self.me
    }
    fn area_exists(&mut self, object: u32) -> bool {
        self.runner.object_kind(object) == Some(kind::AREA)
    }
    /// GetGameObject, then AsSWSObject and its : the module and an area are game objects but no
    /// CSWSObject, so their AsSWSObject is null
    /// and PlaySound queues nothing on them.
    fn takes_commands(&mut self, object: u32) -> bool {
        matches!(self.runner.object_kind(object), Some(k) if k != kind::MODULE && k != kind::AREA) && self.runner.commandable(object)
    }
    fn sound_object(&mut self, object: u32) -> bool {
        matches!(self.thing(object), Some(Thing::Sound(_)))
    }
    fn strref_sound_length(&mut self, strref: i32) -> Option<f32> {
        let talk = crate::dialogue::talk_table(self.runner)?;
        Some(talk.sound_length(strref as u32))
    }
    fn movie_playing(&mut self) -> i32 {
        self.runner.server.movies.is_playing() as i32
    }
    fn rumble(&mut self, _start: bool, _pattern: i32) -> i32 {
        // Assumed, not read from the engine: no controller to rumble, so 0 ( answers 1 for a
        // pattern index inside the table it holds; how that table is filled was not read).
        0
    }
    fn player_area(&mut self) -> bool {
        let pc = crate::dialogue::player_creature(self.runner);
        self.runner.creature_of(pc).is_some()
    }
    fn client_object(&mut self, object: u32) -> bool {
        object != INVALID && object == self.runner.server.party.controlled_creature()
    }
    fn waypoint_with_note(&mut self, object: u32) -> bool {
        matches!(self.thing(object), Some(Thing::Waypoint(w)) if w.has_map_note != 0)
    }
    fn module_map(&mut self) -> bool {
        self.runner.server.area.is_some()
    }
    fn rendering_hidden(&mut self, object: u32) -> Option<bool> {
        self.thing(object)?;
        Some(self.runner.server.presentation.hidden.contains(&object))
    }
    fn creature_with_client(&mut self, object: u32) -> Option<bool> {
        self.runner.creature_of(object).map(|_| true)
    }
    fn client_weather(&mut self) -> bool {
        self.runner.server.area.is_some()
    }
    fn message_panel(&mut self, _datapad: bool) -> bool {
        true
    }
    fn game_object(&mut self, object: u32) -> bool {
        self.runner.object_kind(object).is_some()
    }
    fn level_up_gui(&mut self) -> i32 {
        // opens the level up panel (1) whenever the in-game GUI has its player.
        let open = crate::dialogue::player_creature(self.runner) != INVALID;
        if open {
            self.request(Request::LevelUpGui);
        }
        open as i32
    }
    fn live_alias(&mut self, _n: i32) -> bool {
        false
    }
    fn last_conversation(&mut self) -> String {
        self.runner.server.dialogue.last_conversation.iter().map(|&b| b as char).collect()
    }
    fn door(&mut self, object: u32) -> bool {
        matches!(self.thing(object), Some(Thing::Door(_)))
    }
    fn store(&mut self, object: u32) -> bool {
        matches!(self.thing(object), Some(Thing::Store(_)))
    }
    fn speaker(&mut self, object: u32) -> bool {
        self.runner.server.area.as_ref().and_then(|a| a.get(tsl_world::ObjectId(object))).is_some()
    }
    fn gui_busy(&mut self) -> bool {
        self.runner.server.dialogue.gui_state != 0
    }

    fn request(&mut self, request: Request) {
        // Defense-in-depth Visas `853NIH` pre-Telos guard: if any script attempts to jump to
        // `853NIH` before the player has arrived on Telos, suppress the transition and keep
        // `000_Event_Movie` / `003EBO_VISAS_ARRIVES` unset so it triggers cleanly on Telos.
        if let Request::StartNewModule { module, .. } = &request
            && module.eq_ignore_ascii_case("853nih")
            && !crate::load::has_arrived_on_telos(self.runner)
        {
            tsl_nwscript::commands::globals::set_value_number(
                &mut self.runner.server.globals,
                b"000_Event_Movie",
                0,
            );
            tsl_nwscript::commands::globals::set_value_boolean(
                &mut self.runner.server.globals,
                b"003EBO_VISAS_ARRIVES",
                0,
            );
            crate::module_change::note(
                self.runner,
                "visas-gate: suppressed premature StartNewModule(\"853NIH\") before Telos arrival".into(),
            );
            return;
        }
        // Entry #77 ("All Roads Lead to Telos"): under TSF Docking Embargo (`PR_REP_TSF <= -25`),
        // deny normal Docking Module 126 arrival from `003ebo` and route through Czerka Mod 063,
        // Ithorian Mod 118, or Exchange Undercity Mod 099 (zero softlock).
        if let Request::StartNewModule { module, .. } = &request
            && crate::cut_the_threads::intercept_telos_embargo_transition(self.runner, module)
        {
            return;
        }
        // The dialog state as the handler meets it (before the request's own server half, which may write it).
        let state = self.runner.server.dialogue.gui_state;
        apply(&mut *self.runner, &mut *self.observer, self.me, &request);
        let p = &mut self.runner.server.presentation;
        if p.requests.len() >= KEEP {
            p.requests.remove(0);
            if !p.request_states.is_empty() {
                p.request_states.remove(0);
            }
        }
        p.requests.push(request);
        p.request_states.push(state);
    }
}

/// The server's half of a request.
fn apply(runner: &mut Runner, observer: &mut dyn Observer, me: u32, request: &Request) {
    let game = runner.server.game.clone();
    match request {
        Request::PlayMovie { name, streaming_music } => {
            runner.server.movies.play_movie(&game, name, *streaming_music);
        }
        Request::QueueMovie { name, flag } => {
            let s = &mut runner.server;
            s.movies.queue_movie(&game, name, *flag != 0);
            // : the game-complete count goes to its global.
            if name.eq_ignore_ascii_case("malmov12") || name.eq_ignore_ascii_case("malmov14") {
                let count = i32::from(s.movies.game_complete);
                s.globals.set(b"GBL_GAME_COMPLETE", tsl_nwscript::commands::globals::Kind::Number, count);
            }
        }
        Request::PlayMovieQueue { allow_skips } => runner.server.movies.play_queue(*allow_skips != 0),
        Request::GlobalDialogState { state } => {
            let who = format!("a script's SetGlobalDialogState run by {}", crate::dialogue_start::describe(runner, me));
            crate::dialogue::set_gui_state(runner, *state as u32, who);
        }
        Request::CustomToken { number, text } => {
            let bytes: Vec<u8> = text.chars().map(|c| c as u32 as u8).collect();
            runner.server.tokens.script_set_custom(*number, &bytes);
        }
        Request::GalaxyMap { planet } => runner.server.client_galaxy_maps.push(*planet),
        Request::UpgradeScreen { item, character, no_creation, no_upgrade, background } => {
            runner.server.client_upgrades.push(crate::workbench::UpgradeOpen {
                item: *item,
                character: *character,
                no_creation: *no_creation != 0,
                no_upgrade: *no_upgrade != 0,
                background: background.clone(),
            });
        }
        Request::ChemicalScreen { character } => runner.server.client_chemicals.push(*character),
        Request::MapPinEnabled { waypoint, enabled } => {
            if let Some(Thing::Waypoint(w)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(*waypoint))) {
                w.map_note_enabled = *enabled as u32;
            }
        }
        Request::Rendering { object, hidden } => {
            let set = &mut runner.server.presentation.hidden;
            if *hidden {
                set.insert(*object);
            } else {
                set.remove(object);
            }
            if let Some(Thing::Creature(c)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(*object))) {
                c.data.will_not_render = u32::from(*hidden);
            }
        }
        Request::LockOrientationInDialog { object, lock } => {
            if let Some(q) = runner.server.dialogue.gui_feed.as_mut() {
                q.push_back(crate::dialogue::GuiArrival::LockDialog { head: false, object: *object, lock: *lock });
            }
        }
        Request::LockHeadFollowInDialog { object, lock } => {
            if let Some(q) = runner.server.dialogue.gui_feed.as_mut() {
                q.push_back(crate::dialogue::GuiArrival::LockDialog { head: true, object: *object, lock: *lock });
            }
        }
        Request::VideoEffect { effect } => {
            if let Some(q) = runner.server.dialogue.gui_feed.as_mut() {
                q.push_back(crate::dialogue::GuiArrival::VideoEffect(Some(*effect)));
            }
        }
        Request::VideoEffectOff => {
            if let Some(q) = runner.server.dialogue.gui_feed.as_mut() {
                q.push_back(crate::dialogue::GuiArrival::VideoEffect(None));
            }
        }
        Request::AreaFogColor { area, packed, .. } => {
            runner.server.presentation.fog.insert(*area, *packed);
        }
        Request::AreaTransitionBmp { id, bmp, .. } => {
            runner.server.presentation.transition_bmp.insert(*id, bmp.clone());
        }
        Request::Paused { paused } => runner.server.presentation.paused = *paused,
        Request::PlaySoundAction { caller, sound } => {
            // : CSWSObject::AddAction(0x17, 0xffff, 4, the sound's name): the play-sound action
            // sends it to the players in reach when it runs.
            let name: Vec<u8> = sound.chars().map(|c| c as u32 as u8).collect();
            runner.queue_mut(*caller).add(0x17, tsl_nwscript::commands::actions::GROUP_NEW, vec![crate::actions::Param::String(name)]);
        }
        Request::Datapad { placeable } => {
            if runner.object_kind(*placeable).is_some() {
                use tsl_nwscript::commands::{globals, locals};
                locals::set(&mut runner.server.state_mut(*placeable).locals, 0x5e, 1, globals::Kind::Boolean);
            }
        }
        Request::TutorialWindow { number } => {
            let dialog_state = runner.server.dialogue.gui_state;
            let list = &mut runner.server.presentation.tutorials;
            if list.len() >= KEEP {
                list.remove(0);
            }
            list.push(TutorialAsked { number: *number, dialog_state });
        }
        Request::OneLiner { caller, resref, target } => {
            let bytes: Vec<u8> = resref.chars().map(|c| c as u32 as u8).collect();
            crate::barks::speak_one_liner(runner, observer, *caller, &bytes, *target);
        }
        Request::OpenStore { store, player, markup, markdown } => {
            let mut world = crate::items::SimItems::new(runner);
            tsl_items::store::open_store(&mut world, *store, *player, *markup, *markdown);
        }
        Request::StartNewModule { module, waypoint, movies } => {
            let p = &mut runner.server.presentation;
            p.move_to_module = 1;
            p.module = module.clone();
            p.waypoint = waypoint.clone();
            let names: Vec<&str> = movies.iter().map(String::as_str).collect();
            runner.server.movies.add_load_movies(&game, &names);
            let listed = runner.server.movies.load.clone();
            let caller = me;
            crate::module_change::note(runner, format!("the script's StartNewModule({module:?}, {waypoint:?}, movies {movies:?}) from {caller:#x}: 1, the load movies listed {listed:?}"));
        }
        Request::StartGlobalFade => {
            // StartNewModule's with a conversation or a fade up: CGuiInGame::
            // StartGlobalFade(0, 0, 0, black), the screen black at once until the module changes.
            let crate::server::Server { cutscene, clock, .. } = &mut runner.server;
            cutscene.start_global_fade(clock, 0, 0.0, 0.0, [0.0; 3]);
            crate::module_change::note(runner, "StartNewModule's fade: StartGlobalFade(0, 0, 0, black) (a conversation or a fade was up)".into());
        }
        Request::DoorClosed { door } => {
            if let Some(Thing::Door(d)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(*door))) {
                d.set_open_state(0, false);
            }
        }
        Request::EndGame { .. } | Request::CreditSequence { .. } => {
            runner.server.presentation.credits_in_progress = true;
        }
        // The rest are the client's alone: kept for a viewer.
        _ => {
            let _ = me;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_presentation_routine_has_a_name_in_the_registry() {
        for h in lift::HANDLERS {
            for &r in h.routines {
                assert!(!name_of(r).is_empty(), "{}", h.name);
                assert_eq!(routine_of(name_of(r)), Some(r));
            }
        }
    }

    #[test]
    fn the_area_sounds_switches_map_to_the_models_calls() {
        use tsl_nwscript::commands::presentation::{AmbientOp, MusicOp};
        let m = |op| Request::Music { area: 1, op };
        assert_eq!(area_switch(&m(MusicOp::BackgroundPlaying(false))), Some(AreaSwitch::Music(false)));
        assert_eq!(area_switch(&m(MusicOp::BattlePlaying(true))), Some(AreaSwitch::Battle(true)));
        assert_eq!(area_switch(&Request::Ambient { area: 1, op: AmbientOp::Playing(true) }), Some(AreaSwitch::Ambience(true)));
        assert_eq!(area_switch(&m(MusicOp::BackgroundDelay(5))), None);
        assert!(unshown(&m(MusicOp::BackgroundDelay(5))).is_some());
        assert_eq!(unshown(&Request::RevealWholeMap), None);
        assert_eq!(unshown(&Request::RevealMapPoint { point: [1.0, 2.0, 0.0], radius: 5 }), None);
        assert_eq!(unshown(&Request::LockOrientationInDialog { object: 1, lock: 1 }), None);
        assert_eq!(unshown(&Request::LockHeadFollowInDialog { object: 1, lock: 1 }), None);
        assert_eq!(crate::dialogue::GuiArrival::LockDialog { head: false, object: 1, lock: 1 }.conversation(), None);
    }
}
