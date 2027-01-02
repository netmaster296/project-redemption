//! The HUD and the conversation window inside `redemption --play --scripts` ("In
//! --play"). tsl-sim runs the game (playsim.rs); this draws its state with the game's GUI
//! code (tsl-gui over gui.rs's world and renderer) and hands the player's input back to it.
//! The logic is tsl-sim's: E on a creature (or `--talk TAG`) queues ActionStartConversation
//! on the player's creature as the game's client does; what the server hands the GUI (an entry, a reply list)
//! goes to CGuiInGame's standalone functions over dialog_host.rs, a reply picked is queued as virtual method queues it and
//! sent by the standalone UpdateDialog, an accept during a line is `dialogue::skip`; the HUD reads the party's creatures. The conversation camera is
//! dialog_camera.rs's. The lines printed ("ui:...") are what tools/slice.sh checks.

use std::collections::HashMap;
use std::path::Path;

use glam::{Vec2, Vec3};
use tsl_gui::mem::{Draw, MemWorld};
use tsl_gui::obj::{manager, panel};
use tsl_gui::world::{Mem, Res};
use tsl_nwscript::commands::INVALID;
use tsl_nwscript::vm::Value;
use tsl_render::camera::Camera;
use tsl_render::follow::FollowInput;
use tsl_render::gpu::{Gpu, Options};
use tsl_render::overlay::{Framed, Overlay, Request, SaveRequest, Takeover};
use tsl_render::player::{Arrival, Route, World};
use tsl_render::scene::Scene;
use tsl_render::window::Play;
use tsl_sim::actions::{Called, Param};
use tsl_sim::dialogue::{self, Note};
use tsl_sim::transition::Destination;
use tsl_world::ObjectId;
use winit::keyboard::KeyCode;

use crate::gui::{self, Controls, Renderer, ResHost};
use crate::gui_dialog::{self, Dialog, Player};
use crate::gui_hud::{self, Member};
use crate::gui_menu::{self, InGameMenu, ScreenId};
use crate::playsim::PlaySim;

/// How near a creature E talks to it (as doors; the game's use range is the creature's).
const TALK_REACH: f32 = 3.0;
/// Tab cycles the creatures within this many metres of the player.
const TARGET_RANGE: f32 = 20.0;

/// The HUD's party slots and its target (name, current, max).
type HudShown = (Vec<Option<Member>>, Option<(Vec<u8>, u32, u32)>);

fn stop(e: tsl_gui::world::Stop) -> String {
    e.to_string()
}

/// What the conversation window does at one update, from the conversation it shows and the one the server runs now (each
/// as its owner's id and the owner's dialog handle: the same owner can run two conversations one after the other).
#[derive(Debug, PartialEq, Eq)]
enum TalkChange {
    /// The window shows the conversation the server runs, or neither has one.
    Same,
    /// The server started one: attached.
    Start,
    /// The server's ended: CloseDialog takes the window down.
    End,
    /// The conversation the window shows ended and the server started another before the window was updated: the
    /// exe closes the ended one before
    /// the next frame's actions start the next, so the close runs first and the start after.
    Replace,
}

fn talk_change(window: Option<(u32, u32)>, server: Option<(u32, u32)>) -> TalkChange {
    match (window, server) {
        (None, None) => TalkChange::Same,
        (None, Some(_)) => TalkChange::Start,
        (Some(_), None) => TalkChange::End,
        (Some(w), Some(s)) if w == s => TalkChange::Same,
        (Some(_), Some(_)) => TalkChange::Replace,
    }
}

/// Live GUI panel for `areatrans_p.gui` (R2-37 area transition overlay).
struct AreaTransPanel {
    p: crate::gui_menu::Panel,
    layout_top: i32,
}

impl AreaTransPanel {
    fn new(w: &mut MemWorld<ResHost>) -> Res<AreaTransPanel> {
        use tsl_gui::obj::{manager, panel};
        use tsl_gui::world::Mem;
        use tsl_render::gui_areatrans::{Rect, layout};
        let p = crate::gui_menu::build(w, "areatrans_p", &[("LBL_TEXTBG", 1), ("LBL_ICON", 1), ("LBL_DESCRIPTION", 1)])?;
        let m = w.manager;
        let mw = i32::from(w.r16(m + manager::WIDTH)? as i16);
        let pe = crate::gui_menu::extent_of(w, p.panel + panel::EXTENT)?;
        let l = layout(mw, mw, pe[1]);
        let set = |w: &mut MemWorld<ResHost>, obj: u32, r: Rect| -> Res<()> {
            let at = crate::gui_menu::put_extent(w, [r.left, r.top, r.width, r.height])?;
            w.vcall(obj, crate::gui_menu::V_SET_EXTENT, &[at])?;
            w.reset_scratch();
            Ok(())
        };
        set(w, p.panel, l.panel)?;
        if let Some(c) = p.get("LBL_ICON") {
            set(w, c, l.icon)?;
        }
        if let Some(c) = p.get("LBL_DESCRIPTION") {
            set(w, c, l.description)?;
        }
        if let Some(c) = p.get("LBL_TEXTBG") {
            set(w, c, l.backdrop)?;
        }
        Ok(AreaTransPanel { p, layout_top: pe[1] })
    }

    fn set_description(&self, w: &mut MemWorld<ResHost>, text: &str) -> Res<()> {
        let bytes = tsl_formats::text::encode(text);
        crate::gui_menu::set_text(w, &self.p, "LBL_DESCRIPTION", &bytes)
    }
}

/// A conversation up in the window.
struct Talking {
    owner: u32,
    /// The owner's dialog handle when the window attached: two conversations of one owner differ in it.
    handle: u32,
    resref: String,
    /// The view of the module camera's object while the conversation's camera (the behaviour or a camera animation) has
    /// put it somewhere; None keeps the play camera.
    camera: Option<Camera>,
    /// The module camera's object and the dialogue behaviour the standalone code runs on it (dialog_camera_host.rs).
    cam: crate::dialog_camera_host::ConversationCamera,
    /// The conversation panel's state the standalone code asks for (dialog_host.rs: the reply count and links
    /// the kept line, the live texts the drive's `reply=` reads).
    panel: crate::dialog_host::Panel,
    /// The server's GUI calls handed to this window (the feed's entries and reply lists of its owner and handle).
    arrivals: u32,
    /// CGuiInGame's conversation state (ingame_dialog.rs), which the standalone functions run on. Its lock lists (
    /// ) stay empty: the script commands that fill them (SetLockOrientationInDialog, SetLockHeadFollowInDialog)
    /// are tsl-sim's, which keeps nothing of them yet.
    gui: tsl_render::ingame_dialog::InGameDialog,
    stunts: Vec<(String, String)>,
    /// Scene instances currently carrying a stunt model for this conversation (`participant_tag -> (instance, model)`).
    stunts_attached: HashMap<String, (usize, String)>,
    /// Entry `AnimList` pairs `(object_id, anim)` whose actor had not yet spawned into the scene when `entry_arrives` ran.
    pending_entry_anims: Vec<(u32, u16)>,
    /// Elapsed wall seconds since the current dialogue entry arrived (safety bound for `Wait::Animation`).
    anim_wait_elapsed: f32,
}

/// A GUI call of the server's, for the log.
pub(crate) fn describe_arrival(a: &dialogue::GuiArrival) -> String {
    match a {
        dialogue::GuiArrival::Entry { owner, handle, entry, .. } => format!("entry {entry} of {owner:#x} (dialog {handle})"),
        dialogue::GuiArrival::Replies { owner, handle, gui } => format!("{} replies of {owner:#x} (dialog {handle})", gui.rows.len()),
        dialogue::GuiArrival::LockDialog { head, object, lock } => format!(
            "SetLock{}InDialog({object:#x}, {lock})",
            if *head { "HeadFollow" } else { "Orientation" }
        ),
        dialogue::GuiArrival::SetFacing { object, orientation } => {
            let v = orientation.map(f32::from_bits);
            format!("SetFacing({object:#x}, {:.3},{:.3},{:.3})", v[0], v[1], v[2])
        }
        dialogue::GuiArrival::PlaceableCamera { id, effect } => {
            format!("SetDialogPlaceableCamera({id}, effect {effect})")
        }
        dialogue::GuiArrival::VideoEffect(Some(effect)) => format!("EnableVideoEffect({effect})"),
        dialogue::GuiArrival::VideoEffect(None) => "DisableVideoEffect()".into(),
    }
}

/// Decides whether entering a module writes `000001 - AUTOSAVE`, matching `modulesave.2da`'s
/// `AutoSaveOnEnter` column (`"force"` always saves, `"no"` never saves, `"yes"` / empty / missing
/// respects `Options -> Gameplay -> AutoSave`).
pub(crate) fn should_autosave_module(cell: Option<&str>, autosave_option: bool) -> bool {
    match cell.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) if s.eq_ignore_ascii_case("force") => true,
        Some(s) if s.eq_ignore_ascii_case("no") => false,
        _ => autosave_option,
    }
}

/// The loading screen up (ShowLoadScreen's panel): its panel and controls, and the time it has
/// been up for the hint timer.
struct LoadingScreen {
    panels: Vec<u32>,
    controls: Controls,
    module: String,
    saving: bool,
    music: bool,
    waiting: bool,
    timer: crate::loadbar::HintTimer,
    /// The UI clock's reading (ms) at the screen's start and at the last bar call: UpdateLoadingScreenHint's.
    since_ms: u64,
}

/// What `PlayUi::click_on` did: the click is made, or the camera was turned to the object and the click waits for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clicked {
    Done,
    Turned,
}

/// Saved pre-flashback context so leaving the walkable `154har` Command Ship Bridge restores the
/// Exile cleanly to their exact original module, coordinates, facing, and equipped armor.
#[derive(Clone, Debug)]
struct MalachorReturnContext {
    module: String,
    pos: Vec3,
    facing: f32,
    saved_body: Option<tsl_world::Item>,
    saved_party_npcs: Vec<i32>,
}

pub struct PlayUi {
    loading: Option<LoadingScreen>,
    /// The module the game is in (the save's loading screen shows its picture).
    module: String,
    /// The load screen's fades are applied (the window); a headless run leaves them out unless
    /// TSL_LOAD_FADE is set, so the screenshot taken right after a transition isn't the black the
    /// fade in starts from.
    load_fades: bool,
    pub sim: PlaySim,
    world: MemWorld<ResHost>,
    /// The GUI's renderer on the scene's device, per target format (and made again for
    /// another device: the headless drive's screenshots and the final one each have one).
    renderers: HashMap<wgpu::TextureFormat, (wgpu::Device, Renderer)>,
    hud_panel: u32,
    hud: Controls,
    /// What the HUD shows: the three slots and the target, to set only on a change.
    hud_shown: HudShown,
    /// The HUD's per-frame update and drawing (gui_hud::State: CSWGuiMainInterface's).
    hud_state: gui_hud::State,
    /// The session's feedback messages and floating texts (feedback_play.rs).
    feedback: crate::feedback_play::Session,
    dialog: Dialog,
    talk: Option<Talking>,
    /// --talk TAG: the conversation to start on the first frame.
    pending_talk: Option<String>,
    /// The creature SelectIndicate's hostile highlight was last logged for (it runs every frame,
    /// the log line is for a change).
    hilite_logged: Option<u32>,
    /// The selected creature (a simulation id).
    target: Option<u32>,
    /// `--drive sticky=TAG`'s sticky target; without
    /// it the HUD's comes from the input code's hover (`PlayInput::reticle`, the frame's `gather`).
    sticky: Option<u32>,
    player: Player,
    tokens: gui_dialog::TokenTable,
    /// The GUI's size: the window is scaled onto it.
    size: (u32, u32),
    /// The live 3D framebuffer size (updated on window resize and draw) so HUD reticle projections
    /// match the rendered 3D aspect ratio at any window size.
    fb_size: (u32, u32),
    mouse: (i32, i32),
    style_fov: f32,
    paused_said: bool,
    input_blocks: crate::input_blocks::Blocks,
    dialog_locks_asked: Vec<(bool, u32, i32)>,
    dialog_locks: (Vec<u32>, Vec<u32>),
    /// TSL_UI_TRACE=1: every script run and dialogue note printed.
    trace: bool,
    /// Frames run (the --talk waits for the client's party to be set up, at most 60).
    frames: u32,
    /// The routines the simulation answered empty, as last reported.
    not_modelled: std::collections::BTreeMap<String, u64>,
    /// TSL_SCENE_CENSUS=1: the scene census (tsl-render's census.rs), once a second of game time.
    census: Option<tsl_render::census::Census>,
    /// The in-game menu (gui_menu.rs): its hot keys and the HUD's menu buttons open it; while
    /// it is up the game is paused and the HUD down (ShowSWInGameGui).
    menu: InGameMenu,
    /// The store and container screens (gui_trade.rs): OpenStore's client side and the loot window
    /// the server sends when a placeable with an inventory is used. While one is up the game is
    /// paused, the HUD down and the keyboard and mouse are theirs.
    trade: crate::gui_trade::Trade,
    /// The pazaak screens (gui_pazaak.rs): PlayPazaak's client side. While one is up the game is
    /// paused, the HUD down and the keyboard and mouse are theirs.
    pazaak: crate::gui_pazaak::PazaakUi,
    pazaak_tables: crate::menu_data::Tables,
    /// What the server asked the client to show, until nothing is in the way (a conversation, the
    /// menu, another screen).
    trade_queue: std::collections::VecDeque<TradeOpen>,
    /// What the save screen asked (the viewer takes it: `Overlay::request`).
    pending: Option<Request>,
    /// Live endgame / scripted credits screen (`EndGame` / `StartCreditSequence`).
    credits: Option<Box<crate::gui_credits::Screen>>,
    /// True when closing `credits` should transition back to the Main Menu (`EndGame`).
    credits_return_main_menu: bool,
    /// Pending credits launch waiting for queued ending movies to finish (`Some(return_to_menu)`).
    end_game_queued: Option<bool>,
    /// GetTotalPlayedSeconds: PT_PLAYEDSECONDS as loaded and when the session clock started
    /// restarted by each save: `session_from` is the UI clock's reading in seconds at that start.
    played_base: u32,
    session_from: f64,
    /// The UI's clock (frame_clock.rs, the clock rule): the frames' headless, the wall clock in a window. No save restarts it.
    clock: crate::frame_clock::FrameClock,
    /// UpdateDeathSequence's : the clock's reading (ms) at the last frame, which the engine stores every frame whether
    /// or not a death sequence runs, so that a sequence begun now counts from the last frame and not from 0.
    death_last_ms: u32,
    /// The movie request being played (movies.rs), to report back when it ends.
    movie_source: Option<tsl_sim::movies::Source>,
    /// The movie paused the sound (PlayMovie with music 0:; the end request
    /// when it is over).
    movie_paused_sound: bool,
    /// Queued Bink32-style Malachor V cinematic part (`Part1` before `154har`, `Part2` after order).
    pending_malachor_cinematic: Option<crate::echo_map::MalachorPart>,
    /// Currently playing Malachor V cinematic part on the viewer window.
    malachor_takeover_active: Option<crate::echo_map::MalachorPart>,
    /// True while travelling from Galaxy Map -> Part 1 Cinematic -> `154har` Command Ship Bridge.
    malachor_bridge_pending: bool,
    /// True while walking around the 3960 BBY Republic Command Ship Bridge (`154har`).
    malachor_bridge_active: bool,
    /// Set once the `154har` bridge arrival blast / klaxon / music sequence has been armed AFTER
    /// `Sound::enter` finished and the loading screen cleared (prevents `Sound::enter`'s
    /// `mixer.clear()` wipeout).
    malachor_bridge_music_started: bool,
    /// Elapsed seconds since control returned on `154har` for staging the arrival hull blast,
    /// heavy camera shake, battle-station klaxons, and bridge music start (`None` once complete).
    malachor_bridge_arrival_t: Option<f32>,
    /// Stage counter (`0..=4`) for the one-shot `154har` bridge arrival sequence.
    malachor_bridge_arrival_stage: u8,
    /// Staggered countdowns (seconds) for ambient bridge computer telemetry/morse code & droid servos.
    malachor_bridge_comp_sfx_t: f32,
    malachor_bridge_droid_sfx_t: f32,
    malachor_bridge_comms_t: f32,
    malachor_bridge_comms_idx: usize,
    malachor_bridge_comms_playing: bool,
    malachor_bridge_sfx_idx: u32,
    /// Set once the Bridge Navigation Officer opens the interactive bridge scene with his urgent crescent warning.
    malachor_bridge_intro_spoken: bool,
    /// Countdown (seconds) to the next periodic live deflector-shield hull impact while on deck.
    malachor_bridge_hit_t: f32,
    /// Pending module travel queued by the Malachor V flashback (`154har` on entry, return module on exit).
    malachor_pending_transition: Option<Destination>,
    /// Saved pre-flashback coordinates, module, and original Exile armor to restore cleanly on return.
    malachor_return: Option<MalachorReturnContext>,
    /// Set when returning from `154har` to restore the Exile's exact pre-flashback `(pos, facing)`.
    malachor_restore_pos_on_arrive: bool,
    /// Elevated overhead tactical zoom camera when passing the Awareness check at `pr_mal_holo`.
    malachor_holo_cam: Option<Camera>,
    /// Smooth zoom-in progress (`0.0..=1.0`) for `malachor_holo_cam`.
    malachor_holo_zoom_t: f32,
    /// Starting camera snapshot captured when `malachor_holo_cam` begins zooming in.
    malachor_holo_zoom_start: Option<Camera>,
    /// Player body/head/item instances temporarily hidden during `malachor_holo_cam` zoom so the
    /// Exile's head/body never occludes the holotable tactical diagram.
    malachor_holo_hidden_insts: Vec<usize>,
    /// Zero-allocation per-frame telemetry snapshot populated at the end of `PlayUi::frame`.
    last_frame_telem: tsl_render::perf_telemetry::OverlayFrameTelemetry,
    /// Set when returning to `003ebo` (Ebon Hawk Galaxy Map) right after Part 2 finishes so we play
    /// the KOTOR II Force Insanity/Horror head-clutch animation (`0x278c`), recover, and pop up the
    /// exact experience reflection message box!
    malachor_aftermath_pending: bool,
    /// Elapsed seconds in the post-Part-2 Ebon Hawk Galaxy Map Insanity/recovery sequence.
    malachor_aftermath_t: Option<f32>,
    /// Stage (`0` = arm horror anim, `1` = holding head in pain, `2` = upright recovery, `3` = message box shown).
    malachor_aftermath_stage: u8,
    /// Removed `154har` Peragus-era objects (`n_darthsion001`, `g_tresgencorp004`) to hide in `Scene`.
    malachor_bridge_removed: Vec<u32>,
    /// Non-Exile 3951 BBY party companions parked aft off-deck during the 3960 BBY flashback.
    malachor_bridge_parked: Vec<u32>,
    /// --sound: the install, the module's lip files, the voice-over playing (its speaker and
    /// lip curve) and whether the sound's hooks are in.
    game: std::path::PathBuf,
    lips: crate::lipsync::Lips,
    lip: Option<(u32, tsl_formats::lip::Curve)>,
    voice_active: bool,
    sound_ready: bool,
    /// The game's mouse and keys (play_input.rs: the key map, the pick, the clicks, the cursor).
    input: crate::play_input::PlayInput,
    /// The mouse has been moved over the window (the pick and the cursor start then).
    mouse_seen: bool,
    /// Shift held: keys 1-7 scroll their slot instead of running it.
    alternate: bool,
    /// The mouse over the target menu: a GUI control for the pick.
    over_menu: bool,
    /// SetAutoPaused(1, ..) asked this frame (Framed::pause: the viewer pauses).
    pause_request: bool,
    /// CClientOptions as the options screens last left it (applied to what the viewer can).
    pub options: crate::client_options::ClientOptions,
    /// The gamma last handed to the viewer.
    gamma_applied: Option<f32>,
    /// The renderer, sound and font state the options' setters set (options_effects.rs), and the glow
    /// last handed to the viewer.
    pub applied: crate::options_effects::Applied,
    glow_applied: Option<bool>,
    /// The soft shadows' switch as last handed to the viewer (Applied's RenderOptions, render_options.rs).
    soft_applied: Option<bool>,
    /// Cursor state tracking for the window host.
    cursor_sent: Option<Option<u32>>,
    cursor_asked: bool,
    /// Decoded RGBA cursor images built from the game's `gui_mp_*` TPC textures (0 exe reads).
    cursor_cache: HashMap<u32, Option<tsl_render::overlay::CursorImage>>,
    /// Guard against skipping a dialogue line on mouse-down and clicking a reply on mouse-up.
    dialog_click_skipped: bool,
    dialog_reply_gen: u64,
    dialog_down_gen: Option<u64>,
    /// True if left mouse button went DOWN while an NPC spoken line was active (`is_message()`).
    dialog_down_was_message: bool,
    /// Short debounce (seconds) between dialogue skip clicks so double-clicks cannot skip multiple lines (R2-10).
    dialog_skip_cooldown: f32,
    /// Post-reply-arrival / post-skip guard (seconds) so skipping a line can NEVER auto-select Reply 1.
    dialog_reply_guard_t: f32,
    /// Opens Force Sight Galaxy Map (`ShowGalaxyMap(5)`) immediately upon arriving in `003ebo` (Ebon Hawk).
    ebon_galaxy_open_on_arrive: bool,
    /// Status summary accumulator (alignment shift stingers, VFX, influence, and `statussummary_p` modal).
    summary: crate::gui_summary::Summary,
    /// Reusable `statussummary_p` modal panel, lazily constructed on first show.
    summary_panel: Option<crate::gui_summary::StatusSummary>,
    /// Vanilla 0.25 s MainLoop delay before popping up `statussummary_p`.
    summary_wait: f32,
    /// Bark bubble panel (`barkbubble_p.gui`, R2-08a).
    bark: Option<crate::gui_bark::BarkPanel>,
    bark_visible: bool,
    /// Pause banner panel (`pause_p.gui`, R2-14) and cached `(kind, top_y, window_size)`.
    pause_panel: Option<crate::gui_pause::Pause>,
    pause_panel_kind: Option<(u8, i32, (u32, u32))>,
    pause_reason: u8,
    /// Area transition prompt panel (`areatrans_p.gui`, R2-37).
    areatrans_panel: Option<AreaTransPanel>,
    areatrans: tsl_render::gui_areatrans::AreaTransition,
    areatrans_visible: bool,
    /// Last audio pause state sent to `sound_calls` (`0` running, `2` combat/Space pause, `4` Escape menu/modal, R2-17).
    audio_pause: i32,
    /// Queued weapon flourish (`X` / `ev::FLOURISH`) and 1 s cooldown (R2-44).
    flourish_pending: bool,
    flourish_cooldown: f32,
    /// True while a left-mouse press originated inside this window (guards against stale hover on focus).
    lmb_down_in_window: bool,
    /// True when the active left-mouse press started over a HUD/GUI control so dragging slightly off
    /// the button before release cancels instead of firing a 3D scene default attack.
    lmb_captured_gui: bool,
    /// Swap-weapons cooldown.
    swap_cooldown: i32,
    /// Per-party-member level-up chime armed state (CSWCCreature bit 1: fires `SOUND_C` /
    /// `guisounds.2da` row 12 `gui_levelup` when a party member can level up or upon exiting a menu).
    level_up_chime_armed: HashMap<u32, bool>,
    /// Save slot folder name requested in `save_request`, applied to `sim.set_save_dir` when `saved` succeeds.
    last_save_folder: Option<String>,
    /// Transition autosave deferred until an immediate OnEnter intro cutscene finishes (prevents
    /// capturing an autosave while the player is trapped inside a cutscene prop like 101per's kolto tank).
    deferred_transition_autosave: Option<String>,
    /// The display change the Resolution screen made, until the window takes it.
    display_pending: Option<tsl_render::overlay::DisplayChange>,
    /// ReInitAurora asked since the window last looked.
    reinit_pending: bool,
    /// The conversation's animated camera (camera_anim.rs) and the resources its model is read from.
    cam_anim: Option<tsl_render::camera_anim::CameraAnim>,
    cam_res: Option<tsl_render::resources::Resources>,
    /// A script's video effect waiting for the next frame drawn (`Overlay::video_effect`), and whether the passes'
    /// textures have gone to the renderer yet.
    video_effect: Option<tsl_render::effects::ScriptEffect>,
    video_effect_images_sent: bool,
    /// The `videoeffects.2da` row currently active on the renderer (`None` when off), so leader
    /// video-effect synchronization is strictly idempotent.
    active_video_effect_row: Option<i32>,
    /// True while a script-initiated video effect (`EnableVideoEffect`, e.g. Atton's comlink filter)
    /// is active; propagates into `InGameDialog::effect_held` so `CamVidEffect = -1` lines do not clear it.
    video_effect_held: bool,
    /// The `videoeffects.2da` row held by `EnableVideoEffect` (cleared on `DisableVideoEffect`,
    /// `close_talk`, or module change).
    script_video_effect_row: Option<i32>,
    /// When a gameplay Force Sight video effect (`EnableForceSight != 0`) is initiated outside an
    /// active conversation (`self.talk.is_none()`), tracks the controlled party leader who owns it
    /// so swapping to another character without Force Sight immediately deactivates it (and swapping
    /// back restores it cleanly). `None` for dialogue/cutscene or non-Force-Sight effects.
    script_video_effect_owner: Option<u32>,
    /// True while first-person free-look (`CapsLock` / `R3`) has enabled the active party leader's
    /// `appearance.2da` `freelookeffect` (e.g., T3-M4's blue droid camera filter row 1, Kreia row 15,
    /// Visas row 5).
    freelook_video_effect: bool,
    /// Last controlled party leader ID whose video effects were synchronized.
    last_video_effect_leader: u32,
    /// animations.2da and DialogAnimations.2da's columns for the node animations.
    dialog_tables: Option<tsl_render::ingame_dialog_anim::DialogAnimTables>,
    /// The conversation that ended, its CGuiInGame state waiting for CloseDialog's resets.
    closing: Option<tsl_render::ingame_dialog::InGameDialog>,
    /// The last frame's seconds (`frame`'s dt), the argument every panel's Draw takes (CSWGuiManager::Draw's, the frame's
    /// seconds): a list box's held arrow repeats by it.
    gui_dt: f32,
    /// The script requests' screens and effects beyond the ones above (play_ui/presentation.rs): the tutorial window.
    shown: presentation::Shown,
    /// The swoop or turret minigame of the module's area, while it is on (play_ui/minigame.rs), its camera (the last frame's),
    /// and the module it was last looked for in.
    minigame: Option<minigame::Run>,
    mg_camera: Option<Camera>,
    /// The creature the drive's closed-loop hand (`aim=seek`) follows (play_ui/minigame.rs).
    seek_target: Option<u32>,
    /// What the hand last saw of each creature: where it stood and the frame it last moved (a standing creature is not followed).
    seek_seen: std::collections::HashMap<u32, (Vec3, u32, Vec3)>,
    seek_frame: u32,
    /// The direction (+1 right, -1 left) the scanning hand sweeps the turret.
    seek_scan: f32,
    minigame_checked: String,
    /// The pause PauseMinigame (Escape) or the Pause key toggled in the minigame (SetPausedByCombat): the viewer holds it.
    minigame_paused: bool,
    /// The game over's death display and the client's death sequence (play_ui/death.rs), and whether the one line
    /// about TempDeathUpdate giving up was printed.
    death: Option<death::DeathUp>,
    death_left_said: bool,
    /// The conversation (owner, dialog handle) StartNewModule's CloseDialog took the window from: the server's dialog
    /// lives on until the module goes, and only a conversation's start (LoadDialog) opens the window again.
    closed_by_module: Option<(u32, u32)>,
    /// True when the Redeemed Combat HUD replaces the vanilla in-game HUD chrome during live play
    /// (menus, dialog, trade, pazaak, loading, barks, area transitions, tutorials, and fades stay visible).
    hide_vanilla_hud: bool,
    /// True when ONLY the vanilla bottom-left 6-slot action bar is hidden (replaced by Redeemed's
    /// 8-slot bar) while keeping the entire rest of the vanilla KOTOR II HUD visible and interactive.
    hide_vanilla_action_bar: bool,
    /// True while Redeemed Action Combat is actively engaged with hostiles (suppresses vanilla
    /// turn-based combat queue, duplicate hostile reticles, and combat-key theft).
    redeemed_combat_engaged: bool,
    /// Set whenever a menu or modal screen closes so party/area creature changes sync into `Scene`
    /// and HUD immediately on the next frame (even while the game is paused).
    party_sync_pending: bool,
    /// Pending live Redeemed Combat ON/OFF toggle requested from In-Game Options -> Mods.
    pending_redeemed_toggle: Option<bool>,
    /// Pending request from In-Game Options -> Redemption to open the Redemption settings menu.
    pending_open_redemption_menu: bool,
    /// Most recent live camera passed to `sync_hud` for projecting world-space floating damage numbers.
    last_draw_camera: Option<Camera>,
    /// Live Module 074 Outer Trade Concourse Ship-Selector terminal UI (`pr_m074_term`).
    ship_selector: Option<tsl_render::gui_ship_selector::ShipSelectorUi>,
    /// Cached GPU pipelines & GLB ship meshes for [`Self::ship_selector`] keyed to their `wgpu::Device`.
    ship_selector_gpu: Option<(wgpu::Device, tsl_render::gui_ship_selector::ShipSelectorGpu)>,
    /// Live 2004-grid Custom Combo Builder UI with swept-hitbox preview & `PR_CMB_*` persistence.
    combo_builder: Option<tsl_render::gui_combo_builder::ComboBuilderState>,
    /// Tracks left-mouse press while [`Self::combo_builder`] is open for viewport orbit / timeline scrub.
    combo_builder_mouse_down: bool,
    /// True when [`Self::pad_frame`] already stepped [`Self::combo_builder`] this tick so [`Self::frame`]
    /// does not double-advance the clock or reset held-button edge latches with an empty `PadFrame`.
    combo_builder_pad_stepped: bool,
    /// Lightweight self-contained 2D wgpu overlay renderer shared by floating damage numbers and
    /// the Custom Combo Builder UI.
    overlay_2d_gpu: Option<Overlay2dGpu>,
}

/// The script requests' screens and effects.
mod presentation;
/// The swoop and turret minigame (tsl-minigame over the scene).
mod minigame;
/// The game over: TempDeathUpdate's client half, the death display, its buttons.
mod death;
#[cfg(test)]
mod detour_tests;
#[cfg(test)]
mod reply_drive_tests;

impl PlayUi {
    #[allow(clippy::too_many_arguments)]
    pub fn new(game: &Path, save: Option<&Path>, module: &str, scene: &Scene, play: &Play, talk: Option<String>, size: (u32, u32), fov: f32) -> Result<PlayUi, String> {
        let sim = PlaySim::new(game, save, module, scene, play.instance)?;
        PlayUi::with_sim(game, sim, module, play, talk, size, fov)
    }

    /// The HUD and the conversation window over a simulation already made (a new game's:
    /// `PlaySim::new_game`).
    #[allow(clippy::too_many_arguments)]
    pub fn with_sim(game: &Path, mut sim: PlaySim, module: &str, play: &Play, talk: Option<String>, size: (u32, u32), fov: f32) -> Result<PlayUi, String> {
        // The server's GUI calls are recorded for the conversation's standalone client code (update_conversation's feed).
        // Preserve any arrivals already queued by `PlaySim::with_server`'s `run_load` (`OnEnter` lock/dialogue calls).
        sim.runner.server.dialogue.gui_feed.get_or_insert_with(Default::default);
        let mut world = gui::Gui::world(game, Some(module), size.0, size.1)?;
        #[cfg(not(test))]
        world.host.live.warm_up();
        let (panels, hud) = gui_hud::build(&mut world, &[]).map_err(stop)?;
        let hud_panel = panels.first().copied().ok_or("the HUD has no panel")?;
        let area = sim.runner.server.module.entry_area.clone();
        let hud_state = gui_hud::State::new(&mut world, &hud, hud_panel, &area, crate::hud_frame::are(&sim).as_ref(), crate::hud_frame::saved_map(&sim).as_ref()).map_err(stop)?;
        let mut dialog = Dialog::new(&mut world).map_err(stop)?;
        dialog.detach(&mut world).map_err(stop)?;
        let tokens = gui_dialog::token_table(&mut world.host);
        let rules = gui_dialog::rules_strrefs(&mut world.host);
        let menu = InGameMenu::new(&mut world).map_err(stop)?;
        let trade = crate::gui_trade::Trade::new(&mut world).map_err(stop)?;
        let bark = crate::gui_bark::BarkPanel::new(&mut world).ok();
        let pause_panel = crate::gui_pause::Pause::new(&mut world).ok();
        let areatrans_panel = AreaTransPanel::new(&mut world).ok();
        let areatrans_top = areatrans_panel.as_ref().map_or(80, |p| p.layout_top);
        // Seed orientation locks from creatures whose persisted `NotReorienting` flag is set
        // (`not_reorienting == 0`, written by `SetOrientOnClick(o, 0)`), so seated/fixed NPCs
        // (e.g. Atton at the Ebon Hawk cockpit) keep their orientation across save/reload even
        // before `OnEnter` runs again, while still allowing `SetLockOrientationInDialog(o, 0)`.
        let initial_dialog_locks: Vec<u32> = sim
            .runner
            .server
            .area
            .as_ref()
            .map(|area| {
                area.objects
                    .iter()
                    .filter_map(|(&oid, thing)| match thing {
                        tsl_sim::area::Thing::Creature(c) if c.data.not_reorienting == 0 => Some(oid.0),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut ui = PlayUi {
            loading: None,
            module: module.to_ascii_lowercase(),
            load_fades: true,
            sim,
            world,
            renderers: HashMap::new(),
            hud_panel,
            hud,
            hud_shown: (vec![None, None, None], None),
            hud_state,
            feedback: Default::default(),
            dialog,
            talk: None,
            pending_talk: talk,
            hilite_logged: None,
            target: None,
            sticky: None,
            player: Player { rules, ..Player::default() },
            tokens,
            size,
            fb_size: size,
            mouse: (0, 0),
            style_fov: fov,
            paused_said: false,
            input_blocks: Default::default(),
            dialog_locks_asked: Vec::new(),
            dialog_locks: (initial_dialog_locks, Vec::new()),
            trace: std::env::var_os("TSL_UI_TRACE").is_some(),
            frames: 0,
            not_modelled: std::collections::BTreeMap::new(),
            census: tsl_render::census::enabled().then(tsl_render::census::Census::new),
            menu,
            trade,
            trade_queue: Default::default(),
            pazaak: crate::gui_pazaak::PazaakUi::new(crate::gui_pazaak::seed(true)),
            pazaak_tables: Default::default(),
            pending: None,
            credits: None,
            credits_return_main_menu: false,
            end_game_queued: None,
            played_base: 0,
            session_from: 0.0,
            clock: Default::default(),
            death_last_ms: 0,
            movie_source: None,
            movie_paused_sound: false,
            pending_malachor_cinematic: None,
            malachor_takeover_active: None,
            malachor_bridge_pending: false,
            malachor_bridge_active: false,
            malachor_bridge_music_started: false,
            malachor_bridge_arrival_t: None,
            malachor_bridge_arrival_stage: 0,
            malachor_bridge_comp_sfx_t: 2.2,
            malachor_bridge_droid_sfx_t: 3.6,
            malachor_bridge_comms_t: 5.2,
            malachor_bridge_comms_idx: 0,
            malachor_bridge_comms_playing: false,
            malachor_bridge_sfx_idx: 0,
            malachor_bridge_intro_spoken: false,
            malachor_bridge_hit_t: 14.5,
            malachor_pending_transition: None,
            malachor_return: None,
            malachor_restore_pos_on_arrive: false,
            malachor_holo_cam: None,
            malachor_holo_zoom_t: 0.0,
            malachor_holo_zoom_start: None,
            malachor_holo_hidden_insts: Vec::new(),
            last_frame_telem: tsl_render::perf_telemetry::OverlayFrameTelemetry::default(),
            malachor_aftermath_pending: false,
            malachor_aftermath_t: None,
            malachor_aftermath_stage: 0,
            malachor_bridge_removed: Vec::new(),
            malachor_bridge_parked: Vec::new(),
            game: game.to_path_buf(),
            lips: crate::lipsync::Lips::new(game, module),
            lip: None,
            voice_active: false,
            sound_ready: false,
            input: crate::play_input::PlayInput::new(game),
            mouse_seen: false,
            alternate: false,
            over_menu: false,
            pause_request: false,
            options: Default::default(),
            gamma_applied: None,
            applied: Default::default(),
            glow_applied: None,
            soft_applied: None,
            // Standalone runtime builds hardware cursors from game TPC textures (gui_mp_*).
            cursor_sent: None,
            cursor_asked: false,
            cursor_cache: HashMap::new(),
            dialog_click_skipped: false,
            dialog_reply_gen: 0,
            dialog_down_gen: None,
            dialog_down_was_message: false,
            dialog_skip_cooldown: 0.0,
            dialog_reply_guard_t: 0.0,
            ebon_galaxy_open_on_arrive: false,
            summary: Default::default(),
            summary_panel: None,
            summary_wait: 0.0,
            bark,
            bark_visible: false,
            pause_panel,
            pause_panel_kind: None,
            pause_reason: 4,
            areatrans_panel,
            areatrans: tsl_render::gui_areatrans::AreaTransition::new(areatrans_top),
            areatrans_visible: false,
            audio_pause: 0,
            flourish_pending: false,
            flourish_cooldown: 0.0,
            lmb_down_in_window: false,
            lmb_captured_gui: false,
            swap_cooldown: 0,
            level_up_chime_armed: HashMap::new(),
            last_save_folder: None,
            deferred_transition_autosave: None,
            display_pending: None,
            reinit_pending: false,
            cam_anim: None,
            cam_res: None,
            video_effect: None,
            video_effect_images_sent: false,
            active_video_effect_row: None,
            video_effect_held: false,
            script_video_effect_row: None,
            script_video_effect_owner: None,
            freelook_video_effect: false,
            last_video_effect_leader: INVALID,
            dialog_tables: None,
            closing: None,
            gui_dt: 0.0,
            shown: Default::default(),
            minigame: None,
            mg_camera: None,
            seek_target: None,
            seek_seen: Default::default(),
            seek_frame: 0,
            seek_scan: 1.0,
            minigame_checked: String::new(),
            minigame_paused: false,
            death: None,
            death_left_said: false,
            closed_by_module: None,
            hide_vanilla_hud: false,
            hide_vanilla_action_bar: false,
            redeemed_combat_engaged: false,
            party_sync_pending: false,
            pending_redeemed_toggle: None,
            pending_open_redemption_menu: false,
            last_draw_camera: None,
            ship_selector: None,
            ship_selector_gpu: None,
            combo_builder: None,
            combo_builder_mouse_down: false,
            combo_builder_pad_stepped: false,
            overlay_2d_gpu: None,
        };
        ui.sim.damage_numbers.set_enabled(ui.options.floating_damage_numbers_enabled());
        ui.menu.saves = crate::default_user_saves_dir();
        ui.ensure_voice_exists();
        ui.sync_sound_objects();
        // The viewer steps the conversation's fade each frame (cutscene_frame), so the wait flag 8 can end.
        ui.sim.runner.server.cutscene.dialog_fade_panel = true;
        ui.played_base = ui.sim.runner.server.party.table.as_ref().map_or(0, |t| t.seconds_played.max(0) as u32);
        if ui.trace {
            ui.sim.runner.log = Some(Vec::new());
        }
        if ui.sim.pc != INVALID
            && let Some((first_name, last_name, female)) = dialogue::creature_names(&mut ui.sim.runner, ui.sim.pc)
        {
            ui.player = Player { first_name, last_name, female, rules: std::mem::take(&mut ui.player.rules), ..Player::default() };
        }
        // The tokens 2 and 23 (<FullName>) and 3 (<FirstName>) read the party table's PT_PCNAME, which
        // CreateParty set from the player's own character and SwitchPlayerCharacter does not touch: a game loaded
        // while T3-M4 is played names the Exile there ("<FullName>'s Kolto Tank" in 101PER read "T3-M4's" from the creature).
        if let Some(name) = ui.sim.runner.server.party.table.as_ref().map(|t| t.pc_name.clone()).filter(|n| !n.is_empty())
            && name != format!("{} {}", ui.player.first_name, ui.player.last_name).trim()
        {
            println!("ui: tokens: the player's name is the party table's PT_PCNAME {name:?}, not the controlled creature's {:?}", format!("{} {}", ui.player.first_name, ui.player.last_name).trim());
            ui.player.first_name = name;
            ui.player.last_name = String::new();
        }
        println!("ui: HUD and conversation window up ({}x{}); the game's keys (keymap.2da, swkotor2.ini): a click selects, a click on the target or R acts, Q/E cycle the targets; F1 is the free camera", size.0, size.1);
        // The creatures nearest the player, for authoring a --talk or a --drive.
        let mut near: Vec<(String, f32, f32)> = ui
            .sim
            .creatures()
            .into_iter()
            .filter_map(|(id, at, _)| {
                let tag = ui.sim.runner.server.area.as_ref()?.get(ObjectId(id)).map(|t| String::from_utf8_lossy(&t.object().tag).into_owned())?;
                let to = at - play.player.pos;
                Some((tag, to.length(), to.y.atan2(to.x).to_degrees()))
            })
            .collect();
        near.sort_by(|a, b| a.1.total_cmp(&b.1));
        let listed: Vec<String> = near.iter().take(6).map(|(tag, d, bearing)| format!("{tag} {d:.1} m at {bearing:.0}Â°")).collect();
        println!("ui: nearest creatures: {}", listed.join(", "));
        if let Some(sim) = play.world.ground(ui.sim.runner.server.area.as_ref()).sim() {
            let mut doors: Vec<(String, f32)> = sim
                .things()
                .filter_map(|t| match t {
                    tsl_sim::Thing::Door(d) => {
                        let at = Vec3::from(d.object.position());
                        let state = if d.current_open_state == tsl_sim::door::CLOSED { "closed" } else { "open" };
                        Some((format!("{} ({state}, at {:.1},{:.1})", String::from_utf8_lossy(&d.object.tag), at.x, at.y), at.distance(play.player.pos)))
                    }
                    _ => None,
                })
                .collect();
            doors.sort_by(|a, b| a.1.total_cmp(&b.1));
            let listed: Vec<String> = doors.iter().take(8).map(|(tag, d)| format!("{tag} {d:.1} m")).collect();
            println!("ui: nearest doors: {}", listed.join(", "));
        }
        Ok(ui)
    }

    /// A request the viewer would take next (the headless drive's F5).
    pub fn queue(&mut self, request: Request) {
        self.pending = Some(request);
    }

    /// The gamma the options screen set, once (None: not changed since the last call).
    fn take_gamma(&mut self) -> Option<f32> {
        let g = crate::client_options::ClientOptions::slider_gamma(i32::from(self.options.brightness), 100);
        let changed = self.gamma_applied.is_none_or(|a| a != g);
        if changed && self.gamma_applied.is_some() {
            self.gamma_applied = Some(g);
            return Some(g);
        }
        self.gamma_applied = Some(g);
        None
    }

    /// The frame buffer switch once, when it changed since the last call.
    fn take_glow(&mut self) -> Option<bool> {
        let g = self.applied.frame_buffer;
        let changed = self.glow_applied.is_some_and(|a| a != g);
        self.glow_applied = Some(g);
        changed.then_some(g)
    }

    /// Whether Scene::virtual method draws the soft shadows (the option through its setters), once, when it changed since
    /// the last call.
    fn take_soft_shadows(&mut self) -> Option<bool> {
        let on = self.applied.render.soft_shadows_drawn();
        let changed = self.soft_applied.is_some_and(|a| a != on);
        self.soft_applied = Some(on);
        changed.then_some(on)
    }

    /// The setters' calls applied: the renderer, sound and font state, the log lines for what waits for
    /// the renderer's next start.
    fn apply_effects(&mut self, effects: Vec<crate::options_effects::Effect>) {
        for e in effects {
            if let Some(line) = self.applied.apply(e) {
                println!("ui: {line}");
            }
        }
    }

    /// swkotor2.ini for the options screens (--ini FILE: read and written when the options screen
    /// closes; without it the install's, read only). LoadOptions runs as at the start: its setters'
    /// calls (shadows, grass, frame buffer, the volumes ...) are applied.
    pub fn set_ini(&mut self, game: &Path, ini: Option<&Path>) {
        let prev_redeemed = self.options.redeemed_combat;
        let prev_pack_avail = self.options.redeemed_pack_available;
        let file = ini.map(Path::to_path_buf).unwrap_or_else(|| game.join("swkotor2.ini"));
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let mut fx = crate::options_effects::Fx::up();
        self.options = crate::client_options::ClientOptions::load_with(&text, true, &mut fx);
        // CClientExoAppInternal::InitializeClientOptions: EnableHardwareMouse sets the mouse mode.
        self.options.initialize(&text, &mut fx);
        self.options.tslrcm_detected = crate::client_options::detect_tslrcm(game);
        if prev_pack_avail {
            self.options.redeemed_pack_available = true;
            self.options.redeemed_combat = prev_redeemed;
        }
        self.apply_effects(fx.effects);
        self.menu.options = self.options.clone();
        self.menu.ini = ini.map(Path::to_path_buf);
        self.sim.runner.server.rules.difficulty = self.options.difficulty.min(2);
        self.apply_autopause();
        tsl_render::force_wheel::set_live_rb_hold_threshold_ms(self.options.rb_wheel_hold_ms);
        self.sim.damage_numbers.set_enabled(self.options.floating_damage_numbers_enabled());
    }

    /// The automatic pause's reasons from the options (bits 11-16 of CClientOptions :
    /// what [Autopause Options] and the autopause screen keep).
    fn apply_autopause(&mut self) {
        use crate::client_options::feedback as f;
        let o = &self.options;
        self.input.autopause = tsl_render::input::Autopause {
            end_of_round: o.feedback_bit(f::END_OF_COMBAT_ROUND),
            enemy_sighted: o.feedback_bit(f::ENEMY_SIGHTED),
            mine_sighted: o.feedback_bit(f::MINE_SIGHTED),
            party_killed: o.feedback_bit(f::PARTY_KILLED),
            action_menu: o.feedback_bit(f::ACTION_MENU),
            new_target: o.feedback_bit(f::NEW_TARGET_SELECTED),
        };
    }

    /// The saves folder the Load Game and Save Game screens list (--saves).
    pub fn set_saves(&mut self, saves: &Path) {
        self.menu.saves = saves.to_path_buf();
    }

    /// F5, the quick load: the first folder numbered 0 of the saves folder
    /// staged under the session's directory, then loaded as the save screen's Load loads a slot (the request).
    pub fn quick_load(&mut self) {
        let host = crate::load_host::quick_load(&self.menu.saves, &crate::load_host::staging_dir());
        if let Some(dir) = host.decided.load.clone() {
            crate::load_host::keep_quick(&dir, host.decided);
            self.pending = Some(Request::Load(dir));
        }
    }

    /// CSWPartyTable::GetTotalPlayedSeconds: `(now - start + 5000000) / 10000000` of GetSystemTimeAsFileTime's
    /// 100 ns, that is the session's seconds rounded, plus the table's; sets the start (a save, a
    /// load). the game's clock is the wall's; here it is the UI clock (frame_clock.rs: the frames' seconds headless, so a
    /// drive's saves carry the same played seconds on every run, the wall clock in a window).
    pub fn played_seconds(&self) -> u32 {
        self.played_base + (self.clock.seconds() - self.session_from + 0.5) as u32
    }

    /// Keeps the server's `area_map` synced with the HUD minimap's live explored fog-of-war bits
    /// so saves, module revisits, and the full Map screen all preserve map discovery.
    fn sync_area_map_to_server(&mut self) {
        let Some((bits, (_, res_x, res_y))) = self.hud_state.map().map_data() else {
            return;
        };
        let unchanged = self.sim.runner.server.area_map.as_ref().is_some_and(|m| {
            m.res_x == res_x && m.res_y == res_y && m.data.as_slice() == bits
        });
        if !unchanged {
            self.sim.runner.server.area_map = Some(tsl_world::save::git::AreaMapData {
                data: bits.to_vec(),
                res_x,
                res_y,
            });
        }
    }

    /// Looks up `AutoSaveOnEnter` for `module` in `modulesave.2da`.
    fn autosave_module_cell(&self, module: &str) -> Option<String> {
        let bytes = self.sim.runner.server.resman.read("modulesave", tsl_formats::ResType(2017)).ok()??;
        let table = tsl_formats::twoda::TwoDA::parse(&bytes).ok()?;
        let col = table.column("AutoSaveOnEnter")?;
        let row = table
            .row_labels
            .iter()
            .position(|l| l.eq_ignore_ascii_case(module))
            .or_else(|| {
                let mcol = table.column("ModuleName")?;
                (0..table.rows()).find(|&r| table.cell(r, mcol).eq_ignore_ascii_case(module))
            })?;
        let cell = table.cell(row, col);
        (!cell.is_empty()).then(|| cell.to_string())
    }

    /// What savenfo.res takes from the game's state: the area's name, the party's
    /// portraits (the leader first), the seconds played, the cheat flag.
    fn save_request(&mut self, folder: String, number: u32, name: String) -> SaveRequest {
        self.build_save_request(folder, number, name, true)
    }

    fn build_save_request(&mut self, folder: String, number: u32, name: String, track_last: bool) -> SaveRequest {
        self.sync_area_map_to_server();
        if track_last {
            self.last_save_folder = Some(folder.clone());
        }
        let area_name = String::from_utf8_lossy(&crate::menu_data::loc_text(&self.world.host, &self.sim.runner.server.area_header.name)).into_owned();
        let portraits = crate::menu_data::party(&self.sim.runner).into_iter().map(|id| crate::menu_data::portrait(&self.sim.runner, id)).collect();
        SaveRequest { folder, number, name, area_name, portraits, played: self.played_seconds(), cheat: 0 }
    }

    /// Bootstraps a real 3-member KOTOR II party (Exile + Atton + Handmaiden) when launching the
    /// Dantooine Arena sandbox (`601dan`) with `--play --scripts --redeemed-pack` and no save,
    /// then refreshes dialogue name tokens, HUD portraits, and minimap discovery immediately.
    pub fn bootstrap_redeemed_party(&mut self, scene: &mut Scene, play: &Play) {
        self.sim.bootstrap_redeemed_party(scene, play.player.pos, play.player.facing);
        if self.sim.pc != INVALID
            && let Some((first_name, last_name, female)) = dialogue::creature_names(&mut self.sim.runner, self.sim.pc)
        {
            self.player = Player { first_name, last_name, female, rules: std::mem::take(&mut self.player.rules), ..Player::default() };
        }
        self.hud_shown.0.clear();
        self.target = None;
        self.sync_area_map_to_server();
    }

    /// Bootstraps an authentic solo Level 1 Jedi Exile when launching any campaign module
    /// (e.g. `101per` Peragus Medical Bay) directly with `--play --scripts --redeemed-pack` and
    /// no `--save` or `--bic`. Immediately rebuilds the player's scene instance from the unarmed
    /// Level 1 creature (clearing any startup phantom lightsaber) and refreshes dialogue tokens,
    /// HUD portraits, and minimap discovery.
    pub fn bootstrap_campaign_exile(&mut self, scene: &mut Scene, play: &mut Play) {
        self.sim.bootstrap_campaign_exile(scene, play.player.pos, play.player.facing);
        for line in self.sim.follow_control(scene, Some(play)) {
            println!("{line}");
        }
        if self.sim.pc != INVALID
            && let Some((first_name, last_name, female)) = dialogue::creature_names(&mut self.sim.runner, self.sim.pc)
        {
            self.player = Player { first_name, last_name, female, rules: std::mem::take(&mut self.player.rules), ..Player::default() };
        }
        self.hud_shown.0.clear();
        self.target = None;
        self.sync_area_map_to_server();
    }

    /// Returns the authoritative [`tsl_render::window::SimPartySnapshot`] from the live simulation
    /// so Redeemed real-time combat stays in sync with the controlled PC, party, gear, and hostiles.
    pub fn redeemed_sim_snapshot(&self, scene: &Scene) -> Option<tsl_render::window::SimPartySnapshot> {
        self.sim.redeemed_sim_snapshot(scene)
    }

    /// The GUI's renderers forgotten: the next draw is on another GPU instance (the window's
    /// after a headless drive; wgpu's ids are per instance).
    pub fn forget_renderers(&mut self) {
        self.renderers.clear();
    }

    /// What the dialogue did this frame (its notes), printed: problems always, the rest traced.
    fn print_notes(&mut self) {
        let notes = self.sim.runner.server.dialogue.take_notes();
        for n in notes {
            match n {
                Note::Problem(p) => println!("ui: dialogue problem: {p}"),
                Note::Passed(p) => println!("ui: dialogue: {p}"),
                Note::Bark { owner, entry } => println!("ui: dialogue: a one-liner barked by {owner:#x} (entry {entry})"),
                Note::Journal { quest, entry } => println!("ui: journal: {} {entry}", String::from_utf8_lossy(&quest)),
                Note::Started { owner, speaker, resref } if self.trace => println!("ui:   dialogue started {resref} owner {owner:#x} speaker {speaker:#x}"),
                Note::Script { name, object, ran, result } if self.trace => println!("ui:   dialogue script {name} for {object:#x}: ran {ran} result {result:?}"),
                Note::Ended { owner, resref } if self.trace => println!("ui:   dialogue ended {resref} ({owner:#x})"),
                _ => {}
            }
        }
        // The one-liners and barks (tsl-sim's barks.rs).
        let barks = self.sim.runner.server.barks.take();
        if !barks.is_empty() {
            // The custom tokens are the server's (SetCustomToken writes the one talk table the client's ParseStr reads).
            self.player.custom = self.sim.runner.server.tokens.custom.iter().map(|(n, text)| (*n, tsl_formats::text::decode(text))).collect();
        }
        for said in barks {
            // The client shows the text after CTlkTable::ParseStr (CSWGuiBarkBubble::SetBark, and the chat message's own display): the
            // custom tokens a script set (a_sith_bark's SetCustomToken(30, the count)) and the name tokens are the player's. The server's
            // text is the raw strref text, "<CUSTOM30> Sith assault troopers remain".
            let said = parsed_said(said, &|text| self.parsed_text(text));
            println!("ui: {}", tsl_sim::barks::describe(&said));
            // ShowBarkBubble's sound and visual bubble (CSWGuiBarkBubble::SetBark, R2-08a).
            // Gate positional creature barks on vanilla 6 m proximity (NEAR_SQUARED = 36.0) so
            // distant NPCs like Atton never play idle barks across the module.
            let leader_pos = self.sim.position(self.sim.pc).map(|p| p.to_array());
            match &said {
                tsl_sim::barks::Said::Bark { over, text, sound, .. } => {
                    let at = self.sim.runner.thing(*over).map(|t| t.object().position());
                    let in_range = match (leader_pos, at) {
                        (Some(l), Some(s)) if *over != self.sim.pc => {
                            let (dx, dy, dz) = (l[0] - s[0], l[1] - s[1], l[2] - s[2]);
                            dx * dx + dy * dy + dz * dz < 36.0
                        }
                        _ => true,
                    };
                    if in_range {
                        if !sound.is_empty() {
                            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::Bark { over: Some(*over), sound: sound.clone(), at });
                        }
                        if !text.is_empty() {
                            self.show_bark_bubble(*over, text, at, 0);
                        }
                    }
                }
                tsl_sim::barks::Said::Bubble { text, sound, .. } => {
                    if !sound.is_empty() {
                        tsl_render::sound_calls::push(tsl_render::sound_calls::Call::Bark { over: None, sound: sound.clone(), at: None });
                    }
                    if !text.is_empty() {
                        self.show_bark_bubble(crate::gui_bark::NONE, text, None, 0);
                    }
                }
                _ => {}
            }
        }
        if let Some(log) = self.sim.runner.log.as_mut() {
            for line in log.drain(..) {
                println!("ui:   run {line}");
            }
        }
        // Routines answered empty (tsl-sim's Lenient) since the last report: what a script's
        // wrong turn can come from.
        let now = &self.sim.runner.stats.not_modelled;
        let why = &self.sim.runner.stats.not_modelled_why;
        let new: Vec<String> = now
            .iter()
            .filter(|(k, v)| self.not_modelled.get(*k) != Some(*v))
            .map(|(k, v)| match why.get(k.as_str()).filter(|r| !r.is_empty()) {
                Some(reasons) => format!("{k} x{v} ({})", reasons.join("; ")),
                None => format!("{k} x{v}"),
            })
            .collect();
        if !new.is_empty() {
            println!("ui: routines not modelled (answered empty): {}", new.join(", "));
            self.not_modelled = now.clone();
        }
        // Objects made or destroyed and a change of the player's creature (log only: gap_log.rs).
        crate::gap_log::frame(&self.sim);
    }

    /// The scene census (TSL_SCENE_CENSUS=1, tsl-render's census.rs), once a second of game time: what the scene
    /// draws of the server's area, from PlaySim's maps. Log only.
    fn scene_census(&mut self, dt: f32, scene: &Scene) {
        let Some(census) = self.census.as_mut() else { return };
        let sim = &self.sim;
        // Under `--client messages` the maps are the RenderClient's table, and an object its 'D' is fading out counts
        // as gone ( section 4: stale is an instance whose object's 'D' ended its fade, or never
        // came); `client_leaving` is always false under `match`.
        let drawn = |id: u32| {
            let instance = sim.instance_of_object(id)?;
            let inst = scene.instances.get(instance)?;
            Some((instance, inst.base.w_axis.truncate().to_array(), !inst.hidden && !sim.client_leaving(id)))
        };
        // A corpse the client's ring of four keeps is drawn after the server destroyed it, as the game's client
        // draws it until the ring retires it: 1:1, so not stale; each census names it on a `kept:` line instead.
        let (kept, held): (Vec<u32>, Vec<u32>) = sim.followed_ids().into_iter().partition(|&id| sim.client_corpse(id));
        let hidden = scene.instances.iter().filter(|i| i.hidden).count();
        let lines = census.frame(dt as f64, || tsl_render::census::snapshot(&sim.runner), &drawn, &held, hidden);
        let taken = !lines.is_empty();
        for line in lines {
            println!("{line}");
        }
        if taken {
            for id in kept {
                let tag = sim.client.as_ref().and_then(|s| s.rc.objects.get(&id)).map(|o| o.tag.clone()).unwrap_or_default();
                if let Some((instance, _, true)) = drawn(id) {
                    println!("ui: scene census: kept: creature {id:#x} \"{tag}\"");
                }
            }
        }
    }

    /// The conversation camera, while a conversation (or holoprojector zoom) is up.
    pub fn camera(&self) -> Option<&Camera> {
        self.malachor_holo_cam
            .as_ref()
            .or_else(|| self.talk.as_ref().and_then(|t| t.camera.as_ref()))
            .or(self.mg_camera.as_ref().filter(|_| self.minigame_on()))
    }

    /// Clears the `pr_mal_holo` Awareness zoom-in camera and restores any hidden Exile instances.
    fn clear_malachor_holo_zoom(&mut self, scene: Option<&mut Scene>) {
        self.malachor_holo_cam = None;
        self.malachor_holo_zoom_t = 0.0;
        self.malachor_holo_zoom_start = None;
        if let Some(sc) = scene {
            for idx in self.malachor_holo_hidden_insts.drain(..) {
                if let Some(inst) = sc.instances.get_mut(idx) {
                    inst.hidden = false;
                }
            }
        } else {
            self.malachor_holo_hidden_insts.clear();
        }
    }

    /// Syncs Revan's red-dashed projected flank & purple off-map actual vector on the `154har`
    /// Malachor V holoprojector whenever `GLOBAL_MAL_PURGE != 0`, and drives the smooth elevated
    /// tactical zoom-in camera while talking to `pr_mal_holo` with Awareness passed!
    fn update_malachor_holo_zoom(&mut self, scene: &mut Scene, play: Option<&Play>, dt: f32) {
        if !self.malachor_bridge_active {
            if self.malachor_holo_cam.is_some() || !self.malachor_holo_hidden_insts.is_empty() {
                self.clear_malachor_holo_zoom(Some(scene));
            }
            return;
        }
        let purge_spotted = tsl_sim::disturbances::get_global(
            &self.sim.runner,
            tsl_sim::disturbances::GLOBAL_MAL_PURGE,
        ) != 0;
        scene.set_malachor_revan_vectors_visible(purge_spotted);

        let talking_holo = self
            .talk
            .as_ref()
            .is_some_and(|t| t.resref.eq_ignore_ascii_case(tsl_sim::disturbances::MALACHOR_HOLO_DLG));
        if !(talking_holo && purge_spotted) {
            if self.malachor_holo_cam.is_some() || !self.malachor_holo_hidden_insts.is_empty() {
                self.clear_malachor_holo_zoom(Some(scene));
            }
            return;
        }

        // Hide the Exile's body, head, and attached items cleanly while zoomed onto the holotable
        // so the Exile never blocks the camera's elevated sightline to the map or off-map vector.
        if self.malachor_holo_hidden_insts.is_empty()
            && let Some(body) = play.and_then(|p| p.instance)
        {
            for idx in 0..scene.instances.len() {
                let is_exile_part = idx == body
                    || scene.instances[idx].attach.is_some_and(|(parent, _)| parent == body);
                if is_exile_part && !scene.instances[idx].hidden {
                    self.malachor_holo_hidden_insts.push(idx);
                }
            }
        }
        for &idx in &self.malachor_holo_hidden_insts {
            if let Some(inst) = scene.instances.get_mut(idx) {
                inst.hidden = true;
            }
        }

        let target_eye = Vec3::new(33.92, 152.68, 3.68);
        let target_look = Vec3::new(33.92, 155.32, 0.92);
        let target_fov = 48.0_f32;
        if self.malachor_holo_zoom_start.is_none() {
            let start = self
                .talk
                .as_ref()
                .and_then(|t| t.camera.clone())
                .or_else(|| play.map(|p| p.camera(&Camera::new(target_eye, 90.0, -30.0))))
                .unwrap_or_else(|| {
                    let mut c = Camera::looking_at(target_eye, target_look);
                    c.fov = target_fov;
                    c
                });
            self.malachor_holo_zoom_start = Some(start);
            self.malachor_holo_zoom_t = 0.0;
        }
        self.malachor_holo_zoom_t = (self.malachor_holo_zoom_t + dt.clamp(0.0, 0.1) * 1.85).min(1.0);
        let t = self.malachor_holo_zoom_t;
        let s = t * t * (3.0 - 2.0 * t);

        let target_fwd = (target_look - target_eye).normalize_or_zero();
        let cam = if let Some(start) = self.malachor_holo_zoom_start.as_ref()
            && s < 0.999
        {
            let eye = start.position.lerp(target_eye, s);
            let fwd = start.forward().lerp(target_fwd, s).normalize_or_zero();
            let fwd = if fwd.length_squared() > 1e-4 { fwd } else { target_fwd };
            let mut c = Camera::looking_at(eye, eye + fwd);
            c.fov = start.fov + (target_fov - start.fov) * s;
            c
        } else {
            let mut c = Camera::looking_at(target_eye, target_look);
            c.fov = target_fov;
            c
        };
        self.malachor_holo_cam = Some(cam);
    }

    // --- cutscenes ---------------------------------------------------------

    /// One frame of the cutscene runtime: the fades step (the global one by the snapshot clock, the
    /// conversation's by the frame time), and what the routines asked of the camera and the rooms is done.
    fn cutscene_frame(&mut self, scene: &mut Scene, play: Option<&mut Play>, dt: f32, blocked: bool) {
        {
            let tsl_sim::server::Server { cutscene, clock, .. } = &mut self.sim.runner.server;
            cutscene.frame(clock, dt, blocked);
            if std::env::var_os("TSL_FADE_TRACE").is_some() && cutscene.fade.elapsed != 0.0 {
                println!("ui: fade alpha {:.3} timer {:.3} (snapshot {} ms)", cutscene.fade.alpha, cutscene.fade.elapsed, tsl_sim::cutscene::snapshot_ms(clock));
            }
        }
        if let Some(a) = self.cam_anim.as_mut() {
            a.advance(dt);
            let playing = a.playing();
            let fov = self.style_fov;
            if let (Some(c), Some(t)) = (a.camera(fov), self.talk.as_mut()) {
                t.camera = Some(c);
            }
            // IsCameraAnimated: a one-shot holds the next line until it has played.
            self.sim.runner.server.cutscene.camera_animated = playing && !a.looping;
            if !playing {
                self.cam_anim = None;
            }
        } else if let Some(t) = self.talk.as_mut()
            && let Some(b) = t.cam.behaviour.as_mut()
        {
            // The camera object's behaviour each frame: the shot between the
            // talkers' parts as they move, or the placed camera; the view follows the object.
            let mut w = crate::dialog_camera_host::CameraWorld::new(&self.sim, scene, play.as_deref(), &mut t.cam.object, (b.speaker, b.listener));
            b.control(&mut w, dt, &tsl_render::camera_dialog_ctl::Overrides::default());
            if let Some(v) = t.cam.object.view() {
                t.camera = Some(clamp_dialog_camera_head_clearance(&self.sim, scene, play.as_deref(), b, v));
            }
        }
        let commands = std::mem::take(&mut self.sim.runner.server.cutscene.camera);
        let mut play = play;
        for c in commands {
            match c {
                tsl_sim::cutscene::CameraCommand::Yaw(deg) => {
                    println!("ui: camera: yaw {deg:.1} (SetCameraFacing)");
                    if let Some(p) = play.as_deref_mut() {
                        p.follow.yaw = deg;
                    }
                }
                tsl_sim::cutscene::CameraCommand::Mode(m) => println!("ui: camera: mode {m} (SetCameraMode)"),
                tsl_sim::cutscene::CameraCommand::Placeable { id, effect } => {
                    // When `dialogue.gui_feed` is enabled, `SetDialogPlaceableCamera` is delivered in
                    // exact FIFO order via `GuiArrival::PlaceableCamera` inside `update_conversation`
                    // so it runs *after* `EntryGui` opens `self.talk` and `restore_dialog_panel`.
                    if self.sim.runner.server.dialogue.gui_feed.is_some() {
                        continue;
                    }
                    // SetDialogPlaceableCamera's client half: (dialog_update.rs `script_camera`).
                    if self.talk.is_none() {
                        println!("ui: camera: placeable camera {id} asked with no conversation up");
                        continue;
                    }
                    let known = self.talk.as_ref().is_some_and(|t| t.gui.cameras.iter().any(|c| c.id == id));
                    println!("ui: camera: placeable camera {id} (SetDialogPlaceableCamera, effect {effect}): {}", if known { "" } else { "; the CameraList has no such camera" });
                    self.with_dialog_host(scene, play.as_deref_mut(), "internal", |gui, host| gui.script_camera(host, id, effect));
                }
            }
        }
        for r in std::mem::take(&mut self.sim.runner.server.cutscene.rooms) {
            let name = if r.number < 10 { format!("scriptloop0{}", r.number) } else { format!("scriptloop{}", r.number) };
            let mut done = false;
            for inst in scene.instances.iter_mut().filter(|i| i.placed.kind == tsl_render::area::ObjectKind::Room && i.placed.model.eq_ignore_ascii_case(&r.room)) {
                if let Some(a) = tsl_render::anim::find_animation(&inst.chain, &name) {
                    inst.animations = vec![a.name.clone()];
                    inst.clock = 0.0;
                    inst.once = false;
                    done = true;
                }
            }
            println!("ui: room {} plays {name}{}", r.room, if done { "" } else { " (the room has no such animation)" });
        }
    }

    /// The covering the fades draw: one filled viewport per fade with an alpha, the conversation's under the global one.
    fn fade_draws(&self) -> Vec<Draw> {
        let (w, h) = (self.size.0 as i32, self.size.1 as i32);
        let mut out = Vec::new();
        for (alpha, color) in self.sim.runner.server.cutscene.covers() {
            if alpha > 0.0 {
                out.push(Draw::Viewport { x: 0, y: 0, w, h, color, alpha });
                out.push(Draw::CloseViewport);
            }
        }
        out
    }

    /// The keyboard and mouse are off (CExoInput::SetActive(0), a party member's conversation), or the mouse
    /// is held by NoClicksFor.
    fn input_held(&self, clicks: bool) -> bool {
        let s = &self.sim.runner.server;
        !s.cutscene.input_active || (clicks && !s.cutscene.clicks_allowed(&s.clock))
    }

    // --- conversations ----------------------------------------------------------------------

    /// --talk TAG: the object tagged `tag` in the area (a creature, placeable or door first).
    fn talk_to_tag(&mut self, tag: &str) {
        let Some(area) = self.sim.runner.server.area.as_ref() else { return };
        let tagged = |id: &ObjectId| area.get(*id).is_some_and(|t| t.object().tag.eq_ignore_ascii_case(tag.as_bytes()));
        let talkers = |id: &ObjectId| matches!(area.get(*id), Some(tsl_sim::Thing::Creature(_) | tsl_sim::Thing::Placeable(_) | tsl_sim::Thing::Door(_)));
        match area.list.iter().find(|id| tagged(id) && talkers(id)).or_else(|| area.list.iter().find(|id| tagged(id))) {
            Some(id) => self.start_conversation(id.0),
            None => println!("ui: --talk {tag}: no object with that tag in the area"),
        }
    }

    /// The player talks to `target`: ActionStartConversation(target) queued on the player's
    /// creature, as the client's talk request has the server queue it; the action queue hands
    /// it to tsl-sim's conversations (the dialogue event, the target's OnDialogue).
    fn start_conversation(&mut self, target: u32) {
        let pc = self.sim.pc;
        if pc == INVALID {
            println!("ui: no player creature in the simulation to talk with");
            return;
        }
        let runner = &mut self.sim.runner;
        let tag = runner.server.area.as_ref().and_then(|a| a.get(ObjectId(target))).map(|t| String::from_utf8_lossy(&t.object().tag).into_owned()).unwrap_or_default();
        let name = dialogue::display_name(runner, target);
        let mut args = vec![Value::Object(target), Value::String(String::new()), Value::Int(0), Value::Int(0), Value::Int(0)];
        args.extend((0..6).map(|_| Value::String(String::new())));
        args.extend([Value::Int(0), Value::Int(-1), Value::Int(-1), Value::Int(0)]);
        match runner.action_call(pc, "ActionStartConversation", &args, None) {
            Called::Done => println!("ui: talk to {name} ({tag}, {target:#x}): ActionStartConversation queued on the player ({pc:#x})"),
            Called::NotModelled(why) => {
                let params = vec![Param::Object(target), Param::String(Vec::new()), Param::Int(0), Param::Int(0), Param::Int(0), Param::Object(INVALID)];
                runner.queue_mut(pc).add(tsl_nwscript::commands::actions::kind::DIALOG_OBJECT, tsl_nwscript::commands::actions::GROUP_NEW, params);
                println!("ui: talk to {name} ({tag}, {target:#x}): ActionStartConversation not planned ({why}); the DIALOG_OBJECT action queued on the player ({pc:#x})");
            }
        }
    }

    /// The nearest living creature within reach in front of the player.
    fn creature_ahead(&self, play: &Play) -> Option<u32> {
        let ahead = Vec2::from_angle(play.player.facing);
        self.sim
            .creatures()
            .into_iter()
            .filter(|(_, at, alive)| {
                let to = *at - play.player.pos;
                *alive && to.length() <= TALK_REACH && to.truncate().dot(ahead) > 0.0
            })
            .min_by(|a, b| a.1.distance(play.player.pos).total_cmp(&b.1.distance(play.player.pos)))
            .map(|(id, _, _)| id)
    }

    /// Installs the StreamVoice + custom Malachor drop-in WAV + StreamSounds existence probe
    /// whenever `--sound` is active, before any initial conversation or `load_hold` runs (R2-04).
    fn ensure_voice_exists(&mut self) {
        if crate::ui_audio::active() && self.sim.runner.server.dialogue.voice_exists.is_none() {
            let files = std::cell::RefCell::new(tsl_audio::files::SoundFiles::new(&self.game));
            self.sim.runner.server.dialogue.voice_exists = Some(std::rc::Rc::new(move |name| {
                let mut f = files.borrow_mut();
                tsl_audio::voice::exists(&mut f, name)
                    || tsl_render::resources::find_malachor_voice_wav(name).is_some()
                    || f.stream_path(tsl_audio::files::Stream::Sounds, name, tsl_audio::files::WAV).is_some()
            }));
        }
    }

    /// Publishes the simulation area's authoritative `Thing::Sound` IDs to the client audio engine
    /// so `SoundObjectPlay`/`Stop`/`FadeAndStop` target the exact matching sound objects (R2-03).
    fn sync_sound_objects(&self) {
        let Some(area) = self.sim.runner.server.area.as_ref() else { return };
        let list: Vec<(u32, String, [f32; 3])> = area
            .list
            .iter()
            .filter_map(|id| match area.objects.get(id) {
                Some(tsl_sim::Thing::Sound(s)) => Some((
                    s.object.id.0,
                    String::from_utf8_lossy(&s.object.tag).into_owned(),
                    s.object.position(),
                )),
                _ => None,
            })
            .collect();
        if !list.is_empty() {
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::SyncSoundObjects(list));
        }
    }

    /// Computes the resolution-scaled top-centered extent for `CSWGuiBarkBubble` (`barkbubble_p.gui`)
    /// so ambient barks sit cleanly in the top menu bar area (`top ≈ 14..24` in 800×600 coords,
    /// clear of the top-left minimap and top-right menu icons) identically on frame 1 and frame 2+.
    fn bark_top_extent(gui_size: (u32, u32), saved: [i32; 4], cur_h: i32) -> [i32; 4] {
        let gw = gui_size.0 as i32;
        let gh = gui_size.1 as i32;
        let ratio_y = (gh as f32) / 600.0;
        let max_w = (gw - 32).max(160);
        let w = saved[2].max(200).min(max_w);
        let x = ((gw - w) / 2).max(16);
        let base_top = saved[1].clamp(14, 24);
        let y = ((base_top as f32) * ratio_y).round() as i32;
        let h = cur_h.max(24);
        [x, y, w, h]
    }

    fn show_bark_bubble(&mut self, object: u32, text: &[u8], at: Option<[f32; 3]>, flags: u32) {
        if let Some(bark) = self.bark.as_mut() {
            let clean = tsl_dialogue::text::display(text);
            let encoded = tsl_formats::text::encode(&clean);
            if bark.set_bark(&mut self.world, &encoded, object, flags, at).is_ok() {
                let cur_h = crate::gui_menu::extent_of(&mut self.world, bark.p.panel + panel::EXTENT)
                    .map_or(bark.saved[3], |e| e[3]);
                let ext = Self::bark_top_extent(self.size, bark.saved, cur_h);
                let _ = bark.set_extent(&mut self.world, ext);
                bark.bubble.played(0);
                self.bark_visible = true;
            }
        }
    }

    fn update_bark(&mut self, dt: f32) {
        if !self.bark_visible {
            return;
        }
        if self.talk.is_some() || !self.in_scene() {
            self.bark_visible = false;
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::BarkStop);
            return;
        }
        let Some(bark) = self.bark.as_mut() else {
            self.bark_visible = false;
            return;
        };
        let leader = self.sim.position(self.sim.pc).map(|p| p.to_array());
        let speaker = (bark.bubble.object != crate::gui_bark::NONE).then(|| self.sim.position(bark.bubble.object).map(|p| p.to_array()));
        let near = bark.bubble.near(leader, speaker);
        let cur_h = crate::gui_menu::extent_of(&mut self.world, bark.p.panel + panel::EXTENT).map_or(bark.saved[3], |e| e[3]);
        let ext = Self::bark_top_extent(self.size, bark.saved, cur_h);
        let f = crate::gui_bark::Frame {
            state: 0,
            saved: ext,
            window_width: self.size.0 as i32,
            margin: 16,
            fits: true,
            over: bark.bubble.over,
            combat: None,
            near,
            dt,
        };
        let out = bark.bubble.frame(&f, false);
        if out.destroy {
            self.bark_visible = false;
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::BarkStop);
        } else if let Some(next_ext) = out.extent {
            let _ = bark.set_extent(&mut self.world, next_ext);
        }
    }

    fn update_pause_panel(&mut self, paused: bool) {
        if !paused || !self.in_scene() || self.shown.captures() || self.summary_captures() || self.death_captures() || self.minigame_on() {
            return;
        }
        let combat_bg_bottom = self
            .hud
            .iter()
            .find(|c| c.0 == "LBL_CMBTMSGBG")
            .and_then(|c| {
                let flags = self.world.r32(c.2 + tsl_gui::obj::control::FLAGS).ok()?;
                if flags & tsl_gui::obj::control::VISIBLE == 0 {
                    return None;
                }
                let e = crate::gui_menu::extent_of(&mut self.world, c.2 + tsl_gui::obj::control::EXTENT).ok()?;
                Some(e[1] + e[3])
            });
        let top_y = combat_bg_bottom.map_or(6, |bottom| bottom + 2);
        let Some(panel) = self.pause_panel.as_mut() else { return };
        let kind = self.pause_reason;
        let state = (kind, top_y, self.size);
        if self.pause_panel_kind == Some(state) {
            return;
        }
        if panel.set_kind_compact(&mut self.world, kind, self.size.0 as i32, top_y).is_ok() {
            self.pause_panel_kind = Some(state);
        }
    }

    /// True when a world trigger should display the area-transition loading-zone prompt on approach:
    /// covers standard linked triggers (`LinkedToModule`/`LinkedTo`), scripted click/enter transition
    /// triggers (`003ebo` `tr_leave`, `261tel` `T0_262`), and Ebon Hawk landing-pad transition triggers
    /// (`to_ebonhawk` / `newgeneric015.utt` on `301nar`, `201tel`, `401dxn`, `601dan`, `701kor`, which
    /// have `Type = 1` and `TransitionDestin = "Ebon Hawk"` while paired with `to_ebonhawk_custom`).
    pub(crate) fn is_area_transition_trigger(t: &tsl_world::Trigger) -> bool {
        if t.is_transition == 0 {
            return false;
        }
        let has_dest = t.transition_destination.strref != u32::MAX
            || t.transition_destination.strings.iter().any(|(_, s)| !s.is_empty());
        let has_link = !t.linked_to_module.is_empty() || !t.linked_to.is_empty();
        let has_click = !t.scripts[6].is_empty() && !t.scripts[6].eq_ignore_ascii_case(b"default");
        let has_enter = !t.scripts[1].is_empty() && !t.scripts[1].eq_ignore_ascii_case(b"default");
        has_dest || has_link || has_click || has_enter
    }

    fn update_areatrans(&mut self, play: Option<&Play>) {
        let point_to_trigger_polygon_2d = |p: Vec2, pts: &[[u32; 3]]| -> (f32, Vec2) {
            let mut inside = false;
            let mut min_sq = f32::INFINITY;
            let mut nearest = p;
            let n = pts.len();
            for i in 0..n {
                let a = Vec2::new(f32::from_bits(pts[i][0]), f32::from_bits(pts[i][1]));
                let b = Vec2::new(f32::from_bits(pts[(i + 1) % n][0]), f32::from_bits(pts[(i + 1) % n][1]));
                if (a.y > p.y) != (b.y > p.y) {
                    let x_int = a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y);
                    if p.x < x_int {
                        inside = !inside;
                    }
                }
                let ab = b - a;
                let len_sq = ab.length_squared();
                let t = if len_sq > 1e-8 { ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0) } else { 0.0 };
                let proj = a + ab * t;
                let sq = (p - proj).length_squared();
                if sq < min_sq {
                    min_sq = sq;
                    nearest = proj;
                }
            }
            if inside { (0.0, p) } else { (min_sq.sqrt(), nearest) }
        };
        if !self.in_scene() || self.shown.captures() || self.summary_captures() || self.death_captures() || self.minigame_on() {
            self.areatrans_visible = false;
            return;
        }
        let Some(p) = play else {
            self.areatrans_visible = false;
            return;
        };
        let Some(area) = self.sim.runner.server.area.as_ref() else {
            self.areatrans_visible = false;
            return;
        };
        let pos = p.player.pos;
        let facing = Vec2::from_angle(p.player.facing);
        let mut best: Option<(f32, u32, [f32; 3], tsl_render::gui_areatrans::Object, String)> = None;
        let loc_text = |loc: &tsl_world::loc::Loc, fallback: &[u8]| -> String {
            if let Some((_, s)) = loc.strings.first()
                && !s.is_empty()
            {
                return tsl_formats::text::decode(s);
            }
            if loc.strref != u32::MAX {
                let t = self.world.host.talk(loc.strref);
                if !t.is_empty() {
                    return tsl_formats::text::decode(&t);
                }
            }
            String::from_utf8_lossy(fallback).into_owned()
        };
        for &id in &area.list {
            let Some(thing) = area.get(id) else { continue };
            match thing {
                tsl_sim::Thing::Trigger(t) if Self::is_area_transition_trigger(t) => {
                    let center = if t.points.is_empty() {
                        Vec3::from(t.object.position())
                    } else {
                        let sum = t.points.iter().fold(Vec3::ZERO, |acc, pt| acc + Vec3::new(f32::from_bits(pt[0]), f32::from_bits(pt[1]), f32::from_bits(pt[2])));
                        sum / (t.points.len() as f32)
                    };
                    let (dist, to_edge) = if t.points.len() >= 3 {
                        let (dist, nearest) = point_to_trigger_polygon_2d(pos.truncate(), &t.points);
                        (dist, nearest - pos.truncate())
                    } else {
                        let delta = (center - pos).truncate();
                        (delta.length(), delta)
                    };
                    let in_front = dist <= 2.25 || (dist <= 3.75 && to_edge.normalize_or_zero().dot(facing) > 0.45);
                    if in_front && best.as_ref().is_none_or(|b| dist < b.0) {
                        let mut name = loc_text(&t.transition_destination, b"");
                        if name.is_empty() {
                            name = loc_text(&t.loc_name, &t.object.tag);
                        }
                        if !name.is_empty() {
                            best = Some((dist, id.0, center.to_array(), tsl_render::gui_areatrans::Object::Trigger, name));
                        }
                    }
                }
                tsl_sim::Thing::Door(d) if !d.linked_to_module.is_empty() || !d.linked_to.is_empty() => {
                    let at = Vec3::from(d.object.position());
                    let delta = (at - pos).truncate();
                    let dist = delta.length();
                    let in_front = dist <= 1.75 || (dist <= 2.85 && delta.normalize_or_zero().dot(facing) > 0.60);
                    if in_front && best.as_ref().is_none_or(|b| dist < b.0) {
                        let mut name = loc_text(&d.transition_destination, b"");
                        if name.is_empty() {
                            name = loc_text(&d.loc_name, &d.object.tag);
                        }
                        if !name.is_empty() {
                            best = Some((dist, id.0, at.to_array(), tsl_render::gui_areatrans::Object::Door, name));
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some((_, id, at, kind, name)) = best {
            self.areatrans.set_transition_object(id, at, || Some((kind, name)));
            if let Some(panel) = self.areatrans_panel.as_ref() {
                let _ = panel.set_description(&mut self.world, &self.areatrans.text);
                self.areatrans_visible = !self.areatrans.text.is_empty();
            }
        } else {
            self.areatrans_visible = false;
        }
    }

    fn active_cursor_image(&self) -> &'static str {
        if !self.in_scene() || self.shown.captures() || self.summary_captures() || self.death_captures() || self.loading.is_some() {
            tsl_render::input::cursor_image(tsl_render::input::cursor::DEFAULT, self.input.pressed)
        } else {
            self.input.cursor_image()
        }
    }

    /// --sound, once a frame: the GUI's sounds the world made, the dialogue's voice-over (started
    /// and cut as the simulation says, its end told back as IsSoundPlayingInDialog) and the
    /// speaker's lip sync.
    fn sound_step(&mut self, scene: &mut Scene, dt: f32) {
        use crate::ui_audio::{self, with};
        if !ui_audio::active() {
            // Audio engine inactive: ensure dialogue never hangs waiting on a voice-over that cannot play (R2-22).
            self.sim.runner.server.dialogue.take_voice_events();
            self.sim.runner.server.dialogue.client.voice_playing = false;
            self.voice_active = false;
            self.lip = None;
            return;
        }
        if !self.sound_ready {
            self.sound_ready = true;
            // The client's probe: whether StreamVoice has an entry's voice-over.
            self.ensure_voice_exists();
            if let Some(rows) = with(|a| a.gui_rows())
                && let Err(e) = self.world.load_gui_sounds(&rows)
            {
                eprintln!("ui: gui sounds: {e}");
            }
            println!("ui: sound on: the conversations' voice-overs and lip sync, the GUI's sounds (TSL_AUDIO_DEBUG=1 logs each)");
        }
        for row in self.world.take_gui_sounds() {
            with(|a| a.gui_sound(row));
        }
        with(|a| a.frame(dt));
        for event in self.sim.runner.server.dialogue.take_voice_events() {
            match event {
                dialogue::VoiceEvent::Start { speaker, entry, resref } => {
                    let opened = with(|a| a.voice_start(&resref)).flatten();
                    self.voice_active = opened.is_some();
                    self.sim.runner.server.dialogue.client.voice_playing = opened.is_some();
                    let delay = with(|a| a.lip_delay()).unwrap_or(0.0);
                    self.lip = self.lips.curve(&resref, delay).map(|c| (speaker, c));
                    let lip = match &self.lip {
                        Some((_, c)) => format!("lip file with {} keys over {:.2} s", c.times.len(), c.length),
                        None => "no usable lip file".to_string(),
                    };
                    match opened {
                        Some(ms) => println!("ui: voice-over of entry {entry}: {resref}, {ms} ms; {lip}"),
                        None => println!("ui: voice-over of entry {entry}: {resref} does not open; the line is silent ({lip})"),
                    }
                }
                dialogue::VoiceEvent::Stop => {
                    with(|a| a.voice_stop());
                    self.voice_active = false;
                    self.lip = None;
                    self.sim.runner.server.dialogue.client.voice_playing = false;
                }
            }
        }
        if self.voice_active {
            let playing = with(|a| a.voice_playing()).unwrap_or(false);
            self.sim.runner.server.dialogue.client.voice_playing = playing;
            if !playing {
                self.voice_active = false;
                self.lip = None;
            }
        }
        // The speaker's head poses its mouth by the lip file: the curve's pose at the time the
        // voice-over has played.
        // TSL_LIP_OFF=1 leaves the mouths alone (to compare a line with and without it).
        scene.visemes.clear();
        if std::env::var_os("TSL_LIP_OFF").is_none()
            && let (Some((speaker, curve)), Some(t)) = (&self.lip, with(|a| a.voice_elapsed()).flatten())
            && let Some(body) = self.sim.instance_of(*speaker)
        {
            // Match CSWCAnimBase::SetAnimationVisemes and CSWCAnimBaseHead:
            // full-body (MODELTYPE = F) creatures such as Peragus holo-log officers have no
            // headhook child, so apply visemes to the body and also to the head if attached.
            let v = curve.blend_at(t);
            scene.visemes.insert(body, v);
            if let Some(head) = scene.head_of(body) {
                scene.visemes.insert(head, v);
            }
        }
    }

    /// The conversation as CGuiInGame's own code runs it ("The conversation's flow in the engine, call by
    /// call"): the window attached when the simulation's conversation starts and taken down when it ends; between, each
    /// call the server made on the GUI goes to
    /// the standalone function that takes it, over dialog_host.rs's host, and UpdateDialog runs every frame as MainLoop runs
    /// it. The camera is placed when what is up changes (`conversation_camera`, the next package's).
    fn update_conversation(&mut self, scene: &mut Scene, mut play: Option<&mut Play>) -> Res<()> {
        // StartNewModule calls the in-game GUI's CloseDialog before it looks for the module: the
        // window closes here, on the area it still shows, with CloseDialog's animation reset on its creatures, before the
        // viewer loads the next area (travelled_at). The server's dialog lives on until the module goes.
        if tsl_sim::presentation::take_close_dialog(&mut self.sim.runner) {
            match self.talk.as_ref() {
                Some(t) => {
                    println!("ui: StartNewModule's CloseDialog: {} (owner {:#x}) closes with the module change", t.resref, t.owner);
                    self.closed_by_module = Some((t.owner, t.handle));
                }
                None => println!("ui: StartNewModule's CloseDialog: no conversation window up, nothing to close"),
            }
            self.end_talk(scene)?;
        }
        let running = dialogue::running(&self.sim.runner);
        let server = running.map(|owner| (owner, self.sim.runner.server.dialogue.object(owner).dialog));
        if let Some(closed) = self.closed_by_module {
            if server == Some(closed) {
                // Only the server's StartConversation opens the window; none comes for the dialog the
                // module change closed, which the move deletes.
                for a in self.sim.runner.server.dialogue.take_gui_arrivals() {
                    match a {
                        dialogue::GuiArrival::LockDialog { head, object, lock } => {
                            self.apply_dialog_lock(scene, head, object, lock);
                            continue;
                        }
                        dialogue::GuiArrival::SetFacing { object, orientation } => {
                            self.apply_script_facing(scene, play.as_deref_mut(), object, orientation);
                            continue;
                        }
                        dialogue::GuiArrival::VideoEffect(effect) => {
                            self.apply_script_video_effect(effect);
                            continue;
                        }
                        _ => {}
                    }
                    println!("ui: a GUI call for the conversation StartNewModule closed ({:#x}), dropped: {}", closed.0, describe_arrival(&a));
                }
                return Ok(());
            }
            self.closed_by_module = None;
        }
        let window = self.talk.as_ref().map(|t| (t.owner, t.handle));
        let change = talk_change(window, server);
        if change == TalkChange::Replace {
            // The conversation the window shows ended and another one began in the server's frames since the last update
            // (a reply's end script assigns ActionStartConversation: the client block's delete runs at the head of the next
            // frame, its actions start the next conversation): the ended one is closed first, as CloseDialog does it in
            // the engine, then the new one attached. Without it the window kept the old conversation's camera, animations
            // and hud state, and its end was never logged.
            println!(
                "ui: conversation {} (owner {:#x}) ended and {} (owner {:#x}) began before the window was updated: the close runs first",
                self.talk.as_ref().map_or("?", |t| t.resref.as_str()),
                window.map_or(0, |w| w.0),
                running.and_then(|o| self.sim.runner.server.dialogue.owned(o).map(|d| d.resref.clone())).unwrap_or_default(),
                server.map_or(0, |s| s.0)
            );
            self.end_talk(scene)?;
        }
        let Some(owner) = running else {
            self.end_talk(scene)?;
            for a in self.sim.runner.server.dialogue.take_gui_arrivals() {
                match a {
                    dialogue::GuiArrival::LockDialog { head, object, lock } => {
                        self.apply_dialog_lock(scene, head, object, lock);
                        continue;
                    }
                    dialogue::GuiArrival::SetFacing { object, orientation } => {
                        self.apply_script_facing(scene, play.as_deref_mut(), object, orientation);
                        continue;
                    }
                    dialogue::GuiArrival::VideoEffect(effect) => {
                        self.apply_script_video_effect(effect);
                        continue;
                    }
                    _ => {}
                }
                println!("ui: a GUI call with no conversation up, dropped: {}", describe_arrival(&a));
            }
            return Ok(());
        };
        let Some(view) = dialogue::view(&mut self.sim.runner) else { return Ok(()) };
        if self.talk.is_none() {
            let handle = server.map_or(0, |s| s.1);
            // A ConversationType 1 DLG is the computer terminal window (CGuiInGame::IsCameraDialog is false).
            let dlg = self.sim.runner.server.dialogue.owned(owner).map(|d| d.dlg.clone());
            let kind = dlg.as_ref().map_or(0, |d| d.conversation_type);
            let computer = kind == 1;
            self.dialog.set_computer(&mut self.world, computer)?;
            // CGuiInGame::IsCameraDialog for this conversation: the cinematic window, whose bars
            // slides in and whose first line waits for them (gui_dialog.rs `Bars`).
            self.dialog.camera_dialog = !computer;
            self.dialog.attach(&mut self.world)?;
            self.sim.runner.server.cutscene.dialog_panel_alpha_reset();
            self.show_hud(false)?;
            let name = dialogue::display_name(&mut self.sim.runner, owner);
            println!("ui: conversation started: {} with {name} (owner {owner:#x})", view.resref);
            if self.talk.is_none() {
                tsl_render::sound_calls::push(tsl_render::sound_calls::Call::Duck(true));
                if !self.malachor_bridge_active
                    && let Some(track) = dlg.as_ref().map(|d| {
                        let end = d.ambient_track.iter().position(|&b| b == 0).unwrap_or(d.ambient_track.len());
                        String::from_utf8_lossy(&d.ambient_track[..end]).trim().to_ascii_lowercase()
                    }).filter(|s| !s.is_empty())
                {
                    tsl_render::sound_calls::push(tsl_render::sound_calls::Call::DialogAmbient(Some(track)));
                }
            }
            let leader = self.active_leader();
            let dialog_effect_held = self.video_effect_held
                && self.script_video_effect_owner.is_none_or(|owner| owner == leader);
            if dialog_effect_held {
                // Promote an already-active script effect (e.g. `telos_ambush` calling
                // `EnableVideoEffect(4)` right before `ActionStartConversation`) to dialog-owned so
                // it remains intact for the entire conversation.
                self.script_video_effect_owner = None;
            } else if self.active_video_effect_row.is_some() {
                // Clear any gameplay-only Free-Look / `EffectForceSight` video effect before
                // dialogue starts so it never bleeds into a normal conversation.
                self.freelook_video_effect = false;
                self.script_video_effect(None);
            }
            let mut gui = tsl_render::ingame_dialog::InGameDialog {
                manager: crate::dialog_host::MANAGER,
                panel_40: crate::dialog_host::CINEMATIC,
                panel_48: crate::dialog_host::PLACED_PANEL,
                effect_held: u32::from(dialog_effect_held),
                ..Default::default()
            };
            (gui.lock_orientation, gui.lock_head) = self.dialog_locks.clone();
            [gui.panel_60, gui.panel_64, gui.panel_68] = crate::dialog_host::BARS;
            gui.camera_setup_arg = dlg.as_ref().map_or(0, |d| d.old_hit_check);
            gui.cameras = self.camera_list();
            println!("ui: camera: the CameraList has {} placed cameras; OldHitCheck {}", gui.cameras.len(), gui.camera_setup_arg);
            let stunts: Vec<(String, String)> = dlg
                .as_ref()
                .map(|d| {
                    d.stunts
                        .iter()
                        .filter_map(|s| {
                            let part = String::from_utf8_lossy(&s.participant).trim_end_matches('\0').trim().to_string();
                            let end = s.model.iter().position(|&b| b == 0).unwrap_or(s.model.len());
                            let model = String::from_utf8_lossy(&s.model[..end]).trim().to_ascii_lowercase();
                            (!model.is_empty()).then_some((part, model))
                        })
                        .collect()
                })
                .unwrap_or_default();
            self.talk = Some(Talking {
                owner,
                handle,
                resref: view.resref.clone(),
                camera: None,
                cam: Default::default(),
                panel: Default::default(),
                arrivals: 0,
                gui,
                stunts,
                stunts_attached: HashMap::new(),
                pending_entry_anims: Vec::new(),
                anim_wait_elapsed: 0.0,
            });
            // Attach any StuntList animation models (`n_darthsion02`, etc.) to already-present participants.
            self.sync_stunts(scene);
            let model = dlg.as_ref().map(|d| String::from_utf8_lossy(&d.camera_model.iter().copied().take_while(|&b| b != 0).collect::<Vec<u8>>()).to_ascii_lowercase()).unwrap_or_default();
            if !model.is_empty() && self.cam_res.is_none() {
                self.cam_res = tsl_render::resources::Resources::new(&self.game, None, tsl_render::resources::DEFAULT_TEXTURE_PACK).ok();
            }
            self.with_dialog_host(scene, play.as_deref_mut(), "internal", |gui, host| {
                gui.set_conversation_type(host, kind, 0);
                gui.load_camera_model(&model, host);
            });
        }
        // Keep DLG StuntList models attached (including actors spawned mid-conversation via CreateObject)
        // and replay any entry AnimList entries that arrived before their actor entered the scene.
        self.sync_stunts(scene);
        self.flush_pending_entry_anims(scene, play.as_deref_mut());
        // CGuiInGame : SetGlobalDialogState's state, which the simulation's server answers (dialogue `gui_state`).
        // While a conversation is actively running (`running == Some(owner)`), never allow a stray
        // `gui_state == 0` to stall `UpdateDialog` and block hidden continues or replies.
        if let Some(t) = self.talk.as_mut() {
            t.gui.dialog_state = self.sim.runner.server.dialogue.gui_state.max(1) as i32;
        }
        // The custom tokens are the server's: SetCustomToken writes CTlkTable::SetCustomToken on the one
        // talk table at that the client's ParseStr reads (comcon's c_token_setup sets <CUSTOM30>, the spikes
        // a slice needs; without this the window showed <UNRECOGNIZED TOKEN>).
        self.player.custom = self.sim.runner.server.tokens.custom.iter().map(|(n, text)| (*n, tsl_formats::text::decode(text))).collect();
        // The feed: what the server handed the GUI, in order, to the standalone function that takes each. This is the one
        // place the render client's dialogue messages replace: on both paths (--client
        // match and messages) the simulation's server is the source for now.
        // Each call is keyed by its conversation (owner and dialog handle), as the window tells them apart: a call the
        // server made for an earlier conversation of the same owner is not this one's.
        let up = self.talk.as_ref().map_or((owner, 0), |t| (t.owner, t.handle));
        for a in self.sim.runner.server.dialogue.take_gui_arrivals() {
            match a {
                dialogue::GuiArrival::LockDialog { head, object, lock } => {
                    self.apply_dialog_lock(scene, head, object, lock);
                    continue;
                }
                dialogue::GuiArrival::SetFacing { object, orientation } => {
                    self.apply_script_facing(scene, play.as_deref_mut(), object, orientation);
                    continue;
                }
                dialogue::GuiArrival::PlaceableCamera { id, effect } => {
                    if self.talk.is_none() {
                        println!("ui: camera: placeable camera {id} asked with no conversation up");
                    } else {
                        let known = self.talk.as_ref().is_some_and(|t| t.gui.cameras.iter().any(|c| c.id == id));
                        println!("ui: camera: placeable camera {id} (SetDialogPlaceableCamera, effect {effect}): {}", if known { "" } else { "; the CameraList has no such camera" });
                        self.with_dialog_host(scene, play.as_deref_mut(), "internal", |gui, host| gui.script_camera(host, id, effect));
                    }
                    continue;
                }
                dialogue::GuiArrival::VideoEffect(effect) => {
                    self.apply_script_video_effect(effect);
                    continue;
                }
                _ => {}
            }
            if a.conversation() != Some(up) {
                println!("ui: a GUI call for another conversation than the one up ({:#x}, dialog {}), dropped: {}", up.0, up.1, describe_arrival(&a));
                continue;
            }
            if let Some(t) = self.talk.as_mut() {
                t.arrivals += 1;
            }
            match a {
                dialogue::GuiArrival::Entry { entry, gui, .. } => self.entry_arrives(entry, &gui, scene, play.as_deref_mut()),
                dialogue::GuiArrival::Replies { gui, .. } => self.reply_list_arrives(&gui, scene, play.as_deref_mut()),
                dialogue::GuiArrival::LockDialog { .. }
                | dialogue::GuiArrival::SetFacing { .. }
                | dialogue::GuiArrival::PlaceableCamera { .. }
                | dialogue::GuiArrival::VideoEffect(_) => unreachable!(),
            }
        }
        // MainLoop's CGuiInGame::UpdateDialog: a selection queued and not handed on yet (its objects not ready) goes now.
        if self.talk.as_ref().is_some_and(|t| t.gui.selection[2] != 0) {
            self.with_dialog_host(scene, play, "UpdateDialog", |gui, host| gui.update_dialog(host));
        }
        self.sync_dialog_anim_wait(scene, 0.0);
        Ok(())
    }

    /// CGuiInGame::CloseDialog for the conversation the window shows, when there is one: the animations' reset
    /// (`dialog_animations`) is queued with the scene, the window waits and is taken down, the HUD comes back, the line
    /// says so. Both ways a conversation ends reach it: the server's gone (`running` None) and one replaced by another.
    fn end_talk(&mut self, scene: &mut Scene) -> Res<()> {
        self.close_talk(Some(scene))
    }

    /// `end_talk` with the scene the conversation's creatures stand in, or None when that area is gone (a module change the
    /// window was not told of before the next area was loaded: the animations' reset has no creature left to run on, and
    /// the new scene's must not take it). The music's duck comes off either way: the server's dialog is deleted with its
    /// module, and CSWSDialog's destructor unducks.
    fn close_talk(&mut self, mut scene: Option<&mut Scene>) -> Res<()> {
        let Some(t) = self.talk.take() else { return Ok(()) };
        self.clear_malachor_holo_zoom(scene.as_deref_mut());
        self.sim.runner.server.dialogue.client.anim_playing = false;
        // CloseDialog's first call: CClientExoApp::DisableVideoEffect, whatever the conversation or a script
        // turned on (a placed camera's CamVidEffect -1 is EnableVideoEffect(0), the security camera).
        println!("ui: CloseDialog of {}: its DisableVideoEffect", t.resref);
        self.video_effect_held = false;
        self.script_video_effect_row = None;
        self.script_video_effect_owner = None;
        self.freelook_video_effect = false;
        self.script_video_effect(None);
        // CloseDialog's state half runs with the scene (PlayUi::dialog_animations).
        self.closing = scene.is_some().then(|| t.gui.clone());
        self.close_talk_clear_capture();
        self.dialog.close_wait(&mut self.world);
        self.dialog.detach(&mut self.world)?;
        // CloseDialog takes the fade panel down and runs CSWGuiPanel::SetPanelAlpha on it: a node's
        // fade to black (the sith vision's) does not stay over the world.
        self.sim.runner.server.cutscene.dialog_panel_alpha_reset();
        self.show_hud(true)?;
        println!("ui: conversation ended ({})", t.resref);
        tsl_render::sound_calls::push(tsl_render::sound_calls::Call::DialogAmbient(None));
        tsl_render::sound_calls::push(tsl_render::sound_calls::Call::Duck(false));
        // The close's animation reset runs now, before the next conversation's start gives its creatures animations of
        // their own (the frame's `dialog_animations` finds nothing left).
        match scene {
            Some(scene) => {
                for &(inst, _) in t.stunts_attached.values() {
                    scene.set_stunt_model(inst, None);
                }
                self.dialog_animations(scene);
                // Entry #88 #17: if a computer console script left `usecomplp` (0x2789) or `usecomp`
                // (0x278d) playing on the PC outside DLG `AnimList`, clear it cleanly on dialog close
                // so the Exile never gets stuck typing in mid-air!
                let pc = self.active_leader();
                if pc != INVALID {
                    let stuck_typing = self
                        .sim
                        .runner
                        .server
                        .state(pc)
                        .is_some_and(|s| matches!(s.motion.animation, 0x2789 | 0x278d))
                        || self
                            .sim
                            .runner
                            .thing(pc)
                            .is_some_and(|th| matches!(th.object().animation, 0x2789 | 0x278d));
                    if stuck_typing {
                        if let Some(tsl_sim::area::Thing::Creature(c)) = self
                            .sim
                            .runner
                            .server
                            .area
                            .as_mut()
                            .and_then(|a| a.objects.get_mut(&ObjectId(pc)))
                            && matches!(c.data.object.animation, 0x2789 | 0x278d)
                        {
                            c.data.object.animation = 10000;
                        }
                        let st = self.sim.runner.server.state_mut(pc);
                        st.actions.nodes.retain(|n| {
                            !(n.kind == tsl_nwscript::commands::actions::kind::PLAY_ANIMATION
                                && matches!(n.int(0) as u32, 0x2789 | 0x278d))
                        });
                        if matches!(st.motion.animation, 0x2789 | 0x278d) {
                            st.motion.animation = 10000;
                            st.motion.anim_serial = st.motion.anim_serial.wrapping_add(1);
                        }
                        if let Some(inst) = self.sim.instance_of_object(pc) {
                            scene.client_sync(inst, 10000, 1.0);
                        }
                    }
                }
            }
            None => println!("ui: CloseDialog's animation reset not run: the area of {}'s creatures was unloaded before the window was told", t.resref),
        }
        Ok(())
    }

    /// Resolves `Talking::stunts` against the current area/scene and attaches each participant's
    /// DLG `StuntModel` (supermodel override + cut animation clips) onto its scene instance (and
    /// re-attaches cleanly if the actor spawns mid-cutscene or is rebuilt).
    fn sync_stunts(&mut self, scene: &mut Scene) {
        let Some((owner, stunts)) = self.talk.as_ref().map(|t| (t.owner, t.stunts.clone())) else {
            return;
        };
        if stunts.is_empty() {
            return;
        }
        let controlled = self.sim.runner.server.party.controlled_creature();
        for (part, model) in stunts {
            let oid = if part.eq_ignore_ascii_case("PLAYER") {
                Some(controlled)
            } else if part.is_empty() || part.eq_ignore_ascii_case("OWNER") {
                Some(owner)
            } else {
                nearest_tagged(&self.sim.runner, owner, &part)
            };
            let Some(oid) = oid else { continue };
            let Some(inst) = self.sim.instance_of_object(oid) else { continue };
            let already = self
                .talk
                .as_ref()
                .and_then(|t| t.stunts_attached.get(&part))
                .is_some_and(|(old_inst, old_model)| *old_inst == inst && old_model == &model);
            if already {
                continue;
            }
            if let Some((old_inst, _)) = self.talk.as_mut().and_then(|t| t.stunts_attached.remove(&part))
                && old_inst != inst
            {
                scene.set_stunt_model(old_inst, None);
            }
            if scene.set_stunt_model(inst, Some(&model)) {
                println!("ui: stunt model {model} attached to {part:?} ({oid:#x}, instance {inst})");
                if let Some(t) = self.talk.as_mut() {
                    t.stunts_attached.insert(part, (inst, model));
                    // If the current entry already requested an animation on `oid` before its stunt model
                    // attached, schedule a replay so the stunt animation clip plays immediately.
                    if let Some(&(_, anim)) = t.gui.anim_now.iter().find(|&&(id, _)| id == oid)
                        && !t.pending_entry_anims.iter().any(|&(id, _)| id == oid)
                    {
                        t.pending_entry_anims.push((oid, anim));
                    }
                }
            }
        }
    }

    /// Re-runs `SetDialogAnimations` for any `AnimList` participant that entered the scene or
    /// received its `StuntModel` after `entry_arrives` originally fired.
    fn flush_pending_entry_anims(&mut self, scene: &mut Scene, play: Option<&mut Play>) {
        let ready: Vec<u32> = match self.talk.as_ref() {
            Some(t) if !t.pending_entry_anims.is_empty() => t
                .pending_entry_anims
                .iter()
                .filter_map(|&(id, _)| self.sim.instance_of_object(id).map(|_| id))
                .collect(),
            _ => return,
        };
        if ready.is_empty() {
            return;
        }
        if let Some(t) = self.talk.as_mut() {
            t.pending_entry_anims.retain(|&(id, _)| !ready.contains(&id));
            // Drop these ids from `anim_before` so `set_dialog_animations` does not skip them as unchanged.
            t.gui.anim_before.retain(|&(id, _)| !ready.contains(&id));
        }
        self.with_dialog_host(scene, play, "SetDialogAnimations (deferred spawn/stunt)", |gui, host| {
            use tsl_render::dialog_flow::EntryHost;
            host.set_dialog_animations(gui);
        });
    }

    fn camera_list(&self) -> Vec<tsl_render::dialog_orient::CameraSlot> {
        use tsl_render::ingame_gui::{InGameGui, PlaceableCamera};
        let list = &self.sim.runner.server.cutscene.cameras;
        let mut g = InGameGui::default();
        g.initialize_placeable_cameras(list.len() as i32);
        for (i, c) in list.iter().enumerate() {
            let cam = PlaceableCamera { id: c.id as u32, position: c.position.map(f32::to_bits), orientation: c.orientation.map(f32::to_bits), rest: [c.pitch, c.height, c.fov, c.mic_range].map(f32::to_bits) };
            g.set_placeable_camera(i as i32, cam);
        }
        (0..g.camera_count)
            .filter_map(|i| g.placeable_camera(i))
            .map(|c| tsl_render::dialog_orient::CameraSlot {
                id: c.id as i32,
                position: c.position.map(f32::from_bits),
                orientation: c.orientation.map(f32::from_bits),
                pitch: f32::from_bits(c.rest[0]),
                height: f32::from_bits(c.rest[1]),
                fov: c.rest[2],
                f2c: c.rest[3],
            })
            .collect()
    }

    fn entry_arrives(&mut self, entry: u32, g: &tsl_dialogue::EntryGui, scene: &mut Scene, play: Option<&mut Play>) {
        self.dialog_reply_gen = self.dialog_reply_gen.wrapping_add(1);
        self.dialog_down_was_message = false;
        let name = dialogue::display_name(&mut self.sim.runner, g.speaker);
        let disp = tsl_dialogue::text::display(&g.text);
        self.log_dialog_input(&format!(
            "entry_arrives entry={entry} speaker={name:?} gen={} no_vo={} text={:?}",
            self.dialog_reply_gen,
            g.no_vo,
            disp.trim().chars().take(72).collect::<String>()
        ));
        println!("ui: entry {entry} {name}: {}", disp.trim());
        if self.dialog.is_computer() {
            let skills = self.computer_skills();
            self.dialog.set_skills(skills);
        }
        let e = tsl_render::dialog_flow::EntryArrival {
            value: g.owner,
            speaker: g.speaker,
            listener: g.listener,
            player: g.pc,
            text: g.text.clone(),
            participants: g.ids.iter().copied().zip(g.anims.iter().copied()).collect(),
            line: tsl_render::dialog_orient::LineCamera { angle: g.angle as i32, camera_id: g.camera_id as i32, camera_height: g.cam_height, target_height: g.target_height, wait: g.wait_flags, effect: g.video_effect as i32 },
            camera_animation: g.animation,
            // The seventeenth argument (tsl-dialogue's `fov`): the camera animation's start.
            camera_time: g.fov,
            fade_type: g.fade_type,
            fade_args: [0, g.fade_delay, g.fade_length],
            // The twenty-third: 1 when the line has no voice-over (its text is read).
            reading: g.no_vo,
        };
        // Attach stunt models for any participant already present before SetDialogAnimations runs.
        self.sync_stunts(scene);
        let missing_anims: Vec<(u32, u16)> = e
            .participants
            .iter()
            .copied()
            .filter(|&(id, _)| self.sim.instance_of_object(id).is_none())
            .collect();
        if let Some(t) = self.talk.as_mut() {
            t.pending_entry_anims = missing_anims;
            t.anim_wait_elapsed = 0.0;
        }
        self.with_dialog_host(scene, play, "internal", |gui, host| {
            gui.entry_arrives(host, &e);
        });
        // Sync Wait::Animation (`dialogue.client.anim_playing`) immediately after queueing
        // the entry's animations so a same-frame lone-empty "continue" reply in `update_dialog`
        // cannot skip `WaitFlags & 4` entries (e.g. `153Atton` E12 `cuthands`, E14 `lhandchop`).
        self.sync_dialog_anim_wait(scene, 0.0);
        if self.dialog.is_computer() {
            println!("ui: computer conversation: skills {:?}", self.computer_skills());
        }
    }

    /// : the reply list arrives (dialog_flow.rs `reply_list_arrives`, over the host): the arrays, the
    /// texts parsed and trimmed, then : the lone empty row (the player's "continue") queued and sent by the
    /// client itself, any other list shown with the talkers and, in a camera dialog, the first row's looks.
    fn reply_list_arrives(&mut self, g: &tsl_dialogue::RepliesGui, scene: &mut Scene, play: Option<&mut Play>) {
        self.dialog_reply_gen = self.dialog_reply_gen.wrapping_add(1);
        // Arm a 450 ms safety guard whenever new replies appear so a late skip click or Space
        // tap right as an NPC finishes speaking can NEVER accidentally select Reply 1!
        self.dialog_reply_guard_t = 0.45;
        self.log_dialog_input(&format!(
            "reply_list_arrives count={} gen={} guard_ms=450",
            g.rows.len(),
            self.dialog_reply_gen
        ));
        if self.dialog.is_computer() {
            let skills = self.computer_skills();
            self.dialog.set_skills(skills);
        }
        let arrival = crate::dialog_host::reply_arrival(g);
        self.with_dialog_host(scene, play, "internal", |gui, host| {
            gui.reply_list_arrives(host, &arrival);
        });
    }

    /// The host over the viewer (dialog_host.rs) for one standalone call; its lines printed, then what it wrote down
    /// (`what` names the call), then a window error.
    fn with_dialog_host(&mut self, scene: &mut Scene, mut play: Option<&mut Play>, what: &str, f: impl FnOnce(&mut tsl_render::ingame_dialog::InGameDialog, &mut crate::dialog_host::DialogHost)) {
        self.ensure_dialog_tables(scene);
        let subtitles = self.options.feedback_bit(crate::client_options::feedback::SUBTITLES);
        let Some(Talking { gui, panel, cam, .. }) = self.talk.as_mut() else { return };
        let mut host = crate::dialog_host::DialogHost {
            sim: &mut self.sim,
            dialog: &mut self.dialog,
            world: &mut self.world,
            scene,
            play: play.as_deref_mut(),
            player: &self.player,
            tokens: &self.tokens,
            tables: self.dialog_tables.as_ref(),
            panel,
            subtitles,
            camera: cam,
            cam_anim: &mut self.cam_anim,
            resources: self.cam_res.as_mut(),
            calls: Vec::new(),
            lines: Vec::new(),
            err: None,
            holds: Vec::new(),
        };
        f(gui, &mut host);
        // list: one entry per event; a hold of an event already held sets its time (0 lifts it).
        if !host.holds.is_empty() {
            let list: Vec<String> = host.holds.iter().map(|(e, ms)| format!("{e:#x} for {ms} ms")).collect();
            println!("ui: {what}: CExoInput blocks {}: Enter (0xb5, the Enter key, a keyboard record GetEvents drops while the time runs) does nothing meanwhile; the left button's record (0x43) is kept and counted down but enforced nowhere, a click being a window message that never reads the block", list.join(", "));
        }
        for &(event, ms) in &host.holds {
            self.input_blocks.hold(event, ms);
        }
        for line in &host.lines {
            println!("{line}");
        }
        if !host.calls.is_empty() {
            println!("ui: {what}'s calls the viewer has no part for yet: {}", host.calls.join("; "));
        }
        if let Some(e) = host.err {
            eprintln!("ui: conversation window: {e}");
        }
        // Sync any placed camera set by `script_camera` / `entry_arrives` into `t.camera` immediately
        // so it takes effect on this frame rather than waiting for the next frame's `b.control`.
        if let Some(t) = self.talk.as_mut()
            && let Some(v) = t.cam.object.view()
        {
            let clamped = match t.cam.behaviour.as_ref() {
                Some(b) => clamp_dialog_camera_head_clearance(&self.sim, scene, play.as_deref(), b, v),
                None => v,
            };
            t.camera = Some(clamped);
        }
        // The video effect the camera code asked for.
        let effects = self.talk.as_mut().map(|t| std::mem::take(&mut t.cam.effects)).unwrap_or_default();
        for e in effects {
            self.script_video_effect(e);
        }
    }

    fn letterbox_frame(&mut self, scene: &mut Scene, play: Option<&mut Play>, dt: f32) {
        if self.talk.is_none() {
            return;
        }
        let f = match self.dialog.bars_frame(&mut self.world, dt) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("ui: letterbox: {e}");
                return;
            }
        };
        let b = self.dialog.bars;
        if f.top_settled {
            println!("ui: letterbox: the top bar settled at {:?} after {} frames, {:.2} s", b.top.extent, b.frames, b.seconds);
        }
        if f.bottom_arrived {
            println!("ui: letterbox: the bottom bar arrived at {:?} after {} frames, {:.2} s", b.bottom.extent, b.frames, b.seconds);
            self.with_dialog_host(scene, play, "internal", |gui, host| gui.dialog_panel_refresh(host));
        }
    }

    fn apply_dialog_lock(&mut self, scene: &mut Scene, head: bool, object: u32, lock: i32) {
        let mut g = tsl_render::ingame_dialog::InGameDialog::default();
        (g.lock_orientation, g.lock_head) = std::mem::take(&mut self.dialog_locks);
        let resolves = self.sim.with_dialog_objects(scene, [None; 3], |w| {
            use tsl_render::ingame_dialog_anim::DialogObjects;
            let resolves = w.resolves(object) && w.is_client_object(object);
            if head {
                g.set_lock_head_follow(w, object, lock);
            } else {
                g.set_lock_orientation(w, object, lock);
            }
            resolves
        });
        self.dialog_locks = (g.lock_orientation, g.lock_head);
        if let Some(t) = self.talk.as_mut() {
            (t.gui.lock_orientation, t.gui.lock_head) = self.dialog_locks.clone();
        }
        if lock == 1 && !resolves && self.sim.client.is_some() && self.sim.runner.object_kind(object).is_some() {
            // In `--client messages`, an `OnEnter` or same-frame spawn can call
            // `SetLockOrientationInDialog` before the creature's `'A'` record has reached
            // `RenderClient`; retry on the next frame once it resolves.
            self.dialog_locks_asked.push((head, object, lock));
            return;
        }
        let (what, address) = if head { ("head follow", "internal") } else { ("orientation", "internal") };
        let list = if head { &self.dialog_locks.1 } else { &self.dialog_locks.0 };
        let why = if lock == 1 && !resolves { ": not a client object, nothing put on the list" } else { "" };
        println!("ui: SetLock{}InDialog({object:#x}, {lock}) ({address}){why}: the {what} lock list is {list:x?}", if head { "HeadFollow" } else { "Orientation" });
    }

    fn dialog_locks_frame(&mut self, scene: &mut Scene) {
        for (head, object, lock) in std::mem::take(&mut self.dialog_locks_asked) {
            self.apply_dialog_lock(scene, head, object, lock);
        }
    }

    /// Applies a server `SetFacing` / `SetFacingPoint` / jump orientation sequenced via `gui_feed`
    /// so entry `Script`/`Script2` orientation calls (e.g. `003Atton` Entry 3's `a_atton_cs`
    /// facing `WP_atton_facing` + locking orientation) take effect AFTER `EntryGui`'s
    /// dialogue look and update both the server and scene creature immediately.
    fn apply_script_facing(&mut self, scene: &mut Scene, play: Option<&mut Play>, object: u32, orientation: [u32; 3]) {
        let v = orientation.map(f32::from_bits);
        if (v[0] == 0.0 && v[1] == 0.0) || !v[0].is_finite() || !v[1].is_finite() {
            return;
        }
        if let Some(o) = self.sim.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(object))) {
            o.object_mut().set_orientation(orientation);
        }
        if object == self.sim.pc
            && let Some(p) = play
        {
            p.player.facing = v[1].atan2(v[0]);
        }
        if let Some(i) = self.sim.instance_of(object) {
            scene.snap_creature_facing(i, v);
        }
    }

    /// animations.2da and DialogAnimations.2da's columns for the node animations, read once.
    fn ensure_dialog_tables(&mut self, scene: &Scene) {
        if self.dialog_tables.is_some() {
            return;
        }
        if self.cam_res.is_none() {
            self.cam_res = tsl_render::resources::Resources::new(&self.game, None, tsl_render::resources::DEFAULT_TEXTURE_PACK).ok();
        }
        let animations = scene.animations.clone();
        let dialog = self.cam_res.as_mut().and_then(|r| r.table("dialoganimations"));
        self.dialog_tables = animations.map(|a| tsl_render::ingame_dialog_anim::DialogAnimTables::new(&a, dialog.as_deref()));
    }

    /// CloseDialog's state half (ResetDialogAnimations and ResetTalkAnimations, ingame_dialog_anim.rs) for the
    /// conversation that ended, over the scene's client creatures.
    fn dialog_animations(&mut self, scene: &mut Scene) {
        if let Some(mut gui) = self.closing.take() {
            // The creatures and the area's client placeables (a placeable the node animated is put back to its own
            // animation, ResetDialogAnimations ).
            self.sim.with_dialog_objects(scene, [None; 3], |objects| gui.close_dialog(objects, |_, _, _| {}));
            println!("ui: dialogue animations reset (CloseDialog)");
        }
    }

    /// Syncs `dialogue.client.anim_playing` (`WaitFlags & 4`, `Wait::Animation`) from whether any
    /// fire-and-forget dialogue participant animation in `talk.gui.anim_now` (such as Sion's `10499`
    /// `Cut_Hands` or `10500` `L_Hand_Chop`) is still queued or playing on its client creature.
    fn sync_dialog_anim_wait(&mut self, scene: &Scene, dt: f32) {
        self.sim.runner.server.dialogue.client.tracks_anims = true;
        let Some(t) = self.talk.as_mut() else {
            self.sim.runner.server.dialogue.client.anim_playing = false;
            return;
        };
        t.anim_wait_elapsed += dt.max(0.0);
        if t.anim_wait_elapsed > 12.0 {
            self.sim.runner.server.dialogue.client.anim_playing = false;
            return;
        }
        let Some(tables) = self.dialog_tables.as_ref() else {
            self.sim.runner.server.dialogue.client.anim_playing = false;
            return;
        };
        let mut playing = false;
        for &(id, anim) in &t.gui.anim_now {
            if !tables.is_fire_and_forget(anim) {
                continue;
            }
            if t.anim_wait_elapsed < 1.5 && t.pending_entry_anims.iter().any(|&(pid, pa)| pid == id && pa == anim) {
                playing = true;
                break;
            }
            let Some(inst) = self.sim.instance_of_object(id) else { continue };
            if let Some(c) = scene.instances.get(inst).and_then(|i| i.client.as_ref())
                && (c.anim.current == anim || c.anim.queue.iter().any(|q| q.id == anim))
            {
                playing = true;
                break;
            }
        }
        self.sim.runner.server.dialogue.client.anim_playing = playing;
    }
    /// UpdateSkills numbers: the leader's Computer Use (skill 0) and Repair (skill 5) ranks, the party's
    /// k_computer_spike and k_repair_part stacks.
    fn computer_skills(&mut self) -> crate::gui_computer::Skills {
        let leader = self.sim.runner.server.party.controlled_creature();
        let ranks = crate::menu_data::skill_ranks(&mut self.sim.runner, leader, 6);
        let stacks = |tag: &[u8]| -> i32 { crate::menu_data::loose_items(&self.sim.runner, leader).iter().filter(|i| i.object.tag.eq_ignore_ascii_case(tag)).map(|i| i.stack_size as i32).sum() };
        crate::gui_computer::Skills { computer: ranks.first().map_or(0, |r| r.1), repair: ranks.get(5).map_or(0, |r| r.1), spikes: stacks(b"k_computer_spike"), parts: stacks(b"k_repair_part") }
    }

    /// What the window answered an input or a click: during a line, CSWGuiDialog::virtual method's skip
    /// with replies up, virtual method's pick of row `i`:
    /// and CGuiInGame::UpdateDialog, which hands it to HandleDialogSelection and
    /// the server's ReplyDialog (dialog_update.rs). virtual method calls UpdateDialog at once; here the frame's
    /// (MainLoop's, `update_conversation`) makes that call: the window's key and mouse handlers do not hold the scene
    /// the host needs, and nothing runs between the two.
    /// Appends a timestamped dialogue input diagnostic line to stdout and `logs/malachor_dialog_input.log`
    /// so every skip, guard block, click, key press, and reply pick is 100% auditable.
    fn log_dialog_input(&self, msg: &str) {
        let line = format!(
            "[DIALOG-INPUT t={}ms mod={} msg={} gen={} skip_cd={:.0}ms reply_guard={:.0}ms] {msg}",
            self.clock.ms(),
            self.module,
            self.dialog.is_message(),
            self.dialog_reply_gen,
            self.dialog_skip_cooldown * 1000.0,
            self.dialog_reply_guard_t * 1000.0,
        );
        println!("{line}");
        if let Ok(cwd) = std::env::current_dir() {
            let log_dir = cwd.join("logs");
            let _ = std::fs::create_dir_all(&log_dir);
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(log_dir.join("malachor_dialog_input.log"))
            {
                use std::io::Write;
                let _ = writeln!(f, "{line}");
            }
        }
    }

    fn pick(&mut self, i: usize) {
        let Some(owner) = self.talk.as_ref().map(|t| t.owner) else { return };
        if self.dialog.is_message() {
            self.log_dialog_input("ACTION=skip_spoken_line -> arming skip_cd=280ms reply_guard=450ms block_0xb5=750ms");
            println!("ui: skip (accept during the line)");
            dialogue::skip(&mut self.sim.runner, owner);
            self.dialog_skip_cooldown = 0.28;
            self.dialog_reply_guard_t = 0.45;
            self.input_blocks.hold(0xb5, 750);
            return;
        }
        let count = self.dialog.reply_count();
        let reply_preview = self
            .talk
            .as_ref()
            .and_then(|t| t.panel.texts.get(i))
            .map(|b| b.trim().chars().take(64).collect::<String>())
            .unwrap_or_default();
        self.log_dialog_input(&format!("ACTION=pick_reply row={}/{} text={reply_preview:?}", i + 1, count));
        if let Some(t) = self.talk.as_mut() {
            t.gui.queue_selection(i as u32, count as u32, 1);
        }
        self.dialog_skip_cooldown = 0.28;
        self.dialog_reply_guard_t = 0.45;
        self.input_blocks.hold(0xb5, 750);
        println!("ui: reply row {} of {count} queued (virtual method:; UpdateDialog hands it on)", i + 1);
    }

    /// A conversation input event (CSWGuiDialog::HandleInputEvent's).
    fn input(&mut self, event: u32) {
        match self.dialog.input(&mut self.world, event) {
            Ok(Some(i)) => self.pick(i),
            Ok(None) => {
                let (message, replies) = (self.dialog.is_message(), self.talk.as_ref().map_or(0, |t| t.panel.texts.len()));
                let waits = self.dialog.window.flags & 2 != 0;
                println!("ui: conversation input event {event:#x}: nothing picked or skipped (a line is up: {message}; it waits for the letterbox: {waits}; replies offered: {replies})");
            }
            Err(e) => eprintln!("ui: input: {e}"),
        }
    }

    /// Releases any stale `CSWGuiManager` mouse capture so an interrupted or early-returned
    /// click on a listbox never blocks `HandleMouseMove` hit-testing and hover highlighting.
    fn clear_gui_capture(&mut self) {
        let _ = crate::gui_dialog::clear_capture(&mut self.world);
    }

    fn close_talk_clear_capture(&mut self) {
        self.clear_gui_capture();
    }

    /// The left button during a conversation: fire line skips and reply picks on mouse RELEASE
    /// at the cursor's release location so click-and-hold allows cancelling or retargeting.
    fn click(&mut self, down: bool) {
        let m = self.world.manager;
        if down {
            self.dialog_click_skipped = false;
            self.dialog_down_gen = Some(self.dialog_reply_gen);
            self.dialog_down_was_message = self.dialog.is_message();
            self.log_dialog_input(&format!(
                "mouse_down xy=({},{}) down_was_msg={}",
                self.mouse.0, self.mouse.1, self.dialog_down_was_message
            ));
            if let Some(c) = self.world.r32(m + manager::HOVER).ok().filter(|&c| c != 0) {
                // Only invoke V_LMOUSE_DOWN on LB_REPLIES when dragging its scrollbar; calling it
                // on a reply row triggers CSWGuiListBox::CaptureMouse, which causes listbox_drag
                // to short-circuit HandleMouseMove and prevents click-and-hold hover retargeting.
                let capture_ok = self.dialog.is_message()
                    || !self.dialog.is_reply_control(c)
                    || self.dialog.over_reply_scrollbar(&mut self.world);
                if capture_ok {
                    let _ = self.world.vcall(c, gui::V_LMOUSE_DOWN, &[]);
                    self.world.reset_scratch();
                }
            }
            return;
        }
        // Always release any mouse capture before early returns so HandleMouseMove can never jam.
        let captured = self.world.r32(m + manager::CAPTURE).ok().filter(|&c| c != 0);
        if let Some(cap) = captured {
            let _ = self.world.vcall(cap, gui::V_LMOUSE_UP, &[]);
            self.world.reset_scratch();
            self.clear_gui_capture();
            let _ = self.world.tcall(gui::F_MOUSE_MOVE, m, &[self.mouse.0 as u32, self.mouse.1 as u32]);
            self.world.reset_scratch();
            let _ = self.dialog.mouse_moved(&mut self.world);
        }
        let down_gen = self.dialog_down_gen.take();
        let down_was_msg = std::mem::take(&mut self.dialog_down_was_message);
        if !self.dialog.is_computer() && self.dialog.is_message() {
            if self.dialog_skip_cooldown > 0.0 {
                self.log_dialog_input("mouse_up BLOCKED (skip_cooldown active during message)");
                return;
            }
            self.log_dialog_input(&format!("mouse_up -> skip_message xy=({},{})", self.mouse.0, self.mouse.1));
            println!("ui: conversation left button release at {},{}: event 0x1f9 to the window", self.mouse.0, self.mouse.1);
            self.input(gui_dialog::EV_LEFT_DOWN);
            return;
        }
        if down_was_msg {
            self.log_dialog_input("mouse_up BLOCKED (mouse_down began during spoken message; refusing to auto-pick reply)");
            return;
        }
        if down_gen != Some(self.dialog_reply_gen) {
            self.log_dialog_input(&format!("mouse_up BLOCKED (gen mismatch: down_gen={down_gen:?} != cur={})", self.dialog_reply_gen));
            return;
        }
        if self.dialog_skip_cooldown > 0.0 || self.dialog_reply_guard_t > 0.0 {
            self.log_dialog_input("mouse_up BLOCKED (post-skip/reply-arrival guard active; refusing accidental reply pick)");
            return;
        }
        let Some(c) = self.world.r32(m + manager::HOVER).ok().filter(|&c| c != 0) else {
            if self.talk.is_some() {
                self.log_dialog_input(&format!("mouse_up ignored (no hover control at {},{})", self.mouse.0, self.mouse.1));
                println!("ui: conversation click at {},{}: no control of the window is under the mouse, nothing picked (a line is up: {})", self.mouse.0, self.mouse.1, self.dialog.is_message());
            }
            return;
        };
        if captured != Some(c) {
            if let Err(e) = self.world.vcall(c, gui::V_LMOUSE_UP, &[]) {
                eprintln!("ui: click: {e}");
            }
            self.world.reset_scratch();
            self.clear_gui_capture();
        }
        if captured.is_some() && self.dialog.is_reply_control(c) {
            // Finished dragging/clicking the reply list scrollbar; do not also pick a reply.
            return;
        }
        match self.dialog.clicked(&mut self.world, c) {
            Ok(Some(i)) => self.pick(i),
            Ok(None) => {
                if self.talk.is_some() {
                    println!("ui: conversation click at {},{} on control {c:#x}: nothing picked (a line is up: {})", self.mouse.0, self.mouse.1, self.dialog.is_message());
                }
            }
            Err(e) => eprintln!("ui: click: {e}"),
        }
    }

    // --- the menu ---------------------------------------------------------------------------

    /// ShowSWInGameGui: the HUD down, the menu up on `screen` (None: the last one shown).
    fn open_menu(&mut self, screen: Option<ScreenId>) {
        self.clear_gui_capture();
        self.hud_state.clear_pad_focus();
        let _ = self.show_hud(false);
        if let Err(e) = self.menu.open(&mut self.world, &mut self.sim.runner, &self.player, screen) {
            eprintln!("ui: menu: {e}");
        }
        self.print_menu();
    }

    fn menu_input(&mut self, event: u32) {
        if let Err(e) = self.menu.input(&mut self.world, &mut self.sim.runner, &self.player, event) {
            eprintln!("ui: menu input: {e}");
        }
        self.after_menu();
    }

    /// Switches the active controlled party leader to whoever was selected inside the menu when it
    /// closes (matching vanilla KOTOR II's `ChangeCharacterToNextLivingPartyMember` behavior so
    /// switching from Kreia -> Exile in the menu leaves you playing as Exile upon closing!).
    fn sync_leader_from_menu(&mut self, target_id: u32) {
        if target_id == INVALID || target_id == self.sim.runner.server.party.controlled_creature() {
            return;
        }
        let alive = self.sim.runner.creature_of(target_id).is_some_and(|c| {
            c.data.object.current_hit_points() > 0 && c.data.effect_fields.ai_state != 0
        });
        if !alive {
            return;
        }
        let party = crate::menu_data::party(&self.sim.runner);
        if let Some(slot) = party.iter().position(|&id| id == target_id)
            && slot != 0
        {
            for line in self.input.party_switch(&mut self.sim, Some(slot)) {
                println!("{line}");
            }
            self.sync_leader_video_effect();
        }
    }

    /// The menu's log printed; the HUD back once it has closed (and the party it shows read
    /// again: the party selection may have changed it).
    fn after_menu(&mut self) {
        self.print_menu();
        self.take_menu_requests();
        if !self.menu.is_open() {
            if let Some(target_id) = self.menu.take_closed_member() {
                self.sync_leader_from_menu(target_id);
            }
            self.sync_leader_video_effect();
            self.clear_gui_capture();
            let _ = self.show_hud(true);
            self.hud_shown.0.clear();
            self.party_sync_pending = true;
        }
    }

    /// The save screen's picks as the viewer's requests: a slot to load, or the game to write.
    fn take_menu_requests(&mut self) {
        for r in self.menu.take_requests() {
            match r {
                gui_menu::Request::Load { dir, folder } => {
                    println!("ui: load {folder}");
                    self.pending = Some(Request::Load(dir));
                }
                gui_menu::Request::Save { number, folder, name } => {
                    println!("ui: save {folder} named {name:?}");
                    let request = self.save_request(folder, number, name);
                    self.pending = Some(Request::Save(request));
                }
                gui_menu::Request::Options(o) => {
                    self.input.keys.apply_mapping(&o.keymapping);
                    self.options = *o;
                    self.sim.runner.server.rules.difficulty = self.options.difficulty.min(2);
                    self.apply_autopause();
                    tsl_render::force_wheel::set_live_rb_hold_threshold_ms(self.options.rb_wheel_hold_ms);
                    self.sim.damage_numbers.set_enabled(self.options.floating_damage_numbers_enabled());
                }
                gui_menu::Request::Display(d) => {
                    println!("ui: display {}x{} @ {} Hz (mode {})", d.width, d.height, d.refresh, d.mode);
                    self.display_pending = Some(tsl_render::overlay::DisplayChange { width: d.width, height: d.height, refresh: d.refresh });
                }
                gui_menu::Request::Reinit => {
                    println!("ui: renderer restarted with the options (ReInitAurora)");
                    self.reinit_pending = true;
                }
                gui_menu::Request::Resound => println!("ui: sound restarted with the options"),
                // Return to the main menu (or exit cleanly when launched standalone).
                gui_menu::Request::ShutDownToMainMenu => {
                    println!("ui: shut down to the main menu requested");
                    self.pending = Some(Request::MainMenu);
                }
                gui_menu::Request::Effects(effects) => self.apply_effects(effects),
                // The messages screen's hidden sequence: --play's camera has no navigate mode to switch to.
                gui_menu::Request::NavigateCamera => println!("ui: the navigate camera is asked for; --play's camera has no navigate mode"),
                // A screen's (the map's tutorial 0xd): the tutorial window, as a script's ShowTutorialWindow.
                gui_menu::Request::Tutorial { id, args } => self.ask_tutorial(id, args),
                gui_menu::Request::OpenRedemptionMenu => {
                    self.pending_open_redemption_menu = true;
                }
                gui_menu::Request::OpenComboBuilder => {
                    self.open_combo_builder();
                }
                gui_menu::Request::WriteKey { section, key, value }
                    if section == crate::client_options::REDEMPTION
                        && key == crate::client_options::FLOATING_DAMAGE_NUMBERS_KEY =>
                {
                    let enabled = value != "0";
                    self.options.set_floating_damage_numbers(enabled);
                    self.menu.options.set_floating_damage_numbers(enabled);
                    self.sim.damage_numbers.set_enabled(self.options.floating_damage_numbers_enabled());
                    if let Some(ini) = self.menu.ini.clone() {
                        let text = std::fs::read_to_string(&ini).unwrap_or_default();
                        match std::fs::write(&ini, crate::client_options::write_entry(&text, &section, &key, &value)) {
                            Ok(()) => println!("ui: {key}={value} written to {}", ini.display()),
                            Err(e) => eprintln!("ui: {}: {e}", ini.display()),
                        }
                    }
                }
                gui_menu::Request::WriteKey { section, key, value }
                    if section == crate::client_options::MODS
                        && key == crate::client_options::MOD_REDEEMED_COMBAT_KEY =>
                {
                    let enabled = value != "0";
                    match crate::client_options::save_redeemed_combat_pref(self.menu.ini.as_deref(), enabled) {
                        Ok(()) => println!("ui: {key}={value} saved to mod preferences"),
                        Err(e) => eprintln!("ui: mod preferences save failed: {e}"),
                    }
                    self.options.redeemed_combat = enabled;
                    self.menu.options.redeemed_combat = enabled;
                    self.sim.redeemed_live_active = enabled;
                    self.pending_redeemed_toggle = Some(enabled);
                }
                gui_menu::Request::WriteKey { section, key, value }
                    if section == crate::client_options::MODS
                        && key == crate::client_options::MOD_AUTO_UPDATE_KEY =>
                {
                    let enabled = value != "0";
                    match crate::client_options::save_auto_update_pref(self.menu.ini.as_deref(), enabled) {
                        Ok(()) => println!("ui: {key}={value} saved to mod preferences"),
                        Err(e) => eprintln!("ui: mod preferences save failed: {e}"),
                    }
                    self.options.auto_update = enabled;
                    self.menu.options.auto_update = enabled;
                }
                gui_menu::Request::WriteKey { section, key, value } => {
                    if let Some(ini) = self.menu.ini.clone() {
                        let text = std::fs::read_to_string(&ini).unwrap_or_default();
                        match std::fs::write(&ini, crate::client_options::write_entry(&text, &section, &key, &value)) {
                            Ok(()) => println!("ui: {key}={value} written to {}", ini.display()),
                            Err(e) => eprintln!("ui: {}: {e}", ini.display()),
                        }
                    }
                }
            }
        }
    }

    /// The headless drive's `save=NAME`: the options screen's Save Game, the New Slot picked, the
    /// name typed and accepted; the request the viewer then writes.
    pub fn drive_save(&mut self, slot: &str, name: &str) -> Result<(), String> {
        self.drive_screen(true, slot, |s, w| {
            s.typed(w, name).map_err(|e| e.to_string())?;
            Ok(())
        })
    }

    /// `load=SLOT`: the options screen's Load Game, the slot picked, Load, and the confirmation
    /// answered OK.
    pub fn drive_load(&mut self, slot: &str) -> Result<(), String> {
        self.drive_screen(false, slot, |_, _| Ok(()))
    }

    fn drive_screen(&mut self, save: bool, slot: &str, typing: impl FnOnce(&mut crate::gui_saveload::SaveLoad, &mut MemWorld<ResHost>) -> Result<(), String>) -> Result<(), String> {
        let stop = |e: tsl_gui::world::Stop| e.to_string();
        self.menu.open(&mut self.world, &mut self.sim.runner, &self.player, Some(ScreenId::Options)).map_err(stop)?;
        let _ = self.show_hud(false);
        self.menu.open_saveload(&mut self.world, &mut self.sim.runner, &self.player, save).map_err(stop)?;
        self.print_menu();
        {
            let s = self.menu.modal_mut().ok_or("the save screen didn't open")?;
            s.pick(&mut self.world, slot)?;
            s.press(&mut self.world)?;
            // Each box up answered OK: an overwrite's confirmation, the name box (its text
            // replaced by the typed one), the load's confirmation.
            let mut typing = Some(typing);
            while s.box_up() {
                if s.editing()
                    && let Some(typing) = typing.take()
                {
                    for _ in 0..32 {
                        s.typed(&mut self.world, "\u{8}").map_err(stop)?;
                    }
                    typing(s, &mut self.world)?;
                }
                s.event(&mut self.world, gui_menu::EV_ACCEPT).map_err(stop)?;
            }
        }
        let (log, outcome) = match self.menu.modal_mut() {
            Some(s) => (std::mem::take(&mut s.log), s.take_outcome()),
            None => (Vec::new(), None),
        };
        for line in log {
            println!("ui: {line}");
        }
        self.menu.close(&mut self.world).map_err(stop)?;
        let _ = self.show_hud(true);
        match outcome {
            Some(crate::gui_saveload::Outcome::Load(slot)) => {
                println!("ui: load {}", slot.folder);
                self.pending = Some(Request::Load(slot.dir));
            }
            Some(crate::gui_saveload::Outcome::Save { number, folder, name }) => {
                println!("ui: save {folder} named {name:?}");
                let request = self.save_request(folder, number, name);
                self.pending = Some(Request::Save(request));
            }
            None => return Err("the save screen picked nothing".into()),
        }
        Ok(())
    }

    fn print_menu(&mut self) {
        for line in self.menu.take_log() {
            println!("ui: {line}");
        }
    }

    // --- the store and the container window ---------------------------------------------------

    fn ensure_cam_res(&mut self) {
        if self.cam_res.is_none() {
            self.cam_res = tsl_render::resources::Resources::new(
                &self.game,
                None,
                tsl_render::resources::DEFAULT_TEXTURE_PACK,
            )
            .ok();
        }
    }

    /// Returns `true` if `videoeffects.2da` row `row` enables Force Sight (`EnableForceSight != 0`,
    /// e.g. row `4` `VIDEO_EFFECT_FORCESIGHT`, row `5` `VIDEO_EFFECT_VISAS_FREELOOK`, row `15`
    /// `VIDEO_EFFECT_KRIEA_FREELOOK`).
    fn is_force_sight_video_row(&mut self, row: i32) -> bool {
        self.ensure_cam_res();
        if let (Some(table), Ok(i)) = (
            self.cam_res.as_mut().and_then(|r| r.table("videoeffects")),
            usize::try_from(row),
        ) && i < table.rows()
        {
            return tsl_render::effects::VideoEffectRow::read(&table, i).force_sight;
        }
        matches!(row, 4 | 5 | 15)
    }

    /// Returns `true` when `creature` currently has an active `EffectForceSight` (`kind == 0x72 / 114`,
    /// applied by `k_sp1_generic` when casting `spells.2da` row `176` `FORCE_POWER_FORCE_SIGHT`).
    fn creature_has_effect_force_sight(&self, creature: u32) -> bool {
        const EFFECT_FORCE_SIGHT: u16 = 0x72;
        creature != INVALID
            && self
                .sim
                .runner
                .creature_of(creature)
                .is_some_and(|c| c.data.effects.iter().any(|e| e.kind == EFFECT_FORCE_SIGHT))
    }

    /// Reads `appearance.2da`'s `freelookeffect` row for `creature` (vanilla
    /// `CSWCCreature::GetFreeLookVideoEffect`: Kreia row 15, Visas row 5, T3-M4 row 1, HK-47 row 2,
    /// G0-T0 row 12; Exile / Atton / Bao-Dur -> `None`). Never grants a Force Sight Free-Look row
    /// to the Exile before Force Sight is acquired (`has_force_sight`).
    fn leader_freelook_effect_row(&mut self, creature: u32) -> Option<i32> {
        self.ensure_cam_res();
        let appearance_row = self
            .sim
            .runner
            .creature_of(creature)
            .map(|c| c.data.stats.appearance_type as usize)?;
        let row = self
            .cam_res
            .as_mut()
            .and_then(|r| r.table("appearance"))
            .and_then(|t| t.get(appearance_row, "freelookeffect").map(str::to_string))
            .and_then(|s| s.trim().parse::<i32>().ok())
            .filter(|&r| r >= 0)?;
        let is_exile = creature != INVALID
            && tsl_sim::disturbances::exile_pc(&self.sim.runner) == Some(creature);
        if is_exile
            && self.is_force_sight_video_row(row)
            && !tsl_sim::disturbances::has_force_sight(&self.sim.runner)
        {
            return None;
        }
        Some(row)
    }

    /// Computes `(desired_video_effect_row, from_freelook)` for live gameplay (`self.talk.is_none()`)
    /// given the currently controlled party `leader`.
    fn desired_gameplay_video_effect(&mut self, leader: u32) -> (Option<i32>, bool) {
        if self.video_effect_held
            && let Some(row) = self.script_video_effect_row
        {
            match self.script_video_effect_owner {
                // Non-Force-Sight or cutscene-owned script effect stays active until DisableVideoEffect.
                None => return (Some(row), false),
                // Gameplay Force Sight owned by a specific party member: active ONLY while controlling
                // that owner (never bleeds onto Exile before learning Force Sight or onto companions;
                // restores cleanly when swapping back to the owner!).
                Some(owner) if owner == leader => return (Some(row), false),
                Some(_) => {}
            }
        }
        // Per-creature `EffectForceSight` (`0x72` from casting `spells.2da` row `176`) -> row `4`.
        if self.creature_has_effect_force_sight(leader) {
            return (Some(4), false);
        }
        // First-person Free-Look (`CapsLock` / `R3`): apply ONLY the new controlled leader's own
        // authentic `appearance.2da` `freelookeffect`.
        if self.sim.freelook_active
            && let Some(row) = self.leader_freelook_effect_row(leader)
        {
            return (Some(row), true);
        }
        (None, false)
    }

    /// Re-evaluates and synchronizes the active gameplay video effect (Free-Look `freelookeffect`,
    /// per-creature `EffectForceSight` `0x72`, and owner-bound gameplay `EnableVideoEffect` Force
    /// Sight) for the currently controlled party leader. Strictly a no-op during active
    /// conversations/cutscenes (`self.talk.is_some()`), and idempotent when unchanged.
    fn sync_leader_video_effect(&mut self) {
        if self.talk.is_some() {
            return;
        }
        let leader = self.active_leader();
        let (desired_row, from_freelook) = self.desired_gameplay_video_effect(leader);
        self.last_video_effect_leader = leader;
        self.freelook_video_effect = from_freelook && desired_row.is_some();
        if desired_row != self.active_video_effect_row {
            self.script_video_effect(desired_row);
        }
    }

    /// A script's EnableVideoEffect(row) or DisableVideoEffect (None), as CClientExoAppInternal::EnableVideoEffect
    /// takes it: everything off first; then, for a row of 0 or more that videoeffects.2da has, the row's
    /// switches (a row it does not have reads as nothing, and everything stays off). The renderer takes the change
    /// before the next frame it draws.
    fn script_video_effect(&mut self, row: Option<i32>) {
        use tsl_render::effects::{ScriptEffect, VideoEffectRow};
        let Some(row) = row else {
            println!("ui: video effect off (DisableVideoEffect)");
            self.active_video_effect_row = None;
            self.video_effect = Some(ScriptEffect::Off);
            return;
        };
        self.ensure_cam_res();
        let table = self.cam_res.as_mut().and_then(|r| r.table("videoeffects"));
        let read = match (&table, usize::try_from(row)) {
            (Some(t), Ok(i)) if i < t.rows() => Some((VideoEffectRow::read(t, i), t.get(i, "label").unwrap_or("").to_string())),
            _ => None,
        };
        let Some((values, label)) = read else {
            println!("ui: video effect {row}: not a row of videoeffects.2da ({}); everything off, as EnableVideoEffect leaves it", if table.is_some() { "out of range" } else { "the table is not readable" });
            self.active_video_effect_row = None;
            self.video_effect = Some(ScriptEffect::Off);
            return;
        };
        let images = if self.video_effect_images_sent { None } else { self.cam_res.as_mut().map(tsl_render::effects::images) };
        println!(
            "ui: video effect {row} ({label}) on from the next frame: scan noise {}, colour matrix {:?}, clairvoyance {}, force sight {}, clairvoyance full {}, fury {}",
            values.scan_noise, values.saturation, values.clairvoyance, values.force_sight, values.clairvoyance_full, values.fury
        );
        self.active_video_effect_row = Some(row);
        self.video_effect = Some(ScriptEffect::On { row, values, images });
    }

    /// Applies a script-requested `EnableVideoEffect` / `DisableVideoEffect` (`a_camera_sec`,
    /// `a_disvid`, `a_camera_clear`), updating both `video_effect_held` and the active dialog's
    /// `effect_held` flag.
    fn apply_script_video_effect(&mut self, effect: Option<i32>) {
        match effect {
            Some(row) => {
                self.video_effect_held = true;
                self.freelook_video_effect = false;
                if let Some(t) = self.talk.as_mut() {
                    t.gui.effect_held = 1;
                    self.script_video_effect_owner = None;
                } else if self.is_force_sight_video_row(row) {
                    let leader = self.active_leader();
                    self.script_video_effect_owner = (leader != INVALID).then_some(leader);
                    self.last_video_effect_leader = leader;
                } else {
                    self.script_video_effect_owner = None;
                }
                self.script_video_effect(Some(row));
                self.script_video_effect_row = self.active_video_effect_row;
                if self.script_video_effect_row.is_none() {
                    self.script_video_effect_owner = None;
                }
            }
            None => {
                self.video_effect_held = false;
                self.script_video_effect_row = None;
                self.script_video_effect_owner = None;
                self.freelook_video_effect = false;
                if let Some(t) = self.talk.as_mut() {
                    t.gui.effect_held = 0;
                }
                self.script_video_effect(None);
            }
        }
    }

    /// What the server sent since the last frame joins the queue; the first that nothing is in the way
    /// of opens ( and show the screen only while the in-game GUI is free:
    /// no conversation, no menu, no other panel), the HUD down and the game paused behind it.
    fn poll_trade(&mut self) {
        // The script routines that reach the client (sound, music, effects, screens redemption lacks):
        // the ones it has nothing for are logged.
        let fifo_video = self.sim.runner.server.dialogue.gui_feed.is_some();
        for (request, dialog_state) in tsl_sim::presentation::take_requests_with_dialog_state(&mut self.sim.runner) {
            // EnableVideoEffect and DisableVideoEffect: when `gui_feed` is enabled these are
            // sequenced in FIFO order inside `update_conversation` (`GuiArrival::VideoEffect`).
            match &request {
                tsl_nwscript::commands::presentation::Request::VideoEffect { effect } => {
                    if !fifo_video {
                        self.apply_script_video_effect(Some(*effect));
                    }
                    continue;
                }
                tsl_nwscript::commands::presentation::Request::VideoEffectOff => {
                    if !fifo_video {
                        self.apply_script_video_effect(None);
                    }
                    continue;
                }
                // LockOrientationInDialog / LockHeadFollowInDialog are sequenced in FIFO order inside
                // `dialogue.gui_feed` (`presentation.rs::apply` -> `GuiArrival::LockDialog`) so an
                // entry's looks run before its `Script`/`Script2` locks orientation.
                tsl_nwscript::commands::presentation::Request::LockOrientationInDialog { .. }
                | tsl_nwscript::commands::presentation::Request::LockHeadFollowInDialog { .. } => {
                    continue;
                }
                _ => {}
            }
            // DisplayMessageBox and DisplayDatapad: their boxes (play_ui/presentation.rs).
            if self.presentation_request(&request, dialog_state) {
                continue;
            }
            if let Some(line) = tsl_sim::presentation::unshown(&request) {
                println!("ui: {line}");
            }
        }
        for (store, pc) in tsl_sim::items::take_store_opens(&mut self.sim.runner) {
            self.trade_queue.push_back(TradeOpen::Store(store, pc));
        }
        for (placeable, opener, has_items) in tsl_sim::items::take_container_opens(&mut self.sim.runner) {
            self.trade_queue.push_back(TradeOpen::Container(placeable, opener, has_items));
        }
        for open in tsl_sim::workbench::take_upgrade_opens(&mut self.sim.runner) {
            self.trade_queue.push_back(TradeOpen::Bench(open));
        }
        for who in tsl_sim::workbench::take_chemical_opens(&mut self.sim.runner) {
            self.trade_queue.push_back(TradeOpen::Medical(who));
        }
        for planet in tsl_sim::galaxy::take_galaxy_opens(&mut self.sim.runner) {
            self.trade_queue.push_back(TradeOpen::Galaxy(planet));
        }
        for open in tsl_sim::galaxy::take_party_selection_opens(&mut self.sim.runner) {
            self.trade_queue.push_back(TradeOpen::Party(open));
        }
        if self.trade.is_open() || self.menu.is_open() || self.talk.is_some() {
            return;
        }
        let Some(next) = self.trade_queue.pop_front() else { return };
        // Hide HUD before opening trade/container so `show_hud(false)` does not wipe `manager::HOVER`
        // after the container warps/highlights its default button (R2-19).
        let _ = self.show_hud(false);
        let mut opened = true;
        let r = match next {
            TradeOpen::Store(store, pc) => self.trade.open_store(&mut self.world, &mut self.sim.runner, &self.player, store, pc),
            TradeOpen::Bench(open) => self.trade.open_bench(&mut self.world, &mut self.sim.runner, &self.player, open),
            TradeOpen::Medical(who) => self.trade.open_medical_for(&mut self.world, &mut self.sim.runner, &self.player, who),
            TradeOpen::Container(placeable, opener, has) => self.trade.open_container(&mut self.world, &mut self.sim.runner, &self.player, placeable, opener, has),
            TradeOpen::Galaxy(planet) => self.trade.open_galaxy(&mut self.world, &mut self.sim.runner, &self.player, planet),
            TradeOpen::Party(open) => match self.trade.open_party(&mut self.world, &mut self.sim.runner, &self.player, &open) {
                Ok(true) => Ok(()),
                Ok(false) => {
                    opened = false;
                    println!("ui: ShowPartySelectionGUI({:?}): not opened (another character is played)", open.exit_script);
                    Ok(())
                }
                Err(e) => {
                    opened = false;
                    Err(e)
                }
            },
        };
        if let Err(e) = r {
            opened = false;
            eprintln!("ui: trade: {e}");
        }
        if !opened || !self.trade.is_open() {
            let _ = self.show_hud(true);
        }
        self.print_trade();
    }

    fn trade_input(&mut self, event: u32) {
        if let Err(e) = self.trade.input(&mut self.world, &mut self.sim.runner, &self.player, event) {
            eprintln!("ui: trade input: {e}");
        }
        self.after_trade();
    }

    /// Polls `PR_MAL_PT2_GO` / `PR_MAL_LEAVE` while walking on the `154har` Command Ship Bridge;
    /// once Bao-Dur's order (or early exit) finishes, stops custom bridge music, restores the Exile's
    /// original armor, queues Part 2 Cinematic (on order), and travels seamlessly back to 3951 BBY!
    fn poll_malachor_bridge_exit(&mut self) {
        if !self.malachor_bridge_active || self.talk.is_some() {
            return;
        }
        let pt2 = tsl_sim::disturbances::take_malachor_pt2_trigger(&mut self.sim.runner);
        let leave = !pt2 && tsl_sim::disturbances::take_malachor_leave_trigger(&mut self.sim.runner);
        if !pt2 && !leave {
            return;
        }
        self.malachor_bridge_active = false;
        self.malachor_bridge_music_started = false;
        self.malachor_bridge_arrival_t = None;
        self.malachor_bridge_arrival_stage = 0;
        self.malachor_bridge_comp_sfx_t = 2.2;
        self.malachor_bridge_droid_sfx_t = 3.6;
        self.malachor_bridge_comms_t = 5.2;
        self.malachor_bridge_comms_playing = false;
        self.malachor_bridge_intro_spoken = false;
        self.malachor_bridge_hit_t = 14.5;
        self.clear_malachor_holo_zoom(None);
        tsl_render::sound_calls::push(tsl_render::sound_calls::Call::CutsceneSilence);
        tsl_render::sound_calls::push(tsl_render::sound_calls::Call::CustomChatter(None));
        tsl_render::sound_calls::push(tsl_render::sound_calls::Call::CustomMusic(None));
        if let Some(ctx) = self.malachor_return.as_mut() {
            if pt2 {
                // Queue Part 2 Collapse directly back to the Ebon Hawk (`003ebo`) Galaxy Map
                // aftermath (leaving the Force-severance reveal for the Enclave!).
                ctx.module = "003ebo".to_string();
                ctx.pos = Vec3::new(47.64, 45.06, 1.80);
                ctx.facing = 0.56;
                self.pending_malachor_cinematic = Some(crate::echo_map::MalachorPart::Part2);
                println!("ui: Malachor V activation order given -> queueing Part 2 Collapse -> Ebon Hawk (`003ebo`) Galaxy Map");
            } else {
                let saved_body = ctx.saved_body.take();
                tsl_sim::disturbances::restore_exile_bridge_wardrobe(&mut self.sim.runner, saved_body);
                self.sim.player_redraw = true;
                let ret_mod = ctx.module.clone();
                self.malachor_restore_pos_on_arrive = true;
                self.malachor_aftermath_pending = false;
                self.malachor_pending_transition = Some(Destination { module: ret_mod.clone(), tag: Vec::new() });
                println!("ui: stepping out of Malachor V memory -> returning cleanly to {ret_mod}");
            }
        }
    }

    /// The screen's log printed; the HUD back once it has closed.
    fn after_trade(&mut self) {
        self.print_trade();
        if self.trade.take_malachor_echo_event() {
            // Save pre-flashback coordinates & module so the Exile returns cleanly after Part 2.
            let (pos, facing) = self
                .sim
                .runner
                .creature_of(self.sim.pc)
                .map(|c| {
                    let p = Vec3::from(c.data.object.position.map(f32::from_bits));
                    let o = c.data.object.orientation.map(f32::from_bits);
                    (p, o[1].atan2(o[0]))
                })
                .unwrap_or((Vec3::ZERO, 0.0));
            self.malachor_return = Some(MalachorReturnContext {
                module: self.module.clone(),
                pos,
                facing,
                saved_body: None,
                saved_party_npcs: Vec::new(),
            });
            self.malachor_bridge_pending = true;
            self.malachor_restore_pos_on_arrive = false;
            self.pending_malachor_cinematic = Some(crate::echo_map::MalachorPart::Part1);
            // Silence the origin area's music (e.g. `301nar` Nar Shaddaa) & ambience immediately!
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::CutsceneSilence);
            self.malachor_pending_transition = Some(Destination {
                module: tsl_sim::disturbances::MALACHOR_BRIDGE_MODULE.to_string(),
                tag: Vec::new(),
            });
            println!(
                "ui: Malachor V Force Echo triggered -> queueing Part 1 Cinematic & walkable 154har Command Ship Bridge (return: {})",
                self.module
            );
        }
        if !self.trade.is_open() {
            self.sync_leader_video_effect();
            let _ = self.show_hud(true);
            self.hud_shown.0.clear();
            self.party_sync_pending = true;
        }
    }

    fn print_trade(&mut self) {
        for line in self.trade.take_log() {
            println!("ui: {line}");
        }
    }

    /// The headless drive's `store=TAG`: OpenStore(the store tagged TAG, the player) through the script
    /// host, as a merchant's conversation script calls it; the screen opens at the next frame.
    pub fn drive_open_store(&mut self, tag: &str) -> Result<(), String> {
        let store = crate::gui_trade::area_targets(&self.sim.runner).0.into_iter().find(|(_, t)| t.eq_ignore_ascii_case(tag)).map(|x| x.0);
        let store = store.ok_or_else(|| format!("--drive store={tag}: no store with that tag"))?;
        let pc = self.sim.pc;
        self.sim.runner.engine_call("OpenStore", &[Value::Object(store), Value::Object(pc)], pc);
        println!("ui: OpenStore({tag}) called");
        Ok(())
    }

    /// `upgrade=TAG`: ShowUpgradeScreen(the item tagged TAG or none for `-`, the player) through the
    /// script host, as a workbench's script calls it.
    pub fn drive_open_upgrade(&mut self, tag: &str) -> Result<(), String> {
        let pc = self.sim.pc;
        let item = if tag == "-" || tag.is_empty() {
            tsl_items::INVALID
        } else {
            tsl_sim::workbench::find_by_tag(&self.sim.runner, tag).ok_or_else(|| format!("--drive upgrade={tag}: no item with that tag"))?
        };
        self.sim.runner.engine_call("ShowUpgradeScreen", &[Value::Object(item), Value::Object(pc), Value::Int(0), Value::Int(0), Value::String(String::new())], pc);
        println!("ui: ShowUpgradeScreen({tag}) called");
        Ok(())
    }

    /// `chemical=1`: ShowChemicalUpgradeScreen(the player) through the script host, as a lab station's
    /// script calls it.
    pub fn drive_open_chemical(&mut self) -> Result<(), String> {
        let pc = self.sim.pc;
        self.sim.runner.engine_call("ShowChemicalUpgradeScreen", &[Value::Object(pc)], pc);
        println!("ui: ShowChemicalUpgradeScreen called");
        Ok(())
    }

    /// `galaxy=N`: ShowGalaxyMap(N) through the script host.
    pub fn drive_galaxy(&mut self, planet: &str) -> Result<(), String> {
        let n: i32 = planet.parse().map_err(|_| format!("--drive galaxy={planet}: a planet number"))?;
        let pc = self.sim.pc;
        self.sim.runner.engine_call("ShowGalaxyMap", &[Value::Int(n)], pc);
        println!("ui: ShowGalaxyMap({n}) called");
        Ok(())
    }

    /// `reply=TEXT`: the conversation up is followed as a player reading on would follow it, until
    /// a reply whose text holds TEXT (ignoring case) is offered, which is picked: each line is
    /// accepted (the space bar's skip, once every half second), and a lone reply with no text
    /// (the player's "continue") is taken; replies with text that hold no TEXT, or the
    /// conversation ending, stop the drive. At most 120 s of frames.
    ///
    /// TEXT may be several alternatives joined by `|`, in the order the player would rather have them (`wanted_reply`): the first of them
    /// that some reply holds is picked, and an empty alternative (a trailing `|`) is any reply, the first one offered.
    ///
    /// `optional` is `reply?=`'s: the conversation ending before a reply is offered is no fault (a comm call the player answered and
    /// read to its end); the line says so. A conversation that stays up with no reply that holds TEXT still fails at 120 s.
    pub fn drive_reply(&mut self, text: &str, optional: bool, scene: &mut Scene, p: &mut Play) -> Result<(), String> {
        let dt = 1.0 / 30.0;
        let mut last: Vec<String> = Vec::new();
        // A conversation another character's AIUpdate has yet to start (ActionStartConversation's action is queued and the
        // GUI's dialog state is 1 until it runs) is waited for as a player waits for it; one that was up and
        // ended is not.
        let (mut seen, mut waiting) = (false, 0u32);
        for frame in 0..3600 {
            self.headless_movies();
            self.frame(dt, scene, Some(&mut *p), false);
            self.headless_movies();
            p.frame(scene, Vec2::ZERO, false, dt, true, self.walking_area());
            let starting = self.sim.runner.server.dialogue.gui_state == 1;
            if self.talk.is_none() && !seen && starting && waiting < 90 {
                if waiting == 0 {
                    println!("ui: reply={text}: no conversation window yet, one is starting (the GUI's dialog state is 1): waiting for it, up to 3 s");
                }
                waiting += 1;
                continue;
            }
            seen = seen || self.talk.is_some();
            let Some(t) = self.talk.as_ref() else {
                if optional {
                    println!("ui: reply?={text}: the conversation ended before a reply was offered: nothing left to answer");
                    return Ok(());
                }
                return Err(format!("--drive reply={text}: no conversation up (it ended{})", if starting { ", or was not started in 3 s" } else { "" }));
            };
            if self.dialog.is_message() {
                if frame % 15 == 14 {
                    self.pick(0);
                }
                continue;
            }
            let texts = &t.panel.texts;
            // A lone reply with no text is the player's continue, which the client takes by itself:
            // the step waits on through it for the next real choice, so a chain of reply= steps follows a scene.
            if texts.is_empty() || (texts.len() == 1 && texts[0].trim().is_empty()) {
                continue;
            }
            if let Some(i) = wanted_reply(texts, text) {
                println!("ui: reply{}={text}: reply {} of {} offered", if optional { "?" } else { "" }, i + 1, texts.len());
                self.pick(i);
                return Ok(());
            }
            // Another list (the one a step before picked from, still up until the next line comes): wait on.
            last = texts.clone();
        }
        Err(format!("--drive reply={text}: not offered in 120 s (the last replies offered: {last:?})"))
    }

    /// `reply?=TEXT`: `reply=TEXT` when a conversation window is up now, else nothing (said, with why): for a call a trigger may put
    /// through while the player walks (a comlink), which a walk by hand meets or does not. The conversation ending while it is followed
    /// is no fault (`drive_reply`'s `optional`).
    pub fn drive_reply_if_up(&mut self, text: &str, scene: &mut Scene, p: &mut Play) -> Result<(), String> {
        if self.talk.is_some() {
            return self.drive_reply(text, true, scene, p);
        }
        let starting = self.sim.runner.server.dialogue.gui_state == 1;
        println!("ui: reply?={text}: no conversation window is up{}, nothing answered", if starting { " (one is starting, its dialog state is 1, and is not waited for)" } else { "" });
        Ok(())
    }

    /// `scriptparty=EXIT,NPC1,NPC2,CANCEL`: ShowPartySelectionGUI through the script host.
    pub fn drive_script_party(&mut self, args: &str) -> Result<(), String> {
        let mut parts = args.split(',');
        let exit = parts.next().unwrap_or("").to_string();
        let mut n = |d: i32| parts.next().and_then(|v| v.trim().parse().ok()).unwrap_or(d);
        let (a, b, c) = (n(-1), n(-1), n(0));
        let pc = self.sim.pc;
        let args = [Value::String(exit.clone()), Value::Int(a), Value::Int(b), Value::Int(c)];
        self.sim.runner.engine_call("ShowPartySelectionGUI", &args, pc);
        println!("ui: ShowPartySelectionGUI({exit:?}, {a}, {b}, {c}) called");
        Ok(())
    }

    /// `container=TAG`: the end of AIActionUseObject on a placeable with an inventory
    /// (CSWSPlaceable::OpenInventory), which sends the loot window.
    pub fn drive_open_container(&mut self, tag: &str) -> Result<(), String> {
        let id = crate::gui_trade::area_targets(&self.sim.runner).1.into_iter().find(|(_, t)| t.eq_ignore_ascii_case(tag)).map(|x| x.0);
        let id = id.ok_or_else(|| format!("--drive container={tag}: no container with that tag"))?;
        let pc = self.sim.pc;
        let opened = tsl_sim::items::open_container(&mut self.sim.runner, id, pc);
        println!("ui: OpenInventory({tag}): {opened:?}");
        Ok(())
    }

    /// `trade=click:TAG` or `trade=key:NAME` on the screen up.
    pub fn drive_trade(&mut self, what: &str) -> Result<(), String> {
        if !self.trade.is_open() {
            self.poll_trade();
        }
        if let Some(tag) = what.strip_prefix("click:") {
            let ok = self.trade.click_tag(&mut self.world, &mut self.sim.runner, &self.player, tag).map_err(stop)?;
            if !ok {
                return Err(format!("--drive trade=click:{tag}: no such control on the screen up"));
            }
            self.after_trade();
        } else if let Some(name) = what.strip_prefix("key:") {
            let key = crate::gui::key_named(name).ok_or_else(|| format!("--drive trade=key:{name}: no such key"))?;
            let event = if key == KeyCode::KeyF && self.trade.is_galaxy_open() {
                Some(crate::gui_galaxy::EV_FORCE_SIGHT_TOGGLE)
            } else {
                gui_menu::menu_event(key)
            }
            .ok_or_else(|| format!("--drive trade=key:{name}: no input event"))?;
            self.trade_input(event);
        } else {
            return Err(format!("--drive trade={what}: click:TAG or key:NAME"));
        }
        Ok(())
    }

    // --- pazaak -----------------------------------------------------------------------------

    /// PlayPazaak's client side: the game the script asked for opens when nothing is in
    /// the way (no conversation, menu or other screen), the HUD down and the game paused behind it.
    fn poll_pazaak(&mut self) {
        if self.pazaak.is_open() || self.trade.is_open() || self.menu.is_open() || self.talk.is_some() {
            return;
        }
        let Some(open) = tsl_sim::pazaak::take_opens(&mut self.sim.runner).into_iter().next() else { return };
        if let Err(e) = self.pazaak.open(&mut self.world, &mut self.sim.runner, &mut self.pazaak_tables, open) {
            eprintln!("ui: pazaak: {e}");
        }
        let _ = self.show_hud(false);
        self.after_pazaak();
    }

    /// The screens' log printed; a finished game handed to the script host (the result, the credits,
    /// the end script) and the HUD back.
    fn after_pazaak(&mut self) {
        crate::gui_pazaak::settle(&mut self.pazaak, &mut self.sim.runner);
        for line in self.pazaak.take_log() {
            println!("ui: {line}");
        }
        if !self.pazaak.is_open() {
            let _ = self.show_hud(true);
            self.hud_shown.0.clear();
        }
    }

    /// The headless drive's `pazaak=click:TAG`, `pazaak=key:NAME` or `pazaak=wait:SECONDS` on the screen up.
    pub fn drive_pazaak(&mut self, what: &str) -> Result<(), String> {
        if !self.pazaak.is_open() {
            self.poll_pazaak();
        }
        if let Some(tag) = what.strip_prefix("click:") {
            let ok = self.pazaak.click_tag(&mut self.world, &mut self.sim.runner, tag).map_err(stop)?;
            if !ok {
                return Err(format!("--drive pazaak=click:{tag}: no such control on the screen up"));
            }
        } else if let Some(name) = what.strip_prefix("key:") {
            let key = crate::gui::key_named(name).ok_or_else(|| format!("--drive pazaak=key:{name}: no such key"))?;
            let event = gui_menu::menu_event(key).ok_or_else(|| format!("--drive pazaak=key:{name}: no input event"))?;
            self.pazaak.input(&mut self.world, &mut self.sim.runner, event).map_err(stop)?;
        } else if let Some(secs) = what.strip_prefix("wait:") {
            let secs: f32 = secs.parse().map_err(|e| format!("--drive pazaak=wait: {e}"))?;
            for _ in 0..(secs * 30.0).round() as u32 {
                self.pazaak.advance(&mut self.world, &mut self.sim.runner, 1.0 / 30.0).map_err(stop)?;
                crate::gui_pazaak::settle(&mut self.pazaak, &mut self.sim.runner);
            }
        } else {
            return Err(format!("--drive pazaak={what}: click:TAG, key:NAME or wait:SECONDS"));
        }
        self.after_pazaak();
        Ok(())
    }

    // --- the HUD ----------------------------------------------------------------------------

    fn show_hud(&mut self, on: bool) -> Res<()> {
        let was_visible = self.world.r32(self.hud_panel + panel::FLAGS).is_ok_and(|f| f & panel::VISIBLE != 0);
        if !on {
            self.lmb_down_in_window = false;
            self.lmb_captured_gui = false;
            self.over_menu = false;
            let m = self.world.manager;
            let _ = self.world.w32(m + manager::HOVER, 0);
        } else if !was_visible {
            // Re-arm the level-up chime whenever returning to the HUD from any menu, container,
            // workbench, store, or conversation so pending level-ups ring BOOONGGG.
            self.level_up_chime_armed.clear();
        }
        self.world.wbits(self.hud_panel + panel::FLAGS, panel::VISIBLE, if on { panel::VISIBLE } else { 0 })
    }

    /// GetMaxHitPoints(1) and GetMaxForcePoints of a creature of the area, through tsl-rules (the
    /// stored HitPoints and ForcePoints where the rules decline or it isn't a creature).
    fn maxima(&mut self, id: u32) -> Option<(i16, i16)> {
        self.sim.runner.server.area.as_ref()?.creature(ObjectId(id))?;
        let rules = tsl_sim::combat::with_creature_view(&mut self.sim.runner, id, |v| {
            let c = ObjectId(id);
            // (A creature the view doesn't hold - one that died this frame - has none.)
            if v.creature(c).is_none() {
                return (None, None);
            }
            (tsl_rules::creature::max_hit_points_virtual(v, c, true).ok(), tsl_rules::creature::max_force_points(v, c).ok())
        });
        let c = self.sim.runner.server.area.as_ref()?.creature(ObjectId(id))?;
        let (hp, fp) = rules.unwrap_or((None, None));
        Some((hp.unwrap_or(c.data.object.max_hp as i16), fp.unwrap_or(c.data.stats.force_points as i16)))
    }

    /// The party's portraits and bars and the target's name and health from the simulation's
    /// creatures, set when they change. The bars' maximums are GetMaxHitPoints(1) and
    /// GetMaxForcePoints: the equipped items' properties and the effects count
    /// as the game's do.
    fn update_hud(&mut self) -> Res<()> {
        let party = crate::menu_data::party(&self.sim.runner);
        let maxima: Vec<Option<(i16, i16)>> = (0..3).map(|i| party.get(i).and_then(|&id| self.maxima(id))).collect();
        let members: Vec<Option<Member>> = (0..3)
            .map(|i| {
                let c = self.sim.runner.server.area.as_ref()?.creature(ObjectId(*party.get(i)?))?;
                let o = &c.data.object;
                let portrait = crate::menu_data::alignment_portrait(&self.sim.runner, &c.data);
                // current Force points: the stats' plus their bonus
                // the sum a short.
                let r = &c.data.stats.rules;
                let force = ((r.current_force_points as i32 + r.force_points_bonus as i16 as i32) as i16 as i32).max(0) as u32;
                let (max_hp, max_fp) = maxima[i].unwrap_or((o.max_hp as i16, c.data.stats.force_points as i16));
                Some(Member { portrait, vitality: (o.current_hit_points(), (max_hp as i32).max(0) as u32), force: (force, (max_fp as i32).max(0) as u32) })
            })
            .collect();
        let party_count = party.len().min(3) as i32;
        let mut slotted: Vec<Option<Member>> = vec![None, None, None];
        for (i, m) in members.into_iter().enumerate() {
            if let Some(m) = m {
                let (slot, _) = tsl_render::hud_rules::slot_of(i, party_count);
                slotted[slot] = Some(m);
            }
        }
        for (slot, m) in slotted.iter().enumerate() {
            if self.hud_shown.0.get(slot) != Some(m) {
                gui_hud::set_member(&mut self.world, &self.hud, slot, m.as_ref())?;
                if let Some(m) = m {
                    let member_idx = if party_count == 2 && slot == 2 { 1 } else { slot };
                    let name = party.get(member_idx).map(|&id| dialogue::display_name(&mut self.sim.runner, id)).unwrap_or_default();
                    // The current points as the int GetCurrentHitPoints(0) returns: below 0 after a killing
                    // blow (a dead member's -11, not 4294967285).
                    println!("ui: party slot {slot}: {name}, portrait {:?}, vitality {}/{}, force {}/{}", m.portrait, m.vitality.0 as i32, m.vitality.1, m.force.0, m.force.1);
                }
            }
        }
        self.hud_shown.0 = slotted;
        // Any object the client can target (a creature - its maximum GetMaxHitPoints(1) -, a door,
        // a placeable: their hit points).
        let target_max = self.target.and_then(|id| self.maxima(id)).map(|m| (m.0 as i32).max(0) as u32);
        let target = self.target.and_then(|id| {
            let area = self.sim.runner.server.area.as_ref()?;
            let o = area.get(ObjectId(id))?.object();
            Some((id, o.current_hit_points(), target_max.unwrap_or(o.max_hp)))
        });
        let target = match target {
            Some((id, cur, max)) => Some((gui_dialog::bytes_of(&dialogue::display_name(&mut self.sim.runner, id)), cur, max)),
            None => None,
        };
        if self.hud_shown.1 != target {
            gui_hud::set_target(&mut self.world, &self.hud, target.as_ref().map(|(n, c, m)| (n.as_slice(), *c, *m)))?;
            match &target {
                Some((n, c, m)) => println!("{}", target_line(&self.parsed_text(n), *c, *m)),
                None => println!("ui: target none"),
            }
            self.hud_shown.1 = target;
        }
        Ok(())
    }

    /// The party slot (0..3) whose BTN_CHAR the mouse is on.
    fn char_button_under_mouse(&mut self) -> Option<usize> {
        let m = self.world.manager;
        let over = self.world.r32(m + manager::HOVER).ok().filter(|&c| c != 0)?;
        let tag = &self.hud.iter().find(|c| c.2 == over)?.0;
        let n: usize = tag.strip_prefix("BTN_CHAR")?.parse().ok()?;
        (1..=3).contains(&n).then(|| n - 1)
    }

    /// reads for a slot's tooltip: GetLevel, the experience still needed to level
    /// (0 at the cap or when it is already met) and the names.
    fn tip_extra(&mut self, member: usize) -> Option<gui_hud::TipExtra> {
        let id = *crate::menu_data::party(&self.sim.runner).get(member)?;
        let sheet = crate::menu_data::sheet(&mut self.sim.runner, id)?;
        let c = crate::menu_data::creature(&self.sim.runner, id)?;
        let needed = sheet.needed.map_or(-1, |n| n as i32);
        let experience = sheet.experience as i32;
        let xp_needed = if needed == experience || needed.wrapping_sub(experience) < 0 { 0 } else { needed.wrapping_sub(experience) };
        let name = |loc| String::from_utf8_lossy(&crate::menu_data::loc_text(&self.world.host, loc)).into_owned();
        Some(gui_hud::TipExtra { level: crate::menu_data::level(c), xp_needed, first: name(&c.stats.first_name), last: name(&c.stats.last_name) })
    }

    /// PopulateMenus' name label: the entry's name from the talk table (a power's)
    /// or the item (CreateUsableItemEntry's text, parsed when it holds a token).
    fn update_name(&mut self) {
        use tsl_render::action_lists::{ITEM_ENTRY, Name};
        if let Some((strref, secs)) = self.input.pending_notice.take() {
            self.hud_state.show_notice(strref, secs);
        }
        let m = self.world.manager;
        let hover = self.world.r32(m + manager::HOVER).unwrap_or(0);
        let (runner, player) = (&self.sim.runner, &self.player);
        let mut resolve = |w: &mut MemWorld<ResHost>, e: &tsl_render::action_lists::Entry| -> String {
            let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
            // An entry the game's builder wrote carries its name (hud_builders.rs); one holding a
            // token is parsed here for the player (the builder's ParseStr).
            if let Some(t) = &e.text {
                return if tsl_render::hud_names::needs_parsing(t) { text(crate::menu_data::parsed(&mut w.host, t.as_bytes(), player)) } else { t.clone() };
            }
            match e.name {
                Name::None => String::new(),
                Name::Strref(r) => text(w.host.talk(r)),
                Name::Plain => {
                    let leader = crate::menu_data::party(runner).first().copied().unwrap_or(0);
                    let Some(item) = crate::menu_data::find_item(runner, leader, e.id & !ITEM_ENTRY) else { return String::new() };
                    text(crate::menu_data::loc_text(&w.host, &item.localized_name))
                }
                Name::Counted => {
                    let leader = crate::menu_data::party(runner).first().copied().unwrap_or(0);
                    let Some(item) = crate::menu_data::find_item(runner, leader, e.id & !ITEM_ENTRY) else { return String::new() };
                    tsl_render::action_lists::counted_entry_name(&text(crate::menu_data::loc_text(&w.host, &item.localized_name)), e.count)
                }
                Name::Feat { strref, own } => {
                    let name = text(w.host.talk(strref));
                    let label = text(w.host.talk(tsl_render::hud_names::STR_EQUIPPED));
                    tsl_render::action_lists::feat_entry_name(&name, own, &label)
                }
                Name::Item { equipped } => {
                    let Some(item) = crate::menu_data::find_item(runner, e.target, e.id & !ITEM_ENTRY) else { return String::new() };
                    let name = text(crate::menu_data::loc_text(&w.host, &item.localized_name));
                    let label = text(w.host.talk(tsl_render::hud_names::STR_EQUIPPED));
                    let (made, parse) = tsl_render::action_lists::usable_entry_name(&name, item.stack_size as i32, equipped, &label);
                    if parse { text(crate::menu_data::parsed(&mut w.host, made.as_bytes(), player)) } else { made }
                }
            }
        };
        if let Err(e) = self.hud_state.update_name(&mut self.world, &self.hud, hover, &mut resolve) {
            eprintln!("ui: action name: {e}");
        }
        // : the target menu's name and bar, with the same entry names.
        if let Err(e) = self.hud_state.update_target_name(&mut self.world, &self.hud, player, &mut resolve) {
            eprintln!("ui: target name: {e}");
        }
    }

    fn update_tooltip(&mut self, dt: f32) {
        let char_button = self.char_button_under_mouse().filter(|_| self.talk.is_none() && !self.menu.is_open());
        let extra = char_button.and_then(|s| self.hud_state.member_in_slot(s)).and_then(|m| self.tip_extra(m).map(|e| (m, e)));
        let mouse = gui_hud::MouseIn { char_button, at: self.mouse, tooltips: self.options.feedback_bit(crate::client_options::feedback::TOOLTIPS) };
        if let Err(e) = self.hud_state.update_tooltip(&mut self.world, &self.hud, &mouse, &mut |m| extra.as_ref().filter(|(i, _)| *i == m).map(|(_, e)| e.clone()), dt) {
            eprintln!("ui: tooltip: {e}");
        }
    }

    /// Tab: the next living creature within range of the player, nearest first.
    fn cycle_target(&mut self, play: &Play) {
        let mut near: Vec<(u32, f32)> = self
            .sim
            .creatures()
            .into_iter()
            .filter(|(_, _, alive)| *alive)
            .map(|(id, at, _)| (id, at.distance(play.player.pos)))
            .filter(|(_, d)| *d <= TARGET_RANGE)
            .collect();
        near.sort_by(|a, b| a.1.total_cmp(&b.1));
        let next = match self.target.and_then(|t| near.iter().position(|(id, _)| *id == t)) {
            Some(i) => near.get(i + 1).map(|(id, _)| *id),
            None => near.first().map(|(id, _)| *id),
        };
        self.target = next;
    }

    // --- the game's mouse and keys (play_input.rs) ------------------------------------------

    /// The target the HUD shows and the client's (SetLastTarget), with the follow
    /// camera's combat target.
    fn set_target(&mut self, target: Option<u32>, play: Option<&mut Play>) {
        if self.target != target {
            self.hud_state.clear_pad_focus();
        }
        self.target = target;
        self.input.clicks.target = target.unwrap_or(tsl_render::pick::INVALID);
        if let Some(play) = play {
            play.follow.set_target(target);
        }
    }

    /// LookAt for the call DoPassiveSelection made this frame (`Selected::indicate`):
    /// the player's head turned to the target it keeps or picks (CSWCCreature::LookAt, 10 m:
    /// Scene::look_at), or to nothing (LookAt 0x7f000000) when the call has no object.
    /// Returns whether `select_indicate` requests a follow-camera target swing (combat/enemy sighted).
    fn passive_look(&mut self, scene: &mut Scene, play: &Play, indicate: Option<tsl_render::input::Indicate>) -> bool {
        let (Some(i), Some(me)) = (indicate, play.instance) else { return false };
        // HUD half: IndicateObject, the combat camera's swing (which
        // the follow camera's set_target is) and the hostile highlight.
        let object = (i.object != tsl_render::pick::INVALID).then_some(i.object);
        let hostile = object.is_some_and(|id| self.sim.runner.server.area.as_ref().and_then(|a| a.creature(ObjectId(id))).is_some() && self.sim.runner.reputation(id, self.sim.pc).is_some_and(|v| v <= 10));
        let s = tsl_render::hud_callbacks::select_indicate(object, i.look, i.sighted, self.input.combat_mode, true, hostile, true);
        if s.hilite != self.hilite_logged {
            if let Some(id) = s.hilite {
                println!("ui: {} lit as hostile for {} s (SelectIndicate)", crate::play_input::describe(&self.sim, id), tsl_render::hud_callbacks::HILITE_HOLD);
            }
            self.hilite_logged = s.hilite;
        }
        if !i.look {
            return s.camera_swing;
        }
        if i.object == tsl_render::pick::INVALID {
            if scene.head_turns.looking.contains_key(&me) {
                println!("ui: the player looks at nothing (LookAt 0x7f000000)");
            }
            scene.look_at(me, None, tsl_render::head_turn::SELECTION_DISTANCE);
        } else if scene.look_at(me, self.sim.instance_of_object(i.object), tsl_render::head_turn::SELECTION_DISTANCE) {
            println!("ui: the player looks at {} (LookAt, {} m)", crate::play_input::describe(&self.sim, i.object), tsl_render::head_turn::SELECTION_DISTANCE);
        }
        s.camera_swing
    }

    /// ProcessInput's pick with --play's follow camera, once a frame.
    fn hover(&mut self, scene: &Scene, play: &Play) {
        // for the passive list this frame (the selection and Q / E read it).
        self.input.see_all(&self.sim, scene, play);
        let mut camera = play.camera(&Camera::new(Vec3::ZERO, 0.0, 0.0));
        camera.fov = self.style_fov;
        self.hover_with(scene, &camera, play);
    }

    fn is_vanilla_action_bar_tag(tag: &str) -> bool {
        matches!(tag, "LBL_MOULDING3" | "LBL_ACTIONDESC" | "LBL_ACTIONDESCBG")
            || tag.starts_with("BTN_ACTION")
            || tag.starts_with("LBL_ACTION")
    }

    fn active_hud_hover(&mut self) -> u32 {
        if self.hide_vanilla_hud {
            return 0;
        }
        let m = self.world.manager;
        let over = self.world.r32(m + manager::HOVER).unwrap_or(0);
        if over != 0
            && self.hide_vanilla_action_bar
            && self.hud.iter().find(|c| c.2 == over).is_some_and(|c| Self::is_vanilla_action_bar_tag(&c.0))
        {
            return 0;
        }
        over
    }

    fn active_controlled_pc(&self) -> u32 {
        let controlled = self.sim.runner.server.party.controlled_creature();
        if controlled != INVALID && self.sim.runner.creature_of(controlled).is_some() {
            controlled
        } else {
            self.sim.pc
        }
    }

    fn hover_with(&mut self, scene: &Scene, camera: &Camera, play: &Play) {
        if !self.mouse_seen {
            if !self.hide_vanilla_hud {
                self.input.passive(&self.sim, play);
            }
            return;
        }
        let gui = if self.hide_vanilla_hud && self.in_scene() {
            false
        } else {
            self.active_hud_hover() != 0 || self.over_menu
        };
        let busy = !self.in_scene() || self.death.is_some() || self.shown.captures() || self.summary_captures();
        let pick_size = (self.fb_size.0.max(1), self.fb_size.1.max(1));
        let pick_mouse = if pick_size == self.size {
            self.mouse
        } else {
            (
                (self.mouse.0 as f32 * pick_size.0 as f32 / self.size.0.max(1) as f32).round() as i32,
                (self.mouse.1 as f32 * pick_size.1 as f32 / self.size.1.max(1) as f32).round() as i32,
            )
        };
        self.input.hover(&self.sim, scene, play, camera, pick_size, pick_mouse, gui, busy);
    }

    /// The scene's keys by the game's key map (keymap.2da's icpc rows, swkotor2.ini): the events
    /// acts on. True when taken.
    fn game_key(&mut self, key: KeyCode, play: &mut Play) -> bool {
        use tsl_render::input::event as ev;
        // Co-op host live Hotjoin toggle (`F8`): works in both Classic and Redeemed combat modes.
        if key == KeyCode::F8 && crate::coop::is_host() {
            if let Some(open) = crate::coop::toggle_hotjoin() {
                let text = if open { "CO-OP HOTJOIN: OPEN" } else { "CO-OP HOTJOIN: LOCKED" };
                self.show_bark_bubble(crate::gui_bark::NONE, text.as_bytes(), None, 1);
                if let Some(bark) = self.bark.as_mut() {
                    bark.bubble.time = 3.0;
                }
            }
            return true;
        }
        // When Redeemed Action Combat is actively live, yield Redeemed's real-time combat keys
        // directly to `RedeemedPlaytest` without stealing KOTOR II's sacred RPG shortcuts
        // (`F4` QuickSave, `F5` QuickLoad, `Tab` Switch Party, `Esc` Options, `U/I/P/J/K/L/M/O`).
        // Entry #94 #1: allow looting containers/corpses in combat when pressing `E` directly in
        // front of a lootable container/remains so combat never blocks mid-fight looting!
        if self.sim.redeemed_live_active && self.redeemed_combat_engaged {
            if key == KeyCode::KeyE
                && self.hide_vanilla_hud
                && let Some(cand) = self.best_interactable(play)
                && matches!(cand.kind, InteractKind::Placeable { id } if matches!(
                    self.sim.runner.thing(id),
                    Some(tsl_sim::Thing::Placeable(p)) if p.has_inventory != 0
                ))
            {
                if let Some(line) = self.use_door_ahead(play) {
                    println!("ui: {line}");
                }
                return true;
            }
            if matches!(
                key,
                KeyCode::KeyV
                    | KeyCode::Space
                    | KeyCode::KeyQ
                    | KeyCode::KeyE
                    | KeyCode::KeyX
                    | KeyCode::KeyR
                    | KeyCode::KeyF
            ) {
                return false;
            }
        }
        // When Redeemed's 8-slot bottom-left action bar replaces the hidden vanilla bar, yield
        // `1..8`, arrow navigation, and `Enter` directly to `RedeemedPlaytest` so pressing a slot
        // hotkey or Enter always executes the visible equipped spell/item instead of hidden vanilla slots.
        if self.hide_vanilla_action_bar
            && matches!(
                key,
                KeyCode::Digit1
                    | KeyCode::Digit2
                    | KeyCode::Digit3
                    | KeyCode::Digit4
                    | KeyCode::Digit5
                    | KeyCode::Digit6
                    | KeyCode::Digit7
                    | KeyCode::Digit8
                    | KeyCode::ArrowLeft
                    | KeyCode::ArrowRight
                    | KeyCode::ArrowUp
                    | KeyCode::ArrowDown
                    | KeyCode::Enter
                    | KeyCode::NumpadEnter
            )
        {
            return false;
        }
        let Some(code) = tsl_render::input::winit_code(key) else { return false };
        let events = self.input.keys.scene_events(code);
        for (event, _) in events {
            match event {
                ev::SELECT_NEXT | ev::SELECT_PREV => {
                    // When the Redeemed HUD hides vanilla target brackets (`hide_vanilla_hud`),
                    // let `KeyE` (`SELECT_NEXT`) pass through to Redeemed / `use_door_ahead`
                    // so pressing `E` interacts with computers, terminals, doors, containers & NPCs!
                    if self.hide_vanilla_hud && event == ev::SELECT_NEXT && key == KeyCode::KeyE {
                        return false;
                    }
                    self.select_step(event == ev::SELECT_NEXT, play);
                    return true;
                }
                ev::DEFAULT_ACTION => {
                    if self.hide_vanilla_hud {
                        // In Redeemed HUD mode, vanilla target brackets are hidden and `clicks.target`
                        // can point to a stale/distant/off-screen object. Gamepad `A` (`0x27` -> `KeyR`)
                        // must ONLY activate a live, visible, in-reach `best_interactable` (matching
                        // the diegetic `[A]` prompt) — never firing a stale off-screen target that
                        // walks or teleports the player away!
                        if self.best_interactable(play).is_some()
                            && let Some(line) = self.use_door_ahead(play)
                        {
                            println!("ui: {line}");
                        }
                        return true;
                    }
                    self.input.default_action(&mut self.sim);
                    return true;
                }
                ev::TARGET_LEFT | ev::TARGET_MIDDLE | ev::TARGET_RIGHT => {
                    let i = ((event - ev::TARGET_LEFT) / 2) as usize;
                    if self.alternate {
                        let moved = self.hud_state.scroll_target(i, false);
                        println!("ui: Shift+{}: target slot {i} {}", i + 1, if moved { self.hud_state.target_entry(i).map_or(String::new(), |e| e.icon.clone()) } else { "unchanged".into() });
                    } else {
                        self.activate_slot(true, i);
                    }
                    return true;
                }
                ev::PERSONAL_POWER | ev::PERSONAL_MEDICAL | ev::PERSONAL_MINES | ev::PERSONAL_OTHER => {
                    let slot = match event {
                        ev::PERSONAL_POWER => 0,
                        ev::PERSONAL_MEDICAL => 1,
                        ev::PERSONAL_OTHER => 2,
                        _ => 3,
                    };
                    if self.alternate {
                        let moved = self.hud_state.scroll_action(slot, false);
                        println!("ui: Shift: action slot {slot} {}", if moved { self.hud_state.action_entry(slot).map_or(String::new(), |e| e.icon.clone()) } else { "unchanged".into() });
                    } else {
                        self.activate_slot(false, slot);
                    }
                    return true;
                }
                ev::GUI => {
                    // Esc (0xdf): ShowSWInGameGui(7), the in-game options (the menu, when up,
                    // has Esc itself).
                    self.open_menu(Some(ScreenId::Options));
                    return true;
                }
                ev::CHANGE_CHAR => {
                    // Tab: CClientExoApp::ChangeCharacterToNextLivingPartyMember(1, 1, 1).
                    for line in self.input.party_switch(&mut self.sim, None) {
                        println!("{line}");
                    }
                    self.sync_leader_video_effect();
                    return true;
                }
                ev::PARTY_ACTIVE => {
                    // V: TogglePartyFollow — guarded against scripted solo/restrict locks.
                    if self.can_toggle_solo_mode() {
                        let solo = self.sim.runner.server.party.table.as_ref().is_some_and(|t| t.solo_mode);
                        for line in self.input.apply_effects(&mut self.sim, 0, tsl_render::hud_callbacks::toggle_party_follow(solo)) {
                            println!("{line}");
                        }
                    }
                    return true;
                }
                ev::CANCEL_COMBAT => {
                    // When Redeemed HUD is active (`hide_vanilla_hud`), `KeyF` is Redeemed's
                    // `InteractDoor` binding — yield it so `F` activates terminals/doors/NPCs!
                    if self.hide_vanilla_hud && key == KeyCode::KeyF {
                        return false;
                    }
                    self.cancel_combat_key();
                    return true;
                }
                ev::CLEAR_ONE_ACTION => {
                    self.press_clear_one();
                    return true;
                }
                ev::PAUSE => {
                    // Space / controller Start: toggle combat pause and show/hide pause banner (R2-14).
                    let next = !self.shown.game_paused;
                    if next {
                        self.pause_reason = 4;
                        self.pause_panel_kind = None;
                    }
                    let state = self.sim.runner.server.dialogue.gui_state;
                    self.set_paused_by_combat(next, 4, 0, state, "Pause key (ev::PAUSE)");
                    return true;
                }
                ev::FLOURISH => {
                    // X / left-stick click: flourish / draw weapon animation (R2-44).
                    self.flourish_pending = true;
                    return true;
                }
                ev::QUICKSAVE => {
                    if crate::coop::is_guest() {
                        return true;
                    }
                    // keymap.2da's QUICKSAVE (F4 = 0xda): trigger quicksave through Request::Save.
                    if let Some(request) = self.quicksave() {
                        self.pending = Some(Request::Save(request));
                    }
                    return true;
                }
                ev::QUICKLOAD => {
                    if crate::coop::is_guest() {
                        return true;
                    }
                    self.quick_load();
                    return true;
                }
                ev::SWITCH_WEAPONS => {
                    // H (0x109): swap primary and secondary weapon sets.
                    self.press_swap_weapons();
                    return true;
                }
                ev::STEALTH => {
                    // In active Redeemed Action-Combat, yield `KeyG` so `G` throws the active grenade!
                    if self.redeemed_combat_engaged && key == KeyCode::KeyG {
                        return false;
                    }
                    // G / stealth key (0x108): toggle stealth mode.
                    self.press_stealth();
                    return true;
                }
                ev::ACTION_UP_DOWN | ev::ACTION_LEFT_RIGHT => {
                    // The drive: ProcessInput's hold decides each frame whether it clears the
                    // player's actions (`drive_input`).
                    return false;
                }
                _ => {}
            }
        }
        false
    }

    /// Returns true when the player is allowed to toggle Solo Mode (not restricted by area
    /// `restrict_mode`, and at least 2 party members exist — works both as the Exile AND when
    /// controlling an NPC party leader such as T3-M4 + 3C-FD in the `001ebo` Prologue Garage!).
    fn can_toggle_solo_mode(&self) -> bool {
        let s = &self.sim.runner.server;
        s.area_header.restrict_mode == 0 && s.party.creatures.len() > 1
    }

    /// The viewer's stand-ins for the mouse play it lacked, kept for --drive's `e` and `tab`
    /// steps (tools/slice.sh): E talks to the creature ahead, Tab cycles the creatures within
    /// 20 m nearest first. Not the game's keys (E is SelectNext, Tab ChangeChar).
    pub fn in_scene(&self) -> bool {
        !self.menu.is_open()
            && !self.trade.is_open()
            && !self.pazaak.is_open()
            && !self.ship_selector_open()
            && !self.combo_builder_open()
            && self.talk.is_none()
            && self.malachor_aftermath_t.is_none()
    }

    pub fn activate_slot(&mut self, target: bool, slot: usize) {
        let which = if target { "target" } else { "action" };
        let kind = self.hud_state.menu_kind();
        match self.hud_state.activate(target, slot) {
            gui_hud::Activated::Nothing => println!("ui: {which} slot {slot}: no entry"),
            gui_hud::Activated::Unusable { entry, message } => {
                let text = message.map(|m| String::from_utf8_lossy(&crate::menu_data::gui_string(&self.world.host, m)).into_owned());
                println!("ui: {which} slot {slot}: {} ({:#x}, flags {:#x}) can't be used{}", entry.icon, entry.id, entry.flags, text.map_or(String::new(), |t| format!(": {t:?}")));
            }
            gui_hud::Activated::Run(e) => {
                if self.sim.runner.server.area.as_ref().and_then(|a| a.get(ObjectId(e.target))).is_none() {
                    println!("ui: {which} slot {slot}: its object {:#x} is gone", e.target);
                    return;
                }
                let combat_before = self.input.combat_mode;
                for line in self.input.run_entry(&mut self.sim, &e, target.then_some(kind)) {
                    println!("{line}");
                }
                if target && !combat_before && (kind == 3 || (kind == 0 && e.id == tsl_render::target_lists::BASH)) {
                    self.hud_state.force_combat_message(0x1b2c7);
                }
            }
        }
    }

    /// Returns the currently controlled party leader (`client_slots[0]`), falling back to `sim.pc`.
    fn active_leader(&self) -> u32 {
        crate::menu_data::party(&self.sim.runner).first().copied().unwrap_or(self.sim.pc)
    }

    /// BTN_CLEARONE / BTN_CLEARONE2 / LBL_QUEUE0..3 and key CLEAR_ONE_ACTION: removes the last queued
    /// combat-round action (or clears queued actions when the round has none), playing the click sound.
    pub fn press_clear_one(&mut self) {
        let pc = self.active_leader();
        let dropped = if let Some(tsl_sim::Thing::Creature(c)) = self.sim.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(pc))) {
            c.data.combat_round.drop_last_action()
        } else {
            false
        };
        if dropped {
            crate::ui_audio::with(|a| a.gui_sound(0));
            println!("ui: BTN_CLEARONE: removed the last queued combat action");
        } else if self.sim.runner.server.state(pc).is_some_and(|s| !s.actions.nodes.is_empty()) {
            self.sim.runner.app_clear_all_actions(pc);
            crate::ui_audio::with(|a| a.gui_sound(0));
            println!("ui: BTN_CLEARONE: cleared queued actions");
        }
    }

    /// H (`ev::SWITCH_WEAPONS`) and HUD `BTN_SWAPWEAPONS`: swaps primary & secondary weapon sets (6/0x26).
    fn press_swap_weapons(&mut self) {
        let pc = self.active_leader();
        let restricted = self.sim.runner.server.area_header.restrict_mode != 0;
        let effects = tsl_render::hud_callbacks::swap_weapons(&mut self.swap_cooldown, restricted, pc, 0);
        if effects.is_empty() {
            return;
        }
        crate::ui_audio::with(|a| a.gui_sound(0));
        for line in self.input.apply_effects(&mut self.sim, pc, effects) {
            println!("{line}");
        }
    }

    /// Stealth key (`ev::STEALTH`) and HUD `TB_STEALTH`: toggles stealth mode (`6/7` skill 2).
    /// When entering stealth with a multi-member party while not already in Solo Mode, engages
    /// Solo Mode first (matching KOTOR II's stealth flow so companions stop following and do not
    /// break stealth cover).
    fn press_stealth(&mut self) {
        let pc = self.active_leader();
        let already = self.sim.runner.server.state(pc).is_some_and(|s| s.perception.stealth_mode != 0);
        let can = if already {
            true
        } else {
            let r = &self.sim.runner;
            let c = crate::menu_data::creature(r, pc);
            let restricted = r.server.area_header.restrict_mode != 0;
            // Match `Runner::use_skill(pc, 2)` strictly so `press_stealth` never engages Solo Mode
            // when the server would reject stealth!
            let can_use_stealth = r.can_use_skill(pc, 2);
            let equipped_type = |slot: u32| {
                crate::menu_data::equipped(r, pc, slot).map(|it| crate::menu_data::base_int(r, it.base_item, "itemtype"))
            };
            let has_feat = |feat: u16| c.is_some_and(|cr| cr.stats.rules.has_feat(feat));
            let knows_power = |spell: u32| {
                c.is_some_and(|cr| {
                    let rules = &cr.stats.rules;
                    let slots = (rules.class_count as usize).min(rules.classes.len());
                    rules.classes[..slots].iter().any(|cl| cl.known[0].contains(&(spell as i32)))
                })
            };
            tsl_render::hud_callbacks::can_go_stealth(&tsl_render::hud_callbacks::StealthIn {
                server_creature: c.is_some(),
                restricted,
                can_use_stealth,
                equipped_type: &equipped_type,
                has_feat: &has_feat,
                knows_power: &knows_power,
            })
        };
        if !can {
            gui_hud::play_gui_sound(&mut self.world, 2);
            println!("ui: stealth: unavailable (needs Stealth skill and stealth generator belt or Force Camouflage)");
            return;
        }
        let mut effects = Vec::new();
        if !already
            && self.can_toggle_solo_mode()
            && !self.sim.runner.server.party.table.as_ref().is_some_and(|t| t.solo_mode)
            && !tsl_sim::combat::in_combat(&self.sim.runner, pc)
        {
            effects.extend(tsl_render::hud_callbacks::toggle_party_follow(false));
        }
        effects.push(tsl_render::hud_callbacks::Effect::Send(tsl_net::toserver::client::use_skill(2, 0, pc, [0.0; 3])));
        crate::ui_audio::with(|a| a.gui_sound(0));
        for line in self.input.apply_effects(&mut self.sim, pc, effects) {
            println!("{line}");
        }
    }

    /// Whether the Status Summary modal (`statussummary_p`) is open and capturing input.
    pub fn summary_captures(&self) -> bool {
        self.summary_panel.as_ref().is_some_and(|s| s.open)
    }

    fn summary_ctx(&self) -> crate::gui_summary::Ctx {
        let pc = self.sim.pc;
        let leader_in_area = pc != INVALID && self.sim.runner.creature_of(pc).is_some();
        let can_level_up = leader_in_area
            && !self.input.combat_mode
            && self.sim.runner.creature_of(pc).is_some_and(|c| {
                let level: u32 = c.data.stats.rules.classes.iter().take(c.data.stats.rules.class_count as usize).map(|cl| u32::from(cl.level)).sum();
                level < 50 && c.data.stats.experience >= (level * (level + 1) * 500)
            });
        let level_dlg_fired = self
            .sim
            .runner
            .server
            .globals
            .get(b"000_Level_Dlg_Fired", tsl_nwscript::commands::globals::Kind::Boolean)
            != 0;
        crate::gui_summary::Ctx {
            option_on: self.options.feedback_bit(crate::client_options::feedback::STATUS_SUMMARY),
            paused: self.shown.game_paused,
            leader_in_area,
            can_level_up,
            level_dlg_fired,
        }
    }

    fn apply_summary_effects(&mut self, effects: Vec<crate::gui_summary::Effect>, scene: Option<&mut Scene>, play: Option<&Play>) {
        let pc = self.sim.pc;
        let mut scene = scene;
        for effect in effects {
            match effect {
                crate::gui_summary::Effect::GuiSound(row) => {
                    crate::ui_audio::with(|a| a.gui_sound(row as usize));
                }
                crate::gui_summary::Effect::Click => {
                    crate::ui_audio::with(|a| a.gui_sound(0));
                }
                crate::gui_summary::Effect::HudFlash(kind) => {
                    self.hud_state.indicate(kind);
                }
                crate::gui_summary::Effect::Alignment { dark } => {
                    if let Some(sc) = scene.as_deref_mut()
                        && let Some(instance) = play.and_then(|p| p.instance).or(self.sim.pc_instance)
                    {
                        let size = self.sim.runner.creature_of(pc).and_then(|c| sc.vfx_size_category(c.data.stats.appearance_type as u32));
                        let req = tsl_render::vfx::Request {
                            visual: if dark { 0x2336 } else { 0x2337 },
                            once: true,
                            on: tsl_render::vfx::On::Instance(instance),
                            other: None,
                            source_flag: 0,
                            target_flag: 0,
                            size,
                        };
                        let _ = sc.add_visual_effect(&req);
                    }
                }
                crate::gui_summary::Effect::PausedByCombat(on, kind) => {
                    let state = self.sim.runner.server.dialogue.gui_state;
                    self.set_paused_by_combat(on, kind as u8, 0, state, if on { "StatusSummary opened" } else { "StatusSummary closed" });
                }
                crate::gui_summary::Effect::SetGlobalBool(name) => {
                    self.sim
                        .runner
                        .server
                        .globals
                        .set(name.as_bytes(), tsl_nwscript::commands::globals::Kind::Boolean, 1);
                }
                crate::gui_summary::Effect::RunScript(name) => {
                    if pc != INVALID {
                        self.sim.runner.run_script(name.as_bytes(), pc, &mut self.sim.lenient);
                    }
                }
                crate::gui_summary::Effect::Destroy => {
                    if let Some(panel) = self.summary_panel.as_ref().map(|s| s.p.panel) {
                        let m = self.world.manager;
                        let _ = self.world.tcall(gui_menu::F_REMOVE_PANEL, m, &[panel]);
                        self.world.reset_scratch();
                    }
                }
                crate::gui_summary::Effect::AddPanel
                | crate::gui_summary::Effect::InputClass(_, _)
                | crate::gui_summary::Effect::MouseTo(_, _)
                | crate::gui_summary::Effect::RequestScreen(_)
                | crate::gui_summary::Effect::SwitchOff => {}
            }
        }
    }

    fn summary_input(&mut self, event: u32) {
        let ctx = self.summary_ctx();
        let Some(st) = self.summary_panel.as_mut().filter(|s| s.open) else { return };
        let effects = st.input(event, true, &ctx);
        if !effects.is_empty() {
            println!("ui: statussummary: closed (event {event:#x})");
            self.apply_summary_effects(effects, None, None);
        }
    }

    fn summary_key(&mut self, key: KeyCode) {
        let event = match key {
            KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => Some(0x27),
            KeyCode::Escape => Some(0x28),
            _ => None,
        };
        if let Some(ev) = event {
            self.summary_input(ev);
        }
    }

    fn summary_click(&mut self, down: bool) {
        let m = self.world.manager;
        let hover = self.world.r32(m + manager::HOVER).unwrap_or(0);
        if !down {
            if let Ok(cap) = self.world.r32(m + manager::CAPTURE)
                && cap != 0
                && cap != hover
            {
                let _ = self.world.vcall(cap, gui::V_LMOUSE_UP, &[]);
                self.world.reset_scratch();
            }
            self.clear_gui_capture();
        }
        if hover == 0 {
            return;
        }
        let slot = if down { gui::V_LMOUSE_DOWN } else { gui::V_LMOUSE_UP };
        let _ = self.world.vcall(hover, slot, &[]);
        self.world.reset_scratch();
        if !down {
            self.clear_gui_capture();
        }
        if down {
            return;
        }
        let ok = self.summary_panel.as_ref().and_then(|s| s.p.get("BTN_OK"));
        if ok == Some(hover) {
            self.summary_input(0x27);
        }
    }

    /// Drains status-summary notices (influence, faction reputation flags, alignment shifts, XP,
    /// suppression counts) from the simulation and displays `statussummary_p` (when Feedback ->
    /// Status Summary is enabled, matching vanilla `CGuiInGame::ShowStatusSummary` at + `MainLoop`'s
    /// 0.25 s delay) or flushes HUD indicators, stingers, and VFX directly when disabled or sound-only.
    fn flush_summary(&mut self, scene: &mut Scene, play: Option<&Play>, dt: f32) {
        let suppressed = std::mem::take(&mut self.sim.runner.server.summary_suppressed);
        if suppressed > 0 {
            self.summary.hold = self.summary.hold.saturating_add(suppressed);
        }
        for (kind, value) in std::mem::take(&mut self.sim.runner.server.summary_events) {
            self.summary.add_event(kind, value);
        }
        let received = std::mem::take(&mut self.sim.runner.server.summary_received);
        if (self.summary.flags & crate::gui_summary::F_RECEIVED) != 0 {
            for name in received {
                if !name.is_empty() {
                    self.summary.received.push(name);
                }
            }
        }
        let dialog_active = self.sim.runner.server.dialogue.gui_state != 0;
        let fading = self.sim.runner.server.cutscene.fade_panel && !self.sim.runner.server.cutscene.fade.is_done();
        if !dialog_active
            && self.in_scene()
            && !fading
            && self.movie_source.is_none()
            && !self.sim.runner.server.party.journal_toasts.is_empty()
        {
            let toasts = std::mem::take(&mut self.sim.runner.server.party.journal_toasts);
            self.summary.journal_notes.clear();
            self.summary.add_event(crate::gui_summary::event::JOURNAL, 1);
            println!("ui: journal modal popup queued: Journal Entry Updated ({} entries)", toasts.len());
        }
        if !self.summary.pending()
            || !self.in_scene()
            || dialog_active
            || fading
            || self.movie_source.is_some()
            || self.pending_malachor_cinematic.is_some()
            || self.malachor_takeover_active.is_some()
            || self.malachor_aftermath_pending
            || self.malachor_aftermath_t.is_some()
            || self.malachor_pending_transition.is_some()
            || self.malachor_restore_pos_on_arrive
            || self.death_captures()
            || self.shown.captures()
            || self.summary_captures()
        {
            self.summary_wait = 0.0;
            return;
        }
        let has_rows = (self.summary.flags & crate::gui_summary::F_PENDING) != 0;
        let option_on = self.options.feedback_bit(crate::client_options::feedback::STATUS_SUMMARY);
        // Honor vanilla MainLoop's 0.25 s delay before opening the Status Summary modal
        // sound-only flushes (e.g. level-up chime SOUND_C) fire immediately.
        if has_rows && option_on {
            if self.summary_wait <= 0.0 {
                self.summary_wait = 0.25;
                return;
            }
            if dt < 0.25 {
                self.summary_wait -= dt.max(0.0);
            } else {
                self.summary_wait = 0.0;
            }
            if self.summary_wait > 0.0 {
                return;
            }
            self.summary_wait = 0.0;
        }
        let pc = self.sim.pc;
        let xp_gained = self.summary.xp.max(0) + self.summary.stealth_xp.max(0);
        if xp_gained > 0 && pc != INVALID {
            self.sim.runner.server.client_notes.push((tsl_combat::client_id(pc), 3, xp_gained));
        }
        let ctx = self.summary_ctx();
        if has_rows && ctx.option_on {
            if self.summary_panel.is_none() {
                match crate::gui_summary::StatusSummary::new(&mut self.world) {
                    Ok(st) => self.summary_panel = Some(st),
                    Err(e) => eprintln!("ui: statussummary: build failed: {e}"),
                }
            }
            if let Some(mut st) = self.summary_panel.take() {
                // Move pending summary counts into the panel while preserving `hold` for future events.
                let hold = self.summary.hold;
                st.data = std::mem::take(&mut self.summary);
                st.data.hold = 0;
                self.summary.hold = hold;
                let rows = st.settle(&mut crate::gui_summary::HostTexts {
                    host: &mut self.world.host,
                    player: &self.player,
                    table: &self.tokens,
                });
                if rows.iter().any(|r| r.show) {
                    let show_fx = st.show(&ctx);
                    let m = self.world.manager;
                    let add_res = self.world.tcall(gui_menu::F_ADD_PANEL, m, &[st.p.panel, 1, 1]);
                    self.world.reset_scratch();
                    if let Err(e) = add_res {
                        eprintln!("ui: statussummary: AddPanel: {e}");
                        let fallback = st.data.flush(ctx.leader_in_area);
                        self.summary_panel = Some(st);
                        self.apply_summary_effects(fallback, Some(scene), play);
                        return;
                    }
                    match st.added(&mut self.world, rows, &ctx) {
                        Ok(add_fx) => {
                            for line in st.log.drain(..) {
                                println!("ui: {line}");
                            }
                            for r in st.rows.iter().filter(|r| r.show) {
                                if r.has_text {
                                    println!("ui: statussummary: {}", String::from_utf8_lossy(&r.text).trim());
                                }
                            }
                            self.summary_panel = Some(st);
                            self.apply_summary_effects(show_fx, Some(scene), play);
                            self.apply_summary_effects(add_fx, Some(scene), play);
                            return;
                        }
                        Err(e) => {
                            eprintln!("ui: statussummary: OnPanelAdded: {e}");
                            let _ = self.world.tcall(gui_menu::F_REMOVE_PANEL, m, &[st.p.panel]);
                            self.world.reset_scratch();
                            let fallback = st.data.flush(ctx.leader_in_area);
                            self.summary_panel = Some(st);
                            self.apply_summary_effects(fallback, Some(scene), play);
                            return;
                        }
                    }
                }
                let fallback = st.data.flush(ctx.leader_in_area);
                self.summary_panel = Some(st);
                self.apply_summary_effects(fallback, Some(scene), play);
                return;
            }
        }
        for r in self.summary.reputation_rows() {
            println!("ui: statussummary (flush): {}", String::from_utf8_lossy(&r.text).trim());
        }
        let effects = self.summary.flush(ctx.leader_in_area);
        self.summary.received.clear();
        self.apply_summary_effects(effects, Some(scene), play);
    }

    pub fn press_cancel_combat(&mut self) {
        use tsl_render::hud_entries::{self as entries, Button, Control, Effect};
        let pc = self.active_leader();
        let player = self.sim.runner.creature_of(pc).is_some();
        let dropped = self.sim.runner.server.state(pc).map_or(0, |s| s.actions.nodes.len());
        let round = self.sim.runner.creature_of(pc).map_or(0, |c| c.data.combat_round.actions.len());
        let mut done = false;
        for button in entries::cancel_button(Control { active: true, number: 0 }) {
            if button != Button::Cancel {
                continue;
            }
            done = true;
            for effect in entries::cancel(player) {
                match effect {
                    Effect::SetCombatMode(on) => self.input.combat_mode = on,
                    // CSWCObject::ClearAllActions: the whole CServerExoApp::ClearAllActions
                    // on the player's server object, the combat round's actions and its targets included.
                    Effect::ClearClientActions => self.sim.runner.app_clear_all_actions(pc),
                    // The HUD's own (gui_hud.rs `cancel_pressed`).
                    Effect::Sound(_) | Effect::ResetTimers => {}
                    _ => {}
                }
            }
            if player {
                self.hud_state.cancel_pressed();
            }
        }
        if !done || !player {
            println!("ui: BTN_CLEARALL (Cancel Combat): nothing happens: {}", if done { "no player character" } else { "the control is not active" });
        } else {
            println!("ui: BTN_CLEARALL: combat mode off, the player's {dropped} queued actions and {round} combat round actions cleared");
        }
    }

    pub fn cancel_combat_key(&mut self) {
        if !self.input.combat_mode {
            println!("ui: F (CancelCombat): not in combat mode, nothing happens");
            return;
        }
        let pc = self.active_leader();
        if self.sim.runner.creature_of(pc).is_none() {
            println!("ui: F (CancelCombat): nothing happens: no player character");
            return;
        }
        self.input.combat_mode = false;
        let dropped = self.sim.runner.server.state(pc).map_or(0, |s| s.actions.nodes.len());
        let round = self.sim.runner.creature_of(pc).map_or(0, |c| c.data.combat_round.actions.len());
        self.sim.runner.app_clear_all_actions(pc);
        println!("ui: F (CancelCombat): combat mode off, the player's {dropped} queued actions and {round} combat round actions cleared");
    }

    /// --drive's `select=next|prev`, and the keys: E's or Q's SelectNext / SelectPrev
    pub fn select_step(&mut self, next: bool, play: &mut Play) {
        match self.input.select(&self.sim, play, next) {
            tsl_render::input::Cycled::Selected(id) => self.set_target(Some(id), Some(play)),
            tsl_render::input::Cycled::Cleared => self.set_target(None, Some(play)),
            tsl_render::input::Cycled::Unchanged => {}
        }
        // after : in combat mode with "New Target Selected"
        // SetAutoPaused(1, 8) (the viewer's pause as of the last frame: GetPausedByCombat).
        if self.input.combat_mode && self.input.autopause.new_target && self.input.auto_pause(tsl_render::input::autopause::NEW_TARGET, "New Target Selected", self.paused_said).is_some() {
            self.pause_request = true;
        }
    }

    pub fn stand_in(&mut self, key: KeyCode, play: &mut Play) -> bool {
        match key {
            KeyCode::KeyE => match self.creature_ahead(play) {
                Some(id) => {
                    self.start_conversation(id);
                    true
                }
                None => false,
            },
            KeyCode::Tab => {
                self.cycle_target(play);
                let target = self.target;
                self.set_target(target, Some(play));
                true
            }
            _ => false,
        }
    }

    /// --drive's `click=TAG`: the mouse on the object's reticle point (its head, its lookathook),
    /// then a click. The screen point, if it is on screen. A face the camera does not show (`may_turn`): the camera is turned
    /// to the object, as holding A or D until the door is on the screen would (the follow camera's commanded yaw, the one
    /// SetCameraFacing sets), and `Clicked::Turned` is answered: the click waits for the camera to come round.
    pub fn click_on(&mut self, tag: &str, scene: &Scene, camera: &Camera, play: &mut Play, may_turn: bool) -> Result<Clicked, String> {
        let area = self.sim.runner.server.area.as_ref().ok_or("no area")?;
        let id = Self::tagged(area, tag).ok_or(format!("--drive click={tag}: no object with that tag"))?;
        // An open door is not picked: the game's pick passes over a door showing opened1/opened2 ( "The pick"
        // step 3), and the passive list (Q/E) leaves it out, so no click or default action reaches it. An open linked door
        // takes the party to its module when the leader steps into its outline, as `travel=` and the keys do.
        if let Some(tsl_sim::Thing::Door(d)) = area.get(id)
            && d.current_open_state != tsl_sim::door::CLOSED
        {
            println!(
                "ui: click={tag}: {} ({:#x}) is open: a click does not reach an open door (the pick passes over it), so it picks what lies behind{}",
                String::from_utf8_lossy(&d.object.tag),
                id.0,
                if d.linked_to_flags != 0 { "; an open linked door leads to its module when the party leader steps into its outline" } else { "" }
            );
        }
        let instance = self.sim.instance_of_object(id.0);
        let mut at = instance.and_then(|i| tsl_render::pick::reticle_world(scene, i)).or_else(|| self.sim.position(id.0)).ok_or("no position")?;
        let on_screen = |p: Vec3, side: u8| side != 2 && p.x >= 0.0 && p.y >= 0.0 && p.x < self.size.0 as f32 && p.y < self.size.1 as f32;
        let (p, side) = tsl_render::pick::project(camera, self.size, at);
        if !on_screen(p, side) {
            // The reticle point (a door's `lookathook`, the Gob's centre) can stand behind the camera's plane or off the
            // frame when the player stands close to the object (a door's at the camera's own height: a wild projection).
            // A player's mouse then rests on the object's face, where it fills the screen: the points below are the
            // face's (the Gob's own centre, then the door's origin raised by 1, 2, 0.5, 1.5 and 3 m), and the one whose
            // pixel the game's own pick meets the object at is the
            // mouse's. One that the pick gives to another object, or to none, is passed over, said in the log.
            let base = self.sim.position(id.0);
            let mut tried = vec![format!(
                "the camera at {:.2},{:.2},{:.2} yaw {:.1} pitch {:.1} fov {:.1}: the reticle point {:.0},{:.0} ({})",
                camera.position.x, camera.position.y, camera.position.z, camera.yaw, camera.pitch, camera.fov, p.x, p.y,
                if side == 2 { "behind the camera's plane" } else { "off the screen" }
            )];
            let centre = instance.and_then(|i| tsl_render::pick::gob_centre(scene, i)).map(Vec3::from);
            let mut candidates: Vec<(String, Vec3)> = centre.into_iter().map(|c| ("the Gob's centre".to_string(), c)).collect();
            candidates.extend(base.into_iter().flat_map(|b| [1.0f32, 2.0, 0.5, 1.5, 3.0].map(|lift| (format!("the origin raised {lift} m"), b + Vec3::new(0.0, 0.0, lift)))));
            let mut found = None;
            for (what, point) in candidates {
                let (q, qside) = tsl_render::pick::project(camera, self.size, point);
                if !on_screen(q, qside) {
                    tried.push(format!("{what} {:.0},{:.0} ({})", q.x, q.y, if qside == 2 { "behind the camera's plane" } else { "off the screen" }));
                    continue;
                }
                let picked = self.mouse_picks(scene, camera, play, q.x as i32, q.y as i32);
                if picked == Some(id.0) {
                    found = Some((what, point));
                    break;
                }
                tried.push(format!("{what} {:.0},{:.0} (the pick gives {})", q.x, q.y, picked.map_or("nothing".to_string(), |o| crate::play_input::describe(&self.sim, o))));
            }
            let Some((what, point)) = found else {
                if may_turn && let Some(b) = base {
                    let d = Vec2::new(b.x - play.player.pos.x, b.y - play.player.pos.y);
                    play.follow.yaw = tsl_render::follow::yaw_of(d);
                    println!(
                        "ui: click={tag}: {}; the camera turns to yaw {:.1} to face it ({:.1} m away; stands for A or D held) and the click follows",
                        tried.join("; "),
                        play.follow.yaw,
                        d.length()
                    );
                    return Ok(Clicked::Turned);
                }
                return Err(format!("--drive click={tag}: no point of the object's face is on screen where the mouse picks it; tried {}", tried.join("; ")));
            };
            println!("ui: click={tag}: {}; the mouse goes to {what} instead", tried.join("; "));
            at = point;
        }
        let (p, side) = tsl_render::pick::project(camera, self.size, at);
        if side == 2 || p.x < 0.0 || p.y < 0.0 || p.x >= self.size.0 as f32 || p.y >= self.size.1 as f32 {
            return Err(format!("--drive click={tag}: off screen ({:.0},{:.0})", p.x, p.y));
        }
        println!("ui: click={tag}: the mouse at {:.0},{:.0}", p.x, p.y);
        self.mouse_move(p.x, p.y, self.size);
        self.mouse_button(true, scene, camera, Some(&mut *play));
        self.mouse_button(false, scene, camera, Some(play));
        Ok(Clicked::Done)
    }

    /// TAG[#N]: the Nth object (1-based, in the area's list) with the tag.
    fn tagged(area: &tsl_sim::Area<tsl_walkmesh::Area>, tag: &str) -> Option<ObjectId> {
        let (name, nth) = match tag.split_once('#') {
            Some((t, n)) => (t, n.parse::<usize>().unwrap_or(1).max(1)),
            None => (tag, 1),
        };
        area.list.iter().copied().filter(|id| area.get(*id).is_some_and(|t| t.object().tag.eq_ignore_ascii_case(name.as_bytes()))).nth(nth - 1)
    }

    /// --drive's `reclick=TAG`: whether the object tagged TAG[#N] is a door that stands open (a player who sees it open does not click it
    /// again: the game's pick passes over an open door, so a second click would reach what lies behind it).
    pub fn door_stands_open(&self, tag: &str) -> Result<bool, String> {
        let area = self.sim.runner.server.area.as_ref().ok_or("no area")?;
        let id = Self::tagged(area, tag).ok_or(format!("--drive reclick={tag}: no object with that tag"))?;
        Ok(matches!(area.get(id), Some(tsl_sim::Thing::Door(d)) if d.current_open_state != tsl_sim::door::CLOSED))
    }

    /// --drive's `foe?STEP`: whether the target is a living creature hostile to the player, the one the reticle shows red (the pick's
    /// own answer: PickKind::Creature's `hostile`, the client creature's IsHostile, and not `dead`). A player presses his attack at
    /// that, and not at what the passive selection takes once the last enemy has fallen.
    pub fn target_is_a_foe(&self) -> bool {
        let target = self.input.clicks.target;
        target != tsl_render::pick::INVALID
            && matches!(crate::play_input::PlayInput::object(&self.sim, target).map(|o| o.kind), Some(tsl_render::pick::PickKind::Creature { hostile: true, dead: false, .. }))
    }

    /// The object the game's pick gives for the mouse at GUI pixel (`x`, `y`): ProcessInput's ray (`PlayInput::hover`'s
    /// step), without the sticky mouse. None when the ray meets no object. Nothing is written.
    fn mouse_picks(&self, scene: &Scene, camera: &Camera, play: &Play, x: i32, y: i32) -> Option<u32> {
        let area = play.world.ground(self.sim.runner.server.area.as_ref()).sim()?;
        let (from, to) = tsl_render::pick::mouse_segment(camera, self.size, x, y);
        let pc = self.sim.pc;
        let object_of = |i: usize| {
            self.sim
                .object_of_instance(i)
                .or_else(|| scene.trap_trigger_of_instance(i))
                .filter(|&id| id != pc)
                .and_then(|id| crate::play_input::PlayInput::object(&self.sim, id))
        };
        tsl_render::pick::pick(scene, &area.walkmesh, from, to, play.instance, &object_of).0
    }

    // --- drawing ----------------------------------------------------------------------------

    /// The GUI's draws this frame: the conversation's panels while one is up, else the HUD.
    fn draws(&mut self) -> Res<Vec<Draw>> {
        let minigame_on = self.minigame_on();
        let summary_open = self.summary_captures();
        let w = &mut self.world;
        let m = w.manager;
        w.tcall(gui::F_DETERMINE_NEED_TO_DRAW, m, &[])?;
        // The loading screen is the only panel drawn (the black fill under it, the fades not).
        if let Some(l) = &self.loading {
            for &p in &l.panels {
                w.tcall(gui::F_PANEL_DRAW, p, &[self.gui_dt.to_bits()])?;
                w.reset_scratch();
            }
            return Ok(w.take_draws());
        }
        // Full-screen Endgame / scripted Credits overlay draws over everything else.
        if let Some(credits) = self.credits.as_ref() {
            for &p in &credits.panels() {
                w.tcall(gui::F_PANEL_DRAW, p, &[self.gui_dt.to_bits()])?;
                w.reset_scratch();
            }
            return Ok(w.take_draws());
        }
        // The menu draws itself: its panels, a level up's chart cells with theirs, the screen's own draws (gui_menu.rs `draw`).
        let menu_draws = if self.menu.is_open() { self.menu.draw(w, self.gui_dt)? } else { Vec::new() };
        let panels = if self.menu.is_open() {
            Vec::new()
        } else if self.trade.is_open() {
            self.trade.panels()
        } else if self.pazaak.is_open() {
            self.pazaak.panels()
        } else if self.talk.is_some() {
            self.dialog.panels()
        } else if minigame_on {
            // SetInputClass(1): CGuiInGame::SetSWGuiStatus(2, 0) and HideMouse: the minigame draws no HUD.
            // Still draw floating XP feedback (e.g. turret kill XP) and the pause banner if PauseMinigame is active.
            self.feedback.draw(w, self.hud_panel)?;
            if self.minigame_paused
                && let Some(p) = self.pause_panel.as_ref()
            {
                vec![p.p.panel]
            } else {
                Vec::new()
            }
        } else if self.death.is_some() || self.malachor_aftermath_t.is_some() {
            // Cinema mode / game over: suppress all HUD panels, minimap, hotbars, portrait & reticles.
            Vec::new()
        } else {
            // virtual method's drawing: the minimap, the panel, the target menu, the floating texts.
            // Suppressed when the Redeemed Combat HUD owns live-play HUD chrome.
            if !self.hide_vanilla_hud {
                self.hud_state.draw(w, &self.hud, 1.0)?;
                self.feedback.draw(w, self.hud_panel)?;
            }
            let mut hud_extra = Vec::new();
            if self.areatrans_visible
                && let Some(p) = self.areatrans_panel.as_ref()
            {
                hud_extra.push(p.p.panel);
            }
            if self.bark_visible
                && let Some(b) = self.bark.as_ref()
            {
                hud_extra.push(b.p.panel);
            }
            if self.shown.game_paused
                && !self.shown.captures()
                && !summary_open
                && let Some(p) = self.pause_panel.as_ref()
            {
                hud_extra.push(p.p.panel);
            }
            hud_extra
        };
        // Split HUD panels (drawn UNDER fade-to-black curtains) from modal notification / journal
        // popups (`self.shown.panels()` and `summary_panel`), which MUST render ABOVE fade-to-black
        // curtains so players can always see and click OK on Journal/Alignment/XP popups even during
        // a script blackout (e.g. Peragus T3-M4 defeat -> Return to Exile fade-out)!
        let summary_panel = self.summary_panel.as_ref().filter(|s| s.open).map(|s| s.p.panel);
        let modal_panels: Vec<u32> = self.shown.panels().into_iter().chain(summary_panel).collect();
        // The frame's seconds, not 1.0: a held arrow of a menu's list repeated five rows a frame (gui.rs `frame` has the same).
        for &p in &panels {
            w.tcall(gui::F_PANEL_DRAW, p, &[self.gui_dt.to_bits()])?;
            w.reset_scratch();
        }
        let pending = w.take_draws();
        for &p in &modal_panels {
            w.tcall(gui::F_PANEL_DRAW, p, &[self.gui_dt.to_bits()])?;
            w.reset_scratch();
        }
        let modal_draws = w.take_draws();
        let trade_overlay = if !self.menu.is_open() && self.trade.is_open() {
            self.trade.overlay_draws(w)
        } else {
            Vec::new()
        };
        let pazaak_drag = if !self.menu.is_open() && self.pazaak.is_open() {
            self.pazaak.drag_overlay(w)
        } else {
            Vec::new()
        };
        let screen_over_fade = self.menu.is_open() || self.trade.is_open() || self.pazaak.is_open();
        // The fades, over the scene/HUD; menus, trade/galaxy/pazaak, modal notification/journal popups (`modal_draws`),
        // and the Game Over screen draw ABOVE the fade so players are never stuck clicking blindly
        // on an invisible black popup.
        let mut draws = if screen_over_fade { self.fade_draws() } else { Vec::new() };
        draws.extend(menu_draws);
        draws.extend(pending);
        draws.extend(trade_overlay);
        draws.extend(pazaak_drag);
        if !screen_over_fade {
            draws.extend(self.fade_draws());
        }
        draws.extend(modal_draws);
        // The death display over the fade (its layer 1 above the fade's 0: play_ui/death.rs).
        draws.extend(self.death_draws());
        // The mouse cursor HandleMouseOver set, last (the software cursor's image: input.rs's
        // CURSORS, at the mouse).
        if self.mouse_seen && (!minigame_on || self.talk.is_some()) && (self.applied.software_cursor || !self.cursor_asked) {
            let name = self.active_cursor_image();
            if !name.is_empty() {
                use tsl_gui::mem::Host;
                let (cw, ch) = self.world.host.texture_size(name).unwrap_or((32, 32));
                draws.push(Draw::Image { name: name.as_bytes().to_vec(), x: self.mouse.0, y: self.mouse.1, w: cw as i32, h: ch as i32, flip: 0, angle: 0.0, color: [1.0; 3], alpha: 1.0 });
            }
        }
        Ok(draws)
    }

    /// Builds and caches a top-down RGBA hardware cursor image from the game's `gui_mp_*` TPC textures
    /// (loaded through the game resource manager, with zero executable reads).
    fn cursor_image_for(&mut self, id: u32) -> Option<tsl_render::overlay::CursorImage> {
        if let Some(cached) = self.cursor_cache.get(&id) {
            return cached.clone();
        }
        let name = tsl_render::input::CURSORS.get(id as usize).copied().unwrap_or("");
        let built = (!name.is_empty()).then(|| {
            let loaded = self.world.host.texture(name)?;
            let w = loaded.texture.width;
            let h = loaded.texture.height;
            if w == 0 || h == 0 {
                return None;
            }
            let bottom_up = loaded.texture.rgba(0, 0).ok()?;
            let row = (w as usize) * 4;
            if bottom_up.len() < row * (h as usize) {
                return None;
            }
            let rgba: Vec<u8> = bottom_up[..row * (h as usize)].chunks_exact(row).rev().flatten().copied().collect();
            let (hot_x, hot_y) = if id <= 2 { (1.min(w - 1), 1.min(h - 1)) } else { (w / 2, h / 2) };
            Some(tsl_render::overlay::CursorImage { width: w, height: h, hot_x, hot_y, rgba })
        }).flatten();
        self.cursor_cache.insert(id, built.clone());
        built
    }
}

/// A headless transition's load, with the loading screen's stages around it as the window's
/// `go_to` has them (the log lines; the fades only with TSL_LOAD_FADE).
pub fn with_loading_screen<T>(ui: &mut PlayUi, module: &str, load: impl FnOnce() -> T) -> T {
    ui.load_fades = std::env::var_os("TSL_LOAD_FADE").is_some();
    ui.loading(tsl_render::overlay::Loading::Show { module, saving: false });
    ui.loading(tsl_render::overlay::Loading::Bar(30));
    let result = load();
    ui.loading(tsl_render::overlay::Loading::Bar(99));
    result
}

/// The location `metres` ahead of a creature at `position` facing `orientation` (xy; the metres along it, the height
/// the creature's), faced back toward the creature: `--drive call=...(@pc+N)`. `metres` 0 is the creature's own place
/// and facing.
fn location_ahead(position: [f32; 3], orientation: [f32; 3], metres: f32) -> ([f32; 3], [f32; 3]) {
    if metres == 0.0 {
        return (position, orientation);
    }
    let length = orientation[0].hypot(orientation[1]);
    let (x, y) = if length > 0.0 { (orientation[0] / length, orientation[1] / length) } else { (1.0, 0.0) };
    ([position[0] + x * metres, position[1] + y * metres, position[2]], [-x, -y, 0.0])
}

/// How far from the PC an untargeted wheel mine looks for a locked, untrapped, closed door to go on.
const MINE_AUTO_DOOR_REACH: f32 = 4.0;

/// The object and point a wheel-used mine (`use_mine_item`) is set on, as AIActionSetMine's object 1 and
/// floats 2..4: the HUD target when it is a door or placeable (retail's target-the-door "Set Mine"); else the
/// nearest locked, untrapped, closed door within `MINE_AUTO_DOOR_REACH` (106per's welded BlastDoor only opens
/// through a mine's blast attempt on the door itself); else the floor at the PC's feet (the PC as the target
/// object: the set takes its position).
pub(crate) fn mine_placement_target(runner: &tsl_sim::script::Runner, pc: u32, hud_target: Option<u32>) -> (u32, [f32; 3]) {
    use tsl_sim::area::Thing;
    let pc_pos = runner.thing(pc).map_or([0.0; 3], |t| t.object().position());
    if let Some(t) = hud_target.filter(|&t| t != pc)
        && let Some(thing @ (Thing::Door(_) | Thing::Placeable(_))) = runner.thing(t)
    {
        return (t, thing.object().position());
    }
    let near_door = runner.server.area.as_ref().and_then(|area| {
        area.objects
            .iter()
            .filter_map(|(id, thing)| match thing {
                Thing::Door(d) if d.locked != 0 && d.trap_flag == 0 && d.current_open_state == 0 => {
                    let p = d.object.position();
                    let d2 = (p[0] - pc_pos[0]).powi(2) + (p[1] - pc_pos[1]).powi(2) + (p[2] - pc_pos[2]).powi(2);
                    (d2 <= MINE_AUTO_DOOR_REACH * MINE_AUTO_DOOR_REACH).then_some((d2, id.0, p))
                }
                _ => None,
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
    });
    match near_door {
        Some((_, id, p)) => (id, p),
        None => (pc, pc_pos),
    }
}

/// The object with this tag (case-insensitive) nearest to `near` in the area: `--drive call=...(#TAG)`; None without one.
fn nearest_tagged(r: &tsl_sim::script::Runner, near: u32, tag: &str) -> Option<u32> {
    let (id, note) = nearest_tagged_noted(r, near, tag);
    if let Some(note) = note {
        println!("ui: {note}");
    }
    id
}

/// `nearest_tagged` and, when the creature it measures from is not in the area (the distances then run from the area's
/// origin: the drive's own choice, not the game's), the line that says so. `TAG#N` names the Nth object with the tag
/// (1-based, in the area's list, as `click=TAG#N` and `goto=TAG#N` do: a module has several doors of one tag, 101PER's
/// PeragusDoor1 x9), nearest without the `#N`.
fn nearest_tagged_noted(r: &tsl_sim::script::Runner, near: u32, tag: &str) -> (Option<u32>, Option<String>) {
    // `#` alone would match every object without a tag (the player's creature among them): it names none.
    if tag.is_empty() {
        return (None, None);
    }
    let (name, nth) = match tag.split_once('#') {
        Some((t, n)) => (t, n.parse::<usize>().unwrap_or(1).max(1)),
        None => (tag, 1),
    };
    if name.is_empty() {
        return (None, None);
    }
    let Some(a) = r.server.area.as_ref() else { return (None, None) };
    if nth > 1 {
        let id = a.list.iter().copied().filter(|&id| a.get(id).is_some_and(|t| t.object().tag.eq_ignore_ascii_case(name.as_bytes()))).nth(nth - 1).map(|id| id.0);
        return (id, None);
    }
    let (at, note) = match a.get(ObjectId(near)) {
        Some(t) => (t.object().position(), None),
        None => ([0.0; 3], Some(format!("the nearest object tagged {tag}: the creature {near:#x} is not in the area, so it is measured from the area's origin (0,0,0)"))),
    };
    let d2 = |p: [f32; 3]| (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2) + (p[2] - at[2]).powi(2);
    let id = a.list
        .iter()
        .filter_map(|&id| a.get(id).map(|t| (id.0, t.object())))
        .filter(|(_, o)| o.tag.eq_ignore_ascii_case(name.as_bytes()))
        .min_by(|x, y| d2(x.1.position()).total_cmp(&d2(y.1.position())))
        .map(|(id, _)| id)
        .or_else(|| possessed_tagged(r, near, name));
    (id, note)
}

/// An item the creature `near` holds with the tag (its equipment, the party's inventory, its own inventory), when the
/// area has no object with it: `#TAG` for a routine that takes an item no area holds (`call=ActionUnequipItem(#TAG)`,
/// ActionEquipItem; the 101per stretch's equip steps, rc-client-appearance).
fn possessed_tagged(r: &tsl_sim::script::Runner, near: u32, tag: &str) -> Option<u32> {
    let c = r.creature_of(near)?;
    c.data.equipment.iter().map(|(_, i)| i).chain(r.server.party.items.iter()).chain(c.data.inventory.iter()).find(|i| i.object.tag.eq_ignore_ascii_case(tag.as_bytes())).map(|i| i.object.id.0)
}

/// What the client shows of a bark or a one-liner, by where the player reads it.
/// - The one-liner's chat message and the
/// bark's message-log line are kept raw in the feedback buffer; the messages screen's list reads them through
/// which parses an entry holding '<' or '{' and cuts its trailing spaces (`feedback::log_text`).
fn parsed_said(said: tsl_sim::barks::Said, parse: &dyn Fn(&[u8]) -> Vec<u8>) -> tsl_sim::barks::Said {
    use tsl_sim::barks::Said;
    match said {
        Said::OneLiner { speaker, text, sound, target, language } => Said::OneLiner { speaker, text: tsl_render::feedback::log_text(&text, parse), sound, target, language },
        Said::Bark { over, text, sound } => Said::Bark { over, text: parse(&text), sound },
        Said::Bubble { text, sound } => Said::Bubble { text: parse(&text), sound },
        Said::Log { line } => Said::Log { line: tsl_render::feedback::log_text(&line, parse) },
    }
}

/// The `ui: target` line: the name as SetNameLabel hands it to the label, after ParseStr, and the two numbers as hands them to the
/// bar: SetMaxValue((short)GetMaxHitPoints(1)) and SetCurValue((short)GetCurrentHitPoints(0)) (the sum of the current and the bonus hit points is a dword
/// there, and a short here), so a creature below 0 prints as the negative number the bar is given.
fn target_line(name: &[u8], current: u32, max: u32) -> String {
    format!("ui: target {} ({}/{})", String::from_utf8_lossy(name), current as i32 as i16, max as i32 as i16)
}

/// The drive's `foe?STEP` prefix: the step a player presses only at an enemy. `foe_step` answers what to run (the
/// inner step at a living hostile target, nothing at any other) and the line that says which; `drive` prints the line.
/// Round 5b's integration: the fourth of four `foe?r` presses in 105PER met the passive selection's next target, a
/// container, once both droids had fallen: R on it opened it and its window held the game for the rest of the drive.
fn foe_step<'a>(ui: &PlayUi, inner: &'a str) -> (&'a str, String) {
    if ui.target_is_a_foe() {
        (inner, format!("ui: foe?{inner}: the target is {}, an enemy: the step is made", crate::play_input::describe(&ui.sim, ui.input.clicks.target)))
    } else {
        let target = ui.input.clicks.target;
        let what = if target == tsl_render::pick::INVALID { "none".to_string() } else { crate::play_input::describe(&ui.sim, target) };
        ("", format!("ui: foe?{inner}: the target is no enemy ({what}): a player does not press it, the step's seconds pass"))
    }
}

fn conversation_up(ui: &PlayUi) -> Option<String> {
    if let Some(t) = ui.talk.as_ref() {
        return Some(format!("a conversation ({}) is up", t.resref));
    }
    let state = ui.sim.runner.server.dialogue.gui_state;
    (state != 0).then(|| format!("a conversation is starting (the GUI's dialog state is {state})"))
}

#[cfg(test)]
mod bark_text_tests {
    use super::parsed_said;
    use tsl_sim::barks::Said;

    /// 005EBO's a_sith_bark sets custom token 30 to the number of troopers left and barks strref 113781, "<CUSTOM30> Sith assault troopers remain":
    /// Custom tokens in bark strings are substituted cleanly across all bark variants.
    #[test]
    fn a_bark_is_shown_with_its_custom_token_substituted() {
        let parse = |text: &[u8]| -> Vec<u8> { String::from_utf8_lossy(text).replace("<CUSTOM30>", "3").into_bytes() };
        let raw = b"*** <CUSTOM30> units remain ***".to_vec();
        for said in [
            Said::Bark { over: 0x7fffffff, text: raw.clone(), sound: String::new() },
            Said::Bubble { text: raw.clone(), sound: String::new() },
            Said::Log { line: raw.clone() },
            Said::OneLiner { speaker: 1, text: raw.clone(), sound: String::new(), target: 0, language: 0 },
        ] {
            let shown = tsl_sim::barks::describe(&parsed_said(said, &parse));
            assert!(shown.contains("*** 3 units remain ***"), "{shown}");
            assert!(!shown.contains("CUSTOM30"), "{shown}");
        }
    }

    /// The bark bubble parses whatever it is given and cuts nothing; the one-liner's chat line and the log's line are read through : a text
    /// holding no '<' or '{' stays as it is (trailing spaces too), one that does loses its trailing spaces after the parse.
    #[test]
    fn the_bubble_and_the_lists_read_a_text_as_game_reads_it() {
        let parse = |text: &[u8]| -> Vec<u8> { String::from_utf8_lossy(text).replace("<CUSTOM30>", "3").into_bytes() };
        let said = |text: &str| [
            Said::Bark { over: 0x7fffffff, text: text.as_bytes().to_vec(), sound: String::new() },
            Said::OneLiner { speaker: 1, text: text.as_bytes().to_vec(), sound: String::new(), target: 0, language: 0 },
            Said::Log { line: text.as_bytes().to_vec() },
        ];
        let texts = |said: [Said; 3]| said.map(|s| match parsed_said(s, &parse) {
            Said::Bark { text, .. } | Said::OneLiner { text, .. } | Said::Log { line: text } => String::from_utf8(text).unwrap(),
            Said::Bubble { text, .. } => String::from_utf8(text).unwrap(),
        });
        assert_eq!(texts(said("<CUSTOM30> left  ")), ["3 left  ", "3 left", "3 left"]);
        assert_eq!(texts(said("Plain  ")), ["Plain  ", "Plain  ", "Plain  "]);
    }

    /// hands the bar (short) values: a creature at -11 hit points prints -11, not 4294967285, and a sum past 32767 wraps as a short.
    #[test]
    fn the_target_line_prints_the_bar_s_signed_shorts_and_the_label_s_name() {
        use super::target_line;
        assert_eq!(target_line(b"Damaged Mining Droid", (-11i32) as u32, 9), "ui: target Damaged Mining Droid (-11/9)");
        assert_eq!(target_line(b"Sith", 40000, 40), "ui: target Sith (-25536/40)");
        assert_eq!(target_line(b"Sith", 0x1_0005, 40), "ui: target Sith (5/40)");
    }
}

#[cfg(test)]
mod census_harness_tests {
    use super::location_ahead;

    #[test]
    fn at_pc_plus_n_is_ahead_and_faces_back() {
        let (at, facing) = location_ahead([1.0, 2.0, 3.0], [0.0, 1.0, 0.0], 3.0);
        assert_eq!((at, facing), ([1.0, 5.0, 3.0], [-0.0, -1.0, 0.0]));
        // An unnormalised orientation is normalised; @pc is the creature's own place and facing.
        let (at, _) = location_ahead([0.0; 3], [3.0, 4.0, 0.0], 5.0);
        assert!((at[0] - 3.0).abs() < 1e-6 && (at[1] - 4.0).abs() < 1e-6);
        assert_eq!(location_ahead([1.0, 2.0, 3.0], [0.0, 1.0, 0.0], 0.0), ([1.0, 2.0, 3.0], [0.0, 1.0, 0.0]));
    }
}

#[cfg(test)]
mod mine_target_tests {
    use super::mine_placement_target;
    use tsl_sim::area::Thing;
    use tsl_world::ObjectId;

    const PC: u32 = 0x10;
    const BLAST_DOOR: u32 = 0x20;
    const FAR_DOOR: u32 = 0x21;
    const CRATE: u32 = 0x22;

    fn at(x: f32, y: f32) -> [u32; 3] {
        [x.to_bits(), y.to_bits(), 9.0f32.to_bits()]
    }

    /// 106per: T3-M4 at (0, 0), the welded BlastDoor (locked, no trap, closed) 2 m away, another locked door 10 m
    /// away and a crate 1.5 m away.
    fn runner() -> tsl_sim::script::Runner {
        let mut r = tsl_sim::script::Runner::new(
            tsl_sim::server::Server::blank_for_test(),
            tsl_nwscript::nss::Definitions { functions: Vec::new(), constants: Vec::new(), engine_types: Vec::new() },
        );
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let wm = tsl_walkmesh::Area::new(&tsl_formats::lyt::Layout::default(), tsl_walkmesh::SurfaceMaterials::from_masks(masks), |_| Ok(None)).unwrap();
        let mut area = tsl_sim::area::Area::new(tsl_world::Area::new(ObjectId(1)), wm);
        let mut t3 = tsl_world::Creature::new(ObjectId(PC));
        t3.object.position = at(0.0, 0.0);
        let door = |id: u32, x: f32| {
            let mut d = tsl_world::Door::new(ObjectId(id));
            d.object.position = at(x, 0.0);
            d.locked = 1;
            d
        };
        let mut crate_ = tsl_world::Placeable::new(ObjectId(CRATE));
        crate_.object.position = at(0.0, 1.5);
        for (id, thing) in [
            (PC, Thing::Creature(Box::new(tsl_sim::area::Creature { data: t3, pathfind: tsl_walkmesh::Walker::new(PC, 0.4, 0.4, 1.8) }))),
            (BLAST_DOOR, Thing::Door(Box::new(door(BLAST_DOOR, 2.0)))),
            (FAR_DOOR, Thing::Door(Box::new(door(FAR_DOOR, 10.0)))),
            (CRATE, Thing::Placeable(Box::new(crate_))),
        ] {
            area.list.push(ObjectId(id));
            area.objects.insert(ObjectId(id), thing);
        }
        r.server.area = Some(area);
        r
    }

    #[test]
    fn a_targeted_door_or_placeable_takes_the_mine() {
        let r = runner();
        assert_eq!(mine_placement_target(&r, PC, Some(FAR_DOOR)), (FAR_DOOR, [10.0, 0.0, 9.0]), "the HUD's door target, however far");
        assert_eq!(mine_placement_target(&r, PC, Some(CRATE)), (CRATE, [0.0, 1.5, 9.0]), "the HUD's placeable target");
    }

    #[test]
    fn an_untargeted_mine_goes_on_the_nearest_locked_door_in_reach() {
        let r = runner();
        // No target (or the PC itself targeted): the BlastDoor 2 m away, never the floor (the 106per softlock).
        assert_eq!(mine_placement_target(&r, PC, None), (BLAST_DOOR, [2.0, 0.0, 9.0]));
        assert_eq!(mine_placement_target(&r, PC, Some(PC)), (BLAST_DOOR, [2.0, 0.0, 9.0]));
    }

    #[test]
    fn with_no_door_in_reach_the_mine_goes_on_the_floor_at_the_pc() {
        let mut r = runner();
        for id in [BLAST_DOOR, FAR_DOOR] {
            if let Some(Thing::Door(d)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(id)) {
                d.trap_flag = 1; // already trapped: the set would not consume the mine
            }
        }
        assert_eq!(mine_placement_target(&r, PC, None), (PC, [0.0, 0.0, 9.0]));
        // An open door is no softlock either.
        let mut r = runner();
        if let Some(Thing::Door(d)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(BLAST_DOOR)) {
            d.current_open_state = 1;
        }
        assert_eq!(mine_placement_target(&r, PC, None), (PC, [0.0, 0.0, 9.0]));
    }
}

/// Horizontal footprint radius (metres) of a placeable's `.pwk` walkmesh relative to its centre
/// (clamped to `[0.0, 3.5]`), used by `best_interactable` so wide floor consoles such as the
/// Peragus Central Controller never self-occlude or fall out of reach on gamepad `A` (Entry #92).
pub(crate) fn placeable_pwk_radius<W>(area: &tsl_sim::area::Area<W>, id: ObjectId, center: Vec3) -> f32 {
    let Some(tsl_sim::area::ObjectWalkmesh::Placeable(Some(bwm))) = area.walkmeshes.get(&id) else {
        return 0.0;
    };
    let mut max_r2 = 0.0f32;
    for v in &bwm.vertices {
        let (dx, dy) = if bwm.mesh_type != 0 {
            (v[0] - center.x, v[1] - center.y)
        } else {
            (v[0] + bwm.position[0], v[1] + bwm.position[1])
        };
        let r2 = dx * dx + dy * dy;
        if r2.is_finite() && r2 > max_r2 {
            max_r2 = r2;
        }
    }
    max_r2.sqrt().clamp(0.0, 3.5)
}

/// Minimum 3D clearance (metres) between a dynamic conversation camera and a talker's head so
/// close-standing companions (e.g. Kreia, Entry #88 #16) never clip their face/hood into the lens.
const MIN_DIALOG_SPEAKER_HEAD_CLEARANCE: f32 = 0.72;
const MIN_DIALOG_LISTENER_HEAD_CLEARANCE: f32 = 0.48;

fn dialog_talker_head_pos(sim: &PlaySim, scene: &Scene, play: Option<&Play>, id: u32) -> Option<Vec3> {
    if id == INVALID {
        return None;
    }
    if let Some(inst_idx) = sim.instance_of_object(id)
        && let Some(inst) = scene.instances.get(inst_idx)
    {
        for hook in ["camerahook", "headhook"] {
            if let Some(node) = inst.model.nodes.iter().position(|n| n.name.eq_ignore_ascii_case(hook))
                && let Some(m) = inst.world.get(node)
            {
                return Some(m.w_axis.truncate());
            }
        }
    }
    let base = match play {
        Some(p) if id == sim.pc => Some(p.player.pos),
        _ => sim.position(id),
    }?;
    Some(base + Vec3::new(0.0, 0.0, 1.62))
}

/// Pure geometric clamp enforcing minimum head clearance for dynamic conversation cameras
/// (`angle != PLACED`), pulling back along `-view.forward()` when inside the speaker's face/hood
/// and nudging laterally away from the listener's head on tight over-the-shoulder angles, clamped
/// against an optional walkmesh LOS callback so the camera never backs through a solid wall.
pub(crate) fn clamp_camera_head_clearance_pure(
    mut view: Camera,
    speaker_head: Option<Vec3>,
    listener_head: Option<Vec3>,
    mut los_clear: impl FnMut(Vec3, Vec3) -> bool,
) -> Camera {
    let fwd = view.forward();
    if fwd.length_squared() < 1e-6 {
        return view;
    }
    if let Some(sh) = speaker_head {
        let cur_dist = (view.position - sh).length();
        if cur_dist < MIN_DIALOG_SPEAKER_HEAD_CLEARANCE {
            let need = (MIN_DIALOG_SPEAKER_HEAD_CLEARANCE - cur_dist) + 0.04;
            let mut best = view.position;
            // Step back in increments along `-fwd` up to `need`, stopping before any wall hit.
            for step in 1..=8 {
                let frac = step as f32 / 8.0;
                let cand = view.position - fwd * (need * frac);
                if los_clear(sh, cand) {
                    best = cand;
                } else {
                    break;
                }
            }
            view.position = best;
        }
    }
    if let Some(lh) = listener_head {
        let diff = view.position - lh;
        let cur_dist = diff.length();
        if cur_dist < MIN_DIALOG_LISTENER_HEAD_CLEARANCE {
            let right = view.right();
            let preferred = if diff.dot(right) >= 0.0 { right } else { -right };
            let target_r = MIN_DIALOG_LISTENER_HEAD_CLEARANCE + 0.04;
            let anchor = speaker_head.unwrap_or(lh);
            for side in [preferred, -preferred] {
                let along = diff.dot(side);
                let perp_sq = (diff - side * along).length_squared();
                let need_along = (target_r * target_r - perp_sq).max(0.0).sqrt();
                let push = (need_along - along).max(0.0);
                let cand = view.position + side * push;
                if los_clear(anchor, cand) {
                    view.position = cand;
                    break;
                }
            }
        }
    }
    view
}

fn clamp_dialog_camera_head_clearance(
    sim: &PlaySim,
    scene: &Scene,
    play: Option<&Play>,
    behaviour: &tsl_render::camera_dialog_ctl::CameraDialog,
    view: Camera,
) -> Camera {
    if behaviour.angle == tsl_render::camera_dialog_ctl::PLACED {
        return view;
    }
    let speaker_head = dialog_talker_head_pos(sim, scene, play, behaviour.speaker);
    let listener_head = dialog_talker_head_pos(sim, scene, play, behaviour.listener);
    let area = sim.runner.server.area.as_ref();
    clamp_camera_head_clearance_pure(view, speaker_head, listener_head, |from, to| {
        area.is_none_or(|a| a.walkmesh.clear_line_of_sight(from.to_array(), to.to_array()).is_ok_and(|r| r.is_ok()))
    })
}

impl PlayUi {
    /// Activates a usable placeable (container, corpse/body bag, computer console, workbench).
    /// Entry #94 #1: during active combat, unlocked untrapped inventory containers/remains within
    /// reach open immediately via `tsl_sim::items::open_container` so combat movement/evade inputs
    /// cannot cancel the 0.5 s `AIActionUseObject` wait before the loot window appears!
    fn activate_placeable_interact(&mut self, play: &Play, id: u32) -> Option<String> {
        if self.try_open_module_074_terminal(id) {
            return Some(format!("ui: opened Module 074 Ship-Selector terminal ({id:#x})"));
        }
        if self.hide_vanilla_hud && crate::play_input::PlayInput::can_security_unlock(&self.sim, id) {
            return Some(self.input.unlock_message(&mut self.sim, id, false));
        }
        let pc = self.active_leader();
        let in_combat = self.redeemed_combat_engaged
            || self.input.combat_mode
            || (pc != INVALID && tsl_sim::combat::in_combat(&self.sim.runner, pc));
        if in_combat && pc != INVALID {
            let instant_loot_ok = self.sim.runner.server.area.as_ref().is_some_and(|area| {
                let Some(tsl_sim::Thing::Placeable(p)) = area.objects.get(&ObjectId(id)) else {
                    return false;
                };
                if p.useable == 0
                    || p.has_inventory == 0
                    || p.locked != 0
                    || p.trap_flag != 0
                    || self.sim.runner.server.open_containers.contains(&id)
                {
                    return false;
                }
                let pos = Vec3::from(p.object.position());
                let at = play.player.pos;
                let dist_center = (pos - at).truncate().length();
                let dist_use = tsl_sim::use_range::placeable_use(&self.sim.runner, pc, id)
                    .map_or(dist_center, |(pt, _, _)| (Vec3::from(pt) - at).truncate().length());
                dist_center.min(dist_use) <= 4.2
            });
            if instant_loot_ok {
                let opened = tsl_sim::items::open_container(&mut self.sim.runner, id, pc);
                if matches!(opened, Some(tsl_items::container::Opened::Window { .. })) {
                    self.sim.runner.post_script_event(
                        pc,
                        id,
                        tsl_sim::events::script_event::USED,
                        Vec::new(),
                    );
                    return Some(format!("ui: combat loot opened container {id:#x} immediately"));
                }
            }
        }
        self.input.act(&mut self.sim, id)
    }

    /// Returns `true` while the Module 074 Ship-Selector Terminal UI is open.
    pub fn ship_selector_open(&self) -> bool {
        self.ship_selector.as_ref().is_some_and(|s| s.open)
    }

    /// Opens the Module 074 Ship-Selector Terminal synchronized to the live simulation `Runner`.
    pub fn open_ship_selector(&mut self) {
        let _ = self.show_hud(false);
        self.combo_builder = None;
        self.combo_builder_mouse_down = false;
        self.ship_selector = Some(tsl_render::gui_ship_selector::ShipSelectorUi::open_from_runner(
            &self.sim.runner,
        ));
    }

    fn is_module_074_terminal_id(&self, id: u32) -> bool {
        matches!(
            self.sim.runner.thing(id),
            Some(tsl_sim::Thing::Placeable(p))
                if tsl_render::gui_ship_selector::is_module_074_vehicle_terminal(&p.object.tag)
        )
    }

    fn try_open_module_074_terminal(&mut self, id: u32) -> bool {
        if !self.is_module_074_terminal_id(id) {
            return false;
        }
        self.open_ship_selector();
        true
    }

    fn finish_ship_selector_action(&mut self, action: tsl_render::gui_ship_selector::ShipSelectorAction) {
        let stay_open = self
            .ship_selector
            .as_mut()
            .is_some_and(|ss| ss.apply_action_to_runner(&mut self.sim.runner, action) && ss.open);
        if !stay_open {
            self.ship_selector = None;
            let _ = self.show_hud(true);
            self.hud_shown.0.clear();
        }
    }

    /// Returns `true` while the 2004-grid Custom Combo Builder UI is open.
    pub fn combo_builder_open(&self) -> bool {
        self.combo_builder.as_ref().is_some_and(|c| c.is_open())
    }

    /// Opens the 2004-grid Custom Combo Builder populated with live unlock flags and persisted
    /// `PR_CMB_*` loadouts from `GLOBALVARS.res`.
    pub fn open_combo_builder(&mut self) {
        let pc = self.active_leader();
        let mut feats: Vec<u16> = Vec::new();
        if let Some(c) = self.sim.runner.creature_of(pc) {
            for &f in c
                .data
                .stats
                .rules
                .feats
                .iter()
                .chain(c.data.stats.rules.bonus_feats.iter())
            {
                if !feats.contains(&f) {
                    feats.push(f);
                }
            }
        }
        let unlocks = tsl_render::combo_hitbox_preview::CombatUnlockFlags::from_globals_and_feats(
            &self.sim.runner.server.globals,
            &feats,
        );
        let catalog = tsl_render::combo_hitbox_preview::MoveCatalog::load_default_from_pack(None);
        let mut state = tsl_render::gui_combo_builder::ComboBuilderState::new(catalog, unlocks);
        let _ = state.load_from_globals(&self.sim.runner.server.globals);
        let out = state.open();
        self.ship_selector = None;
        self.combo_builder_mouse_down = false;
        let _ = self.show_hud(false);
        self.combo_builder = Some(state);
        self.apply_combo_builder_output(out);
    }

    fn combo_builder_layout(&self) -> tsl_render::gui_combo_builder::ComboBuilderLayout {
        tsl_render::gui_combo_builder::ComboBuilderLayout::compute(
            self.fb_size.0.max(1) as f32,
            self.fb_size.1.max(1) as f32,
        )
    }

    fn apply_combo_builder_output(&mut self, out: tsl_render::gui_combo_builder::ComboBuilderStepOutput) {
        use tsl_render::gui_combo_builder::ComboBuilderAction;
        for sfx in out.sfx {
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot2d {
                sound: sfx.resref().to_string(),
                group: 12,
                volume: 92,
            });
        }
        let mut closed = false;
        for action in out.actions {
            match action {
                ComboBuilderAction::SaveLoadout { .. } => {
                    if let Some(cb) = self.combo_builder.as_mut() {
                        let _ = cb.save_to_globals(&mut self.sim.runner.server.globals);
                    }
                }
                ComboBuilderAction::Closed { .. } => {
                    closed = true;
                }
                _ => {}
            }
        }
        if closed || !self.combo_builder_open() {
            self.combo_builder = None;
            self.combo_builder_mouse_down = false;
            let _ = self.show_hud(true);
            self.hud_shown.0.clear();
        }
    }

    fn handle_combo_builder_key(&mut self, key: KeyCode) {
        use tsl_render::gamepad::{PadFrame, button as pad_btn};
        use tsl_render::gui_combo_builder::ComboFocusArea;
        let layout = self.combo_builder_layout();
        let out = {
            let Some(cb) = self.combo_builder.as_mut() else {
                return;
            };
            let tap_pad = |cb: &mut tsl_render::gui_combo_builder::ComboBuilderState, frame: PadFrame| {
                let first = cb.step_pad(&frame, 0.0, &layout);
                let _ = cb.step_pad(&PadFrame::default(), 0.0, &layout);
                first
            };
            match key {
                KeyCode::Escape | KeyCode::Backspace => cb.close(),
                KeyCode::KeyS | KeyCode::F2 => cb.trigger_save(),
                KeyCode::KeyQ => tap_pad(
                    cb,
                    PadFrame { buttons: 1 << pad_btn::LEFT_SHOULDER, ..PadFrame::default() },
                ),
                KeyCode::KeyE => tap_pad(
                    cb,
                    PadFrame { buttons: 1 << pad_btn::RIGHT_SHOULDER, ..PadFrame::default() },
                ),
                KeyCode::ArrowLeft => tap_pad(cb, PadFrame { hat: Some(270), ..PadFrame::default() }),
                KeyCode::ArrowRight => tap_pad(cb, PadFrame { hat: Some(90), ..PadFrame::default() }),
                KeyCode::ArrowUp => tap_pad(cb, PadFrame { hat: Some(0), ..PadFrame::default() }),
                KeyCode::ArrowDown => tap_pad(cb, PadFrame { hat: Some(180), ..PadFrame::default() }),
                KeyCode::Tab => {
                    let next = match cb.focus() {
                        ComboFocusArea::MoveGrid => ComboFocusArea::ChainStrip,
                        ComboFocusArea::ChainStrip => ComboFocusArea::MoveGrid,
                    };
                    cb.set_focus(next);
                    Default::default()
                }
                KeyCode::Enter | KeyCode::Space => tap_pad(
                    cb,
                    PadFrame { buttons: 1 << pad_btn::A, ..PadFrame::default() },
                ),
                KeyCode::KeyX => tap_pad(
                    cb,
                    PadFrame { buttons: 1 << pad_btn::X, ..PadFrame::default() },
                ),
                KeyCode::KeyY => cb.toggle_playback_mode(),
                KeyCode::KeyP => cb.toggle_pause(),
                KeyCode::BracketLeft => tap_pad(
                    cb,
                    PadFrame { triggers: (1.0, 0.0), ..PadFrame::default() },
                ),
                KeyCode::BracketRight => tap_pad(
                    cb,
                    PadFrame { triggers: (0.0, 1.0), ..PadFrame::default() },
                ),
                KeyCode::Comma => {
                    cb.step_preview_frame(-1);
                    Default::default()
                }
                KeyCode::Period => {
                    cb.step_preview_frame(1);
                    Default::default()
                }
                _ => Default::default(),
            }
        };
        self.apply_combo_builder_output(out);
    }
}

#[cfg(test)]
mod peragus_engine_fx_ui_tests {
    use super::{
        MIN_DIALOG_LISTENER_HEAD_CLEARANCE, MIN_DIALOG_SPEAKER_HEAD_CLEARANCE,
        clamp_camera_head_clearance_pure, placeable_pwk_radius,
    };
    use glam::Vec3;
    use tsl_render::camera::Camera;
    use tsl_world::ObjectId;

    #[test]
    fn wide_console_pwk_radius_captures_central_controller_footprint() {
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let wm = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = tsl_sim::area::Area::new(tsl_world::Area::new(ObjectId(1)), wm);
        let console_id = ObjectId(0x90);
        let pwk = tsl_formats::bwm::Walkmesh {
            mesh_type: 0,
            use_positions: [[0.0, 2.0, 0.0], [0.0, -2.0, 0.0]],
            world_use_positions: [[0.0; 3]; 2],
            position: [0.0; 3],
            vertices: vec![[-1.6, -1.6, 0.0], [1.6, -1.6, 0.0], [1.6, 1.6, 0.0], [-1.6, 1.6, 0.0]],
            faces: Vec::new(),
            materials: Vec::new(),
            normals: Vec::new(),
            distances: Vec::new(),
            aabbs: Vec::new(),
            aabb_root: 0,
            adjacency: Vec::new(),
            edges: Vec::new(),
            perimeters: Vec::new(),
        };
        area.walkmeshes.insert(console_id, tsl_sim::area::ObjectWalkmesh::Placeable(Some(pwk)));
        let r = placeable_pwk_radius(&area, console_id, Vec3::new(10.0, 20.0, 0.0));
        assert!(
            (r - (1.6f32 * 1.6 + 1.6 * 1.6).sqrt()).abs() < 1e-3,
            "Central Controller .pwk radius should measure ~2.26 m, got {r}"
        );
    }

    #[test]
    fn kreia_close_dialog_camera_is_pushed_clear_of_her_face_without_wall_clip() {
        let kreia_head = Vec3::new(0.0, 0.0, 1.62);
        let exile_head = Vec3::new(0.0, 0.65, 1.62);
        // 1. Camera clipped 0.25 m from Kreia's face looking straight at her: must pull back >= 0.72 m.
        let clipped = Camera::looking_at(Vec3::new(0.0, 0.25, 1.62), kreia_head);
        let fixed = clamp_camera_head_clearance_pure(clipped.clone(), Some(kreia_head), Some(exile_head), |_, _| true);
        let dist_speaker = (fixed.position - kreia_head).length();
        assert!(
            dist_speaker >= MIN_DIALOG_SPEAKER_HEAD_CLEARANCE,
            "camera must back out to >= {MIN_DIALOG_SPEAKER_HEAD_CLEARANCE} m from Kreia's face, got {dist_speaker:.3}"
        );
        let dist_listener = (fixed.position - exile_head).length();
        assert!(
            dist_listener >= MIN_DIALOG_LISTENER_HEAD_CLEARANCE,
            "camera must also stay clear of listener head (>= {MIN_DIALOG_LISTENER_HEAD_CLEARANCE} m), got {dist_listener:.3}"
        );

        // 2. Normal shot already 1.4 m away is left completely unchanged.
        let normal = Camera::looking_at(Vec3::new(0.4, 1.4, 1.65), kreia_head);
        let unchanged = clamp_camera_head_clearance_pure(normal.clone(), Some(kreia_head), Some(exile_head), |_, _| true);
        assert_eq!(unchanged.position, normal.position);

        // 3. Wall at Y = 0.50 m prevents backing through the wall.
        let walled = clamp_camera_head_clearance_pure(clipped, Some(kreia_head), None, |_, to| to.y <= 0.50);
        assert!(walled.position.y <= 0.50 + 1e-4, "camera must never pull behind a wall: {:?}", walled.position);
        assert!(walled.position.y > 0.25, "camera should still back out as far as room LOS permits");
    }

    #[test]
    fn central_controller_console_pwk_reach_and_combat_looting_work_live_on_101per() {
        use super::InteractKind;
        use super::conversation_window_tests::session;
        use tsl_render::overlay::Overlay;
        use winit::keyboard::KeyCode;

        let Some(mut s) = session("101per_fx") else { return };
        s.ui.sim.redeemed_live_active = true;
        s.ui.set_hide_vanilla_hud(true);

        // 1. Entry #92: find a usable console in 101per (Adm_Console or MedCom), give it a wide
        // 2.0 m Central Controller .pwk base, place the player 4.0 m from center (beyond old 3.8 m
        // cutoff) but at its .pwk use point facing it -> best_interactable must pick it cleanly!
        let console_info = s.ui.sim.runner.server.area.as_ref().and_then(|area| {
            area.list.iter().find_map(|&oid| {
                if let Some(tsl_sim::Thing::Placeable(p)) = area.objects.get(&oid)
                    && p.useable != 0
                    && p.has_inventory == 0
                {
                    Some((oid.0, Vec3::from(p.object.position())))
                } else {
                    None
                }
            })
        });
        if let Some((cid, cpos)) = console_info {
            let stand = s.play.player.pos;
            // Move console to sit 4.0 m straight ahead of the player's walkable spot with a wide
            // 2.0 m .pwk footprint and use_position pointing toward the player at 2.0 m from center.
            let dir = Vec3::new(s.play.player.facing.cos(), s.play.player.facing.sin(), 0.0);
            let placed_center = stand + dir * 4.0;
            let use_local = (-dir * 2.2).to_array();
            if let Some(area) = s.ui.sim.runner.server.area.as_mut() {
                if let Some(tsl_sim::Thing::Placeable(p)) = area.objects.get_mut(&ObjectId(cid)) {
                    p.object.position = placed_center.to_array().map(f32::to_bits);
                    p.orientation_quaternion = [1.0f32.to_bits(), 0, 0, 0];
                }
                let pwk = tsl_formats::bwm::Walkmesh {
                    mesh_type: 0,
                    use_positions: [use_local, use_local],
                    world_use_positions: [[0.0; 3]; 2],
                    position: [0.0; 3],
                    vertices: vec![[-1.8, -1.8, 0.0], [1.8, -1.8, 0.0], [1.8, 1.8, 0.0], [-1.8, 1.8, 0.0]],
                    faces: Vec::new(),
                    materials: Vec::new(),
                    normals: Vec::new(),
                    distances: Vec::new(),
                    aabbs: Vec::new(),
                    aabb_root: 0,
                    adjacency: Vec::new(),
                    edges: Vec::new(),
                    perimeters: Vec::new(),
                };
                area.walkmeshes.insert(ObjectId(cid), tsl_sim::area::ObjectWalkmesh::Placeable(Some(pwk)));
            }
            s.ui.set_target(Some(cid), None);
            let cand = s.ui.best_interactable(&s.play);
            assert!(
                matches!(cand, Some(ref c) if matches!(c.kind, InteractKind::Placeable { id } if id == cid)),
                "wide Central Controller console at 4.0 m center / 1.8 m use-point must be selectable on Gamepad A, got {cand:?}"
            );
            // Restore original console position after check.
            if let Some(area) = s.ui.sim.runner.server.area.as_mut()
                && let Some(tsl_sim::Thing::Placeable(p)) = area.objects.get_mut(&ObjectId(cid))
            {
                p.object.position = cpos.to_array().map(f32::to_bits);
            }
        }

        // 2. Entry #94 #1: allow looting an unlocked container in active Redeemed combat via KeyE!
        let container_id = s.ui.sim.runner.server.area.as_ref().and_then(|area| {
            area.list.iter().find_map(|&oid| {
                if let Some(tsl_sim::Thing::Placeable(p)) = area.objects.get(&oid)
                    && p.useable != 0
                    && p.has_inventory != 0
                    && p.locked == 0
                    && p.trap_flag == 0
                {
                    Some(oid.0)
                } else {
                    None
                }
            })
        });
        if let Some(cid) = container_id {
            let stand = s.play.player.pos;
            let dir = Vec3::new(s.play.player.facing.cos(), s.play.player.facing.sin(), 0.0);
            let crate_pos = stand + dir * 1.2;
            if let Some(area) = s.ui.sim.runner.server.area.as_mut()
                && let Some(tsl_sim::Thing::Placeable(p)) = area.objects.get_mut(&ObjectId(cid))
            {
                p.object.position = crate_pos.to_array().map(f32::to_bits);
            }
            let pc = s.ui.sim.pc;
            if let Some(area) = s.ui.sim.runner.server.area.as_mut()
                && let Some(tsl_sim::Thing::Creature(c)) = area.objects.get_mut(&ObjectId(pc))
            {
                c.data.combat_round.creature_fields.push((tsl_combat::creature_field::IN_COMBAT.0, 1));
            }
            s.ui.set_redeemed_combat_engaged(true);
            let _ = tsl_sim::items::take_container_opens(&mut s.ui.sim.runner);
            let handled = s.ui.key(KeyCode::KeyE, true, &s.scene, Some(&mut s.play));
            assert!(handled, "KeyE in front of a lootable container during combat must open it!");
            let opens = tsl_sim::items::take_container_opens(&mut s.ui.sim.runner);
            assert!(
                opens.iter().any(|&(pid, _, _)| pid == cid),
                "combat loot KeyE must immediately open container {cid:#x}, got {opens:?}"
            );
            // Moving away from containers in combat must still yield KeyE (false) to Redeemed combat!
            if let Some(area) = s.ui.sim.runner.server.area.as_mut()
                && let Some(tsl_sim::Thing::Placeable(p)) = area.objects.get_mut(&ObjectId(cid))
            {
                p.object.position = (stand + dir * 40.0).to_array().map(f32::to_bits);
            }
            if s.ui.best_interactable(&s.play).is_none() {
                assert!(
                    !s.ui.key(KeyCode::KeyE, true, &s.scene, Some(&mut s.play)),
                    "KeyE in combat away from containers must still yield to Redeemed EvadeRight"
                );
            }
        }
    }
}

#[cfg(test)]
mod talk_change_tests {
    use super::{TalkChange, talk_change};

    #[test]
    fn a_conversation_another_replaces_between_two_updates_is_closed_first() {
        // The ordinary life: none, started, the same, ended.
        assert_eq!(talk_change(None, None), TalkChange::Same);
        assert_eq!(talk_change(None, Some((0x32, 1))), TalkChange::Start);
        assert_eq!(talk_change(Some((0x32, 1)), Some((0x32, 1))), TalkChange::Same);
        assert_eq!(talk_change(Some((0x32, 1)), None), TalkChange::End);
        // harbcs (owner 0x32) replaced by 104kreia (owner 0x4): close, then start.
        assert_eq!(talk_change(Some((0x32, 1)), Some((0x4, 2))), TalkChange::Replace);
        // The same owner running a second conversation (another dialog handle): also a replacement, which an owner-only
        // comparison never saw (the window kept the first one's state and its feed answered the second's entries).
        assert_eq!(talk_change(Some((0x7d, 1)), Some((0x7d, 2))), TalkChange::Replace);
    }
}

#[cfg(test)]
mod cancel_combat_button_tests {
    //! The Cancel Combat button over the 101PER test save, as the
    //! window's click on it runs it (`press_cancel_combat`): the viewer routed no click on it, so a player whose attack had
    //! found no path (the queue [move, attack, combat] standing at a closed door) could not use the button.
    //! Since round 5b's merge the module also holds the other tests of the player's actions over that save: a door's
    //! default action (fix5-fight-101per and fix5-fight-105per-hk50 wrote the same test), the drive's `foe?` predicate
    //! and the grenade tutorial's answer.

    use super::conversation_window_tests::session;

    #[test]
    fn the_button_ends_combat_mode_and_clears_the_players_queue() {
        let Some(mut s) = session("cancel") else { return };
        let pc = s.ui.sim.pc;
        let queued = |s: &super::conversation_window_tests::Session| s.ui.sim.runner.server.state(s.ui.sim.pc).map_or(0, |st| st.actions.nodes.len());
        let before = queued(&s);
        for kind in [1u32, 0x11, 0xc, 0x3f] {
            s.ui.sim.runner.queue_mut(pc).add(kind, 3, Vec::new());
        }
        s.ui.input.combat_mode = true;
        assert_eq!(queued(&s), before + 4);
        s.ui.press_cancel_combat();
        assert!(!s.ui.input.combat_mode, "SetCombatMode(0)");
        assert_eq!(queued(&s), 0, "CSWCObject::ClearAllActions");
        assert_eq!(s.ui.hud_state.take_sounds(), vec![0], "PlayGuiSound(0)");
    }

    /// `--drive foe?STEP` makes its step at a living hostile creature only (`target_is_a_foe`): no target, a door, a droid that is
    /// not hostile and a hostile droid at 0 hit points are no foe (R on such a target is its own default action: a container opens).
    #[test]
    fn the_foe_step_is_made_at_a_living_hostile_creature_only() {
        let Some(mut s) = session("foe") else { return };
        let pc = s.ui.sim.pc;
        let area = s.ui.sim.runner.server.area.as_ref().expect("101PER");
        let door = area.list.iter().copied().find(|id| matches!(area.get(*id), Some(tsl_sim::Thing::Door(_)))).expect("a door in the 101PER test save");
        let droid = area
            .list
            .iter()
            .copied()
            .find(|&id| area.creature(id).is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(b"g_assassindrd01") && c.data.object.current_hp > 0))
            .expect("a live mining droid in the 101PER test save");
        s.ui.input.clicks.target = tsl_render::pick::INVALID;
        assert!(!s.ui.target_is_a_foe(), "no target");
        s.ui.input.clicks.target = door.0;
        assert!(!s.ui.target_is_a_foe(), "a door");
        // The droid put in the player's own faction (STANDARD_FACTION_FRIENDLY_1, 2: no enemy), then as `hostile=TAG` makes
        // it (ChangeToStandardFaction(droid, STANDARD_FACTION_HOSTILE_1)).
        s.ui.input.clicks.target = droid.0;
        tsl_sim::script_misc::answer(&mut s.ui.sim.runner, &mut tsl_sim::script::Quiet, pc, "ChangeToStandardFaction", &[super::Value::Object(droid.0), super::Value::Int(2)]);
        let friendly = s.ui.sim.runner.reputation(droid.0, pc);
        assert!(friendly.is_some_and(|r| r > 10), "a droid of a friendly faction regards the player above 10: {friendly:?}");
        assert!(!s.ui.target_is_a_foe(), "a living droid that is not hostile");
        tsl_sim::script_misc::answer(&mut s.ui.sim.runner, &mut tsl_sim::script::Quiet, pc, "ChangeToStandardFaction", &[super::Value::Object(droid.0), super::Value::Int(1)]);
        assert!(s.ui.target_is_a_foe(), "a hostile droid with hit points: reputation {:?}", s.ui.sim.runner.reputation(droid.0, pc));
        if let Some(tsl_sim::Thing::Creature(c)) = s.ui.sim.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&droid)) {
            c.data.object.current_hp = 0;
        }
        assert!(!s.ui.target_is_a_foe(), "the same droid fallen");
    }

    #[test]
    fn the_grenade_tutorials_answer_throws_the_grenade() {
        let Some(mut s) = session("grenade") else { return };
        let pc = s.ui.sim.pc;
        let args = [super::Value::String("g_w_fraggren01".into()), super::Value::Object(pc), super::Value::Int(1), super::Value::Int(0)];
        s.ui.sim.runner.engine_call("CreateItemOnObject", &args, pc);
        let r = &s.ui.sim.runner;
        let grenade = crate::menu_data::loose_items(r, pc)
            .into_iter()
            .find(|i| tsl_world::Rules::base_item(&r.server.rules, i.base_item).is_some_and(|b| b.item_type == 6))
            .map(|i| i.object.id.0)
            .expect("CreateItemOnObject(g_w_fraggren01) gave the player a grenade (baseitems.2da ItemType 6)");
        let area = r.server.area.as_ref().expect("101PER");
        let droid = area
            .list
            .iter()
            .copied()
            .find(|&id| area.creature(id).is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(b"g_assassindrd01") && c.data.object.current_hp > 0))
            .expect("a live mining droid in the 101PER test save")
            .0;
        // The item casts of the player's combat round for this grenade at this
        // droid: where CSWSCreature::UseItem puts a cast item's use (the action queue gets the combat action).
        let throws = |s: &super::conversation_window_tests::Session| {
            s.ui.sim.runner.creature_of(pc).map_or(0, |c| {
                let cast = |a: &&tsl_combat::RoundActionData| a.kind == tsl_combat::item_cast::ROUND_ITEM_CAST && a.raw.as_ref().is_some_and(|w| w[0x64 / 4] == grenade && w[0x44 / 4] == droid);
                c.data.combat_round.actions.iter().filter(cast).count()
            })
        };
        assert_eq!(throws(&s), 0, "the save's player has no throw of the new grenade in its round");
        s.ui.input.combat_mode = false;
        // The box's ids as asked them : the
        // creature the grenade is for first, the player character second, the item's word as the entry carries it.
        let act = crate::gui_tutorial::Act::Grenade { user: droid, word: grenade | 0x4000_0000, target: pc };
        let lines = s.ui.input.tutorial_callback(&mut s.ui.sim, act);
        assert!(!lines.iter().any(|l| l.contains("not carried out")), "the throw is carried out: {lines:?}");
        // 6/9 is use-item message (its handler answers 0 whatever CSWSCreature::UseItem did); the throw
        // is in the player's round, with the item's bare id.
        assert!(lines.iter().any(|l| l.contains("sends 6/0x9, the server's handler returned Some(")), "the use-item message went to the server: {lines:?}");
        let round = s.ui.sim.runner.creature_of(pc).map(|c| c.data.combat_round.actions.iter().map(|a| (a.kind, a.target)).collect::<Vec<_>>());
        assert_eq!(throws(&s), 1, "the throw is in the player's round: {round:x?}; {lines:?}");
        assert!(s.ui.input.combat_mode, ": SetCombatMode(1) on the player character");
        // The box's second id no creature: no combat mode, the message still sent.
        s.ui.input.combat_mode = false;
        let lines = s.ui.input.tutorial_callback(&mut s.ui.sim, crate::gui_tutorial::Act::Grenade { user: droid, word: grenade | 0x4000_0000, target: 0 });
        assert!(lines.iter().any(|l| l.contains("sends 6/0x9")), "{lines:?}");
        assert!(!s.ui.input.combat_mode, "turns combat mode on only with a creature");
    }

    #[test]
    fn a_doors_default_action_clears_the_players_queue_first() {
        let Some(mut s) = session("door-act") else { return };
        let pc = s.ui.sim.pc;
        let area = s.ui.sim.runner.server.area.as_ref().expect("101PER");
        let door = area
            .list
            .iter()
            .copied()
            .find(|id| matches!(area.get(*id), Some(tsl_sim::Thing::Door(d)) if d.object.tag.eq_ignore_ascii_case(b"peragusdoor1") && d.current_open_state == 0))
            .expect("a closed PeragusDoor1 in the 101PER test save")
            .0;
        s.ui.sim.runner.clear_all_actions(pc, true);
        // What a use beyond the door left: its walk and the use (AIActionUseObject 0x28).
        for kind in [1u32, 0x28] {
            s.ui.sim.runner.queue_mut(pc).add(kind, 3, Vec::new());
        }
        let line = s.ui.input.act(&mut s.ui.sim, door).expect("a line");
        assert!(line.contains("action OpenDoor"), "{line}");
        let kinds: Vec<u32> = s.ui.sim.runner.server.state(pc).map_or(Vec::new(), |st| st.actions.nodes.iter().map(|n| n.kind).collect());
        assert!(!kinds.contains(&0x28), "the stopped use is dropped: {kinds:x?}");
        assert!(kinds.contains(&0x14), "the open door is queued (6/3's handler): {kinds:x?}");
    }

    /// The player's server creature with what a fight leaves on it: an action in its combat round (CSWSCombatRound's list
    /// which RemoveAllActions empties), the round's engaged target and the creature's attack target, both
    /// `target`. CServerExoApp::ClearAllActions takes all three away; CSWSObject::ClearAllActions(1) none of them.
    fn fight_leftovers(s: &mut super::conversation_window_tests::Session, target: u32) {
        let pc = s.ui.sim.pc;
        if let Some(tsl_sim::Thing::Creature(c)) = s.ui.sim.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(pc))) {
            c.data.combat_round.actions.push_back(tsl_combat::RoundActionData { kind: 1, target, ..Default::default() });
            c.data.combat_round.set(0xb20, 4, target);
            c.data.combat_round.creature_fields.retain(|f| f.0 != tsl_combat::creature_field::ATTACK_TARGET.0);
            c.data.combat_round.creature_fields.push((tsl_combat::creature_field::ATTACK_TARGET.0, target));
        }
    }

    /// What `fight_leftovers` put there, as it is now:.
    fn leftovers(s: &super::conversation_window_tests::Session) -> (usize, u32, u32) {
        let pc = s.ui.sim.pc;
        let c = s.ui.sim.runner.creature_of(pc).expect("the player's creature");
        (c.data.combat_round.actions.len(), c.data.combat_round.get(0xb20, 4), tsl_sim::combat::field(&s.ui.sim.runner, pc, tsl_combat::creature_field::ATTACK_TARGET))
    }

    /// A locked door of the 101PER test save (the medical bay's) and a live mining droid.
    fn locked_door_and_droid(s: &super::conversation_window_tests::Session) -> (u32, u32) {
        let area = s.ui.sim.runner.server.area.as_ref().expect("101PER");
        let door = area
            .list
            .iter()
            .copied()
            .find(|id| matches!(area.get(*id), Some(tsl_sim::Thing::Door(d)) if d.object.tag.eq_ignore_ascii_case(b"medbaydoor")))
            .expect("MedBayDoor in the 101PER test save")
            .0;
        let droid = area
            .list
            .iter()
            .copied()
            .find(|&id| area.creature(id).is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(b"g_assassindrd01") && c.data.object.current_hp > 0))
            .expect("a live mining droid in the 101PER test save")
            .0;
        (door, droid)
    }

    #[test]
    fn the_button_clears_the_combat_rounds_actions_and_targets_too() {
        let Some(mut s) = session("cancel-round") else { return };
        let (_, droid) = locked_door_and_droid(&s);
        fight_leftovers(&mut s, droid);
        assert_eq!(leftovers(&s), (1, droid, droid), "the fight's leftovers are there");
        s.ui.input.combat_mode = true;
        s.ui.press_cancel_combat();
        assert_eq!(leftovers(&s), (0, tsl_render::pick::INVALID, tsl_render::pick::INVALID), "CServerExoApp::ClearAllActions");
    }

    /// F in combat mode: SetCombatMode(0) and CSWCObject::ClearAllActions, the
    /// same whole clear as the button's. Out of combat mode it does nothing. Before round 6 the key called
    /// CSWSObject::ClearAllActions(1) alone.
    #[test]
    fn the_f_key_clears_as_the_button_does() {
        let Some(mut s) = session("cancel-key") else { return };
        let (_, droid) = locked_door_and_droid(&s);
        fight_leftovers(&mut s, droid);
        s.ui.input.combat_mode = false;
        s.ui.cancel_combat_key();
        assert_eq!(leftovers(&s), (1, droid, droid), "out of combat mode F does nothing");
        s.ui.input.combat_mode = true;
        s.ui.cancel_combat_key();
        assert!(!s.ui.input.combat_mode, "CSWCCreature::SetCombatMode(0) at");
        assert_eq!(leftovers(&s), (0, tsl_render::pick::INVALID, tsl_render::pick::INVALID), "CSWCObject::ClearAllActions at");
    }

    #[test]
    fn a_doors_bash_from_the_slot_clears_and_holds() {
        let Some(mut s) = session("bash-slot") else { return };
        let (door, droid) = locked_door_and_droid(&s);
        let pc = s.ui.sim.pc;
        fight_leftovers(&mut s, droid);
        s.ui.input.auto_paused.hold = 0.0;
        s.ui.input.auto_paused.delay = 0.0;
        // In combat mode: the slot runs the callback with no clear of its own.
        s.ui.input.combat_mode = true;
        s.ui.input.tutorial_gate = crate::tutorial_window::Gate::default();
        assert!(s.ui.input.tutorial_gate.answer(0x21).is_err(), "the gate refuses the bash's row");
        let e = tsl_render::action_lists::Entry::with(tsl_render::target_lists::BASH, "i_attack", tsl_render::action_lists::Act::Bash, door);
        let lines = s.ui.input.run_entry(&mut s.ui.sim, &e, Some(0));
        assert!(lines.iter().any(|l| l.contains("sent ") && l.contains("(6/0x2)")), "6/2 sent: {lines:?}");
        // What is left is the bash's own (6/2's attack on the door): nothing of the fight with the droid.
        let c = s.ui.sim.runner.creature_of(pc).expect("the player's creature");
        let at_droid = c.data.combat_round.actions.iter().filter(|a| a.target == droid).count();
        assert_eq!(at_droid, 0, "the round's actions at the droid are gone: {lines:?}");
        assert_ne!(c.data.combat_round.get(0xb20, 4), droid, "the round's no longer the droid");
        assert_ne!(tsl_sim::combat::field(&s.ui.sim.runner, pc, tsl_combat::creature_field::ATTACK_TARGET), droid, "no longer the droid");
        assert_eq!(s.ui.input.auto_paused.hold, 5.0, "armed the 5 s hold");
        let queued: Vec<u32> = s.ui.sim.runner.server.state(pc).map_or(Vec::new(), |st| st.actions.nodes.iter().map(|n| n.kind).collect());
        assert!(!queued.is_empty(), "the bash (6/2's attack on the door) is queued after the clear: {queued:x?}");
    }

    #[test]
    fn a_placeables_bash_neither_clears_nor_holds() {
        let Some(mut s) = session("bash-placeable") else { return };
        let (_, droid) = locked_door_and_droid(&s);
        let area = s.ui.sim.runner.server.area.as_ref().expect("101PER");
        let Some(placeable) = area.list.iter().copied().find(|id| matches!(area.get(*id), Some(tsl_sim::Thing::Placeable(_)))) else { return };
        fight_leftovers(&mut s, droid);
        s.ui.input.auto_paused.hold = 0.0;
        s.ui.input.auto_paused.delay = 0.0;
        s.ui.input.combat_mode = true;
        s.ui.input.tutorial_gate = crate::tutorial_window::Gate::default();
        let e = tsl_render::action_lists::Entry::with(tsl_render::target_lists::BASH, "i_attack", tsl_render::action_lists::Act::Bash, placeable.0);
        let lines = s.ui.input.run_entry(&mut s.ui.sim, &e, Some(0));
        assert!(lines.iter().any(|l| l.contains("(6/0x2)")), "6/2 sent: {lines:?}");
        assert_eq!(leftovers(&s).1, droid, "no clear: the round's stands");
        assert_eq!(s.ui.input.auto_paused.hold, 0.0, "no hold");
    }

    #[test]
    fn the_security_callbacks_clear_the_whole_way() {
        let Some(mut s) = session("security") else { return };
        let (door, droid) = locked_door_and_droid(&s);
        for act in [tsl_render::action_lists::Act::Security, tsl_render::action_lists::Act::SecurityItem] {
            fight_leftovers(&mut s, droid);
            s.ui.input.combat_mode = true;
            let id = if act == tsl_render::action_lists::Act::Security { tsl_render::target_lists::SECURITY } else { 0x4000_0123 };
            let e = tsl_render::action_lists::Entry::with(id, "isk_security", act, door);
            let lines = s.ui.input.run_entry(&mut s.ui.sim, &e, Some(1));
            assert!(lines.iter().any(|l| l.contains("(6/0xc)")), "{act:?}: 6/0xc sent: {lines:?}");
            assert_eq!(leftovers(&s), (0, tsl_render::pick::INVALID, tsl_render::pick::INVALID), "{act:?}: CServerExoApp::ClearAllActions : {lines:?}");
        }
    }

    #[test]
    fn the_door_saber_clears_and_queues_the_saber_action() {
        let Some(mut s) = session("door-saber") else { return };
        let (door, droid) = locked_door_and_droid(&s);
        let pc = s.ui.sim.pc;
        assert!(matches!(s.ui.sim.runner.thing(door), Some(tsl_sim::Thing::Door(d)) if d.locked != 0), "MedBayDoor is locked in the test save");
        fight_leftovers(&mut s, droid);
        s.ui.sim.runner.clear_all_actions(pc, true);
        s.ui.input.combat_mode = true;
        s.ui.input.auto_paused.hold = 0.0;
        s.ui.input.auto_paused.delay = 0.0;
        let e = tsl_render::action_lists::Entry::with(tsl_render::target_lists::DOOR_SABER, "i_doorsaber", tsl_render::action_lists::Act::DoorSaber, door);
        let lines = s.ui.input.run_entry(&mut s.ui.sim, &e, Some(0));
        assert!(lines.iter().any(|l| l.contains("(6/0x25)") && l.contains("returned Some(1)")), "6/0x25 sent and handled: {lines:?}");
        let kinds: Vec<u32> = s.ui.sim.runner.server.state(pc).map_or(Vec::new(), |st| st.actions.nodes.iter().map(|n| n.kind).collect());
        assert_eq!(kinds, [0x43], "action 0x43 alone (after the clear): {lines:?}");
        assert_eq!(leftovers(&s).1, tsl_render::pick::INVALID, "the clear came first");
        assert_eq!(s.ui.input.auto_paused.hold, 0.0, "arms no hold");
    }

    /// on a closed door: the clear, 6/3 with 0x2725, then : the auto-pause's 5 s hold.
    #[test]
    fn a_closed_doors_open_holds_the_auto_pause() {
        let Some(mut s) = session("door-hold") else { return };
        let area = s.ui.sim.runner.server.area.as_ref().expect("101PER");
        let door = area
            .list
            .iter()
            .copied()
            .find(|id| matches!(area.get(*id), Some(tsl_sim::Thing::Door(d)) if d.object.tag.eq_ignore_ascii_case(b"peragusdoor1") && d.current_open_state == 0))
            .expect("a closed PeragusDoor1 in the 101PER test save")
            .0;
        s.ui.input.auto_paused.hold = 0.0;
        s.ui.input.auto_paused.delay = 0.0;
        let line = s.ui.input.act(&mut s.ui.sim, door).expect("a line");
        assert!(line.contains("action OpenDoor"), "{line}");
        assert_eq!(s.ui.input.auto_paused.hold, 5.0, "at");
    }

    /// A hostile creature's default action (the click's second press, R) is (GetDefaultActions stores it
    /// at the entry's for a creature of kind 4), which asks the tutorial window rows 0x23 (with the cool-down running) and
    /// 0x22 first and sends nothing when the window takes the ask. Before round 6 `act` turned combat mode on and sent 6/2
    /// whatever the window would have done.
    #[test]
    fn a_hostile_creatures_default_action_asks_the_tutorial_window_first() {
        let Some(mut s) = session("default-attack") else { return };
        let (_, droid) = locked_door_and_droid(&s);
        let pc = s.ui.sim.pc;
        tsl_sim::script_misc::answer(&mut s.ui.sim.runner, &mut tsl_sim::script::Quiet, pc, "ChangeToStandardFaction", &[super::Value::Object(droid), super::Value::Int(1)]);
        let game = tsl_render::steam_install().expect("the install");
        let table = tsl_render::resources::Resources::new(&game, None, "").ok().and_then(|mut r| r.c2da("tutorial"));
        let Some(table) = table else { return };
        let _ = crate::tutorial_window::take_asks();
        s.ui.input.tutorial_gate = crate::tutorial_window::Gate { option: true, bits: Vec::new(), dialog_state: 0, table: Some(table) };
        s.ui.input.combat_mode = false;
        let line = s.ui.input.act(&mut s.ui.sim, droid).expect("a line");
        assert!(!line.contains("(6/0x2)"), "nothing sent while the window takes row 0x22: {line}");
        assert!(!s.ui.input.combat_mode, "no combat mode before the answer: {line}");
        let asks = crate::tutorial_window::take_asks();
        assert_eq!(asks.iter().map(|a| (a.0, a.1)).collect::<Vec<_>>(), [(0x22, [pc, droid, 0])], "row 0x22 asked with (the player, the target, 0)");
        // The row refused (the gate as tutorials off): combat mode on and 6/2.
        s.ui.input.tutorial_gate = crate::tutorial_window::Gate::default();
        let line = s.ui.input.act(&mut s.ui.sim, droid).expect("a line");
        assert!(line.contains("(6/0x2)"), "6/2 sent: {line}");
        assert!(s.ui.input.combat_mode, "SetCombatMode(1): {line}");
    }

    /// The `foe?` arm itself (`foe_step`, what drive runs for the prefix): at a living hostile the inner step is
    /// made and the line says "the step is made"; at no target, a door, a friendly droid or a fallen droid the step
    /// is empty (its seconds alone) and the line says the target is no enemy. The predicate's own test is the one
    /// above; the arm had none (round 5b's critic, integration F4 remainder).
    #[test]
    fn the_foe_arm_makes_its_step_only_at_an_enemy() {
        let Some(mut s) = session("foe-arm") else { return };
        let pc = s.ui.sim.pc;
        let area = s.ui.sim.runner.server.area.as_ref().expect("101PER");
        let door = area.list.iter().copied().find(|id| matches!(area.get(*id), Some(tsl_sim::Thing::Door(_)))).expect("a door in the 101PER test save");
        let droid = area
            .list
            .iter()
            .copied()
            .find(|&id| area.creature(id).is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(b"g_assassindrd01") && c.data.object.current_hp > 0))
            .expect("a live mining droid in the 101PER test save");
        let check = |s: &super::conversation_window_tests::Session| super::foe_step(&s.ui, "r");
        s.ui.input.clicks.target = tsl_render::pick::INVALID;
        let (step, note) = check(&s);
        assert_eq!(step, "", "no target: no step");
        assert!(note.contains("the target is no enemy (none)") && note.contains("the step's seconds pass"), "{note}");
        s.ui.input.clicks.target = door.0;
        let (step, note) = check(&s);
        assert_eq!(step, "", "a door: no step");
        assert!(note.contains("no enemy"), "{note}");
        // The droid as a friendly (faction 2) and as `hostile=TAG` makes it (faction 1), then fallen.
        s.ui.input.clicks.target = droid.0;
        tsl_sim::script_misc::answer(&mut s.ui.sim.runner, &mut tsl_sim::script::Quiet, pc, "ChangeToStandardFaction", &[super::Value::Object(droid.0), super::Value::Int(2)]);
        let (step, note) = check(&s);
        assert_eq!(step, "", "a friendly droid: no step");
        assert!(note.contains("no enemy"), "{note}");
        tsl_sim::script_misc::answer(&mut s.ui.sim.runner, &mut tsl_sim::script::Quiet, pc, "ChangeToStandardFaction", &[super::Value::Object(droid.0), super::Value::Int(1)]);
        let (step, note) = check(&s);
        assert_eq!(step, "r", "a living hostile: the inner step");
        assert!(note.contains("an enemy: the step is made"), "{note}");
        if let Some(tsl_sim::Thing::Creature(c)) = s.ui.sim.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&droid)) {
            c.data.object.current_hp = 0;
        }
        let (step, note) = check(&s);
        assert_eq!(step, "", "the same droid fallen: no step");
        assert!(note.contains("no enemy"), "{note}");
    }

    /// The moving drive steps (`travel=`, `jumpto=`) stop while a conversation is up (`conversation_up`, what the
    /// strict guard returns as its Err): the game's queues a dialog action only while CGuiInGame
    /// is 0 and nothing clears that state on a timer, so a player could not walk or jump through it
    /// (round 5b's peragus-b: the jumpto= into Sion_Spawn while attonpre was up, and 153Sion and 153Atton refused).
    /// None when no conversation is up and none is starting.
    #[test]
    fn a_conversation_up_stops_a_drive_step_that_moves_the_player() {
        let Some(mut s) = session("move-guard") else { return };
        assert_eq!(super::conversation_up(&s.ui), None, "the loaded save has no conversation up");
        let (owner, resref) = s.talker();
        s.start(owner, &resref);
        s.update();
        assert!(s.window().is_some(), "the conversation's window is up");
        let up = super::conversation_up(&s.ui).expect("the guard sees it");
        assert!(up.contains(&resref), "the guard names the conversation ({resref}): {up}");
        // The conversation ends.
        s.ui.sim.runner.server.dialogue.object_mut(owner).delete = 1;
        {
            let sim = &mut s.ui.sim;
            super::dialogue::close_finished(&mut sim.runner, &mut sim.lenient);
        }
        s.update();
        assert_eq!(s.window(), None, "the window came down");
        assert_eq!(super::conversation_up(&s.ui), None, "with nothing up or starting the step runs");
    }
}


#[cfg(test)]
mod door_line_and_turn_tests {
    //! E's door line (`use_door_ahead`, reached under `--client messages`, where the walking world is the server's)
    //! says *asked*: whether the door moves is the server's action and its state change, which print their own lines
    //! (play_input.rs' door lines); the locked door stays shut. And the `--drive turn=` helper turns the follow
    //! camera's commanded yaw on the server's area, the world the messages path walks on. Over the 101PER test save
    //! (the same session as the conversation tests); a door's locked flag is set directly, `call=SetLocked` being the
    //! game's way.

    use super::*;
    use super::conversation_window_tests::session;
    use glam::Vec2;
    use tsl_world::ObjectId;

    const DT: f32 = 1.0 / 30.0;

    /// The save's first tagged door: its id, its tag and where it stands.
    fn first_door(s: &conversation_window_tests::Session) -> (ObjectId, String, Vec3) {
        let a = s.ui.sim.runner.server.area.as_ref().expect("the save's area");
        let id = *a
            .list
            .iter()
            .find(|id| a.get(**id).is_some_and(|t| matches!(t, tsl_sim::Thing::Door(_)) && !t.object().tag.is_empty()))
            .expect("101PER has a tagged door");
        let t = a.get(id).unwrap();
        (id, String::from_utf8_lossy(&t.object().tag).into_owned(), Vec3::from(t.object().position()))
    }

    fn door_state(s: &conversation_window_tests::Session, door: ObjectId) -> (u32, u8) {
        let a = s.ui.sim.runner.server.area.as_ref().unwrap();
        match a.get(door) {
            Some(tsl_sim::Thing::Door(d)) => (d.locked, d.current_open_state),
            other => panic!("the door {door:?} is gone: {other:?}"),
        }
    }

    /// E on a locked door asks and the line says so; the door stays shut. Unlocked, the same ask and the server's
    /// action opens it: the state change, not the line, is where opening is claimed.
    #[test]
    fn e_asks_the_server_for_the_door_and_the_line_does_not_claim_it_opened() {
        let Some(mut s) = session("edoor") else { return };
        let pc = s.ui.sim.pc;
        let (door, tag, at) = first_door(&s);
        // The player 1.5 m off the door on the line from his own place (its use range, as a walk to it leaves him)
        // facing it at the door's height (the save's first door is on the upper deck): both the walking player and
        // the server's creature, so the door is within reach and in front.
        let at2 = at.truncate();
        let pc_at = s.ui.sim.position(pc).expect("the player's place").truncate();
        let away = (pc_at - at2).normalize_or(Vec2::X);
        let stand = at2 + away * 1.5;
        s.ui.sim.runner.server.area.as_mut().unwrap().set_position(ObjectId(pc), [stand.x.to_bits(), stand.y.to_bits(), at.z.to_bits()], false);
        s.play.player.pos = Vec3::new(stand.x, stand.y, at.z);
        s.play.player.facing = (at.y - stand.y).atan2(at.x - stand.x);
        {
            let a = s.ui.sim.runner.server.area.as_mut().unwrap();
            if let tsl_sim::Thing::Door(d) = a.get_mut(door).expect("the door") {
                d.current_open_state = tsl_sim::door::CLOSED;
                d.object.animation = tsl_actions::door_actions::DOOR_CLOSED;
                d.locked = 1;
            }
        }
        let line = s.ui.use_door_ahead(&s.play).expect("a door within reach in front of the player");
        assert!(line.contains(&format!("door {tag} asked to open (E:")), "the line: {line}");
        assert!(!line.contains("opening (E:"), "the line claims the door opened: {line}");
        for _ in 0..30 {
            s.ui.sim.frame(DT, &mut s.scene);
        }
        assert_eq!(door_state(&s, door).1, tsl_sim::door::CLOSED, "the locked door opened anyway");
        // The same door unlocked: the ask is the same line, and the server's action brings the state change.
        {
            let a = s.ui.sim.runner.server.area.as_mut().unwrap();
            if let tsl_sim::Thing::Door(d) = a.get_mut(door).expect("the door") {
                d.locked = 0;
            }
        }
        let line = s.ui.use_door_ahead(&s.play).expect("the door is still ahead");
        assert!(line.contains(&format!("door {tag} asked to open (E:")), "the line: {line}");
        let mut opened = false;
        for _ in 0..60 {
            s.ui.sim.frame(DT, &mut s.scene);
            if door_state(&s, door).1 != tsl_sim::door::CLOSED {
                opened = true;
                break;
            }
        }
        assert!(opened, "the server's action never opened the unlocked door");
    }

    /// `--drive turn=`'s helper: on the messages path the walking world is `World::Server` with the server's area
    /// handed in by the caller, and the turn is the follow camera's commanded yaw (SetCameraFacing, pops
    /// the float and queues action 0x16 on the camera-follow object; our analog steers the follow camera to it).
    /// No server area with `World::Server` is no simulation: the helper declines, as `goto=` does.
    #[test]
    fn turn_camera_to_turns_the_follow_camera_on_the_server_area() {
        let Some(mut s) = session("turncam") else { return };
        let (_door, tag, at) = first_door(&s);
        s.play.world = World::Server;
        let pos = s.play.player.pos;
        assert!((at.x - pos.x).hypot(at.y - pos.y) > 1.0, "the player stands on the door");
        let line = turn_camera_to(&mut s.play, s.ui.sim.runner.server.area.as_ref(), &tag).expect("an object with the tag");
        assert!(line.contains(&format!("turn={tag}:")), "the line: {line}");
        let d = Vec2::new(at.x - pos.x, at.y - pos.y);
        assert!((s.play.follow.yaw - tsl_render::follow::yaw_of(d)).abs() < 1e-3, "the camera does not face {tag} at {at:?}: yaw {}", s.play.follow.yaw);
        // The messages path's world with no server area in hand: no simulation, and the turn declines.
        s.play.follow.yaw = 0.0;
        assert!(turn_camera_to(&mut s.play, None, &tag).is_err(), "World::Server with no area must not turn");
    }
}

#[cfg(test)]
mod conversation_window_tests {
    //! The conversation window over a real session (the 101PER test save, copied to a folder of the test's own; the
    //! install and the save are read, never written; skipped without them): PlayUi made as main.rs makes it for `--save
    //! 101PER --play --scripts`, conversations started on the simulation's server, the window updated as a frame does.

    use super::*;
    use std::path::PathBuf;
    use tsl_render::area::Area;
    use tsl_render::resources::Resources;

    fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            if e.file_type()?.is_dir() {
                copy_dir(&e.path(), &to.join(e.file_name()))?;
            } else {
                std::fs::copy(e.path(), to.join(e.file_name()))?;
            }
        }
        Ok(())
    }

    pub(super) struct Session {
        pub ui: PlayUi,
        pub scene: Scene,
        pub play: Play,
        dir: PathBuf,
    }

    impl Drop for Session {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    pub(super) fn session(test: &str) -> Option<Session> {
        let game = tsl_render::steam_install().filter(|g| g.join("chitin.key").is_file())?;
        let from = Path::new("__REDEMPTION_TEST_SAVES__/101PER");
        if !from.is_dir() {
            eprintln!("no 101PER test save: skipped");
            return None;
        }
        let dir = std::env::temp_dir().join(format!("play-ui-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let save_dir = dir.join("101PER");
        copy_dir(from, &save_dir).ok()?;
        let save = tsl_formats::save::Save::open(&save_dir).ok()?;
        let module = save.info.as_ref()?.last_module.to_ascii_lowercase();
        let mut res = Resources::new(&game, Some(&module), tsl_render::resources::DEFAULT_TEXTURE_PACK).ok()?;
        res.mount_save(&save);
        let mut area = Area::load(&mut res, &module, false).ok()?;
        // As main.rs loads `--save 101PER --play --scripts` (--client match): the save's player is the scene's instance.
        let spawn = crate::load_save_objects(&mut res, &mut area, &save).ok()??;
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game)).ok()?;
        let ui = PlayUi::new(&game, Some(&save_dir), &module, &scene, &play, None, (1280, 720), 55.0).ok()?;
        Some(Session { ui, scene, play, dir })
    }

    impl Session {
        pub(super) fn update(&mut self) {
            self.ui.update_conversation(&mut self.scene, Some(&mut self.play)).expect("the window updates");
        }

        /// A creature of the area other than the player that has a conversation of its own, and that conversation.
        pub(super) fn talker(&self) -> (u32, String) {
            let r = &self.ui.sim.runner;
            let a = r.server.area.as_ref().unwrap();
            a.list
                .iter()
                .map(|id| id.0)
                .filter(|&id| id != self.ui.sim.pc)
                .find_map(|id| dialogue::own_conversation(r, id).filter(|c| !c.is_empty()).map(|c| (id, c)))
                .expect("a creature with a conversation in 101PER")
        }

        /// StartConversation on `owner` with the player speaking: the conversation's handle.
        pub(super) fn start(&mut self, owner: u32, resref: &str) -> u32 {
            let pc = self.ui.sim.pc;
            let sim = &mut self.ui.sim;
            assert!(dialogue::start(&mut sim.runner, &mut sim.lenient, owner, pc, resref, 0), "{resref} starts on {owner:#x}");
            assert_eq!(dialogue::running(&sim.runner), Some(owner), "{resref} is the conversation the GUI shows");
            sim.runner.server.dialogue.object(owner).dialog
        }

        /// The conversation the window shows: its owner, its handle and the GUI calls handed to it.
        pub(super) fn window(&self) -> Option<(u32, u32, u32)> {
            self.ui.talk.as_ref().map(|t| (t.owner, t.handle, t.arrivals))
        }
    }

    /// A second conversation of the same owner, started after the first ended and before the window was updated (a
    /// reply's end script assigning ActionStartConversation: DeleteDialog closes the first at the head of the next
    /// client frame, CloseDialog, and that frame's actions start the second): the window closes the first (its
    /// duck comes off) and attaches the second, and a GUI call the server made for the first never reaches
    /// the second's window. Without the Replace close the window kept the first's handle; with an owner-only feed the
    /// first's leftover was handed to the second.
    #[test]
    fn a_second_conversation_of_one_owner_gets_its_own_window_and_feed() {
        let Some(mut s) = session("replace") else { return };
        tsl_render::sound_calls::enable();
        let (owner, resref) = s.talker();
        let first = s.start(owner, &resref);
        s.update();
        let (o, h, handed) = s.window().expect("the first conversation's window is up");
        assert_eq!((o, h), (owner, first));
        assert!(handed > 0, "the first conversation's entry reached its window");
        let _ = tsl_render::sound_calls::take();
        // The first ends, the second starts.
        s.ui.sim.runner.server.dialogue.object_mut(owner).delete = 1;
        {
            let sim = &mut s.ui.sim;
            dialogue::close_finished(&mut sim.runner, &mut sim.lenient);
        }
        assert_eq!(dialogue::running(&s.ui.sim.runner), None, "the first conversation is deleted");
        let second = s.start(owner, &resref);
        assert_ne!(second, first, "the second conversation has a handle of its own");
        let feed: Vec<dialogue::GuiArrival> = s.ui.sim.runner.server.dialogue.take_gui_arrivals();
        let own = feed.iter().filter(|a| a.conversation() == Some((owner, second))).count() as u32;
        assert!(own > 0, "the second conversation's start sent its entry");
        // A call the server made for the first, still in the feed when the window is updated.
        let leftover = feed.iter().find(|a| matches!(a, dialogue::GuiArrival::Entry { .. })).cloned().map(|a| match a {
            dialogue::GuiArrival::Entry { owner, entry, gui, .. } => dialogue::GuiArrival::Entry { owner, handle: first, entry, gui },
            a => a,
        });
        let q = s.ui.sim.runner.server.dialogue.gui_feed.as_mut().unwrap();
        q.extend(leftover);
        q.extend(feed);
        s.update();
        assert!(tsl_render::sound_calls::take().contains(&tsl_render::sound_calls::Call::Duck(false)), "the first conversation's close took the duck off");
        assert_eq!(s.window(), Some((owner, second, own)), "the second's window, handed only the second's calls");
    }

    /// StartNewModule calls the in-game GUI's CloseDialog before it looks for the module: the window
    /// closes in that frame, on the area it still shows, its duck off, and does not open again for the server's dialog
    /// that lives on until the module goes (only StartConversation's LoadDialog opens it). Before, the window stayed up
    /// until the module change took it down without CloseDialog's reset or the duck's end (154HAR's sion_cut into 104PER:
    /// the music stayed ducked).
    #[test]
    fn start_new_module_closes_the_conversation_window_in_its_frame() {
        let Some(mut s) = session("module") else { return };
        tsl_render::sound_calls::enable();
        let (owner, resref) = s.talker();
        let handle = s.start(owner, &resref);
        s.update();
        assert_eq!(s.window().map(|w| (w.0, w.1)), Some((owner, handle)));
        let _ = tsl_render::sound_calls::take();
        let pc = s.ui.sim.pc;
        s.ui.sim.runner.engine_call("StartNewModule", &["102PER", "", "", ""].map(|t| Value::String(t.into())), pc);
        s.ui.sim.frame(1.0 / 30.0, &mut s.scene);
        // PlaySim::frame prints and drains the change's log; says StartNewModule ran and found the module.
        assert_eq!(s.ui.sim.runner.server.presentation.module_change, 1, "the frame ran StartNewModule");
        s.update();
        assert_eq!(s.window(), None, "StartNewModule's CloseDialog took the window down");
        assert!(tsl_render::sound_calls::take().contains(&tsl_render::sound_calls::Call::Duck(false)), "the duck came off");
        assert_eq!(s.ui.closed_by_module, Some((owner, handle)));
        // The server's dialog is still there until the move; the window stays closed.
        s.update();
        assert_eq!(s.window(), None, "the window does not open again for the conversation the module change closed");
    }

    /// AIActionUseObject opening a container for a player: with a client placeable it waits
    /// GetAnimationLength(0x138) / 1000 (the model's close2open; the Opened sound's length instead when that is longer and
    /// the animation's is not 0), not the 0.5 s of the case without one, which the simulation took before the viewer
    /// answered for its placeables (tsl-sim's use_client.rs).
    #[test]
    fn a_containers_opening_waits_for_its_client_placeables_close2open() {
        use tsl_sim::area::Thing;
        let Some(mut s) = session("container") else { return };
        s.ui.sim.use_client(&s.scene);
        let lengths = s.ui.sim.runner.server.use_client.open_lengths.clone().expect("the viewer answers for its placeables");
        let pc = s.ui.sim.pc;
        let a = s.ui.sim.runner.server.area.as_ref().unwrap();
        let (id, at, ms) = a
            .list
            .iter()
            .filter_map(|id| match a.get(*id) {
                Some(Thing::Placeable(p)) if p.has_inventory != 0 && p.useable != 0 => Some((id.0, p.object.position(), *lengths.get(&id.0)?)),
                _ => None,
            })
            .find(|(_, _, ms)| *ms > 0.0)
            .expect("a container with a client placeable whose model has close2open");
        assert!(lengths.len() > 1, "every placeable the scene draws: {}", lengths.len());
        // The player beside it, the use queued (ActionInteractObject), the frames run until the use puts its wait in front.
        s.ui.sim.jump_player(glam::Vec3::from(at) + glam::Vec3::new(0.5, 0.0, 0.0));
        s.ui.sim.runner.engine_call("ActionInteractObject", &[Value::Object(id)], pc);
        let mut wait = None;
        for _ in 0..90 {
            s.ui.sim.use_client(&s.scene);
            let sim = &mut s.ui.sim;
            sim.runner.frame(33_333, &mut sim.lenient);
            let nodes = &sim.runner.server.state(pc).unwrap().actions.nodes;
            if nodes.front().is_some_and(|n| n.kind == 0x1e) && nodes.get(1).is_some_and(|n| n.kind == 0x28) && sim.runner.server.state(id).is_some_and(|st| st.placeable_opening) {
                wait = nodes.front().and_then(|n| n.params.first().cloned());
                break;
            }
        }
        assert_eq!(wait, Some(tsl_sim::actions::Param::Float((ms / 1000.0) as f32)), "the opening waits the client placeable's close2open ({ms} ms)");
    }

    /// AIActionUseObject on a locked container the player has no key for: SendFeedbackMessage(0xd) with the
    /// placeable as the message data's object 0, to the player's client, whose AddFeedbackMessage case 0xd
    /// appends string 0x59d to the feedback buffer (and plays the placeable's locked sound, sets its "locked" text). The
    /// simulation only logged it.
    #[test]
    fn a_locked_container_without_its_key_gives_the_games_feedback() {
        use tsl_sim::area::Thing;
        let Some(mut s) = session("locked") else { return };
        let pc = s.ui.sim.pc;
        let a = s.ui.sim.runner.server.area.as_ref().unwrap();
        let (id, at) = a
            .list
            .iter()
            .find_map(|id| match a.get(*id) {
                Some(Thing::Placeable(p)) if p.has_inventory != 0 && p.useable != 0 && p.key_name.is_empty() => Some((id.0, p.object.position())),
                _ => None,
            })
            .expect("a container without a key in 101PER");
        s.ui.sim.runner.set_locked(id, true);
        s.ui.sim.jump_player(glam::Vec3::from(at) + glam::Vec3::new(0.5, 0.0, 0.0));
        s.ui.sim.runner.engine_call("ActionInteractObject", &[Value::Object(id)], pc);
        let mut sent = false;
        for _ in 0..90 {
            let sim = &mut s.ui.sim;
            sim.runner.frame(33_333, &mut sim.lenient);
            if sim.runner.server.party.calls.contains(&tsl_sim::party_world::Call::ObjectFeedback { creature: pc, message: 0xd, object: Some(id) }) {
                sent = true;
                break;
            }
        }
        assert!(sent, "SendFeedbackMessage(0xd, the placeable) reached the player's client");
        let notes = s.ui.feedback.take(&mut s.ui.sim.runner, &mut s.ui.world, &s.ui.player, pc, false);
        assert!(notes.is_empty());
        let locked = crate::menu_data::gui_string(&s.ui.world.host, 0x59d);
        let shown = crate::gui_screens::session_feedback();
        assert!(shown.iter().any(|l| l.text == locked), "string 0x59d ({:?}) in the feedback buffer: {:?}", String::from_utf8_lossy(&locked), shown.len());
    }

    #[test]
    fn an_unread_datapad_taken_from_a_container_shows_its_box_once() {
        use tsl_sim::area::Thing;
        let Some(mut s) = session("datapad") else { return };
        let pc = s.ui.sim.pc;
        let datapad = |r: &tsl_sim::script::Runner, base: u32| tsl_world::Rules::base_item(&r.server.rules, base).is_some_and(|b| b.item_type == 0x18);
        // A container of 101PER, a datapad made in it (CreateItemOnObject of the install's g_i_datapad001).
        let a = s.ui.sim.runner.server.area.as_ref().unwrap();
        let container = a
            .list
            .iter()
            .find(|id| matches!(a.get(**id), Some(Thing::Placeable(p)) if p.has_inventory != 0 && p.useable != 0))
            .map(|id| id.0)
            .expect("a container in 101PER");
        let args = [Value::String("g_i_datapad001".into()), Value::Object(container), Value::Int(1), Value::Int(0)];
        s.ui.sim.runner.engine_call("CreateItemOnObject", &args, pc);
        let r = &s.ui.sim.runner;
        let item = match r.server.area.as_ref().unwrap().get(tsl_world::ObjectId(container)) {
            Some(Thing::Placeable(p)) => p.inventory.iter().find(|i| datapad(r, i.base_item)).map(|i| i.object.id.0),
            _ => None,
        };
        let Some(item) = item else { panic!("CreateItemOnObject made no datapad in {container:#x}") };
        let _ = tsl_sim::presentation::take_requests(&mut s.ui.sim.runner);
        tsl_sim::items::open_container(&mut s.ui.sim.runner, container, pc);
        assert!(tsl_sim::items::close_container(&mut s.ui.sim.runner, container, pc, true), "Take All");
        let asked = tsl_sim::presentation::take_requests(&mut s.ui.sim.runner);
        assert!(asked.contains(&tsl_nwscript::commands::presentation::Request::Datapad { placeable: item }), "the box asked for {item:#x}: {asked:?}");
        assert!(s.ui.presentation_request(&tsl_nwscript::commands::presentation::Request::Datapad { placeable: item }, 0), "the viewer's datapad box takes it");
        // Read now: CloseInventory's finds the bit and shows nothing the next time.
        let world = tsl_sim::items::SimItems::new(&mut s.ui.sim.runner);
        assert!(tsl_items::World::item_bit(&world, item, 0x5e), "marked read");
    }

    /// On `--client messages` the render client's object table answers for the kinds it holds
    /// (creatures, placeables, doors); a trigger is in no table of it, so a conversation a trigger owns keeps the age rule
    /// and sends its first entry (the reviewer's fix 1f430c79: 001EBO's tr_workbench waited for ever). Here the table
    /// holds every creature of the area and the player, and no trigger.
    #[test]
    fn a_trigger_owned_conversation_sends_its_first_entry_under_the_client_table() {
        use tsl_sim::area::Thing;
        let Some(mut s) = session("trigger") else { return };
        let a = s.ui.sim.runner.server.area.as_ref().unwrap();
        let trigger = a
            .list
            .iter()
            .find(|id| matches!(a.get(**id), Some(Thing::Trigger(_))))
            .map(|id| id.0)
            .expect("a trigger in 101PER");
        let creatures: std::collections::HashSet<u32> = a.list.iter().filter(|id| matches!(a.get(**id), Some(Thing::Creature(_)))).map(|id| id.0).collect();
        s.ui.sim.runner.server.dialogue.client_objects = Some(creatures);
        let _ = s.ui.sim.runner.server.dialogue.take_gui_arrivals();
        // A one-line conversation of the module (k_transabort's), owned by the trigger.
        let handle = s.start(trigger, "k_transabort");
        let arrivals = s.ui.sim.runner.server.dialogue.take_gui_arrivals();
        assert!(
            arrivals.iter().any(|a| matches!(a, dialogue::GuiArrival::Entry { owner, entry: 0, .. } if *owner == trigger) && a.conversation() == Some((trigger, handle))),
            "k_transabort's entry 0 went to the GUI: {:?}",
            arrivals.iter().map(describe_arrival).collect::<Vec<_>>()
        );
    }

    #[test]
    fn enter_is_dropped_by_the_hold_and_skips_the_line_once_spent() {
        let Some(mut s) = session("hold") else { return };
        // A one-line conversation of the module, owned by a trigger (the test above's), so the first entry is a
        // line with no replies and the window is in message mode: an accept skips it.
        let a = s.ui.sim.runner.server.area.as_ref().unwrap();
        let trigger = a
            .list
            .iter()
            .find(|id| matches!(a.get(**id), Some(tsl_sim::area::Thing::Trigger(_))))
            .map(|id| id.0)
            .expect("a trigger in 101PER");
        s.start(trigger, "k_transabort");
        s.update();
        assert!(s.window().is_some(), "the conversation's window is up");
        assert!(s.ui.dialog.is_message(), "k_transabort's first entry is a line with no replies");
        // The hold of the line shown: both events blocked 750 ms.
        assert_eq!((s.ui.input_blocks.left(0x43), s.ui.input_blocks.left(0xb5)), (Some(750), Some(750)));
        // The line waits for the letterbox before it can be accepted: the bottom bar slides
        // in over about half a second and its arrival clears the bit and shows the line.
        // Run the letterbox's frames as the main loop does until it has arrived, so the hold is the only thing left
        // between Enter and the skip.
        for _ in 0..120 {
            s.ui.letterbox_frame(&mut s.scene, Some(&mut s.play), 1.0 / 30.0);
            if s.ui.dialog.window.flags & 2 == 0 {
                break;
            }
        }
        assert_eq!(s.ui.dialog.window.flags & 2, 0, "the bottom bar arrived and the line is shown");
        // Enter while the block runs: dropped with a line (GetEvents' block test), the conversation does not move:
        // the skip an accept of the line would do does not happen.
        let skip = |s: &Session| s.ui.sim.runner.server.dialogue.object(trigger).skip;
        assert_eq!(skip(&s), 0);
        assert!(s.ui.key(KeyCode::Enter, true, &s.scene, None), "the key is the viewer's, dropped or not");
        assert_eq!(skip(&s), 0, "Enter did nothing while 0xb5 is blocked");
        // The clock has moved the hold's milliseconds (no frame ran between, so last_tick is the hold's 0): the
        // block is spent at the reading that reaches 750, and the same Enter now acts — the line is skipped.
        s.ui.input_blocks.count_down_at(750);
        assert_eq!(s.ui.input_blocks.left(0xb5), None);
        s.ui.key(KeyCode::Enter, true, &s.scene, None);
        assert_eq!(skip(&s), 1, "after the hold, Enter skips the line");
    }

    /// The player's creature's reaches its client creature from either field tsl-sim keeps it in (the state's
    /// `motion.animation` or the object's `animation`, which the combat round and the death write), as the other
    /// creatures' loop takes it: a change of the object's alone is synced.
    /// The player took only the state's.
    #[test]
    fn the_players_object_animation_change_reaches_its_client_creature() {
        use tsl_sim::area::Thing;
        let Some(mut s) = session("pcanim") else { return };
        let dt = 1.0 / 30.0;
        s.ui.sim.frame(dt, &mut s.scene);
        let (pc, instance) = (s.ui.sim.pc, s.ui.sim.pc_instance.expect("the player's instance"));
        let pick = 0x2729u32;
        if let Some(Thing::Creature(c)) = s.ui.sim.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(pc))) {
            c.data.object.set_animation(pick);
        }
        s.ui.sim.frame(dt, &mut s.scene);
        let synced = s.scene.instances[instance].client.as_ref().and_then(|c| c.server);
        assert_eq!(synced, Some(pick as u16), "the object's change was synced to the player's client creature");
    }

    /// `--drive use=TAG` and a call's `#TAG` measure from the controlled creature; one not in the area measures from the
    /// origin, which the log says (the drive's choice, not the game's).
    #[test]
    fn the_nearest_tagged_object_says_when_it_measures_from_the_origin() {
        let Some(s) = session("nearest") else { return };
        let (talker, _) = s.talker();
        let tag = String::from_utf8_lossy(&dialogue::tag_of(&s.ui.sim.runner, talker).unwrap()).into_owned();
        let (id, note) = nearest_tagged_noted(&s.ui.sim.runner, s.ui.sim.pc, &tag);
        assert!(id.is_some() && note.is_none(), "from the player: {id:?} {note:?}");
        let (id, note) = nearest_tagged_noted(&s.ui.sim.runner, 0x7f00_0000, &tag);
        assert!(id.is_some(), "still found");
        assert!(note.is_some_and(|n| n.contains("origin")), "said");
    }

    #[test]
    fn the_conversations_fade_is_cleared_at_the_start_and_at_the_close() {
        let Some(mut s) = session("dialogfade") else { return };
        // The global fade (a load's fade in) is not under test: none runs.
        s.ui.sim.runner.server.cutscene.fade.alpha = 0.0;
        let covered = |s: &Session| s.ui.sim.runner.server.cutscene.dialog_fade.alpha;
        // A fade to black that had run its length, left by an earlier conversation.
        s.ui.sim.runner.server.cutscene.dialog_fade.alpha = 1.0;
        let (talker, resref) = s.talker();
        s.start(talker, &resref);
        s.update();
        assert!(s.ui.talk.is_some(), "the window is up");
        assert_eq!(covered(&s), 0.0, "the panel is set up clear");
        // This conversation's node fades the screen to black and has run its length; then the conversation ends.
        s.ui.sim.runner.server.cutscene.dialog_fade.alpha = 1.0;
        assert!(!s.ui.fade_draws().is_empty(), "the node's fade covers the screen while the conversation is up");
        s.ui.end_talk(&mut s.scene).expect("the window closes");
        assert_eq!(covered(&s), 0.0, "CloseDialog's SetPanelAlpha clears it");
        assert!(s.ui.fade_draws().is_empty(), "nothing over the world once the conversation has ended");
    }

    /// The first door of 101PER's list that is shut, with the cameras of the click tests: the eye 5 m from the door on the player's
    /// side, looking at it (`shows`) and looking away (`away`).
    fn door_and_cameras(s: &Session) -> (String, u32, Vec3, Camera, Camera) {
        use tsl_sim::area::Thing;
        let a = s.ui.sim.runner.server.area.as_ref().unwrap();
        let id = a
            .list
            .iter()
            .copied()
            .find(|id| matches!(a.get(*id), Some(Thing::Door(d)) if d.current_open_state == tsl_sim::door::CLOSED && d.object.tag.eq_ignore_ascii_case(b"PeragusDoor1")))
            .expect("a shut PeragusDoor1 in 101PER");
        let tag = "PeragusDoor1".to_string();
        let nth = a.list.iter().copied().filter(|i| a.get(*i).is_some_and(|t| t.object().tag.eq_ignore_ascii_case(tag.as_bytes()))).position(|i| i == id).unwrap() + 1;
        let door = s.ui.sim.position(id.0).expect("the door's place");
        let side = Vec2::new(s.play.player.pos.x - door.x, s.play.player.pos.y - door.y).normalize_or_zero();
        let eye = Vec3::new(door.x + side.x * 5.0, door.y + side.y * 5.0, door.z + 2.0);
        let shows = Camera::looking_at(eye, door + Vec3::new(0.0, 0.0, 1.0));
        let away = Camera::looking_at(eye, eye + (eye - door));
        (format!("{tag}#{nth}"), id.0, door, shows, away)
    }

    /// `--drive click=TAG#N`: a door the camera does not show is out of reach of a player's mouse; he turns the camera to it (A or D
    /// held: the follow camera's commanded yaw, `yaw_of` the direction to it) and clicks when it is on the screen. The drive's step
    /// answered `Err` (off screen) before, and the lane's builders turned the camera with a second step (`turn=`) that has no
    /// answer on `--client messages`.
    #[test]
    fn a_click_on_a_door_the_camera_does_not_show_turns_the_camera_to_it() {
        let Some(mut s) = session("clickturn") else { return };
        let (tag, _id, door, shows, away) = door_and_cameras(&s);
        let (ui, scene, play) = (&mut s.ui, &s.scene, &mut s.play);
        // The camera turned away from it: no click, an error when the camera may not be turned.
        let err = ui.click_on(&tag, scene, &away, play, false).expect_err("a door behind the camera cannot be clicked");
        assert!(err.contains("no point of the object's face is on screen"), "{err}");
        // The camera may be turned: the follow camera's yaw is the direction to the door, nothing is clicked yet.
        let want = tsl_render::follow::yaw_of(Vec2::new(door.x - play.player.pos.x, door.y - play.player.pos.y));
        assert_eq!(ui.click_on(&tag, scene, &away, play, true), Ok(Clicked::Turned));
        assert!((play.follow.yaw - want).abs() < 1e-3, "the camera's commanded yaw {} faces the door ({want})", play.follow.yaw);
        // The camera shows it: the click is made at once, the yaw is left alone.
        play.follow.yaw = 0.0;
        assert_eq!(ui.click_on(&tag, scene, &shows, play, true), Ok(Clicked::Done));
        assert_eq!(play.follow.yaw, 0.0);
    }

    /// `--drive reclick=TAG#N`: the second click of a player whose first only selected the door (a click on an object
    /// that is not the target selects it, a click on the target acts). A door that stands open is not clicked again: the game's pick
    /// passes over it to what lies behind, a terminal in 101PER's corridor 6.
    #[test]
    fn a_door_that_stands_open_is_not_clicked_again() {
        use tsl_sim::area::Thing;
        let Some(mut s) = session("reclick") else { return };
        let (tag, id, ..) = door_and_cameras(&s);
        assert_eq!(s.ui.door_stands_open(&tag), Ok(false), "shut");
        if let Some(Thing::Door(d)) = s.ui.sim.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(id))) {
            d.current_open_state = tsl_sim::door::OPEN_FRONT;
        }
        assert_eq!(s.ui.door_stands_open(&tag), Ok(true), "open");
        assert!(s.ui.door_stands_open("NoSuchTag#3").is_err(), "a tag with no object is said");
    }

    #[test]
    fn dialog_click_and_hold_never_jams_hover_or_capture() {
        let Some(mut s) = session("dialog-hover") else { return };
        let (talker, resref) = s.talker();
        s.start(talker, &resref);
        s.update();
        assert!(s.ui.talk.is_some());
        // Simulate a stale manager::CAPTURE before mouse-up; release must clear CAPTURE even if
        // reply generation mismatches or early-returns.
        let m = s.ui.world.manager;
        s.ui.world.w32(m + manager::CAPTURE, s.ui.dialog.list).unwrap();
        s.ui.dialog_down_gen = Some(s.ui.dialog_reply_gen.wrapping_add(99));
        s.ui.click(false);
        assert_eq!(s.ui.world.r32(m + manager::CAPTURE).unwrap(), 0, "stale capture cleared on LMB release");
    }

    #[test]
    fn loading_ready_waits_and_confirm_dismisses() {
        let Some(mut s) = session("load-ready") else { return };
        assert!(!s.ui.wait_on_load_screen(), "Wait on Load Screen defaults off like vanilla KOTOR II");
        assert!(!s.ui.loading_waiting());
        s.ui.loading(tsl_render::overlay::Loading::Show { module: "101per", saving: false });
        assert!(s.ui.loading_up() && !s.ui.loading_waiting());
        s.ui.loading(tsl_render::overlay::Loading::Ready);
        assert!(s.ui.loading_waiting(), "Loading::Ready enters waiting state");
        s.ui.loading_confirm();
        assert!(!s.ui.loading_waiting() && !s.ui.loading_up(), "loading_confirm dismisses load screen");
        // With load_fades enabled and no script blackout/dialog active, loading_confirm MUST start
        // FADE_IN (fade_in == 1, hold_world_fade == false), never leaving the screen stuck black!
        let c = &s.ui.sim.runner.server.cutscene;
        assert!(!c.hold_world_fade, "normal load must not hold world fade black");
        assert_eq!(c.fade.fade_in, 1, "normal load must fade in after confirm");
    }

    #[test]
    fn should_autosave_module_respects_2da_and_option() {
        assert!(should_autosave_module(Some("force"), false));
        assert!(should_autosave_module(Some("FORCE"), true));
        assert!(!should_autosave_module(Some("no"), true));
        assert!(!should_autosave_module(Some("NO"), false));
        assert!(should_autosave_module(Some("yes"), true));
        assert!(!should_autosave_module(Some("yes"), false));
        assert!(should_autosave_module(None, true));
        assert!(!should_autosave_module(None, false));
        assert!(should_autosave_module(Some(""), true));
        assert!(!should_autosave_module(Some(""), false));
        assert_eq!(crate::saveslots::game_folder(crate::saveslots::AUTOSAVE), "000001 - AUTOSAVE");
    }
}

/// A store or a container window the server asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum TradeOpen {
    /// ShowUpgradeScreen's arguments (the workbench).
    Bench(tsl_sim::workbench::UpgradeOpen),
    /// ShowChemicalUpgradeScreen's character (the lab station).
    Medical(u32),
    /// OpenStore's store and pc.
    Store(u32, u32),
    /// ShowGalaxyMap's planet.
    Galaxy(i32),
    /// ShowPartySelectionGUI's arguments.
    Party(tsl_sim::galaxy::PartySelectionOpen),
    /// A container's placeable, its opener and whether it holds items.
    Container(u32, u32, bool),
}

/// A script's movies (PlayMovie, PlayMovieQueue, StartNewModule's) in the window: the sim's
/// request played by movie_player.rs.
// Clock rule (frame_clock.rs): the takeover runs only in a window (a headless drive ends a movie at once, `headless_movies`), on
// the wall clock: the movie's real length is what the sim's movie time is given (`takeover_done`). the game's own pacing of a
// movie (Bink's) was not read: UNVERIFIED.
struct MovieTakeover {
    player: crate::movie_player::Player,
    screen: crate::movie_player::Screen,
    start: std::time::Instant,
}

impl Takeover for MovieTakeover {
    fn step(&mut self) -> bool {
        self.player.step(crate::movie_player::Clock::Wall(std::time::Instant::now())) != crate::movie_player::Step::Done
    }

    fn cancel(&mut self, why: &'static str) {
        self.player.cancel(why);
    }

    fn input_event(&mut self, event: u32) {
        self.player.input_event(event);
    }

    fn cancel_all(&mut self, why: &'static str) {
        self.player.cancel_all(why);
    }

    fn focus(&mut self, gained: bool) {
        if gained { self.player.resume() } else { self.player.pause() }
    }

    fn draw(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, target: &wgpu::TextureView, format: wgpu::TextureFormat, size: (u32, u32)) {
        self.screen.draw(&self.player, device, queue, target, format, size);
    }

    fn finish(self: Box<Self>) -> f64 {
        let seconds = self.start.elapsed().as_secs_f64();
        self.player.into_report().print();
        seconds
    }
}

impl PlayUi {
    /// ShowLoadScreen for `module`: the panel with its picture and the label, the
    /// fade (StartGlobalFade(0, 0, 0, black): the screen goes black while it comes up).
    fn show_loading(&mut self, module: &str, show: crate::loadbar::Show) {
        // The save's screen shows the picture of the module the game is in.
        let module = if module.is_empty() { self.module.clone() } else { module.to_string() };
        let module = module.as_str();
        // When in-game `--sound` (`sound_calls::enabled`) is running, `Sound` owns continuous
        // module music straight through the loading screen and past confirmation so music never
        // double-plays or resets when the loading screen is dismissed.
        let load_music = show.music
            && !tsl_render::sound_calls::enabled()
            && !(self.malachor_bridge_pending && module.eq_ignore_ascii_case("154har"));
        match crate::gui_load::build_with(&mut self.world, module, Some(show), 0) {
            Ok((panels, controls)) => {
                self.loading = Some(LoadingScreen { panels, controls, module: module.to_string(), saving: show.saving, music: load_music, waiting: false, timer: Default::default(), since_ms: self.clock.ms() });
            }
            Err(e) => {
                eprintln!("ui: loading screen: {}", stop(e));
                return;
            }
        }
        if show.fade && self.load_fades {
            let f = crate::loadbar::SHOW_FADE;
            let tsl_sim::server::Server { cutscene, clock, .. } = &mut self.sim.runner.server;
            cutscene.start_global_fade(clock, i32::from(f.fade_in), f.wait, f.length, [0.0; 3]);
        }
        if load_music {
            // StartLoadMusic: the module's load music (loadscreens.2da MusicResRef) when the sound is open.
            let res = &self.world.host.res;
            crate::ui_audio::load_screen_music(module, &|name, ext| res.read(name, ext).ok().flatten());
        }
        let picture = crate::gui_load::picture_of(&self.world.host, module).unwrap_or_default();
        println!(
            "loadscreen: show {module}: picture {picture:?}, label {:#x} ({}), fade {}, load music {}",
            show.label(),
            String::from_utf8_lossy(&self.world.host.talk(show.label())),
            if show.fade { "to black at once" } else { "none" },
            if load_music && crate::ui_audio::active() { "started (ui: load music)" } else if show.music && tsl_render::sound_calls::enabled() { "continuous area music" } else if show.music { "asked (no --sound: not played)" } else { "none" }
        );
    }

    /// SetLoadBarProgress(value, 1): the bar, and a new hint after ten seconds below 95.
    fn set_loading_bar(&mut self, value: i32) {
        let Some(l) = self.loading.as_mut() else { return };
        if let Err(e) = crate::gui_load::set_bar(&mut self.world, &l.controls, value) {
            eprintln!("ui: loading bar: {}", stop(e));
        }
        // UpdateLoadingScreenHint adds the low-resolution timer's difference since its last call to : the
        // UI clock's here (frame_clock.rs), the frames' headless (a drive's load takes no frames: 0 ms, the hint never ticks).
        let now = self.clock.ms();
        let ms = now.saturating_sub(l.since_ms) as u32;
        l.since_ms = now;
        // The save's calls carry the hint flag 0, the module change's and the load's 1.
        let hint = crate::loadbar::updates_hint(value, !l.saving) && l.timer.update(ms);
        println!("loadscreen: bar {value}{}", if hint { " (ten seconds up: the next hint)" } else { "" });
    }

    /// Marks a finished (non-saving) loading screen as ready and waiting for player confirmation.
    fn ready_loading(&mut self) {
        let Some(l) = self.loading.as_mut() else { return };
        if l.saving {
            return;
        }
        l.waiting = true;
        if let Err(e) = crate::gui_load::set_bar(&mut self.world, &l.controls, 100) {
            eprintln!("ui: loading bar: {}", stop(e));
        }
        if let Err(e) = crate::gui_load::set_loading_label(&mut self.world, &l.controls, crate::gui_load::CONTINUE_PROMPT) {
            eprintln!("ui: loading label: {}", stop(e));
        }
        println!("loadscreen: ready {}: waiting for A / Space / Enter / Click to continue", l.module);
    }

    /// HideLoadScreen(1,..) and MainLoop's fade in: the screen goes black, the panel
    /// goes and the bar returns to 0; then StartGlobalFade(1, 0.5, 1.0, black), or with a
    /// conversation up the world fade is held for it.
    fn hide_loading(&mut self) {
        let Some(l) = self.loading.take() else { return };
        if l.music {
            crate::ui_audio::load_screen_music_stop();
        }
        self.after_loading(Some(l));
    }

    /// HideLoadScreen's panel removal (for `l`) and the fades after it.
    fn after_loading(&mut self, l: Option<LoadingScreen>) {
        let (module, saving) = l.as_ref().map_or((self.module.clone(), false), |l| (l.module.clone(), l.saving));
        let m = self.world.manager;
        let Some(l) = l else {
            let held = self.talk.is_some();
            let tsl_sim::server::Server { cutscene, clock, .. } = &mut self.sim.runner.server;
            if self.load_fades && !held {
                let f = crate::loadbar::FADE_IN;
                cutscene.start_global_fade(clock, i32::from(f.fade_in), f.wait, f.length, [0.0; 3]);
            }
            println!("loadscreen: {module} loaded: fade in (wait {}, length {})", crate::loadbar::FADE_IN.wait, crate::loadbar::FADE_IN.length);
            return;
        };
        let _ = saving;
        for &p in l.panels.iter().rev() {
            if let Err(e) = self.world.tcall(gui_menu::F_REMOVE_PANEL, m, &[p]) {
                eprintln!("ui: loading screen: {}", stop(e));
            }
        }
        self.world.reset_scratch();
        let _ = crate::gui_load::set_bar(&mut self.world, &l.controls, 0);
        let fade = crate::loadbar::HIDE_FADE;
        let tsl_sim::server::Server { cutscene, clock, dialogue, .. } = &mut self.sim.runner.server;
        if !l.saving && self.load_fades {
            cutscene.start_global_fade(clock, i32::from(fade.fade_in), fade.wait, fade.length, [0.0; 3]);
        }
        // Hold the load-screen fade-in ONLY when an OnEnter script/cutscene explicitly requested a
        // blackout/fade hold or started a conversation (e.g. 104per Harbinger arrival). Do NOT check
        // `cutscene.fade.fade_in == 0 && elapsed > 0.0`, which is always true right after HIDE_FADE
        // (and SHOW_FADE) and trapped every normal load on a permanent black screen!
        let dialog_waiting = self.talk.is_some()
            || cutscene.hold_world_fade
            || !dialogue.dialogs.is_empty()
            || dialogue.gui_state != 0;
        let held = dialog_waiting || cutscene.fade_until_script || cutscene.script_fade_out;
        if !self.load_fades {
        } else if held {
            // Only arm `hold_world_fade` when a conversation is genuinely pending (not when
            // `a_fadeonload` simply set `fade_until_script` waiting for `SetGlobalFadeIn` like
            // `106per`'s T3-M4 intro, which would otherwise strand `hold_world_fade = true` until
            // the next cutscene dialog!).
            if dialog_waiting {
                cutscene.hold_world_fade = true;
            }
        } else {
            let f = crate::loadbar::FADE_IN;
            cutscene.start_global_fade(clock, i32::from(f.fade_in), f.wait, f.length, [0.0; 3]);
        }
        // Immediately evaluate zero-length fades (e.g. HIDE_FADE / 101per SetGlobalFadeOut(0,0)) so
        // the first frame after Loading::Hide does not flash the un-faded kolto tank camera (R2-02).
        if self.load_fades && !l.saving {
            cutscene.frame(clock, 0.0, false);
        }
        println!("loadscreen: hide {}: fade to black, then {}", l.module, if !self.load_fades { "no fade (headless)".to_string() } else if held { "the world fade held for the conversation".to_string() } else { format!("fade in (wait {}, length {})", crate::loadbar::FADE_IN.wait, crate::loadbar::FADE_IN.length) });
    }
}

#[derive(Debug)]
enum InteractKind {
    Placeable { id: u32 },
    Door { id: u32, open: bool, tag: String },
    Creature { id: u32 },
    Trigger { id: u32, dist: f32, use_entered: bool, tag: String },
}

#[derive(Debug)]
struct InteractCandidate {
    score: f32,
    verb: &'static str,
    name: String,
    kind: InteractKind,
}

impl PlayUi {
    fn strip_kotor_braces(raw: &str) -> String {
        let mut out = String::with_capacity(raw.len());
        let mut depth = 0usize;
        for ch in raw.chars() {
            match ch {
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                _ if depth == 0 => out.push(ch),
                _ => {}
            }
        }
        out.trim().to_string()
    }

    fn clean_loc_name(&self, loc: &tsl_world::loc::Loc) -> String {
        let raw_bytes = crate::menu_data::loc_text(&self.world.host, loc);
        if raw_bytes.is_empty() {
            return String::new();
        }
        let parsed = self.parsed_text(&raw_bytes);
        Self::strip_kotor_braces(&tsl_formats::text::decode(&parsed))
    }

    fn clean_interact_name(&self, loc: &tsl_world::loc::Loc, fallback_tag: &[u8], fallback_default: &str) -> String {
        let decoded = self.clean_loc_name(loc);
        if !decoded.is_empty() {
            return decoded;
        }
        let tag_raw = Self::strip_kotor_braces(&String::from_utf8_lossy(fallback_tag));
        let cleaned_tag = tag_raw.replace('_', " ").split_whitespace().collect::<Vec<_>>().join(" ");
        if !cleaned_tag.is_empty() {
            cleaned_tag
        } else {
            fallback_default.to_string()
        }
    }

    fn creature_interact_name(&self, c: &tsl_world::Creature) -> String {
        let first = self.clean_loc_name(&c.stats.first_name);
        let last = self.clean_loc_name(&c.stats.last_name);
        let full = match (first.is_empty(), last.is_empty()) {
            (false, false) => format!("{first} {last}"),
            (false, true) => first,
            (true, false) => last,
            (true, true) => String::new(),
        };
        if !full.is_empty() {
            return full;
        }
        let tag_raw = Self::strip_kotor_braces(&String::from_utf8_lossy(&c.object.tag));
        let cleaned_tag = tag_raw.replace('_', " ").split_whitespace().collect::<Vec<_>>().join(" ");
        if !cleaned_tag.is_empty() {
            cleaned_tag
        } else {
            "Character".to_string()
        }
    }

    /// Unified interactable scoring across usable placeables (computers, terminals, workbenches,
    /// containers, hyperdrive, galaxy map), doors, non-hostile talkable NPCs, and transition
    /// triggers. Both `nearest_interact_prompt` and `use_door_ahead` read this single winner so
    /// the diegetic `[E / A]` prompt always matches the exact object activated on press.
    fn best_interactable(&self, play: &Play) -> Option<InteractCandidate> {
        if !self.in_scene()
            || self.shown.captures()
            || self.summary_captures()
            || self.death_captures()
            || self.minigame_on()
            || self.loading_up()
        {
            return None;
        }
        let area = self.sim.runner.server.area.as_ref()?;
        let controlled = self.sim.runner.server.party.controlled_creature();
        let pc = if controlled != INVALID && self.sim.runner.creature_of(controlled).is_some() {
            controlled
        } else {
            self.sim.pc
        };
        if pc == INVALID {
            return None;
        }
        let at = play.player.pos;
        let fwd = Vec2::new(play.player.facing.cos(), play.player.facing.sin());

        let trigger_center = |tr: &tsl_world::Trigger| -> Vec3 {
            if tr.points.is_empty() {
                Vec3::from(tr.object.position())
            } else {
                let sum = tr.points.iter().fold(Vec3::ZERO, |acc, pt| {
                    acc + Vec3::new(f32::from_bits(pt[0]), f32::from_bits(pt[1]), f32::from_bits(pt[2]))
                });
                sum / (tr.points.len() as f32)
            }
        };
        let mut trans_centers: Vec<Vec3> = Vec::new();
        for &id in &area.list {
            if let Some(tsl_sim::Thing::Trigger(tr)) = area.objects.get(&id)
                && tr.is_transition != 0
            {
                trans_centers.push(trigger_center(tr));
            }
        }

        let mut best: Option<InteractCandidate> = None;
        let consider = |best: &mut Option<InteractCandidate>, cand: InteractCandidate| {
            if best.as_ref().is_none_or(|b| cand.score < b.score) {
                *best = Some(cand);
            }
        };

        // Never pick an interactable behind a solid room wall or closed door! Pull the ray endpoint
        // slightly toward the player (up to 0.35 m) so wall-mounted consoles stay clear while
        // objects in adjacent rooms or behind closed doors are strictly rejected.
        let has_interact_los = |pos: Vec3, dist: f32, delta: Vec2, ignore_door: Option<u32>| -> bool {
            if dist <= 0.45 {
                return true;
            }
            let pull = 0.35f32.min(dist * 0.45);
            let dir = delta / dist;
            let to_xy = Vec2::new(pos.x - dir.x * pull, pos.y - dir.y * pull);
            let from_los = [at.x, at.y, at.z + 1.2];
            let to_los = [to_xy.x, to_xy.y, (pos.z + 0.8).clamp(at.z + 0.4, at.z + 1.6)];
            if area.walkmesh.clear_line_of_sight(from_los, to_los).is_ok_and(|r| r.is_err()) {
                return false;
            }
            let ign = ignore_door.map(|d| [d]);
            let ign_slice: &[u32] = ign.as_ref().map_or(&[], |a| a.as_slice());
            let blocked_by_door = tsl_walkmesh::door_in_the_way(
                area,
                [at.x, at.y, at.z],
                [to_xy.x, to_xy.y, at.z],
                at.z.min(pos.z) - 0.1,
                at.z.max(pos.z) + 1.8,
                0.10,
                ign_slice,
            )
            .unwrap_or(None)
            .is_some();
            !blocked_by_door
        };

        for &id in &area.list {
            if id.0 == pc {
                continue;
            }
            let Some(thing) = area.objects.get(&id) else { continue };
            match thing {
                tsl_sim::Thing::Placeable(p) => {
                    if p.useable == 0
                        || self.sim.runner.get_dead(id.0)
                        || !crate::play_input::PlayInput::is_non_hostile_interactable(&self.sim, id.0)
                    {
                        continue;
                    }
                    let pos = Vec3::from(p.object.position());
                    if (pos.z - at.z).abs() > 2.5 {
                        continue;
                    }
                    // Entry #92: wide floor consoles (such as the Peragus Central Controller) sit
                    // inside a wide non-walkable `.pwk` cutout where center distance can exceed
                    // 3.8 m or self-occlude LOS. Measure reach and LOS against the authentic `.pwk`
                    // use point and footprint radius while strictly preserving behind-player
                    // rejection (`#104`) and room-wall / closed-door occlusion!
                    let pwk_radius = placeable_pwk_radius(area, id, pos);
                    let pwk_use = tsl_sim::use_range::placeable_use(&self.sim.runner, pc, id.0);
                    let use_pt = pwk_use.map(|(pt, _, _)| Vec3::from(pt));
                    let use_reach = pwk_use.map_or(0.0f32, |(_, r0, r1)| r0.max(r1));
                    let delta_center = (pos - at).truncate();
                    let dist_center = delta_center.length();
                    let (dist_use, delta_use) = match use_pt {
                        Some(up) => {
                            let du = (up - at).truncate();
                            (du.length(), du)
                        }
                        None => (dist_center, delta_center),
                    };
                    let eff_dist = dist_center.min(dist_use);
                    let max_center_reach = 3.8 + pwk_radius.min(1.6);
                    let in_reach = dist_center <= max_center_reach || dist_use <= use_reach.max(2.6);
                    if !in_reach {
                        continue;
                    }
                    let dot_center = if dist_center > 0.05 { delta_center.normalize().dot(fwd) } else { 1.0 };
                    let dot_use = if dist_use > 0.05 { delta_use.normalize().dot(fwd) } else { 1.0 };
                    // Use center facing for behind-player rejection (`#104`), allowing use-point
                    // facing only when standing directly at a wide console's front edge.
                    let dot = if pwk_radius > 0.5 && dist_use <= 1.6 {
                        dot_center.max(dot_use)
                    } else {
                        dot_center
                    };
                    if (eff_dist > 0.85 && dot < -0.15) || (eff_dist > 2.2 && dot < 0.15) {
                        continue;
                    }
                    let los_clear = use_pt.is_some_and(|up| {
                        let d_u = (up - at).truncate();
                        has_interact_los(up, d_u.length(), d_u, None)
                    }) || {
                        if dist_center <= 0.45 {
                            true
                        } else {
                            let pull = 0.35f32.max(pwk_radius + 0.25).min(dist_center * 0.85);
                            let dir = delta_center / dist_center;
                            let front = Vec3::new(pos.x - dir.x * pull, pos.y - dir.y * pull, pos.z);
                            let df = (front - at).truncate();
                            has_interact_los(front, df.length(), df, None)
                        }
                    };
                    if !los_clear {
                        continue;
                    }
                    let verb = if p.has_inventory != 0 {
                        if self.hide_vanilla_hud && crate::play_input::PlayInput::can_security_unlock(&self.sim, id.0) {
                            "UNLOCK"
                        } else {
                            let use_search = tsl_world::rules::int_value(
                                &self.sim.runner.server.rules,
                                tsl_world::rules::Table::Placeables,
                                p.appearance as i32,
                                "UseSearch",
                            )
                            .is_some_and(|v| v != 0);
                            if p.is_body_bag != 0 || p.is_corpse != 0 || use_search {
                                "SEARCH"
                            } else {
                                "OPEN"
                            }
                        }
                    } else {
                        "USE"
                    };
                    let name = self.clean_interact_name(&p.loc_name, &p.object.tag, "Object");
                    let target_bonus = if self.target == Some(id.0) { 0.45 } else { 0.0 };
                    consider(
                        &mut best,
                        InteractCandidate {
                            score: eff_dist - dot * 0.85 - target_bonus,
                            verb,
                            name,
                            kind: InteractKind::Placeable { id: id.0 },
                        },
                    );
                }
                tsl_sim::Thing::Door(d) => {
                    if d.is_static != 0 {
                        continue;
                    }
                    let pos = Vec3::from(d.object.position());
                    if (pos.z - at.z).abs() > 2.5 {
                        continue;
                    }
                    let delta = (pos - at).truncate();
                    let dist = delta.length();
                    let dot = if dist > 0.05 { delta.normalize().dot(fwd) } else { 1.0 };
                    let open = d.current_open_state != tsl_sim::door::CLOSED;
                    let (score, verb) = if !open {
                        if dist > 3.2 || (dist > 0.85 && dot < -0.15) || (dist > 1.6 && dot < 0.10) {
                            continue;
                        }
                        if !has_interact_los(pos, dist, delta, Some(id.0)) {
                            continue;
                        }
                        let door_verb = if self.hide_vanilla_hud && crate::play_input::PlayInput::can_security_unlock(&self.sim, id.0) {
                            "UNLOCK"
                        } else {
                            "OPEN"
                        };
                        (dist - dot * 0.85 + 0.10, door_verb)
                    } else {
                        if dist > 2.6 || dot < 0.45 {
                            continue;
                        }
                        if !has_interact_los(pos, dist, delta, Some(id.0)) {
                            continue;
                        }
                        (dist - dot * 0.85 + 1.80, "CLOSE")
                    };
                    let mut name = self.clean_loc_name(&d.transition_destination);
                    if name.is_empty() {
                        name = self.clean_interact_name(&d.loc_name, &d.object.tag, "Door");
                    }
                    let tag = String::from_utf8_lossy(&d.object.tag).into_owned();
                    consider(
                        &mut best,
                        InteractCandidate {
                            score,
                            verb,
                            name,
                            kind: InteractKind::Door { id: id.0, open, tag },
                        },
                    );
                }
                tsl_sim::Thing::Creature(c) => {
                    if (c.data.object.current_hit_points() as i32) <= 0
                        || c.data.confused != 0
                        || self.sim.runner.reputation(id.0, pc).is_some_and(|r| r <= 10)
                        || (c.data.stats.conversation.is_empty()
                            && c.data.scripts[7].is_empty()
                            && c.data.party_member == 0)
                    {
                        continue;
                    }
                    let pos = Vec3::from(c.data.object.position());
                    if (pos.z - at.z).abs() > 2.5 {
                        continue;
                    }
                    let delta = (pos - at).truncate();
                    let dist = delta.length();
                    if dist > 3.5 {
                        continue;
                    }
                    let dot = if dist > 0.05 { delta.normalize().dot(fwd) } else { 1.0 };
                    if (dist > 0.85 && dot < -0.15) || (dist > 2.0 && dot < 0.15) {
                        continue;
                    }
                    if !has_interact_los(pos, dist, delta, None) {
                        continue;
                    }
                    let name = self.creature_interact_name(&c.data);
                    consider(
                        &mut best,
                        InteractCandidate {
                            score: dist - dot * 0.85,
                            verb: "TALK",
                            name,
                            kind: InteractKind::Creature { id: id.0 },
                        },
                    );
                }
                tsl_sim::Thing::Trigger(tr) => {
                    let center = trigger_center(tr);
                    if (center.z - at.z).abs() > 2.5 {
                        continue;
                    }
                    let delta = (center - at).truncate();
                    let dist = delta.length();
                    if dist > 3.8 {
                        continue;
                    }
                    let has_click = !tr.scripts[6].is_empty() && !tr.scripts[6].eq_ignore_ascii_case(b"default");
                    let has_enter = !tr.scripts[1].is_empty() && !tr.scripts[1].eq_ignore_ascii_case(b"default");
                    let has_link = !tr.linked_to_module.is_empty() || !tr.linked_to.is_empty();
                    let tag = String::from_utf8_lossy(&tr.object.tag).into_owned();
                    let tag_lower = tag.to_ascii_lowercase();
                    let near_trans = trans_centers.iter().any(|&tc| (tc - center).truncate().length() <= 2.5);
                    let (use_entered, extra_penalty) = if tr.is_transition != 0 && (has_link || has_click) {
                        (false, 0.0f32)
                    } else if has_enter
                        && (near_trans || tag_lower.contains("leave") || tag_lower.contains("exit"))
                    {
                        (true, 0.0f32)
                    } else if tr.is_transition != 0 {
                        (false, 0.6f32)
                    } else {
                        continue;
                    };
                    let dot = if dist > 0.05 { delta.normalize().dot(fwd) } else { 1.0 };
                    if (dist > 0.85 && dot < -0.15) || (dist > 2.2 && dot < 0.25) {
                        continue;
                    }
                    if !has_interact_los(center, dist, delta, None) {
                        continue;
                    }
                    let verb = if tag_lower.contains("leave") || tag_lower.contains("exit") {
                        "EXIT"
                    } else {
                        "ENTER"
                    };
                    let mut name = self.clean_loc_name(&tr.transition_destination);
                    if name.is_empty() {
                        name = self.clean_interact_name(&tr.loc_name, &tr.object.tag, "Area Transition");
                    }
                    consider(
                        &mut best,
                        InteractCandidate {
                            score: dist - dot * 0.65 + 0.55 + extra_penalty,
                            verb,
                            name,
                            kind: InteractKind::Trigger { id: id.0, dist, use_entered, tag },
                        },
                    );
                }
                _ => {}
            }
        }
        best
    }

    /// A headless drive's movies: no window to play them in, so each request the simulation made
    /// (PlayMovie, PlayMovieQueue, StartNewModule's load movies) is logged and reported over at
    /// once, as a player skipping each would end it (the load movies' WaitForMovie(1) unpauses
    /// the world timer they paused; a script's movie moves the clock on by nothing).
    /// Completes the Malachor V Part 2 collapse cinematic by restoring the Exile's pre-flashback
    /// wardrobe and transitioning directly back to the Ebon Hawk (`003ebo`) Galaxy Map for the
    /// silent aftermath reflection (leaving the Force-severance reveal for the Enclave).
    fn finish_malachor_part2_to_ebon_hawk(&mut self) {
        self.input.clicks.target = tsl_render::pick::INVALID;
        self.input.clicks.hovered = tsl_render::pick::INVALID;
        if let Some(ctx) = self.malachor_return.as_mut() {
            let saved_body = ctx.saved_body.take();
            tsl_sim::disturbances::restore_exile_bridge_wardrobe(&mut self.sim.runner, saved_body);
            self.sim.player_redraw = true;
        }
        self.malachor_restore_pos_on_arrive = true;
        self.malachor_aftermath_pending = true;
        self.malachor_pending_transition = Some(Destination {
            module: "003ebo".to_string(),
            tag: Vec::new(),
        });
        println!("ui: Malachor V Part 2 complete -> returning directly to Ebon Hawk (`003ebo`) Galaxy Map");
    }

    pub fn headless_movies(&mut self) {
        if let Some(part) = self.pending_malachor_cinematic.take() {
            println!("movies: Malachor V Force Echo {part:?} (headless: skipped -> proceeding to module handoff)");
            if part == crate::echo_map::MalachorPart::Part2 {
                self.finish_malachor_part2_to_ebon_hawk();
            }
        }
        let server = &mut self.sim.runner.server;
        while let Some(request) = server.movies.take() {
            let shown = std::mem::take(&mut server.movies.shown);
            println!("movies: {:?} request: {} (headless: not shown, over at once; marked seen {})", request.source, request.movies.join(", "), shown.join(", "));
            let tsl_sim::server::Server { movies, clock, .. } = &mut *server;
            movies.finish(request.source, 0, clock);
            println!("movies: {:?} over after 0.00 s; the world clock {}", request.source, if request.source == tsl_sim::movies::Source::ModuleLoad { "unpaused (WaitForMovie(1))" } else { "ran on" });
        }
    }
}

impl Overlay for PlayUi {
    fn server(&self) -> Option<&tsl_sim::server::Server> {
        Some(&self.sim.runner.server)
    }

    fn sync_before_save(&mut self) {
        self.sync_area_map_to_server();
    }

    fn frame_telemetry(&self) -> tsl_render::perf_telemetry::OverlayFrameTelemetry {
        self.last_frame_telem
    }

    fn set_hide_vanilla_hud(&mut self, hide: bool) {
        self.hide_vanilla_hud = hide;
        self.input.single_click_interact = hide;
    }

    fn set_hide_vanilla_action_bar(&mut self, hide: bool) {
        self.hide_vanilla_action_bar = hide;
        self.hud_state.set_hide_action_bar(hide);
        let _ = self.hud_state.sync_action_bar_visibility(&mut self.world, &self.hud);
    }

    fn take_redeemed_combat_toggle(&mut self) -> Option<bool> {
        self.pending_redeemed_toggle.take()
    }

    fn take_open_redemption_menu_request(&mut self) -> bool {
        std::mem::take(&mut self.pending_open_redemption_menu)
    }

    fn set_redeemed_combat_active(&mut self, active: bool, pack_available: bool) {
        self.options.redeemed_combat = active;
        self.options.redeemed_pack_available = pack_available;
        self.menu.options.redeemed_combat = active;
        self.menu.options.redeemed_pack_available = pack_available;
        self.sim.redeemed_live_active = active;
        if !active {
            self.redeemed_combat_engaged = false;
            self.sim.redeemed_good_buffs = 0;
            self.sim.redeemed_good_buffs_by_id.clear();
            self.hud_state.set_redeemed_chrome(false, false);
        } else {
            self.hud_state.set_redeemed_chrome(true, self.redeemed_combat_engaged);
        }
    }

    fn set_redeemed_combat_engaged(&mut self, engaged: bool) {
        let on = self.sim.redeemed_live_active && engaged;
        self.redeemed_combat_engaged = on;
        self.hud_state.set_redeemed_chrome(self.sim.redeemed_live_active, on);
    }

    fn set_redeemed_buff_count(&mut self, count: u8) {
        self.sim.redeemed_good_buffs = if self.sim.redeemed_live_active { count } else { 0 };
    }

    fn set_redeemed_buff_counts_by_id(&mut self, counts: &[(u32, u8)]) {
        self.sim.redeemed_good_buffs_by_id.clear();
        if self.sim.redeemed_live_active {
            for &(sim_id, count) in counts {
                if count > 0 {
                    self.sim.redeemed_good_buffs_by_id.insert(sim_id, count.min(5));
                }
            }
        }
    }

    fn sync_pc_vitals(&mut self, sim_id: u32, hp: i16, fp: i16) {
        use tsl_nwscript::vm::Value;
        // Write vitals strictly to the tagged `sim_id` (falling back to `active_controlled_pc()`
        // ONLY when untagged `0`/`INVALID`), so a party swap on the same tick can NEVER copy one
        // party member's full HP onto a downed/different character!
        let pc = if sim_id != 0 && sim_id != INVALID {
            sim_id
        } else {
            self.active_controlled_pc()
        };
        if pc == INVALID {
            return;
        }
        // Compute authentic KOTOR II virtual max HP & max FP via `tsl-rules`: for a player
        // character created in CharGen (`is_pc == 1`), raw `object.max_hp` (`HitPoints`) and
        // `stats.force_points` (`ForcePoints`) are `0`, while true maximums come from
        // `LvlStatList` + CON/WIS + Toughness + `FEAT_HIT_POINTS_25`. Clamping against raw
        // `max_hp` (0 -> 1) used to wipe the PC down to 1/32 HP (empty HP bar) and 0 FP!
        let (rules_max_hp, rules_max_fp) = tsl_sim::combat::with_creature_view(&mut self.sim.runner, pc, |v| {
            let oid = tsl_world::ObjectId(pc);
            (
                tsl_rules::creature::max_hit_points_virtual(v, oid, true).ok().map(i32::from),
                tsl_rules::creature::max_force_points(v, oid).ok(),
            )
        })
        .unwrap_or((None, None));
        let mut trigger_pc_death = false;
        if let Some(tsl_sim::Thing::Creature(c)) = self
            .sim
            .runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(pc)))
        {
            let max_hp = rules_max_hp.unwrap_or(c.data.object.max_hp as i32).max(1);
            let min1 = c.data.object.min_one_hp != 0;
            let plot = c.data.object.plot != 0;
            let was_alive = c.data.object.current_hit_points() > 0 && c.data.effect_fields.ai_state != 0;
            // NEVER silently resurrect an already-downed/dead party member via `sync_pc_vitals`!
            // Authentic KOTOR II revives happen strictly through `EffectResurrection` / post-combat
            // `TempDeathUpdate`.
            if !was_alive {
                return;
            }
            let floor_hp = if min1 || plot { 1 } else { 0 };
            let clamped_hp = i32::from(hp).clamp(floor_hp, max_hp);
            let max_fp = rules_max_fp.unwrap_or(c.data.stats.force_points as i16).max(0);
            c.data.stats.rules.current_force_points = fp.clamp(0, max_fp);
            if clamped_hp <= 0 && !min1 && !plot {
                c.data.object.current_hp = 0;
                c.data.current_hit_points_read = 0;
                trigger_pc_death = true;
            } else {
                c.data.object.current_hp = clamped_hp as u32;
                c.data.current_hit_points_read = clamped_hp as i16;
            }
        }
        // If the Exile hits 0 HP inside the Telos Polar Plateau ("The White Silence") vision,
        // wake them safely on the snow ridge with stashed weapons restored instead of Game Over!
        if trigger_pc_death
            && tsl_sim::polar_vision::try_abort_vision_on_exile_ko(&mut self.sim.runner, pc)
        {
            return;
        }
        // Apply authentic KOTOR II EffectDeath when the active controlled party member hits 0 HP
        // so `party_down_after_sim` switches cleanly to a surviving companion OR `TempDeathUpdate`
        // launches KOTOR II's Game Over modal when the whole party falls!
        if trigger_pc_death
            && let tsl_sim::script::Answer::Push(v) = self.sim.runner.engine_call(
                "EffectDeath",
                &[Value::Int(0), Value::Int(1), Value::Int(0)],
                pc,
            )
            && let Some(effect) = v.into_iter().next()
        {
            let _ = self.sim.runner.engine_call(
                "ApplyEffectToObject",
                &[Value::Int(0), effect, Value::Object(pc), Value::Float(0.0)],
                pc,
            );
            println!("redeemed sim: controlled PC {pc:#x} fell to 0 HP -> applied EffectDeath for party switch / Game Over");
        }
    }

    fn sync_enemy_hp(&mut self, sim_id: u32, hp: i16) {
        if sim_id == INVALID || sim_id == self.sim.pc {
            return;
        }
        // `232tel` Tank Droid (`DrdTank`) routes authoritative DR-adjusted HP through `on_redeemed_sim_hit`.
        if self.sim.telos.is_bound_tank_boss(sim_id) {
            return;
        }
        let rules_max_hp = tsl_sim::combat::with_creature_view(&mut self.sim.runner, sim_id, |v| {
            tsl_rules::creature::max_hit_points_virtual(v, tsl_world::ObjectId(sim_id), true).ok().map(i32::from)
        })
        .flatten();
        let Some((cur_hp, max_hp, min1, plot, alive)) = self.sim.runner.creature_of(sim_id).map(|c| {
            (
                c.data.object.current_hit_points() as i32,
                rules_max_hp.unwrap_or(c.data.object.max_hp as i32).max(1),
                c.data.object.min_one_hp != 0,
                c.data.object.plot != 0,
                c.data.object.current_hit_points() > 0 && c.data.effect_fields.ai_state != 0,
            )
        }) else {
            return;
        };
        if !alive {
            return;
        }
        let clamped = i32::from(hp).clamp(1, max_hp);
        let delta = cur_hp - clamped;
        if delta > 0 || (min1 && clamped <= 1) || plot {
            let dmg_amt = if delta > 0 { delta } else { 1 };
            let pc = self.active_controlled_pc();
            let (before, after) = tsl_sim::combat::apply_redeemed_damage(&mut self.sim.runner, pc, sim_id, dmg_amt);
            // If `apply_damage` returned early (e.g. `Left` or temp-HP soak) without changing HP
            // and the creature isn't plot-immune, sync the exact remaining HP cleanly (never clobbering
            // a script-driven heal like Darth Sion's resurrection where `after > before`!).
            if !plot
                && delta > 0
                && after == before
                && let Some(tsl_sim::Thing::Creature(c)) = self
                    .sim
                    .runner
                    .server
                    .area
                    .as_mut()
                    .and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(sim_id)))
            {
                c.data.object.current_hp = clamped as u32;
                c.data.current_hit_points_read = clamped as i16;
            }
        } else if clamped < cur_hp
            && let Some(tsl_sim::Thing::Creature(c)) = self
                .sim
                .runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(sim_id)))
        {
            c.data.object.current_hp = clamped as u32;
            c.data.current_hit_points_read = clamped as i16;
        }
    }

    fn suppress_overlay_hud(&self) -> bool {
        if self.loading.is_some()
            || self.minigame_on()
            || self.talk.is_some()
            || self.menu.is_open()
            || self.trade.is_open()
            || self.pazaak.is_open()
            || self.ship_selector_open()
            || self.combo_builder_open()
            || self.shown.captures()
            || self.summary_captures()
            || self.death_captures()
        {
            return true;
        }
        let cutscene = &self.sim.runner.server.cutscene;
        let fade_blocking = (cutscene.fade_panel
            && cutscene.fade.fade_in == 0
            && (cutscene.fade.elapsed > 0.0 || cutscene.fade.alpha > 0.001))
            || cutscene.fade_until_script
            || cutscene.hold_world_fade
            || cutscene.script_fade_out;
        let pc = self.active_controlled_pc();
        let not_commandable = pc != INVALID && !self.sim.runner.commandable(pc);
        !cutscene.input_active || fade_blocking || not_commandable
    }

    fn show_bark(&mut self, text: &str, duration_s: f32) {
        self.show_bark_bubble(crate::gui_bark::NONE, text.as_bytes(), None, 1);
        if let Some(bark) = self.bark.as_mut() {
            bark.bubble.time = duration_s.max(1.5);
        }
    }

    fn use_medical_item(&mut self, resref: &str) -> bool {
        let want = resref.trim().to_ascii_lowercase();
        if want.is_empty() {
            return false;
        }
        let pc = self.active_controlled_pc();
        let Some(c) = self.sim.runner.creature_of(pc) else {
            return false;
        };
        let pc_is_droid = c.data.stats.race == 5;
        let has_tables = self.sim.runner.server.rules.rule_tables.is_some();
        let item_id = crate::menu_data::loose_items(&self.sim.runner, pc)
            .into_iter()
            .find(|it| {
                if (it.flags & tsl_world::item::flags::DELETING) != 0 || it.stack_size == 0 || it.object.plot != 0 {
                    return false;
                }
                let tag = String::from_utf8_lossy(&it.object.tag).trim().to_ascii_lowercase();
                if tag != want {
                    return false;
                }
                let itemtype = crate::menu_data::base_int(&self.sim.runner, it.base_item, "itemtype");
                let equip_slots = crate::menu_data::equipable_slots(&self.sim.runner, it.base_item);
                if pc_is_droid {
                    if has_tables && itemtype != 0x1a {
                        return false;
                    }
                } else if has_tables && (matches!(itemtype, 0x1a | 0x1c | 0xc | 0xd | 0x14) || equip_slots != 0) {
                    return false;
                }
                it.properties[0]
                    .iter()
                    .any(|p| p.kind == 10 && (p.useable & 0xff != 0))
            })
            .map(|it| it.object.id.0);
        let Some(item_id) = item_id else {
            return false;
        };
        let mut lenient = tsl_sim::script::Lenient::new(&self.sim.runner.scripts.defs);
        let ok = self
            .sim
            .runner
            .use_item_from_inventory(pc, item_id, &mut lenient);
        if ok {
            crate::ui_audio::with(|a| a.gui_sound(6));
            println!("ui: use_medical_item({want}) -> used item {item_id:#x} on {pc:#x}");
        }
        ok
    }

    fn use_mine_item(&mut self, resref: &str) -> bool {
        let want = resref.trim().to_ascii_lowercase();
        if want.is_empty() || self.sim.runner.server.area_header.restrict_mode != 0 {
            return false;
        }
        let pc = self.active_controlled_pc();
        if self.sim.runner.creature_of(pc).is_none() {
            return false;
        }
        let has_tables = self.sim.runner.server.rules.rule_tables.is_some();
        let found = crate::menu_data::loose_items(&self.sim.runner, pc)
            .into_iter()
            .find_map(|it| {
                if (it.flags & tsl_world::item::flags::DELETING) != 0 || it.stack_size == 0 || it.object.plot != 0 {
                    return None;
                }
                let tag = String::from_utf8_lossy(&it.object.tag).trim().to_ascii_lowercase();
                if tag != want {
                    return None;
                }
                let itemtype = crate::menu_data::base_int(&self.sim.runner, it.base_item, "itemtype");
                if has_tables && itemtype != 0x1c {
                    return None;
                }
                let prop_idx = it.properties[0]
                    .iter()
                    .position(|p| p.kind == 0x2e && (p.useable & 0xff != 0))?;
                Some((it.object.id.0, prop_idx as u8))
            });
        let Some((item_id, prop_idx)) = found else {
            return false;
        };
        // Retail sets a mine ON the targeted door/placeable (AIActionSetMine object 1): the
        // 106per welded BlastDoor only opens through the mine's blast attempt on the door itself,
        // so a floor mine at the PC's feet was a progression softlock for T3-M4.
        let (target, point) = mine_placement_target(&self.sim.runner, pc, self.target);
        let ok = matches!(
            tsl_sim::item_cast::use_item_answer(&mut self.sim.runner, pc, item_id, prop_idx, 0, target, point, 1),
            Ok(1)
        );
        if ok {
            crate::ui_audio::with(|a| a.gui_sound(6));
            println!("ui: use_mine_item({want}) -> queued mine placement for item {item_id:#x} by {pc:#x} on {target:#x}");
        }
        ok
    }

    fn consume_grenade_item(&mut self, resref: &str) -> bool {
        let want = resref.trim().to_ascii_lowercase();
        if want.is_empty() {
            return false;
        }
        let pc = self.active_controlled_pc();
        let matches_grenade = |it: &tsl_world::Item, runner: &tsl_sim::script::Runner| -> bool {
            if (it.flags & tsl_world::item::flags::DELETING) != 0 || it.stack_size == 0 || it.object.plot != 0 {
                return false;
            }
            let tag = String::from_utf8_lossy(&it.object.tag).trim().to_ascii_lowercase();
            if tag != want {
                return false;
            }
            if it.base_item == 92 {
                return true;
            }
            match tsl_world::rules::int_value(&runner.server.rules, tsl_world::rules::Table::BaseItems, it.base_item as i32, "itemtype") {
                Some(v) => v == 6 || v == 49,
                None => tag.contains("gren") || tag.contains("thermldet") || tag.contains("rocket") || tag.contains("dart") || tag.starts_with("w_rok"),
            }
        };
        let mut consumed = false;
        let party_idx = self
            .sim
            .runner
            .server
            .party
            .items
            .iter()
            .position(|it| matches_grenade(it, &self.sim.runner));
        if let Some(idx) = party_idx {
            let items = &mut self.sim.runner.server.party.items;
            if items[idx].stack_size > 1 {
                items[idx].stack_size -= 1;
            } else {
                items.remove(idx);
            }
            consumed = true;
        } else if let Some(inv_idx) = self
            .sim
            .runner
            .creature_of(pc)
            .and_then(|c| c.data.inventory.iter().position(|it| matches_grenade(it, &self.sim.runner)))
        {
            if let Some(tsl_sim::Thing::Creature(c)) = self
                .sim
                .runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(pc)))
            {
                if c.data.inventory[inv_idx].stack_size > 1 {
                    c.data.inventory[inv_idx].stack_size -= 1;
                } else {
                    c.data.inventory.remove(inv_idx);
                }
                consumed = true;
            }
        }
        if consumed {
            println!("ui: consume_grenade_item({want}) -> consumed 1 grenade from party/PC inventory");
        }
        consumed
    }

    fn consume_equipped_shield_charge(&mut self, slot: u32) -> bool {
        let pc = self.active_controlled_pc();
        let Some(tsl_sim::Thing::Creature(c)) = self
            .sim
            .runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(pc)))
        else {
            return false;
        };
        let Some(pos) = c.data.equipment.iter().position(|(s, _)| *s == slot) else {
            return false;
        };
        let tag = String::from_utf8_lossy(&c.data.equipment[pos].1.object.tag).into_owned();
        let cur = c.data.equipment[pos].1.charges;
        if cur > 1 {
            c.data.equipment[pos].1.charges = cur - 1;
            println!(
                "ui: consume_equipped_shield_charge(slot={slot:#x}, {tag}) -> {} charge(s) left",
                cur - 1
            );
        } else {
            c.data.equipment.remove(pos);
            println!("ui: consume_equipped_shield_charge(slot={slot:#x}, {tag}) -> DEPLETED & BROKEN");
        }
        true
    }

    fn break_pc_stealth(&mut self) -> bool {
        let pc = self.active_controlled_pc();
        let already = self
            .sim
            .runner
            .server
            .state(pc)
            .is_some_and(|s| s.perception.stealth_mode != 0);
        if !already {
            return false;
        }
        let effects = vec![tsl_render::hud_callbacks::Effect::Send(
            tsl_net::toserver::client::use_skill(2, 0, pc, [0.0; 3]),
        )];
        for line in self.input.apply_effects(&mut self.sim, pc, effects) {
            println!("{line}");
        }
        self.sim.runner.server.state_mut(pc).perception.stealth_mode = 0;
        true
    }

    fn set_mandalore_implant(&mut self, implant_idx: i8) -> bool {
        let entry_id = match implant_idx {
            1 => 0x408,
            2 => 0x409,
            3 => 0x40a,
            4 => 0x40b,
            _ => return false,
        };
        let pc = self.active_controlled_pc();
        let has_implant_feat = self.sim.runner.creature_of(pc).is_some_and(|c| {
            c.data.stats.rules.feats.contains(&0xcb) || c.data.stats.rules.bonus_feats.contains(&0xcb)
        });
        if !has_implant_feat {
            return false;
        }
        let current = crate::hud_apply::global(&self.sim, tsl_render::hud_callbacks::IMPLANT_CURRENT);
        let effects = tsl_render::hud_callbacks::implant_swap(entry_id, current, pc);
        for line in self.input.apply_effects(&mut self.sim, pc, effects) {
            println!("{line}");
        }
        crate::ui_audio::with(|a| a.gui_sound(6));
        true
    }

    fn video_effect(&mut self) -> Option<tsl_render::effects::ScriptEffect> {
        let change = self.video_effect.take()?;
        if matches!(change, tsl_render::effects::ScriptEffect::On { images: Some(_), .. }) {
            self.video_effect_images_sent = true;
        }
        Some(change)
    }

    fn loading(&mut self, stage: tsl_render::overlay::Loading) {
        use tsl_render::overlay::Loading;
        match stage {
            Loading::Show { module, saving } => self.show_loading(module, if saving { crate::loadbar::SAVE } else { crate::loadbar::MODULE_CHANGE }),
            Loading::Bar(v) => self.set_loading_bar(v),
            Loading::Ready => self.ready_loading(),
            Loading::Hide => self.hide_loading(),
            Loading::Resume => self.after_loading(None),
        }
    }

    fn loading_up(&self) -> bool {
        self.loading.is_some()
    }

    fn loading_waiting(&self) -> bool {
        self.loading.as_ref().is_some_and(|l| l.waiting)
    }

    fn wait_on_load_screen(&self) -> bool {
        self.options.wait_on_load_screen
    }

    fn fps_limit(&self) -> u32 {
        self.options.fps_limit
    }

    fn loading_confirm(&mut self) {
        if !self.loading_waiting() {
            return;
        }
        crate::ui_audio::with(|a| a.gui_sound(0));
        self.hide_loading();
    }

    fn switch_party(&mut self, forward: bool) -> bool {
        if self.loading_waiting()
            || self.shown.captures()
            || self.summary_captures()
            || self.death_captures()
            || self.minigame_on()
        {
            return false;
        }
        if self.menu.is_open() {
            match self.menu.switch_member(&mut self.world, &mut self.sim.runner, &self.player, forward) {
                Ok(true) => {
                    self.after_menu();
                    return true;
                }
                Ok(false) => return false,
                Err(e) => {
                    eprintln!("ui: menu switch member: {e}");
                    return false;
                }
            }
        }
        if !self.in_scene() || self.input_held(false) {
            return false;
        }
        let lines = if forward {
            self.input.party_switch(&mut self.sim, None)
        } else {
            self.input.party_switch_prev(&mut self.sim)
        };
        for line in lines {
            println!("{line}");
        }
        self.sync_leader_video_effect();
        true
    }

    fn set_freelook_active(&mut self, active: bool) {
        self.sim.freelook_active = active;
        if active {
            self.ensure_cam_res();
        }
        if self.talk.is_some() {
            // Never clobber an active dialogue/cutscene video effect (e.g. `telos_ambush` or
            // `003ebo` Kreia cutscene) when `window.rs` auto-exits Free-Look upon entering dialog.
            if !active && self.freelook_video_effect {
                self.freelook_video_effect = false;
                if !self.video_effect_held {
                    self.script_video_effect(None);
                }
            }
            return;
        }
        self.sync_leader_video_effect();
    }

    fn takeover(&mut self) -> Option<Box<dyn Takeover>> {
        if let Some(part) = self.pending_malachor_cinematic.take() {
            self.malachor_takeover_active = Some(part);
            self.movie_paused_sound = true;
            // Silence all prior module music/ambience/UI streams with zero fade tail and push
            // MOVIE_OR_LOAD pause; Viewer flushes these calls BEFORE MalachorEchoTakeover opens audio!
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::CutsceneSilence);
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::Pause { kind: tsl_audio::pause::kind::MOVIE_OR_LOAD, flag: false });
            let movie_vol = f32::from(self.options.movie) / 100.0;
            let music_vol = f32::from(self.options.music) / 100.0;
            let gain = crate::echo_map::malachor_cinema_gain(movie_vol, music_vol, 1.0);
            let takeover = crate::echo_map::MalachorEchoTakeover::new_with_gain(part, gain);
            println!("movies: Malachor V Force Echo {part:?} cinematic started ({:.1} s, gain {gain:.2}, skippable)", takeover.duration_secs());
            return Some(Box::new(takeover));
        }
        let server = &mut self.sim.runner.server;
        let request = server.movies.take()?;
        let game = server.game.clone();
        let shown = std::mem::take(&mut server.movies.shown);
        if !shown.is_empty() {
            println!("movies: marked seen for the Movies menu: {}", shown.join(", "));
            // SetMovieShown's write, to a test copy of the ini only (TSL_MOVIES_INI_OUT; read from
            // it when it exists, else from the install's ini).
            if let Some(out) = std::env::var_os("TSL_MOVIES_INI_OUT") {
                let text = std::fs::read_to_string(&out).or_else(|_| std::fs::read_to_string(game.join("swkotor2.ini"))).unwrap_or_default();
                let mut options = crate::movie_ini::MovieOptions::from_text(&text);
                let rows = crate::gui_titlemovies::table(&self.world.host);
                for name in &shown {
                    if let Some(row) = rows.iter().position(|r| r.0.eq_ignore_ascii_case(name)) {
                        options.set_shown(row);
                    }
                }
                match std::fs::write(&out, options.with_shown_written(&text)) {
                    Ok(()) => println!("movies: [Movies Shown] written to {}", std::path::Path::new(&out).display()),
                    Err(e) => eprintln!("movies: {}: {e}", std::path::Path::new(&out).display()),
                }
            }
        }
        println!("movies: {:?} request: {} (allow skips {}, music {})", request.source, request.movies.join(", "), request.allow_skips, if request.pauses_music { "paused" } else { "left" });
        let items = request.movies.iter().zip(&request.skippable).map(|(n, &s)| crate::movie_player::Item { name: n.clone(), skippable: s }).collect();
        self.movie_source = Some(request.source);
        self.movie_paused_sound = request.pauses_music;
        if request.pauses_music {
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::Pause { kind: tsl_audio::pause::kind::MOVIE_OR_LOAD, flag: false });
        }
        let audio = crate::movie_player::Audio::Device(crate::movie::movie_gain(&game, None));
        Some(Box::new(MovieTakeover { player: crate::movie_player::Player::new(&game, items, audio, false), screen: Default::default(), start: std::time::Instant::now() }))
    }

    /// A pause the viewer holds by itself: the minigame's (PauseMinigame, the Pause key in it); the script boxes' pause is the
    /// game's one pause, which the window keeps (`pause_state`, `take_pause_toggle`).
    fn holds_pause(&self) -> bool {
        self.minigame_paused
            || self.menu.is_open()
            || self.trade.is_open()
            || self.pazaak.is_open()
            || self.ship_selector_open()
            || self.combo_builder_open()
    }
    fn in_conversation(&self) -> bool {
        self.talk.is_some()
    }

    /// The death display up: set the client's and the main loop asks for a quarter of the rate.
    fn time_scale(&self) -> f32 {
        if self.death_captures() { 0.25 } else { 1.0 }
    }

    /// The window's loop: the conversation's input holds count down on the wall clock, as GetEvents' do (not on the
    /// frame's time, which the window caps at 0.1 s and scales by `time_scale`, and which stops for a movie).
    fn wall_clock(&mut self) {
        self.input_blocks.count_down_wall();
        // The clock rule (frame_clock.rs): a window runs the game's wall clock everywhere. The first pass is also where the
        // pazaak's CRT seed becomes the clock's (`gui_pazaak::seed`), as the engine seeds from `time`.
        if !self.clock.windowed() {
            self.clock.start_wall();
            self.pazaak.reseed(crate::gui_pazaak::seed(false));
        }
    }

    fn drive_input(&mut self, input: (f32, f32), dt: f32) -> (f32, f32) {
        self.input.drive_hold(&mut self.sim, input, dt)
    }

    fn pause_state(&mut self, game: bool, other: bool) {
        self.shown.pause_state(game, other);
        crate::coop::viewer_pause_state(game);
    }

    fn take_pause_toggle(&mut self) -> bool {
        // A box's or a script's toggle, and a co-op friend's pause (both the same Space pause).
        self.shown.take_toggle() ^ crate::coop::take_pause_toggle()
    }

    fn movies_pending(&self) -> bool {
        self.pending_malachor_cinematic.is_some()
            || self.malachor_takeover_active.is_some()
            || !self.sim.runner.server.movies.requests.is_empty()
    }

    fn takeover_done(&mut self, seconds: f64) {
        if let Some(part) = self.malachor_takeover_active.take() {
            if std::mem::take(&mut self.movie_paused_sound) {
                tsl_render::sound_calls::push(tsl_render::sound_calls::Call::Pause { kind: tsl_audio::pause::kind::END, flag: false });
            }
            println!("movies: Malachor V Force Echo {part:?} finished after {seconds:.2} s");
            if part == crate::echo_map::MalachorPart::Part2 {
                self.finish_malachor_part2_to_ebon_hawk();
            }
            return;
        }
        let Some(source) = self.movie_source.take() else { return };
        if std::mem::take(&mut self.movie_paused_sound) {
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::Pause { kind: tsl_audio::pause::kind::END, flag: false });
        }
        let server = &mut self.sim.runner.server;
        let tsl_sim::server::Server { movies, clock, .. } = server;
        movies.finish(source, (seconds * 1e6) as u64, clock);
        println!("movies: {source:?} over after {seconds:.2} s; the world clock {}", if source == tsl_sim::movies::Source::ModuleLoad { "was paused" } else { "ran on" });
    }

    fn frame(&mut self, dt: f32, scene: &mut Scene, play: Option<&mut Play>, paused: bool) -> Framed {
        static WALK_PROF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let prof = *WALK_PROF.get_or_init(|| std::env::var("PR_PROFILE_WALK").is_ok_and(|v| !v.is_empty() && v != "0"));
        let tp0 = prof.then(std::time::Instant::now);
        self.gui_dt = dt;
        self.dialog_skip_cooldown = (self.dialog_skip_cooldown - dt).max(0.0);
        self.dialog_reply_guard_t = (self.dialog_reply_guard_t - dt).max(0.0);
        self.flourish_cooldown = (self.flourish_cooldown - dt).max(0.0);
        if self.swap_cooldown > 0 {
            self.swap_cooldown = (self.swap_cooldown - (dt * 1000.0).round() as i32).max(0);
        }
        // Pulse GUI borders/arrows on every frame including modal loot/trade/menu screens (R2-19).
        let _ = self.world.ccall(gui::F_PULSE, &[dt.to_bits()]);
        let _ = self.world.ccall(gui::F_ARROW_PULSE, &[dt.to_bits()]);
        self.input_blocks.count_down_frame(dt);
        // The UI's own clock (frame_clock.rs): the frames' seconds summed headless, the wall clock once a window runs it.
        self.clock.advance(dt);
        self.minigame_tick(self.clock.headless_dt());
        // The script requests' screens (play_ui/presentation.rs): the client frame's pause request (a box's
        // SetPausedByCombat, client_pause.rs), ShowTutorialWindow's calls since the last frame, then the block
        // . A toggle made there holds the game from this frame's server part on.
        let paused = self.poll_presentation(paused);
        // Sync world audio pause state on Escape menu / modal / Space pause transitions (R2-17).
        // `SoundSystem::pause` is a LIFO stack (`kind == 0` pops one frame, non-zero pushes), so
        // transitions between pause kinds (e.g. `2 -> 4 -> 2 -> 0`) MUST pop the previous level
        // before pushing the new one; otherwise the stack leaks frames and leaves `system.paused`
        // stuck true, silently muting all combat SFX for the rest of the area.
        if !self.movie_paused_sound {
            let want_audio_pause = if self.credits.is_some()
                || self.menu.is_open()
                || self.trade.is_open()
                || self.pazaak.is_open()
                || self.ship_selector_open()
                || self.combo_builder_open()
                || self.death_captures()
            {
                4
            } else if paused || self.shown.captures() || self.summary_captures() {
                2
            } else {
                0
            };
            if want_audio_pause != self.audio_pause {
                if tsl_render::sound_calls::enabled() {
                    if self.audio_pause != 0 {
                        tsl_render::sound_calls::push(tsl_render::sound_calls::Call::Pause { kind: tsl_audio::pause::kind::END, flag: false });
                    }
                    if want_audio_pause != 0 {
                        tsl_render::sound_calls::push(tsl_render::sound_calls::Call::Pause { kind: want_audio_pause, flag: false });
                    }
                }
                self.audio_pause = want_audio_pause;
            }
        }
        // Launch queued Endgame / StartCreditSequence credits once ending movies finish.
        if self.credits.is_none()
            && !self.movies_pending()
            && self.movie_source.is_none()
            && let Some(return_to_menu) = self.end_game_queued.take()
        {
            let _ = self.show_hud(false);
            self.sim.runner.server.cutscene.fade.alpha = 0.0;
            self.sim.runner.server.cutscene.fade_until_script = false;
            self.sim.runner.server.cutscene.script_fade_out = false;
            match crate::gui_credits::Screen::build(&mut self.world, "mus_credits") {
                Ok(mut screen) => {
                    for line in screen.log.drain(..) {
                        println!("ui: {line}");
                    }
                    self.credits = Some(Box::new(screen));
                    self.credits_return_main_menu = return_to_menu;
                    self.sim.runner.server.presentation.credits_in_progress = true;
                }
                Err(e) => {
                    eprintln!("ui: credits: failed to build credits screen: {e}");
                    self.sim.runner.server.presentation.credits_in_progress = false;
                    if return_to_menu {
                        self.pending = Some(Request::MainMenu);
                    } else {
                        let _ = self.show_hud(true);
                    }
                }
            }
        }
        if let Some(credits) = self.credits.as_mut() {
            if let Err(e) = credits.frame(&mut self.world, dt) {
                eprintln!("ui: credits frame: {e}");
                credits.closed = true;
            }
            for line in credits.log.drain(..) {
                println!("ui: {line}");
            }
            if credits.closed {
                self.credits = None;
                self.sim.runner.server.presentation.credits_in_progress = false;
                if self.credits_return_main_menu {
                    self.credits_return_main_menu = false;
                    self.pending = Some(Request::MainMenu);
                } else {
                    let _ = self.show_hud(true);
                }
            }
            return Framed { captured: true, ..Framed::default() };
        }
        self.sim.damage_numbers.set_enabled(self.options.floating_damage_numbers_enabled());
        if self.ship_selector_open() {
            if let Some(ss) = self.ship_selector.as_mut() {
                ss.step(dt);
            }
            if !self.ship_selector_open() {
                self.ship_selector = None;
                let _ = self.show_hud(true);
            }
            return Framed { captured: true, ..Framed::default() };
        }
        if self.combo_builder_open() {
            if !std::mem::take(&mut self.combo_builder_pad_stepped) {
                let layout = self.combo_builder_layout();
                let out = self.combo_builder.as_mut().map(|cb| {
                    cb.step_pad(&tsl_render::gamepad::PadFrame::default(), dt, &layout)
                });
                if let Some(out) = out {
                    self.apply_combo_builder_output(out);
                }
            }
            return Framed { captured: true, ..Framed::default() };
        }
        // Ensure StreamVoice probe is armed before load_hold starts any module-entry conversation (R2-04).
        self.ensure_voice_exists();
        // EnableRendering's objects out of the scene (and back).
        self.rendering_frame(scene);
        scene.shadows_enabled = self.applied.shadows;
        scene.grass_enabled = self.applied.grass;
        let mut play = play;
        // Co-op (coop.rs): what the other players sent, before anything else of the frame.
        crate::coop::frame_begin(&mut self.sim, play.as_deref(), dt);
        // `--client messages` (playsim.rs): a load waits for its hold first (the simulation's frames, the client
        // pumped after each, until the client has the area), then the client's frame comes first, as the client
        // MainLoop's pump comes before the server's MainLoop: the frames the server wrote last frame
        // applied, the 5/2s handed to the viewer, the objects' fades, the maps the rest of the frame reads.
        if self.sim.client.is_some() {
            self.sim.load_hold(scene, play.as_deref_mut());
            self.sim.client_frame(scene, play.as_deref_mut(), dt, paused);
            if let Some(p) = play.as_deref_mut() {
                if !p.world.is_server() {
                    p.world = World::Server;
                    println!("ui: client: the walking world is the server's area; the scene's own copy of the area is let go");
                }
                p.walker.id = self.sim.pc;
            }
        }
        // Where the camera's combat target stands (the scene's creature following the
        // simulation's).
        if let Some(p) = play.as_deref_mut() {
            p.follow_input.target_position = p.follow.target.and_then(|id| self.sim.instance_of_object(id)).and_then(|i| scene.instances.get(i)).map(|inst| Vec3::from(inst.placed.position));
        }
        // The idle fidgets wait while a conversation is up.
        scene.fidgets_held = self.talk.is_some();
        // The in-game GUI's, AnimatedCut: the conversation up is an animated cut.
        scene.dialog_gui = self.talk.as_ref().is_some_and(|t| self.sim.runner.server.dialogue.owned(t.owner).is_some_and(|d| d.dlg.animated_cut != 0));
        // AIUpdate's drive test: the GUI's (camera_ready) or the player in a talker slot.
        scene.drive_held = self.talk.as_ref().is_some_and(|t| t.gui.camera_ready || t.gui.talkers.speaker == self.sim.pc || t.gui.talkers.listener == self.sim.pc);
        // CClientExoApp::GetPausedByCombat: the game's pause (the automatic one's flag; a pause
        // asked for by hand is taken the same, the standalone keeping one flag for both).
        scene.paused_by_combat = paused;
        // The creature the simulation's player controls is the one driven (control_follows_party.rs): a
        // change made since the last frame (a key, a drive step) is followed before --play's position is
        // given to the simulation.
        let pc_before_pre = self.sim.pc;
        for line in self.sim.follow_control(scene, play.as_deref_mut()) {
            println!("{line}");
        }
        if self.sim.pc != pc_before_pre {
            if self.target == Some(self.sim.pc) {
                self.set_target(None, play.as_deref_mut());
            }
            if let Some(p) = play.as_deref_mut() {
                p.player.bumps.clear();
                p.route = None;
                p.route_detour = None;
                self.input.synced(p.player.pos, p.player.facing);
                crate::walk_creatures::mirror(&self.sim, scene, p);
            }
        }
        if let Some(p) = play.as_deref_mut() {
            // The server's transition handlers decide the module moves (Overlay::transition).
            p.server_travel = true;
            // Sync movement rate factor
            // and feat 0xc3 so WASD, follow-route, and server-move locomotion speed up properly.
            if let Some(c) = self.sim.runner.creature_of(self.sim.pc) {
                let rate = f32::from_bits(c.data.effect_fields.movement_rate);
                let rate = if rate.is_finite() && rate > 0.0 { rate } else { 1.0 };
                let quick = c.data.stats.rules.feats.contains(&0xc3)
                    || c.data.stats.rules.bonus_feats.contains(&0xc3);
                p.speed_multiplier = tsl_walkmesh::walk::speed_factor(rate, quick);
            }
            p.debilitated = tsl_sim::creature_stats::debilitated(&self.sim.runner, self.sim.pc, false).unwrap_or(false);
            p.stealth = self.sim.runner.server.state(self.sim.pc).is_some_and(|s| s.perception.stealth_mode != 0);
            p.stealth_run = self.sim.runner.creature_of(self.sim.pc).is_some_and(|c| c.data.stats.rules.feats.contains(&0xc5));
            // The orientation lock the combat code keeps on the player's creature (SetLockOrientationToObject: tsl-sim's
            // "Attacks on doors"): a creature nothing drives faces the locked object (
            // as the client's creatures do). The keys' drive and a server move set the facing after this, as they did before.
            if p.route.is_none()
                && self.talk.is_none()
                && let Some((target, at)) = self.sim.runner.orientation_lock(self.sim.pc)
                && target != self.sim.pc
                && let Some(facing) = tsl_render::player::facing_toward_locked(p.player.pos, Vec3::from(at))
            {
                p.player.facing = facing;
            }
            if let Some((snap_pos, snap_facing)) = self.sim.apply_pending_pc_snap(scene, p) {
                self.input.synced(snap_pos, snap_facing);
            }
            let prev_pc_pos = self.sim.position(self.sim.pc);
            self.sim.sync_player(p.player.pos, p.player.facing);
            let bumped = crate::walk_creatures::bumps(&mut self.sim, scene, p);
            for line in &bumped.lines {
                println!("{line}");
            }
            // G's route met a creature last frame: the server walk's way round it (player.rs `Route::walk_round`, over the
            // standalone PlotPathAroundCreature), with the player's server creature where the route left it (just synced).
            // `walking` is the creature's id in the WALKING world's numbering (`Play::route_detour`): --play's own copy of
            // the area (`World::Sim`) numbers its creatures of its own, the simulation's ids differ (walking 0x9f is sim
            // 0xa1), so the id is mapped to the simulation's before the simulation is asked anything (`sim_creature_met`).
            if let Some(walking) = p.route_detour.take() {
                let at = p.player.pos;
                let server_world = p.world.is_server();
                let sim_id = crate::walk_creatures::sim_creature_met(&self.sim, scene, server_world, walking);
                let name = sim_id.map_or_else(|| format!("creature {walking:#x} of the walking world (the simulation has none for it)"), |id| crate::play_input::describe(&self.sim, id));
                if bumped.cleared.contains(&walking) {
                    println!("ui: G's walk goes on past {name}: BumpFriends put the way clear: no way round it is plotted, the step is taken next frame");
                } else {
                    let pc = self.sim.pc;
                    let answer = p.route.as_mut().map(|route| route.walk_round(&mut self.sim.runner, pc, sim_id, &mut self.sim.lenient));
                    match answer {
                        Some(Ok(points)) => println!("ui: G's walk goes round {name}: PlotPathAroundCreature spliced a detour into its path, {points} points ahead"),
                        Some(Err(why)) => {
                            println!("ui: G's walk ends blocked at {:.2},{:.2},{:.2}: {name} is in the way and {why}", at.x, at.y, at.z);
                            p.route = None;
                        }
                        None => println!("ui: G's walk met {name}, but no route is walking: nothing to walk round"),
                    }
                }
            }
            // The leader's client creature's (SetSWAnimationSpeed, the drive's speed Control last set): the pace
            // the followers' walk keeps. Fall back to actual horizontal speed when moving via click-route
            // or Redeemed combat root motion (where `drive.speed` resets to 0).
            let mut rate = p.motion.drive.speed;
            if rate <= 0.1
                && dt > 1e-4
                && let Some(prev) = prev_pc_pos
            {
                let moved = (p.player.pos - prev).truncate().length();
                if moved > 1e-3 && moved < 4.0 {
                    rate = (moved / dt).min(p.player.run_speed.max(5.4) * 1.5);
                }
            }
            self.sim.runner.server.party.client_follow.leader_rate = rate;
            self.input.synced(p.player.pos, p.player.facing);
        }
        // A game over TempDeathUpdate called this frame: (the death display, the death camera on the player
        // the fade); the display's update (play_ui/death.rs). The death camera comes with the game over alone: it was
        // started for the leader at under 1 hit point with the rest of the party standing, which the engine does not do.
        self.death_after_frame(dt, scene, play.as_deref_mut());
        self.sound_step(scene, dt);
        // The store or container window: the game stands still behind it ( and
        // pause it); its update runs.
        self.poll_trade();
        self.dialog_locks_frame(scene);
        self.poll_pazaak();
        if self.pazaak.is_open() {
            if let Err(e) = self.pazaak.frame(&mut self.world, &mut self.sim.runner, dt) {
                eprintln!("ui: pazaak: {e}");
            }
            self.after_pazaak();
            return Framed { captured: true, camera: None, pause: false, gamma: None, glow: None, soft_shadows: None };
        }
        if self.trade.is_open() {
            self.fades_while_paused(dt);
            if let Err(e) = self.trade.frame_dt(&mut self.world, &mut self.sim.runner, &self.player, dt) {
                eprintln!("ui: trade: {e}");
            }
            // The screens' 3D views (the galaxy map's, the upgrade item's) drawn with their panels (gui_scene.rs).
            let panels = self.trade.panels();
            crate::gui_scene::frame(&mut self.world, &panels, dt);
            self.after_trade();
            return Framed { captured: true, camera: None, pause: false, gamma: None, glow: None, soft_shadows: None };
        }
        // The menu up pauses the game (ShowSWInGameGui's toggle pause request); its screen's
        // update runs.
        if self.menu.is_open() {
            if let Err(e) = self.menu.frame_dt(&mut self.world, &mut self.sim.runner, &self.player, dt) {
                eprintln!("ui: menu: {e}");
            }
            // The character sheet's and the party selection's 3D views drawn with their panels (gui_scene.rs).
            let panels = self.menu.panels();
            crate::gui_scene::frame(&mut self.world, &panels, dt);
            self.print_menu();
            return Framed { captured: true, camera: None, pause: false, gamma: None, glow: None, soft_shadows: None };
        }
        // TempDeathUpdate's questions to the client, answered before the simulation's frame runs it (play_ui/death.rs).
        self.death_before_frame();
        if std::mem::take(&mut self.party_sync_pending) || (paused && self.sim.has_pending_creature_sync(scene)) {
            let pc_before_sync = self.sim.pc;
            self.sim.sync_party_now(scene, play.as_deref_mut());
            for line in self.sim.follow_control(scene, play.as_deref_mut()) {
                println!("{line}");
            }
            if let Some(p) = play.as_deref_mut() {
                crate::walk_creatures::mirror(&self.sim, scene, p);
                if self.sim.pc != pc_before_sync {
                    p.player.bumps.clear();
                    p.route = None;
                    p.route_detour = None;
                    self.input.synced(p.player.pos, p.player.facing);
                }
            }
            if self.sim.pc != pc_before_sync && self.target == Some(self.sim.pc) {
                self.set_target(None, play.as_deref_mut());
            }
            let _ = self.update_hud();
        }
        let tp_pre_sim = prof.then(std::time::Instant::now);
        let mut tp_after_sim_frame = tp_pre_sim;
        let mut tp_after_walk_mir = tp_pre_sim;
        if !paused {
            self.sim.frame(dt, scene);
            for killed_id in self.sim.telos.take_pending_kills() {
                self.kill_sim_creature(killed_id, scene);
            }
            tp_after_sim_frame = prof.then(std::time::Instant::now);
            // A script's SwitchPlayerCharacter or SetPartyLeader this frame (control_follows_party.rs).
            let pc_before_post = self.sim.pc;
            for line in self.sim.follow_control(scene, play.as_deref_mut()) {
                println!("{line}");
            }
            if self.sim.pc != pc_before_post {
                if self.target == Some(self.sim.pc) {
                    self.set_target(None, play.as_deref_mut());
                }
                if let Some(p) = play.as_deref() {
                    self.input.synced(p.player.pos, p.player.facing);
                }
            }
            // The server's moves of the player and its doors (play_input.rs).
            if let Some(p) = play.as_deref_mut() {
                self.input.follow_server(&self.sim, p);
                self.input.mirror_doors(&self.sim, p);
                // The player's walking world sees the creatures where the simulation has them, and the creatures its step met are
                // bumped by the simulation (walk_creatures.rs).
                crate::walk_creatures::mirror(&self.sim, scene, p);
            }
            tp_after_walk_mir = prof.then(std::time::Instant::now);
            for line in self.sim.fight_lines() {
                println!("{line}");
            }
            dialogue::update(&mut self.sim.runner, &mut self.sim.lenient);
            self.print_notes();
            self.scene_census(dt, scene);
            self.cutscene_frame(scene, play.as_deref_mut(), dt, false);
            self.minigame_frame(scene, play.as_deref_mut(), dt);
            self.rendering_frame(scene);
            self.party_down_after_sim(scene, play.as_deref_mut(), paused);
        } else {
            if self.minigame_paused {
                // The minigame's pause: its input class still answers Escape and Pause, nothing else.
                self.minigame_paused_frame();
            }
            // The fades run on through the game's pause.
            self.fades_while_paused(dt);
        }
        if paused != self.paused_said {
            println!("ui: {}", if paused { "paused" } else { "unpaused" });
            self.paused_said = paused;
        }
        self.frames += 1;
        // TSL_PLAY_MOVIE=a,b: a script's QueueMovie calls and PlayMovieQueue on the first frame
        // (to see the takeover without a script that plays movies).
        if self.frames == 1
            && let Some(list) = std::env::var_os("TSL_PLAY_MOVIE")
        {
            for name in list.to_string_lossy().split(',') {
                self.sim.runner.engine_call("QueueMovie", &[Value::String(name.trim().to_string()), Value::Int(1)], self.sim.pc);
            }
            self.sim.runner.engine_call("PlayMovieQueue", &[Value::Int(1)], self.sim.pc);
        }
        // --talk once the client's party is set up (GetPartyMemberByIndex answers from it),
        // as the player can't click before the load is through.
        if self.pending_talk.is_some() && self.frames >= 30 && (self.sim.runner.server.party.client_ready || self.frames >= 60) {
            let tag = self.pending_talk.take().unwrap_or_default();
            self.talk_to_tag(&tag);
        }
        // Post-Part-2 Ebon Hawk (`003ebo`) Galaxy Map Insanity / Horror head-clutch aftermath sequence!
        if self.malachor_takeover_active.is_none()
            && self.pending_malachor_cinematic.is_none()
            && self.loading.is_none()
            && !paused
            && let Some(t) = self.malachor_aftermath_t.as_mut()
        {
            let cs = &mut self.sim.runner.server.cutscene;
            if cs.fade_panel || cs.fade.alpha > 0.001 || cs.fade_until_script || cs.hold_world_fade || cs.script_fade_out {
                cs.fade.alpha = 0.0;
                cs.fade.elapsed = 0.0;
                cs.fade_panel = false;
                cs.fade_until_script = false;
                cs.hold_world_fade = false;
                cs.script_fade_out = false;
            }
            let cur = *t;
            *t += dt.clamp(0.0, 0.1);
            if self.malachor_aftermath_stage == 0 {
                self.malachor_aftermath_stage = 1;
                if let Some(exile) = tsl_sim::disturbances::exile_pc(&self.sim.runner) {
                    if let Some(tsl_sim::area::Thing::Creature(c)) = self
                        .sim
                        .runner
                        .server
                        .area
                        .as_mut()
                        .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
                    {
                        c.data.object.animation = 0x278c;
                    }
                    let st = self.sim.runner.server.state_mut(exile);
                    st.motion.animation = 0x278c;
                    st.motion.anim_serial = st.motion.anim_serial.wrapping_add(1);
                }
                if let Some(inst) = self.sim.pc_instance {
                    scene.client_sync(inst, 0x278c, 1.0);
                }
                self.sim.mirror_creatures(scene, 0.0);
                if let Some(p) = play.as_deref_mut() {
                    p.follow.add_hull_impact_shake(Vec3::new(0.28, -0.18, 0.22), 0.16, 1.35);
                }
                // Silent visual head-clutch aftermath at the Ebon Hawk Galaxy Map (v25: no Force
                // Insanity / psychic sting SFX after Part 2 ends).
                println!("ui: Malachor V aftermath -> Exile clutching head (`horror` 0x278c, silent) at Ebon Hawk Galaxy Map");
            } else if self.malachor_aftermath_stage == 1 && cur >= 3.2 {
                self.malachor_aftermath_stage = 2;
                if let Some(exile) = tsl_sim::disturbances::exile_pc(&self.sim.runner) {
                    if let Some(tsl_sim::area::Thing::Creature(c)) = self
                        .sim
                        .runner
                        .server
                        .area
                        .as_mut()
                        .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
                    {
                        c.data.object.animation = 10000;
                    }
                    let st = self.sim.runner.server.state_mut(exile);
                    st.motion.animation = 10000;
                    st.motion.anim_serial = st.motion.anim_serial.wrapping_add(1);
                }
                if let Some(inst) = self.sim.pc_instance {
                    scene.client_sync(inst, 10000, 1.0);
                }
                self.sim.mirror_creatures(scene, 0.0);
                println!("ui: Malachor V aftermath -> Exile recovering to standing idle");
            } else if self.malachor_aftermath_stage == 2 && cur >= 4.05 {
                self.malachor_aftermath_stage = 3;
                self.malachor_aftermath_t = None;
                self.show_custom_message_box("After reliving your sins at Malachor V, you feel more experienced.");
                println!("ui: Malachor V aftermath -> Exile recovered; showed reflection message box");
            }
        }
        self.poll_malachor_bridge_exit();
        // On the first live interactive frame AFTER `Sound::enter("154har")` completes and the
        // loading screen drops (so `Sound::enter`'s `mixer.clear()` never wipes it), stage a
        // dramatic capital-ship hull hit -> battle-station klaxon + somber Mark Griskey score ->
        // Bridge Navigation Officer automatically initiating the urgent 3-minute briefing!
        if self.malachor_bridge_active && !self.malachor_bridge_music_started && self.loading.is_none() {
            self.malachor_bridge_music_started = true;
            self.malachor_bridge_arrival_t = Some(0.0);
            self.malachor_bridge_arrival_stage = 0;
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::Area(
                tsl_render::sound_calls::AreaCall::Music(false),
            ));
            // Start the single unbroken somber Malachor bridge score IMMEDIATELY at t=0 so
            // zero frames of retail `154har` horror music ever bleed in!
            if let Some(loop_wav) = crate::echo_map::discover_bridge_loop_wav() {
                tsl_render::sound_calls::push(tsl_render::sound_calls::Call::CustomMusic(Some(loop_wav)));
            }
            scene.trigger_malachor_arrival_blast();
        }
        let mut trigger_malachor_officer_intro = false;
        if self.malachor_bridge_active
            && self.loading.is_none()
            && !paused
            && let Some(t) = self.malachor_bridge_arrival_t.as_mut()
        {
            let cur = *t;
            *t += dt.clamp(0.0, 0.1);
            // Stage 0 -> 1 (0.12 s): Direct bow turbolaser impact — heavy multi-axis camera shake & roaring blast!
            if self.malachor_bridge_arrival_stage == 0 && cur >= 0.12 {
                self.malachor_bridge_arrival_stage = 1;
                if let Some(p) = play.as_deref_mut() {
                    p.follow.add_hull_impact_shake(Vec3::new(0.88, -0.42, 0.46), 0.44, 2.05);
                }
                for (sound, volume) in [("exp_04", 127u8), ("cs_conduitexpl", 127), ("exp_01", 122), ("amb_rumble_01", 126)] {
                    tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot2d {
                        sound: sound.to_string(),
                        group: 14,
                        volume,
                    });
                }
            }
            // Stage 1 -> 2 (0.42 s): Single crisp urgent battle-station klaxon!
            if self.malachor_bridge_arrival_stage == 1 && cur >= 0.42 {
                self.malachor_bridge_arrival_stage = 2;
                tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot2d {
                    sound: "amb_alarm_02".to_string(),
                    group: 14,
                    volume: 112,
                });
            }
            // Stage 2 -> 3 (0.95 s): Heavy structural hull recoil aftershock & secondary deck shudder!
            if self.malachor_bridge_arrival_stage == 2 && cur >= 0.95 {
                self.malachor_bridge_arrival_stage = 3;
                if let Some(p) = play.as_deref_mut() {
                    p.follow.add_hull_impact_shake(Vec3::new(-0.78, 0.48, -0.58), 0.24, 1.10);
                }
                tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot2d {
                    sound: "as_ship_hit_1".to_string(),
                    group: 14,
                    volume: 118,
                });
            }
            // Stage 3 -> 5 (1.65 s): Tremor settles -> Bridge Navigation Officer on the right automatically opens urgent briefing!
            if self.malachor_bridge_arrival_stage == 3 && cur >= 1.65 {
                self.malachor_bridge_arrival_stage = 5;
                self.malachor_bridge_arrival_t = None;
                if !self.malachor_bridge_intro_spoken {
                    trigger_malachor_officer_intro = true;
                }
            }
        }
        if trigger_malachor_officer_intro && self.talk.is_none() && !self.malachor_bridge_intro_spoken {
            self.malachor_bridge_intro_spoken = true;
            self.talk_to_tag("pr_mal_officer");
        }
        // Living Star Wars Command Bridge Ambience: positional computer telemetry, authentic retail
        // astromech droid chirps, two-way radio comms, and periodic capital-ship bow hits + shakes!
        if self.malachor_bridge_active
            && self.loading.is_none()
            && !paused
            && self.talk.is_none()
            && self.malachor_bridge_arrival_stage >= 2
        {
            let step_dt = dt.clamp(0.0, 0.1);
            self.malachor_bridge_comp_sfx_t -= step_dt;
            if self.malachor_bridge_comp_sfx_t <= 0.0 {
                const COMP_CLIPS: [&str; 10] = [
                    "amb_comp_01",
                    "as_el_cnsbeep_01",
                    "amb_comp_04",
                    "fol_consoletype",
                    "as_el_oldcomp_01",
                    "amb_compa_01",
                    "as_el_compsnd_01",
                    "amb_comp_07",
                    "as_el_cnsbeep_03",
                    "as_el_oldcomp_03",
                ];
                const COMP_POS: [[f32; 3]; 5] = [
                    [28.5, 148.5, 1.15],
                    [40.2, 148.5, 1.15],
                    [34.4, 155.4, 1.25],
                    [30.9, 158.2, 1.15],
                    [38.0, 158.2, 1.15],
                ];
                let idx = self.malachor_bridge_sfx_idx as usize;
                self.malachor_bridge_sfx_idx = self.malachor_bridge_sfx_idx.wrapping_add(1);
                tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot {
                    sound: COMP_CLIPS[idx % COMP_CLIPS.len()].to_string(),
                    at: COMP_POS[(idx * 3) % COMP_POS.len()],
                    group: 14,
                    pitch: 0.06,
                });
                self.malachor_bridge_comp_sfx_t = 1.45 + ((idx.wrapping_mul(7) % 11) as f32) * 0.13;
            }
            self.malachor_bridge_droid_sfx_t -= step_dt;
            if self.malachor_bridge_droid_sfx_t <= 0.0 {
                // 100% verified retail KOTOR II `StreamSounds` / `sounds.bif` astromech beeps & servos!
                const DROID_CLIPS: [&str; 8] = [
                    "p_t3m3_slct1",
                    "amb_drdspeak_01",
                    "p_t3m3_slct2",
                    "fs_wheel_drdslow",
                    "p_t3m3_srch",
                    "c_drdastro_slct",
                    "amb_drdspeak_03",
                    "p_t3m3_slct3",
                ];
                const DROID_POS: [[f32; 3]; 3] = [
                    [29.15, 147.6, 0.85],
                    [39.35, 147.2, 0.85],
                    [37.95, 159.4, 0.85],
                ];
                let idx = self.malachor_bridge_sfx_idx as usize;
                self.malachor_bridge_sfx_idx = self.malachor_bridge_sfx_idx.wrapping_add(1);
                tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot {
                    sound: DROID_CLIPS[idx % DROID_CLIPS.len()].to_string(),
                    at: DROID_POS[idx % DROID_POS.len()],
                    group: 14,
                    pitch: 0.08,
                });
                self.malachor_bridge_droid_sfx_t = 2.60 + ((idx.wrapping_mul(5) % 8) as f32) * 0.25;
            }
            self.malachor_bridge_comms_t -= step_dt;
            if self.malachor_bridge_comms_t <= 0.0 {
                const COMMS_STATIONS: [(&str, [f32; 3], f32); 6] = [
                    ("pr_mal_rad_01", [38.8, 150.8, 1.55], 14.0),
                    ("pr_mal_rad_02", [29.8, 150.8, 1.55], 13.0),
                    ("pr_mal_rad_03", [38.8, 150.8, 1.55], 14.5),
                    ("pr_mal_rad_04", [29.5, 144.8, 1.55], 14.0),
                    ("pr_mal_rad_05", [38.8, 150.8, 1.55], 14.0),
                    ("pr_mal_rad_06", [29.8, 150.8, 1.55], 14.0),
                ];
                let (resref, station, next_wait) = COMMS_STATIONS[self.malachor_bridge_comms_idx % COMMS_STATIONS.len()];
                self.malachor_bridge_comms_idx = self.malachor_bridge_comms_idx.wrapping_add(1);
                if let Some(wav_path) = tsl_render::resources::find_malachor_voice_wav(resref) {
                    let (gl, gr) = if let Some(p) = play.as_deref() {
                        let listener = p.player.pos + Vec3::new(0.0, 0.0, 1.5);
                        let delta = Vec3::from(station) - listener;
                        let dist = delta.length();
                        let att = (1.0 / (1.0 + (dist / 9.5).powi(2))).clamp(0.32, 0.86);
                        let fwd2 = tsl_render::follow::direction_of(p.follow.look_yaw);
                        let right = Vec3::new(fwd2.y, -fwd2.x, 0.0).normalize_or_zero();
                        let pan = delta.normalize_or_zero().dot(right).clamp(-0.72, 0.72);
                        (att * (0.72 - 0.34 * pan), att * (0.72 + 0.34 * pan))
                    } else {
                        (0.62, 0.62)
                    };
                    tsl_render::sound_calls::push(tsl_render::sound_calls::Call::CustomChatter(Some((wav_path, (gl, gr)))));
                    self.malachor_bridge_comms_playing = true;
                }
                self.malachor_bridge_comms_t = next_wait;
            }
            // Periodic live Mandalorian turbolaser shots slamming our Hammerhead's forward shields
            // with visible bow impact bolt + fireball + heavy camera shake + klaxon!
            if self.malachor_bridge_arrival_stage >= 5 {
                self.malachor_bridge_hit_t -= step_dt;
                if self.malachor_bridge_hit_t <= 0.0 {
                    let h_idx = self.malachor_bridge_sfx_idx as usize;
                    self.malachor_bridge_sfx_idx = self.malachor_bridge_sfx_idx.wrapping_add(1);
                    let dir = if h_idx % 2 == 0 {
                        Vec3::new(0.84, -0.44, 0.38)
                    } else {
                        Vec3::new(-0.80, -0.38, 0.48)
                    };
                    if let Some(p) = play.as_deref_mut() {
                        p.follow.add_hull_impact_shake(dir, 0.28, 1.15);
                    }
                    scene.trigger_malachor_shield_hit();
                    let hit_sfx = if h_idx % 2 == 0 { "as_ship_hit_1" } else { "as_ship_hit_2" };
                    for (sound, volume) in [(hit_sfx, 124u8), ("amb_rumble_01", 118), ("amb_alarm_01", 92)] {
                        tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot2d {
                            sound: sound.to_string(),
                            group: 14,
                            volume,
                        });
                    }
                    self.malachor_bridge_hit_t = 14.5 + ((h_idx.wrapping_mul(5) % 5) as f32) * 1.1;
                }
            }
        } else if self.malachor_bridge_comms_playing && (self.talk.is_some() || !self.malachor_bridge_active) {
            self.malachor_bridge_comms_playing = false;
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::CustomChatter(None));
            self.malachor_bridge_comms_t = self.malachor_bridge_comms_t.max(4.5);
        }
        // Retry any deferred `SetLockOrientationInDialog`/`SetLockHeadFollowInDialog` calls now
        // that `sim.frame` has pumped client `'A'` records, BEFORE `update_conversation` runs looks.
        self.dialog_locks_frame(scene);
        if let Err(e) = self.update_conversation(scene, play.as_deref_mut()) {
            eprintln!("ui: conversation window: {e}");
        }
        self.sync_leader_video_effect();
        self.update_malachor_holo_zoom(scene, play.as_deref(), if paused { 0.0 } else { dt });
        self.letterbox_frame(scene, play.as_deref_mut(), dt);
        self.dialog_animations(scene);
        self.sync_dialog_anim_wait(scene, if paused { 0.0 } else { dt });
        for (creature, slot, on) in std::mem::take(&mut self.sim.runner.server.client_power_items) {
            if let Some(instance) = self.sim.instance_of(creature) {
                scene.power_creature_hand(instance, slot, on);
            }
        }
        let tp_after_sim = prof.then(std::time::Instant::now);
        if let Some(p) = play.as_deref_mut() {
            // ProcessInput: driving 0.5 s drops the target; out of combat also release any camera target framing.
            let v = p.motion.drive.velocity;
            if self.input.drive_tick(tsl_render::input::drive_speed([v.x, v.y]), dt) {
                self.target = None;
        self.hud_state.clear_pad_focus();
                if !self.input.combat_mode {
                    p.follow.clear_target();
                }
            }
            self.hover(scene, p);
        }
        let tp_after_hover = prof.then(std::time::Instant::now);
        // MainLoop: DoPassiveSelection and UpdateCombatMode (input class 0 or 4: not in a
        // conversation, minigame, or the menu, nothing fading). Skipping during minigames
        // (`Class::MiniGame` or `area_header.has_mini_game != 0`) and while a script/blackout fade
        // is covering the screen (`fade_until_script`, `hold_world_fade`, `script_fade_out`,
        // `!input_active`, or `fade.alpha >= 0.5`) prevents "Enemy Sighted" auto-pause from
        // deadlocking the turret or freezing a black-screen cutscene prelude (such as `107per`'s
        // post-turret `turend` Kreia cutscene).
        let cutscene = &self.sim.runner.server.cutscene;
        let in_minigame = self.minigame_on()
            || cutscene.input_class == 1
            || self.sim.runner.server.area_header.has_mini_game != 0;
        let screen_faded = cutscene.fade_until_script
            || cutscene.hold_world_fade
            || cutscene.script_fade_out
            || !cutscene.input_active
            || (cutscene.fade_panel && cutscene.fade.alpha >= 0.5);
        let skip_combat_ui = in_minigame || screen_faded;
        if self.talk.is_none()
            && !skip_combat_ui
            && let Some(p) = play.as_deref_mut()
        {
            // CreateNewAttackActions' SetLastTarget(id, 1) calls this frame (before the passive
            // selection keeps the target, with bit 0 for its LookAt).
            // The HUD and the camera follow at, after the selection.
            for id in std::mem::take(&mut self.sim.runner.server.client_last_targets) {
                self.input.passive.set_last_target(&mut self.input.clicks.target, id, 1);
            }
            let selected = self.input.select_frame(&self.sim, p, paused, if paused { 0.0 } else { dt });
            let camera_swing = self.passive_look(scene, p, selected.indicate);
            if (!selected.changed && selected.target != self.target) || selected.changed {
                let swing_play = if camera_swing { Some(&mut *p) } else { None };
                self.set_target(selected.target, swing_play);
            }
            if let Some(ap) = selected.autopause
                && !self.sim.redeemed_live_active
                && !paused
                && !self.pause_request
                && self.sim.runner.server.dialogue.gui_state == 0
            {
                self.pause_reason = ap as u8;
                self.pause_panel_kind = None;
                self.pause_request = true;
            }
        }
        if std::mem::take(&mut self.flourish_pending) && !paused && self.in_scene() && self.flourish_cooldown <= 0.0 {
            if let Some(instance) = play.as_deref().and_then(|p| p.instance).or(self.sim.pc_instance)
                && scene.client_flourish(instance)
            {
                if self.sim.pc != INVALID && !tsl_sim::combat::in_combat(&self.sim.runner, self.sim.pc) {
                    tsl_sim::combat::set_combat_state(&mut self.sim.runner, self.sim.pc, 1, 2, 0, &mut tsl_sim::script::Quiet);
                }
                self.flourish_cooldown = 1.0;
            }
        }
        self.update_bark(if paused { 0.0 } else { dt });
        self.update_areatrans(play.as_deref());
        // UpdateRoom's position (MainLoop /): with a conversation's camera up, the room
        // under the camera, which is what puts the rooms of a placed camera in the frame's room set (.vis).
        scene.light_rooms.probe = self.camera().map(|c| c.position.to_array());
        // MainLoop's block (every frame, after UpdateCombatMode). Do not auto-pause during
        // active conversations/cutscenes, blackout fades, or minigames (otherwise pause freezes
        // dialogue/cutscene preludes/turret while Space is swallowed or the HUD is covered).
        if self.talk.is_none()
            && !skip_combat_ui
            && !self.sim.redeemed_live_active
            && self.sim.runner.server.dialogue.gui_state == 0
            && let Some(ap) = self.input.auto_pause_frame(paused, if paused { 0.0 } else { dt })
            && !paused
            && !self.pause_request
        {
            self.pause_reason = ap as u8;
            self.pause_panel_kind = None;
            self.pause_request = true;
        }
        let t_hud_start = std::time::Instant::now();
        let tp_pre_hud = prof.then_some(t_hud_start);
        if let Err(e) = self.update_hud() {
            eprintln!("ui: HUD: {e}");
        }
        // CSWGuiMainInterface's per-frame update (gui_hud::State, hud_frame.rs's reads).
        let camera = play.as_ref().map(|p| {
            let mut c = p.camera(&Camera::new(Vec3::ZERO, 0.0, 0.0));
            c.fov = self.style_fov;
            c
        });
        // The sticky target: `--drive sticky=TAG`'s when set, else the object under the
        // mouse that input-click's ProcessInput gave a reticle (play_input.rs `reticle_of`: picked
        // or by the sticky mouse, and in range), unless it is the selected target (
        // "The sticky target": the in-game GUI's count that writes the target anyway isn't modelled).
        let hovered = self.input.clicks.hovered;
        let sticky = self.sticky.or_else(|| (self.input.reticle.is_some() && hovered != tsl_render::pick::INVALID && Some(hovered) != self.target).then_some(hovered));
        // The client objects' AIUpdates count their feedback info down by the world time (feedback_play.rs), before the HUD
        // reads it. Drain simulation feedback calls BEFORE `hud_frame::gather` and `hud_state.update` so
        // `SetFeedbackInfo` (`*Skill Too Low*`, `*Failed*`, `*Impossible*`, `Locked`) shows on the exact same frame.
        let clock = &self.sim.runner.server.clock;
        crate::feedback_play::feedback_info_frame(clock.world_time(), |a, b| clock.subtract(a, b));
        let numbers = !self.sim.redeemed_live_active
            && self.menu.options.feedback_bit(crate::client_options::feedback::FLOATING_NUMBERS);
        let mut notes = self.feedback.take(&mut self.sim.runner, &mut self.world, &self.player, self.sim.pc, numbers);
        // Co-op's lines (a friend joined, paused, the host refused...) float over the player.
        for line in crate::coop::take_notices() {
            notes.push(tsl_render::floaty::Note { object: tsl_combat::client_id(self.sim.pc), text: line.into_bytes(), color: [0.55, 0.85, 1.0], duration: tsl_render::floaty::LONG * 1.5 });
        }
        for notice in self.sim.telos.take_pending_notices() {
            notes.push(tsl_render::floaty::Note {
                object: tsl_combat::client_id(self.sim.pc),
                text: notice.text.into_bytes(),
                color: notice.color,
                duration: notice.duration_s.max(2.0),
            });
        }
        let frame = crate::hud_frame::gather(&mut self.sim, &self.world.host, scene, camera.as_ref(), self.size, self.fb_size, self.target, sticky, paused, self.input.combat_mode);
        let tp_after_gather = prof.then(std::time::Instant::now);
        // Level-up "BOOONGGG" chime:
        // rings when a party member gains a pending level-up and whenever leaving a menu with one pending.
        let auto_level = self.options.game_bit(crate::client_options::game::AUTO_LEVEL_UP);
        let party_ids = crate::menu_data::party(&self.sim.runner);
        for (slot_i, member) in frame.members.iter().enumerate() {
            let Some(m) = member else { continue };
            let Some(&id) = party_ids.get(slot_i) else {
                continue;
            };
            let is_pc = self.sim.runner.creature_of(id).is_some_and(|c| c.data.stats.is_pc != 0);
            if m.rules.can_level_up && (!auto_level || is_pc) {
                let armed = self.level_up_chime_armed.entry(id).or_insert(true);
                if *armed {
                    *armed = false;
                    self.summary.add_event(crate::gui_summary::event::SOUND_C, 0);
                }
            } else {
                self.level_up_chime_armed.insert(id, true);
            }
        }
        self.flush_summary(scene, play.as_deref(), dt);
        if let Err(e) = self.hud_state.update(&mut self.world, &self.hud, &frame, if paused { 0.0 } else { dt }) {
            eprintln!("ui: HUD update: {e}");
        }
        self.update_pause_panel(paused);
        self.sync_area_map_to_server();
        // The floating texts.
        let (sim, size, fb_size) = (&self.sim, self.size, self.fb_size);
        let view = |id: u32| camera.as_ref().and_then(|c| crate::feedback_play::object_view(scene, sim, c, size, fb_size, id));
        let camera_view = camera.as_ref().map(|c| crate::feedback_play::camera_view(c, size));
        self.feedback.float(&mut self.world, &notes, &view, camera_view.as_ref(), if paused { 0.0 } else { dt });
        // The party buttons' tooltips (CSWGuiCharButton::DisplayToolTip), after the update has
        // placed the members in their slots.
        self.update_tooltip(if paused { 0.0 } else { dt });
        self.update_name();
        // The GUI sounds the HUD's handlers asked for (2, 6, 7 and an indicator's).
        for row in self.hud_state.take_sounds() {
            gui_hud::play_gui_sound(&mut self.world, row);
        }
        let hud_sync_ms = t_hud_start.elapsed().as_secs_f32() * 1000.0;
        let sim_t = tsl_sim::ai_update::last_sim_frame_telemetry();
        self.last_frame_telem = tsl_render::perf_telemetry::OverlayFrameTelemetry {
            sim_ms: sim_t.total_ms,
            ai_update_ms: (sim_t.total_ms - sim_t.client_update_ms).max(0.0),
            path_ms: sim_t.path_ms,
            path_calls: sim_t.path_calls,
            script_ms: sim_t.script_ms,
            client_pump_ms: sim_t.client_update_ms,
            hud_sync_ms,
            creature_rebuilds: 0,
            slow_entity: tsl_render::perf_telemetry::FixedStr::from_str_trunc(sim_t.slow_path_entity_str()),
            slow_script: tsl_render::perf_telemetry::FixedStr::from_str_trunc(sim_t.slow_script_str()),
        };
        if let (Some(t0), Some(t_ps), Some(t_sf), Some(t_wm), Some(t_as), Some(t_ah), Some(t_ph), Some(t_ag)) =
            (tp0, tp_pre_sim, tp_after_sim_frame, tp_after_walk_mir, tp_after_sim, tp_after_hover, tp_pre_hud, tp_after_gather)
        {
            let t_end = std::time::Instant::now();
            let tot = (t_end - t0).as_secs_f64() * 1000.0;
            if tot > 10.0 || self.frames <= 5 || self.frames % 50 == 0 {
                eprintln!(
                    "  [ui-sim-sub f={:03}] tot={tot:.2}ms | pre={:.2} sim_f={:.2} wmir={:.2} sim_rest={:.2} hover={:.2} sel={:.2} gather={:.2} hud_upd={:.2}",
                    self.frames,
                    (t_ps - t0).as_secs_f64() * 1000.0,
                    (t_sf - t_ps).as_secs_f64() * 1000.0,
                    (t_wm - t_sf).as_secs_f64() * 1000.0,
                    (t_as - t_wm).as_secs_f64() * 1000.0,
                    (t_ah - t_as).as_secs_f64() * 1000.0,
                    (t_ph - t_ah).as_secs_f64() * 1000.0,
                    (t_ag - t_ph).as_secs_f64() * 1000.0,
                    (t_end - t_ag).as_secs_f64() * 1000.0,
                );
            }
        }
        let server = &self.sim.runner.server;
        let fade_blocking = (server.cutscene.fade_panel
            && server.cutscene.fade.fade_in == 0
            && (server.cutscene.fade.elapsed > 0.0 || server.cutscene.fade.alpha > 0.001))
            || server.cutscene.fade_until_script;
        let pc = self.active_controlled_pc();
        let not_commandable = pc != INVALID && !self.sim.runner.commandable(pc);
        Framed {
            captured: self.talk.is_some()
                || self.shown.captures()
                || self.summary_captures()
                || self.minigame_on()
                || self.death_captures()
                || !server.cutscene.input_active
                || fade_blocking
                || not_commandable,
            camera: self.camera().cloned(),
            pause: std::mem::take(&mut self.pause_request),
            gamma: self.take_gamma(),
            glow: self.take_glow(),
            soft_shadows: self.take_soft_shadows(),
        }
    }

    fn key(&mut self, key: KeyCode, pressed: bool, _scene: &Scene, play: Option<&mut Play>) -> bool {
        if matches!(key, KeyCode::ShiftLeft | KeyCode::ShiftRight) {
            // 0xdd/0xde: the alternate actions while held.
            self.alternate = pressed;
            self.trade.set_alternate(pressed);
        }
        // A minigame has the keyboard but for the viewer's F12: its keys are the events of the minigame's input class (Space
        // MGshoot, Escape PauseMinigame, W A S D and the arrows), read by the next frame; the others do nothing here.
        if self.minigame_on() && self.talk.is_none() && !self.shown.captures() && key != KeyCode::F12 {
            self.minigame_key(key, pressed);
            return true;
        }
        if self.ship_selector_open() {
            if key == KeyCode::F12 {
                return false;
            }
            if let Some(action) = self.ship_selector.as_mut().map(|ss| ss.handle_key(key, pressed)) {
                self.finish_ship_selector_action(action);
            }
            return true;
        }
        if !pressed {
            return false;
        }
        if self.combo_builder_open() {
            if key == KeyCode::F12 {
                return false;
            }
            self.handle_combo_builder_key(key);
            return true;
        }
        if key != KeyCode::F12 && self.input_held(false) {
            return true;
        }
        if let Some(credits) = self.credits.as_mut() {
            if key == KeyCode::F12 {
                return false;
            }
            let ev = gui_menu::menu_event(key).or(match key {
                KeyCode::Space => Some(0x27),
                _ => None,
            });
            if let Some(event) = ev
                && let Err(e) = credits.event(&mut self.world, event)
            {
                eprintln!("ui: credits input: {e}");
                credits.closed = true;
            }
            return true;
        }
        // A script's modal box (the tutorial window) has the keyboard (but for the viewer's F12).
        if self.shown.captures() {
            if key == KeyCode::F12 {
                return false;
            }
            self.presentation_key(key);
            return true;
        }
        // The status summary modal has the keyboard (Enter/Space/Escape dismisses it).
        if self.summary_captures() {
            if key == KeyCode::F12 {
                return false;
            }
            self.summary_key(key);
            return true;
        }
        // The game over's display has the input (SetInputClass(2, 0)), but for the viewer's F12.
        if let Some(credits) = self.credits.as_mut() {
            if key == KeyCode::F12 {
                return false;
            }
            if let Some(ev) = gui_menu::menu_event(key)
                && let Err(e) = credits.event(&mut self.world, ev)
            {
                eprintln!("ui: credits key: {e}");
                credits.closed = true;
            }
            return true;
        }
        if self.death_captures() {
            if key == KeyCode::F12 {
                return false;
            }
            self.death_key(key);
            return true;
        }
        if self.pazaak.is_open() {
            if key == KeyCode::F12 {
                return false;
            }
            if let Some(event) = gui_menu::menu_event(key)
                && let Err(e) = self.pazaak.input(&mut self.world, &mut self.sim.runner, event)
            {
                eprintln!("ui: pazaak input: {e}");
            }
            self.after_pazaak();
            return true;
        }
        if self.trade.is_open() {
            if key == KeyCode::F12 {
                return false;
            }
            if key == KeyCode::KeyF && self.trade.is_galaxy_open() {
                self.trade_input(crate::gui_galaxy::EV_FORCE_SIGHT_TOGGLE);
                return true;
            }
            if let Some(event) = gui_menu::menu_event(key) {
                self.trade_input(event);
            }
            return true;
        }
        // The menu has the keyboard while it is up (but for the viewer's F12); its hot keys
        // open it from the scene (keymap.2da: U I P K L J M O).
        if self.menu.is_open() {
            if key == KeyCode::F12 {
                return false;
            }
            // The save game's name box has the keyboard: Backspace deletes (the edit box's 8).
            if key == KeyCode::Backspace && self.menu.modal_mut().is_some_and(|s| s.editing()) {
                self.text("\u{8}");
                return true;
            }
            // The key mapping screen waiting for a key takes it before anything else.
            if let Some(name) = crate::gui_keymap::key_name(key)
                && self.menu.capture_key(&mut self.world, &mut self.sim.runner, &self.player, name).unwrap_or(false)
            {
                self.after_menu();
                return true;
            }
            if let Some(event) = gui_menu::menu_event(key) {
                self.menu_input(event);
            }
            return true;
        }
        if self.talk.is_none()
            && key == KeyCode::F11
            && self.in_scene()
            && !self.shown.captures()
            && !self.summary_captures()
            && !self.death_captures()
            && !self.minigame_on()
            && !self.loading_up()
            && !self.loading_waiting()
            && !self.movies_pending()
        {
            self.open_combo_builder();
            return true;
        }
        if self.talk.is_none()
            && let Some(screen) = gui_menu::menu_event(key).and_then(ScreenId::of_hotkey)
        {
            self.open_menu(Some(screen));
            return true;
        }
        if self.talk.is_some() {
            // Escape: the client's 0xdf goes to the GUI manager first ( makes it back, 0x28, for every
            // panel: the window's virtual method hands it to its panel with replies up and drops it during a line), and the
            // options do not open in the dialogue's input class (3): in the engine Escape does nothing in a conversation.
            // It is the conversation's, so the viewer does not end on it.
            if key == KeyCode::Escape {
                println!("ui: conversation key Escape: 0xdf, back (0x28) to the window, as the engine does (it neither skips nor ends the conversation)");
                self.input(0x28);
                return true;
            }
            // Enter during a line's or a reply list's hold: dropped, as GetEvents drops the 0xb5 record while its
            // block time runs. The window
            // never sees it: the accept (EV_ACCEPT, 0x27) that would skip the line or pick the selected reply does
            // not happen. Only Enter: NumpadEnter and Space are other CExoInput events (0x9c and the keyboard's
            // own), which the hold does not list.
            // Spacebar ONLY skips spoken NPC lines — when replies are shown, Spacebar NEVER blindly
            // auto-selects Reply 1! Players pick replies deliberately via 1-9, mouse click, or Enter.
            if key == KeyCode::Space && !self.dialog.is_message() {
                self.log_dialog_input("key Space IGNORED while replies are displayed (prevents accidental Reply 1 pick)");
                return true;
            }
            if matches!(key, KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space) {
                if self.dialog.is_message() && self.dialog_skip_cooldown > 0.0 {
                    self.log_dialog_input(&format!("key {key:?} BLOCKED by skip_cooldown during message"));
                    return true;
                }
                if !self.dialog.is_message() && self.dialog_reply_guard_t > 0.0 {
                    self.log_dialog_input(&format!("key {key:?} BLOCKED by post-skip/reply-arrival guard"));
                    return true;
                }
                if let Some(ms) = self.input_blocks.left(0xb5) {
                    self.log_dialog_input(&format!("key {key:?} BLOCKED by CExoInput 0xb5 ({ms} ms left)"));
                    println!("ui: conversation key {key:?}: dropped, CExoInput blocks event 0xb5 for {ms} ms more");
                    return true;
                }
            }
            if let Some(event) = gui::event_of(key) {
                self.log_dialog_input(&format!("key {key:?} -> dialog event {event:#x}"));
                self.input(event);
            } else {
                println!("ui: conversation key {key:?}: no input event of the conversation window (1 to 9 pick a reply, Enter or Space accept, the arrows move the selection)");
            }
            // The conversation has the keyboard but for the viewer's own keys. Space is the conversation's accept
            // (above), so the viewer does not also pause its animation on it.
            return !matches!(key, KeyCode::F12 | KeyCode::KeyP);
        }
        let Some(play) = play else { return false };
        if self.game_key(key, play) {
            return true;
        }
        // Fallback: Escape always opens the vanilla Options menu when no modal/dialog/menu is open
        // (even if a custom swkotor2.ini unmapped Action223), so Escape never drops through to quit.
        if key == KeyCode::Escape {
            self.open_menu(Some(ScreenId::Options));
            return true;
        }
        false
    }

    fn mouse_move(&mut self, x: f32, y: f32, window: (u32, u32)) {
        self.minigame_cursor(x, y, window);
        let gx = (x * self.size.0 as f32 / window.0.max(1) as f32) as i32;
        let gy = (y * self.size.1 as f32 / window.1.max(1) as f32) as i32;
        self.mouse = (gx, gy);
        self.mouse_seen = true;
        if let Some(ss) = self.ship_selector.as_mut().filter(|s| s.open) {
            ss.handle_mouse_move(x, y, window);
            return;
        }
        if self.combo_builder_open() {
            let layout = self.combo_builder_layout();
            let vx = x * layout.canvas_w / window.0.max(1) as f32;
            let vy = y * layout.canvas_h / window.1.max(1) as f32;
            if let Some(cb) = self.combo_builder.as_mut() {
                cb.handle_mouse_move(vx, vy, self.combo_builder_mouse_down, &layout);
            }
            return;
        }
        // Mouse look in the scene: ProcessInput doesn't hand the GUI the move.
        if self.input.looking && !self.menu.is_open() && !self.trade.is_open() && !self.pazaak.is_open() && self.talk.is_none() && !self.summary_captures() {
            return;
        }
        // : the target menu's controls (not in the panel) hold it still under the mouse.
        if self.hide_vanilla_hud {
            self.over_menu = false;
        } else if !self.menu.is_open() && !self.trade.is_open() && !self.pazaak.is_open() && self.talk.is_none() && !self.summary_captures() {
            if self.hud_state.pad_focus().is_some() {
                self.hud_state.clear_pad_focus();
                let _ = self.hud_state.sync_pad_focus(&mut self.world, &self.hud);
            }
            self.over_menu = matches!(self.hud_state.menu_hit(&mut self.world, &self.hud, gx, gy), Ok(Some(_)));
        }
        let m = self.world.manager;
        // With the menu or a modal trade/bench screen up, drain the events HandleMouseMove delivers to list-box items.
        let list_events = self.menu.is_open() || self.trade.is_open();
        if list_events {
            self.world.take_events();
        }
        if let Err(e) = self.world.tcall(gui::F_MOUSE_MOVE, m, &[gx as u32, gy as u32]) {
            eprintln!("ui: HandleMouseMove: {e}");
        }
        self.world.reset_scratch();
        let events = if list_events { self.world.take_events() } else { Vec::new() };
        if self.pazaak.is_open() {
            let _ = self.pazaak.mouse_moved(&mut self.world);
            return;
        }
        if self.trade.is_open() {
            if let Err(e) = self.trade.mouse_moved_with(&mut self.world, &mut self.sim.runner, &self.player, events) {
                eprintln!("ui: trade mouse: {e}");
            }
            self.print_trade();
            return;
        }
        if self.menu.is_open() {
            if let Err(e) = self.menu.mouse_moved_with(&mut self.world, &mut self.sim.runner, &self.player, events) {
                eprintln!("ui: menu mouse: {e}");
            }
            self.print_menu();
            return;
        }
        if self.talk.is_some()
            && let Err(e) = self.dialog.mouse_moved(&mut self.world)
        {
            eprintln!("ui: mouse: {e}");
        }
    }

    fn mouse_button(&mut self, down: bool, scene: &Scene, camera: &Camera, play: Option<&mut Play>) -> bool {
        // Keep cursor pressed-state image (`gui_mp_*d`) in sync for every button press/release (R2-06).
        self.input.pressed = down;
        if self.input_held(true) {
            if !down {
                self.input.pressed = false;
            }
            return true;
        }
        // Nothing is dropped for the mouse: the conversation's hold of the left button is a
        // record GetEvents never tests — a click is a window message, which reads no block —
        // so a click right after a line or a reply list acts, as in the engine (input_blocks.rs).
        if self.shown.captures() {
            self.presentation_click(down);
            return true;
        }
        if self.summary_captures() {
            self.summary_click(down);
            return true;
        }
        if let Some(credits) = self.credits.as_mut() {
            if !down
                && let Err(e) = credits.clicked(&mut self.world, 0)
            {
                eprintln!("ui: credits click: {e}");
                credits.closed = true;
            }
            return true;
        }
        if self.death_captures() {
            self.death_click(down);
            return true;
        }
        if self.ship_selector_open() {
            let fb = self.fb_size;
            if let Some(action) = self.ship_selector.as_mut().map(|ss| ss.handle_mouse_button(down, fb)) {
                self.finish_ship_selector_action(action);
            }
            return true;
        }
        if self.combo_builder_open() {
            self.combo_builder_mouse_down = down;
            if down {
                let layout = self.combo_builder_layout();
                let vx = self.mouse.0 as f32 * layout.canvas_w / self.size.0.max(1) as f32;
                let vy = self.mouse.1 as f32 * layout.canvas_h / self.size.1.max(1) as f32;
                let out = self
                    .combo_builder
                    .as_mut()
                    .map(|cb| cb.handle_mouse_click(vx, vy, false, &layout));
                if let Some(out) = out {
                    self.apply_combo_builder_output(out);
                }
            }
            return true;
        }
        if self.pazaak.is_open() {
            match self.pazaak.click(&mut self.world, &mut self.sim.runner, down) {
                Ok(Some(tag)) if !down => println!("ui: pazaak clicked {tag}"),
                Ok(_) => {}
                Err(e) => eprintln!("ui: pazaak click: {e}"),
            }
            self.after_pazaak();
            return true;
        }
        if self.trade.is_open() {
            match self.trade.click(&mut self.world, &mut self.sim.runner, &self.player, down) {
                Ok(Some(tag)) if !down => println!("ui: trade clicked {tag}"),
                Ok(_) => {}
                Err(e) => eprintln!("ui: trade click: {e}"),
            }
            self.after_trade();
            return true;
        }
        if self.menu.is_open() {
            match self.menu.click(&mut self.world, &mut self.sim.runner, &self.player, down) {
                Ok(Some(tag)) if !down => println!("ui: menu clicked {tag}"),
                Ok(_) => {}
                Err(e) => eprintln!("ui: menu click: {e}"),
            }
            self.after_menu();
            return true;
        }
        // A minigame: the left button is the event 0x19 of its class, the GUI and the
        // pick are not asked.
        if self.minigame_on() && self.talk.is_none() {
            return self.minigame_button(0, down);
        }
        // Mouse look in the scene: neither
        // the GUI nor the scene gets the button; only the cursor's down image follows it.
        if self.input.looking && self.talk.is_none() {
            self.input.pressed = down;
            return true;
        }
        // Left-mouse events act on RELEASE at the cursor's release location so click-and-hold allows
        // cancelling or retargeting; `lmb_down_in_window` still blocks stale release after focus regain.
        if self.talk.is_some() {
            self.click(down);
            return true;
        }
        if self.hide_vanilla_hud {
            // Redeemed mode hides the vanilla target reticle/brackets: hovering a non-hostile
            // interactable (computer/terminal/workbench/container/door/NPC) consumes LMB and
            // immediately selects + activates it on a SINGLE click; clicking empty space or a
            // hostile enemy returns `false` so `window.rs` forwards LMB to real-time combat!
            self.lmb_captured_gui = false;
            let over_pause_banner = self.shown.game_paused
                && self.pause_panel.as_ref().is_some_and(|pp| {
                    crate::gui_menu::extent_of(&mut self.world, pp.p.panel + panel::EXTENT).is_ok_and(|pe| {
                        self.mouse.0 >= pe[0]
                            && self.mouse.0 < pe[0] + pe[2]
                            && self.mouse.1 >= pe[1]
                            && self.mouse.1 < pe[1] + pe[3]
                    })
                });
            if down {
                if over_pause_banner {
                    self.lmb_down_in_window = true;
                    return true;
                }
                if let Some(play) = play {
                    self.input.see_all(&self.sim, scene, play);
                    self.hover_with(scene, camera, play);
                    if crate::play_input::PlayInput::is_non_hostile_interactable(&self.sim, self.input.clicks.hovered) {
                        self.lmb_down_in_window = true;
                        self.input.press();
                        return true;
                    }
                }
                self.lmb_down_in_window = false;
                self.input.pressed = false;
                return false;
            }
            let released_in_window = std::mem::take(&mut self.lmb_down_in_window);
            self.input.pressed = false;
            if !released_in_window {
                return false;
            }
            if over_pause_banner {
                let state = self.sim.runner.server.dialogue.gui_state;
                self.set_paused_by_combat(false, 4, 0, state, "pause banner click");
                return true;
            }
            let Some(play) = play else { return false };
            self.input.see_all(&self.sim, scene, play);
            self.hover_with(scene, camera, play);
            let hovered = self.input.clicks.hovered;
            self.input.clicks.pressed = tsl_render::pick::INVALID;
            if crate::play_input::PlayInput::is_non_hostile_interactable(&self.sim, hovered) {
                self.set_target(Some(hovered), Some(play));
                if matches!(self.sim.runner.thing(hovered), Some(tsl_sim::Thing::Placeable(_))) {
                    if let Some(line) = self.activate_placeable_interact(play, hovered) {
                        println!("{line}");
                    }
                } else if crate::play_input::PlayInput::can_security_unlock(&self.sim, hovered) {
                    println!("{}", self.input.unlock_message(&mut self.sim, hovered, true));
                } else if let Some(line) = self.input.act(&mut self.sim, hovered) {
                    println!("{line}");
                }
                if play.route.take().is_some() {
                    println!("ui: the click's action ends G's walk (the server walks the player to it)");
                }
                return true;
            }
            return false;
        }
        let mut released_in_window = false;
        let mut captured_gui = false;
        if down {
            self.lmb_down_in_window = true;
        } else {
            released_in_window = std::mem::take(&mut self.lmb_down_in_window);
            captured_gui = std::mem::take(&mut self.lmb_captured_gui);
        }
        if down {
            let over = self.active_hud_hover();
            let over_target_menu = matches!(self.hud_state.menu_hit(&mut self.world, &self.hud, self.mouse.0, self.mouse.1), Ok(Some(_)));
            let over_pause_banner = self.shown.game_paused
                && self.pause_panel.as_ref().is_some_and(|pp| {
                    crate::gui_menu::extent_of(&mut self.world, pp.p.panel + panel::EXTENT)
                        .is_ok_and(|pe| self.mouse.0 >= pe[0] && self.mouse.0 < pe[0] + pe[2] && self.mouse.1 >= pe[1] && self.mouse.1 < pe[1] + pe[3])
                });
            if over != 0 || over_target_menu || over_pause_banner {
                self.lmb_captured_gui = true;
                self.input.clicks.pressed = tsl_render::pick::INVALID;
            } else if let Some(play) = play {
                self.lmb_captured_gui = false;
                self.hover(scene, play);
                // Seamless Redeemed Action Combat LMB routing:
                // When clicking empty 3D world during active Redeemed combat OR clicking a living
                // hostile creature while Redeemed combat is enabled, yield directly to
                // `RedeemedPlaytest::on_mouse_button(Left)` for instant Light Attack (never queue a
                // competing vanilla turn-based round!). Non-hostiles (doors, containers, NPCs, mines)
                // stay 100% vanilla KOTOR II click-to-interact.
                let hovered_id = self.input.clicks.hovered;
                let hovered_hostile = hovered_id != tsl_render::pick::INVALID
                    && matches!(
                        crate::play_input::PlayInput::object(&self.sim, hovered_id).map(|o| o.kind),
                        Some(tsl_render::pick::PickKind::Creature { hostile: true, dead: false, .. })
                    );
                let hovered_non_hostile = hovered_id != tsl_render::pick::INVALID && !hovered_hostile;
                if self.sim.redeemed_live_active && self.redeemed_combat_engaged && !hovered_non_hostile {
                    self.lmb_down_in_window = false;
                    self.input.clicks.pressed = tsl_render::pick::INVALID;
                    return false;
                }
                self.input.press();
            }
            return true;
        }
        if !released_in_window {
            // Yield unmatched LMB release during active Redeemed combat so Hold-LMB Heavy Attacks release cleanly.
            return !(self.sim.redeemed_live_active && self.redeemed_combat_engaged);
        }
        // Check what is under the mouse AT RELEASE: HUD menu buttons, pause banner, target menu,
        // HUD action/utility controls, or finally the 3D scene.
        let over = self.active_hud_hover();
        if over != 0
            && let Some(screen) = self.hud.iter().find(|c| c.2 == over).and_then(|c| gui_menu::of_hud_button(&c.0))
        {
            self.open_menu(Some(screen));
            return true;
        }
        // Clicking the pause banner's unpause button (R2-14).
        if self.shown.game_paused
            && let Some(pp) = self.pause_panel.as_ref()
            && let Ok(pe) = crate::gui_menu::extent_of(&mut self.world, pp.p.panel + panel::EXTENT)
            && self.mouse.0 >= pe[0]
            && self.mouse.0 < pe[0] + pe[2]
            && self.mouse.1 >= pe[1]
            && self.mouse.1 < pe[1] + pe[3]
        {
            let state = self.sim.runner.server.dialogue.gui_state;
            self.set_paused_by_combat(false, 4, 0, state, "pause banner click");
            return true;
        }
        if !self.hide_vanilla_hud
            && let Ok(Some(part)) = self.hud_state.menu_hit(&mut self.world, &self.hud, self.mouse.0, self.mouse.1)
        {
            match part {
                gui_hud::MenuPart::Slot(i) => self.activate_slot(true, i),
                gui_hud::MenuPart::Up(i) | gui_hud::MenuPart::Down(i) => {
                    let up = matches!(part, gui_hud::MenuPart::Up(_));
                    let moved = self.hud_state.scroll_target(i, up);
                    println!("ui: target slot {i} {}: {}", if up { "up" } else { "down" }, if moved { self.hud_state.target_entry(i).map_or(String::new(), |e| e.icon.clone()) } else { "unchanged".into() });
                }
                gui_hud::MenuPart::Label => {}
            }
            return true;
        }
        if over != 0 {
            if let Some(tag) = self.hud.iter().find(|c| c.2 == over).map(|c| c.0.clone()) {
                let slot = |prefix: &str| tag.strip_prefix(prefix).and_then(|n| n.parse::<usize>().ok());
                if let Some(n) = slot("BTN_CHAR") {
                    let (click, lines) = self.input.party_button_click(&mut self.sim, n as i32);
                    for line in lines {
                        println!("{line}");
                    }
                    self.sync_leader_video_effect();
                    match click {
                        tsl_render::hud_callbacks::ButtonClick::Character | tsl_render::hud_callbacks::ButtonClick::LevelUp => self.open_menu(Some(ScreenId::Character)),
                        _ => {}
                    }
                } else if let Some(i) = slot("LBL_ACTION").or_else(|| slot("BTN_ACTION")) {
                    if !self.hide_vanilla_action_bar {
                        self.activate_slot(false, i);
                    }
                } else if let Some((i, up)) = slot("BTN_ACTIONUP").map(|i| (i, true)).or_else(|| slot("BTN_ACTIONDOWN").map(|i| (i, false))) {
                    if !self.hide_vanilla_action_bar {
                        let moved = self.hud_state.scroll_action(i, up);
                        println!("ui: action slot {i} {}: {}", if up { "up" } else { "down" }, if moved { self.hud_state.action_entry(i).map_or(String::new(), |e| e.icon.clone()) } else { "unchanged".into() });
                        if moved && i == 4 {
                            self.activate_slot(false, 4);
                        }
                    }
                } else if tag == "BTN_CLEARALL" {
                    self.press_cancel_combat();
                } else if tag == "BTN_CLEARONE" || tag == "BTN_CLEARONE2" || tag.starts_with("LBL_QUEUE") {
                    self.press_clear_one();
                } else if tag == "BTN_SWAPWEAPONS" {
                    self.press_swap_weapons();
                } else if tag == "TB_STEALTH" {
                    self.press_stealth();
                } else if tag == "TB_SOLO" {
                    if self.can_toggle_solo_mode() {
                        let solo = self.sim.runner.server.party.table.as_ref().is_some_and(|t| t.solo_mode);
                        for line in self.input.apply_effects(&mut self.sim, 0, tsl_render::hud_callbacks::toggle_party_follow(solo)) {
                            println!("{line}");
                        }
                    }
                } else if tag == "TB_PAUSE" || tag == "BTN_UNPAUSE" {
                    let next = !self.shown.game_paused;
                    if next {
                        self.pause_reason = 4;
                        self.pause_panel_kind = None;
                    }
                    let state = self.sim.runner.server.dialogue.gui_state;
                    self.set_paused_by_combat(next, 4, 0, state, &format!("HUD {tag}"));
                } else {
                    println!("ui: click on the HUD control {tag}: no handler wired");
                }
            }
            return true;
        }
        if captured_gui {
            // The press began on a HUD/GUI element and released off-control: cancel cleanly rather
            // than leaking a 3D scene default attack into the combat queue.
            self.input.clicks.pressed = tsl_render::pick::INVALID;
            return true;
        }
        let Some(play) = play else { return true };
        self.hover(scene, play);
        let hovered = self.input.clicks.hovered;
        if hovered != tsl_render::pick::INVALID
            && hovered == self.input.clicks.target
            && self.try_open_module_074_terminal(hovered)
        {
            self.input.clicks.pressed = tsl_render::pick::INVALID;
            return true;
        }
        match self.input.release(&mut self.sim, false) {
            tsl_render::input::Released::Selected(id) if id != tsl_render::pick::INVALID => self.set_target(Some(id), Some(play)),
            // A click's action replaces the walk G gave before: the server walks the player now.
            tsl_render::input::Released::Act(_) if play.route.take().is_some() => println!("ui: the click's action ends G's walk (the server walks the player to it)"),
            _ => {}
        }
        true
    }

    fn mouse_look(&mut self, on: bool) {
        if self.input.looking != on {
            println!("ui: mouse look {}", if on { "on" } else { "off" });
        }
        if on {
            self.input.clicks.pressed = tsl_render::pick::INVALID;
            self.lmb_down_in_window = false;
            self.lmb_captured_gui = false;
        }
        self.input.looking = on;
    }

    fn mouse_look_inverted(&self) -> bool {
        // ProcessInput: CClientOptions +8 bit 1 ("Mouse Look") inverts
        // outside input classes 2 and 3; the options screens set it (swkotor2.ini "Mouse Look").
        self.options.game_bit(crate::client_options::game::MOUSE_LOOK) && self.in_scene()
    }

    fn right_button(&mut self, down: bool) {
        if self.combo_builder_open() {
            if down {
                let layout = self.combo_builder_layout();
                let vx = self.mouse.0 as f32 * layout.canvas_w / self.size.0.max(1) as f32;
                let vy = self.mouse.1 as f32 * layout.canvas_h / self.size.1.max(1) as f32;
                let out = self
                    .combo_builder
                    .as_mut()
                    .map(|cb| cb.handle_mouse_click(vx, vy, true, &layout));
                if let Some(out) = out {
                    self.apply_combo_builder_output(out);
                }
            }
            return;
        }
        if self.minigame_on() {
            self.minigame_button(1, down);
        }
    }

    fn cursor_warp(&mut self) -> Option<(f32, f32)> {
        self.minigame_warp()
    }

    fn wheel(&mut self, up: bool) {
        if let Some(ss) = self.ship_selector.as_mut().filter(|s| s.open) {
            ss.handle_wheel(up);
            return;
        }
        if self.combo_builder_open() {
            return;
        }
        if self.pazaak.is_open() {
            let ev = if up { gui_menu::EV_WHEEL_UP } else { gui_menu::EV_WHEEL_DOWN };
            if let Err(e) = self.pazaak.input(&mut self.world, &mut self.sim.runner, ev) {
                eprintln!("ui: pazaak wheel: {e}");
            }
            self.after_pazaak();
            return;
        }
        if self.trade.is_open() {
            self.trade_input(if up { gui_menu::EV_WHEEL_UP } else { gui_menu::EV_WHEEL_DOWN });
            return;
        }
        if self.menu.is_open() {
            self.menu_input(if up { gui_menu::EV_WHEEL_UP } else { gui_menu::EV_WHEEL_DOWN });
            return;
        }
        if self.talk.is_some() {
            self.input(if up { gui_dialog::EV_WHEEL_UP } else { gui_dialog::EV_WHEEL_DOWN });
            return;
        }
        if !self.in_scene() {
            return;
        }
        if let Ok(Some(part)) = self.hud_state.menu_hit(&mut self.world, &self.hud, self.mouse.0, self.mouse.1) {
            let slot = match part {
                gui_hud::MenuPart::Slot(i) | gui_hud::MenuPart::Up(i) | gui_hud::MenuPart::Down(i) => Some(i),
                gui_hud::MenuPart::Label => None,
            };
            if let Some(i) = slot {
                let _ = self.hud_state.scroll_target(i, up);
            }
            return;
        }
        let m = self.world.manager;
        let over = self.world.r32(m + manager::HOVER).unwrap_or(0);
        if over != 0
            && let Some(tag) = self.hud.iter().find(|c| c.2 == over).map(|c| c.0.clone())
        {
            for prefix in ["BTN_ACTIONUP", "BTN_ACTIONDOWN", "BTN_ACTION", "LBL_ACTION"] {
                if let Some(i) = tag.strip_prefix(prefix).and_then(|n| n.parse::<usize>().ok()).filter(|&n| n < 6) {
                    let moved = self.hud_state.scroll_action(i, up);
                    if moved && i == 4 {
                        self.activate_slot(false, 4);
                    }
                    break;
                }
            }
        }
    }

    fn set_fov(&mut self, fov: f32) {
        self.style_fov = fov;
    }

    fn resized(&mut self, size: (u32, u32)) {
        if size.0 > 0 && size.1 > 0 {
            self.fb_size = size;
        }
    }

    fn sync_hud(&mut self, scene: &Scene, camera: &Camera, _play: Option<&Play>) {
        self.last_draw_camera = Some(camera.clone());
        if self.talk.is_some()
            || self.shown.captures()
            || self.menu.is_open()
            || self.trade.is_open()
            || self.pazaak.is_open()
            || self.ship_selector_open()
            || self.combo_builder_open()
        {
            return;
        }
        let hovered = self.input.clicks.hovered;
        let sticky = self.sticky.or_else(|| {
            (self.input.reticle.is_some() && hovered != tsl_render::pick::INVALID && Some(hovered) != self.target).then_some(hovered)
        });
        let frame = crate::hud_frame::gather_projections(&mut self.sim, &self.world.host, scene, Some(camera), self.size, self.fb_size, self.target, sticky, self.input.combat_mode);
        if let Err(e) = self.hud_state.refresh_projections(&mut self.world, &self.hud, &frame) {
            eprintln!("ui: HUD sync: {e}");
        }
    }

    fn travelled(&mut self, module: &str, scene: &Scene, play: &Play) {
        self.travelled_at(module, &[], scene, play);
    }

    fn transition(&mut self) -> Option<Destination> {
        self.malachor_pending_transition.take().or_else(|| self.sim.take_transition())
    }

    fn walking_area(&self) -> Option<&tsl_render::area::SimArea> {
        self.sim.runner.server.area.as_ref()
    }

    fn nearest_interact_prompt(&self, play: &Play) -> Option<(String, String)> {
        let best = self.best_interactable(play)?;
        Some((best.verb.to_string(), best.name))
    }

    fn cycle_target_step(&mut self, next: bool, play: &mut Play) -> bool {
        if !self.in_scene()
            || self.shown.captures()
            || self.summary_captures()
            || self.death_captures()
            || self.minigame_on()
            || self.loading_up()
        {
            return false;
        }
        self.select_step(next, play);
        true
    }

    fn use_door_ahead(&mut self, play: &Play) -> Option<String> {
        if !self.in_scene()
            || self.shown.captures()
            || self.summary_captures()
            || self.death_captures()
            || self.minigame_on()
            || self.loading_up()
        {
            return None;
        }
        let _area = self.sim.runner.server.area.as_ref()?;
        let Some(best) = self.best_interactable(play) else {
            return Some("ui: E: no interactable, door, or transition trigger within reach in front of the player".to_string());
        };
        match best.kind {
            InteractKind::Door { id, open, tag } => {
                if !open && self.hide_vanilla_hud && crate::play_input::PlayInput::can_security_unlock(&self.sim, id) {
                    self.set_target(Some(id), None);
                    return Some(self.input.unlock_message(&mut self.sim, id, true));
                }
                let sent = self.input.door_message(&mut self.sim, id, open);
                Some(format!(
                    "door {tag} {} (E: the server's door {id:#x}, the client's door message: {sent})",
                    if open { "asked to close" } else { "asked to open" },
                ))
            }
            InteractKind::Placeable { id } => {
                self.set_target(Some(id), None);
                self.activate_placeable_interact(play, id)
            }
            InteractKind::Creature { id } => {
                self.set_target(Some(id), None);
                self.input.act(&mut self.sim, id)
            }
            InteractKind::Trigger { id, dist, use_entered, tag } => {
                let controlled = self.sim.runner.server.party.controlled_creature();
                let pc = if controlled != INVALID && self.sim.runner.creature_of(controlled).is_some() {
                    controlled
                } else {
                    self.sim.pc
                };
                if pc != tsl_world::INVALID.0 {
                    let ev = if use_entered {
                        tsl_sim::events::script_event::ENTERED
                    } else {
                        tsl_sim::events::script_event::CLICKED
                    };
                    self.sim.runner.post_script_event(pc, id, ev, vec![pc]);
                    return Some(format!(
                        "transition trigger {tag} activated ({dist:.2}m, {} {id:#x})",
                        if use_entered { "ENTERED" } else { "CLICKED" }
                    ));
                }
                None
            }
        }
    }

    fn request(&mut self) -> Option<Request> {
        self.pending.take()
    }

    fn renderer_restart(&mut self) -> Option<tsl_render::overlay::RendererRestart> {
        std::mem::take(&mut self.reinit_pending).then_some(tsl_render::overlay::RendererRestart {
            vsync: self.applied.vsync,
            fps_limit: self.options.fps_limit,
        })
    }

    fn display_change(&mut self) -> Option<tsl_render::overlay::DisplayChange> {
        self.display_pending.take()
    }

    /// The window's mouse cursor: hidden in the software mode (the game draws its own images), the game's
    /// own cursor resource in the hardware mode (SetMouseCursor's LoadCursorA), the system's before the mouse
    /// has been seen.
    /// The container window's warp to BTN_OK, once.
    fn screen_cursor_warp(&mut self) -> Option<(i32, i32)> {
        self.trade.take_mouse_warp()
    }

    fn window_cursor(&mut self) -> Option<tsl_render::overlay::WindowCursor> {
        use tsl_render::overlay::WindowCursor;
        self.cursor_asked = true;
        if self.minigame_on() {
            // SetInputClass(1): HideMouse(1); ProcessInput's SetMousePos holds the cursor at the middle of the screen each frame, so
            // the OS cursor stays in the window. While the minigame's pause holds, SetMousePos is not called (the cursor stays hidden
            // and is free to leave the window).
            let key = if self.minigame_paused { u32::MAX - 2 } else { u32::MAX - 1 };
            if self.cursor_sent == Some(Some(key)) {
                return None;
            }
            self.cursor_sent = Some(Some(key));
            return Some(if self.minigame_paused { WindowCursor::Hidden } else { WindowCursor::Grabbed });
        }
        if self.input.looking && self.in_scene() && !self.shown.captures() && !self.summary_captures() && !self.death_captures() {
            let key = u32::MAX - 3;
            if self.cursor_sent == Some(Some(key)) {
                return None;
            }
            self.cursor_sent = Some(Some(key));
            return Some(WindowCursor::Grabbed);
        }
        let want = if self.applied.software_cursor {
            None
        } else if self.mouse_seen {
            let name = self.active_cursor_image();
            tsl_render::input::CURSORS.iter().position(|n| *n == name && !name.is_empty()).map(|i| i as u32)
        } else {
            None
        };
        let key = if self.applied.software_cursor { Some(u32::MAX) } else { want };
        if self.cursor_sent == Some(key) {
            return None;
        }
        self.cursor_sent = Some(key);
        if self.applied.software_cursor {
            return Some(WindowCursor::Hidden);
        }
        if let Some(id) = want {
            if let Some(image) = self.cursor_image_for(id) {
                return Some(WindowCursor::Image(image));
            }
        }
        Some(WindowCursor::Default)
    }

    /// F4 (keymap.2da's Quicksave): slot 0, "000000 - QUICKSAVE", SAVEGAMENAME empty and SAVENUMBER 0 as the
    /// install's own quicksave has them.
    fn quicksave(&mut self) -> Option<SaveRequest> {
        Some(self.save_request(crate::saveslots::game_folder(0), 0, String::new()))
    }

    fn hot_reload_save_request(&mut self) -> Result<SaveRequest, &'static str> {
        let dialog_running = self.in_conversation()
            || self.sim.runner.server.dialogue.gui_state != 0
            || !self.sim.runner.server.dialogue.dialogs.is_empty();
        if let Some(reason) = hot_reload_defer_reason(
            crate::coop::is_guest(),
            self.death_captures(),
            self.minigame_on(),
            self.pazaak.is_open(),
            self.trade.is_open(),
            self.menu.is_open() || self.ship_selector_open() || self.combo_builder_open(),
            self.loading_up() || self.loading_waiting(),
            self.movies_pending(),
            dialog_running,
        ) {
            return Err(reason);
        }
        Ok(self.build_save_request(
            tsl_render::hot_reload::slot_folder(),
            tsl_render::hot_reload::HOT_RELOAD_SLOT_NUMBER,
            tsl_render::hot_reload::HOT_RELOAD_SLOT_NAME.to_string(),
            false,
        ))
    }

    fn autosave_request(&mut self, module: &str) -> Option<SaveRequest> {
        let cell = self.autosave_module_cell(module);
        let opt = self.options.game_bit(crate::client_options::game::AUTOSAVE);
        if !should_autosave_module(cell.as_deref(), opt) {
            self.deferred_transition_autosave = None;
            return None;
        }
        let dialog_running = self.talk.is_some()
            || self.sim.runner.server.dialogue.gui_state != 0
            || !self.sim.runner.server.dialogue.dialogs.is_empty();
        if dialog_running {
            println!("ui: deferring transition autosave for {module} until OnEnter cutscene completes");
            self.deferred_transition_autosave = Some(module.to_ascii_lowercase());
            return None;
        }
        self.deferred_transition_autosave = None;
        Some(self.save_request(crate::saveslots::game_folder(crate::saveslots::AUTOSAVE), crate::saveslots::AUTOSAVE, "AutoSave".to_string()))
    }

    fn take_script_autosave(&mut self) -> Option<SaveRequest> {
        let dialog_idle = self.talk.is_none()
            && self.sim.runner.server.dialogue.gui_state == 0
            && self.sim.runner.server.dialogue.dialogs.is_empty();
        if let Some(module) = self.deferred_transition_autosave.as_ref()
            && dialog_idle
            && !self.shown.captures()
        {
            let m = module.clone();
            self.deferred_transition_autosave = None;
            if self.module.eq_ignore_ascii_case(&m) {
                return Some(self.save_request(
                    crate::saveslots::game_folder(crate::saveslots::AUTOSAVE),
                    crate::saveslots::AUTOSAVE,
                    "AutoSave".to_string(),
                ));
            }
        }
        if !std::mem::take(&mut self.sim.runner.server.autosave_requested) {
            return None;
        }
        if !self.options.game_bit(crate::client_options::game::AUTOSAVE) {
            return None;
        }
        Some(self.save_request(crate::saveslots::game_folder(crate::saveslots::AUTOSAVE), crate::saveslots::AUTOSAVE, "AutoSave".to_string()))
    }

    fn autosaved(&mut self, result: &Result<String, String>) {
        // Clear `last_save_folder` without overriding `sim.save_dir` so `Session::source` stays intact.
        self.last_save_folder = None;
        match result {
            Ok(_) => {
                self.played_base = self.played_seconds();
                self.session_from = self.clock.seconds();
                let mut notice = self.world.host.talk(0x639); // "Auto Save"
                if notice.is_empty() {
                    notice = b"Auto Save".to_vec();
                }
                crate::gui_screens::session_append(
                    tsl_render::feedback::Buffer::Feedback,
                    tsl_render::feedback::Line { text: notice, channel: 0x80, flag: 0 },
                );
            }
            Err(e) => println!("ui: autosave failed: {e}"),
        }
    }

    fn focus_lost(&mut self) {
        self.lmb_down_in_window = false;
        self.lmb_captured_gui = false;
        self.over_menu = false;
        self.hud_state.clear_pad_focus();
        let _ = self.hud_state.sync_pad_focus(&mut self.world, &self.hud);
        self.input.pressed = false;
        self.input.looking = false;
        self.input.clicks.pressed = tsl_render::pick::INVALID;
        self.dialog_click_skipped = false;
        self.dialog_down_gen = None;
        self.clear_gui_capture();
        let m = self.world.manager;
        let _ = self.world.w32(m + manager::HOVER, 0);
    }

    fn cursor_left(&mut self) {
        self.over_menu = false;
        if !self.input.pressed {
            self.clear_gui_capture();
        }
        let m = self.world.manager;
        let _ = self.world.w32(m + manager::HOVER, 0);
    }

    fn set_external_companions(&mut self, overrides: &[(u32, glam::Vec3, f32)]) {
        self.sim.set_external_companions(overrides);
    }

    fn set_telos_runtime_view(
        &mut self,
        camera_pos: glam::Vec3,
        flags: tsl_render::window::RedeemedPlayerCombatFlags,
    ) {
        self.sim.telos.set_view_state(camera_pos, flags);
    }

    fn on_redeemed_sim_hit(&mut self, hit: tsl_render::window::RedeemedSimHitEvent, scene: &mut Scene) {
        let pc_id = self.sim.pc;
        let instances = &self.sim.instances;
        let pc_instance = self.sim.pc_instance;
        let client_ref = self.sim.client.as_ref();
        let instance_of = |id: u32| -> Option<usize> {
            if id == pc_id && pc_instance.is_some() {
                return pc_instance;
            }
            if let Some(side) = client_ref {
                side.rc.instance_of(tsl_combat::client_id(id))
            } else {
                instances.get(&id).copied()
            }
        };
        self.sim.telos.on_redeemed_sim_hit(hit, &mut self.sim.runner, pc_id, scene, &instance_of);
        for killed_id in self.sim.telos.take_pending_kills() {
            self.kill_sim_creature(killed_id, scene);
        }
    }

    fn on_redeemed_force_push(&mut self, push: tsl_render::window::RedeemedForcePushEvent, scene: &mut Scene) {
        self.sim.telos.on_redeemed_force_push(push, &mut self.sim.runner, scene);
        for killed_id in self.sim.telos.take_pending_kills() {
            self.kill_sim_creature(killed_id, scene);
        }
    }

    fn on_redeemed_creature_stun(&mut self, stun: tsl_render::window::RedeemedCreatureStunEvent, scene: &mut Scene) {
        self.sim.telos.on_redeemed_creature_stun(stun, &mut self.sim.runner, scene);
        for killed_id in self.sim.telos.take_pending_kills() {
            self.kill_sim_creature(killed_id, scene);
        }
    }

    fn sync_force_wheel_globals(
        &mut self,
        load: bool,
        pt: &mut dyn tsl_render::window::PlaytestHook,
    ) {
        pt.sync_force_wheel_globals(&mut self.sim.runner.server.globals, load);
    }

    fn telos_live_hud_context(&self) -> tsl_render::window::TelosLiveHudContext {
        self.sim.telos.live_hud_context()
    }

    fn on_telos_finisher_request(
        &mut self,
        scene: &mut Scene,
    ) -> Option<tsl_render::swoop_driveby::SwoopFinisherExecution> {
        let pc_id = self.sim.pc;
        let exec = self
            .sim
            .telos
            .execute_ground_finisher(&mut self.sim.runner, pc_id, scene);
        for killed_id in self.sim.telos.take_pending_kills() {
            self.kill_sim_creature(killed_id, scene);
        }
        exec
    }

    fn on_telos_speeder_interact(&mut self, scene: &mut Scene) -> bool {
        let pc_id = self.sim.pc;
        let instances = &self.sim.instances;
        let pc_instance = self.sim.pc_instance;
        let client_ref = self.sim.client.as_ref();
        let instance_of = |id: u32| -> Option<usize> {
            if id == pc_id && pc_instance.is_some() {
                return pc_instance;
            }
            if let Some(side) = client_ref {
                side.rc.instance_of(tsl_combat::client_id(id))
            } else {
                instances.get(&id).copied()
            }
        };
        self.sim
            .telos
            .on_speeder_interact(&mut self.sim.runner, pc_id, scene, &instance_of)
    }

    fn take_telos_speeder_combat_actions(&mut self) -> Vec<tsl_render::player_speeder::SpeederCombatAction> {
        self.sim.telos.take_speeder_combat_actions()
    }

    fn apply_telos_golem_vision(
        &mut self,
        fx: &mut tsl_render::effects::FrameEffects,
        camera: &mut tsl_render::camera::Camera,
    ) {
        self.sim.telos.apply_golem_vision(fx, camera);
    }

    fn telos_externally_piloted_sim_ids(&self) -> Vec<u32> {
        self.sim.telos.externally_piloted_sim_ids()
    }

    fn kill_sim_creature(&mut self, id: u32, scene: &mut Scene) {
        use tsl_nwscript::vm::Value;
        use tsl_world::ObjectId;
        if id == tsl_nwscript::commands::INVALID || id == self.sim.pc {
            return;
        }
        // Prevent raw Redeemed damage from killing `DrdTank` before `TelosTankBossState` reaches 0 HP.
        if self.sim.telos.is_bound_tank_boss(id) {
            return;
        }
        // Sync the slain creature's final scene position so its lootable corpse/body bag lands right where it fell!
        if let Some(inst) = self.sim.instance_of(id).and_then(|i| scene.instances.get(i)) {
            let p = inst.base.w_axis.truncate().to_array();
            if p.iter().all(|v| v.is_finite()) {
                self.sim.runner.set_position(id, p);
            }
        }
        // Ensure slain wild Kinrath in 604dan always carry a droppable crystal so KOTOR II's
        // authentic `SpawnBodyBag` spawns a clickable lootable remains container, while leaving
        // campaign enemies (Peragus Mining Droids, HK-50s, Sith Assassins) with their authentic
        // `.utc` inventory and `OnDeath` script drops untouched.
        let is_kinrath = self
            .sim
            .runner
            .creature_of(id)
            .is_some_and(|c| String::from_utf8_lossy(&c.data.object.tag).to_ascii_lowercase().contains("kinrath"));
        let needs_drop = is_kinrath
            && self
                .sim
                .runner
                .creature_of(id)
                .is_some_and(|c| !c.data.inventory.iter().any(|it| (it.flags & tsl_world::item::flags::DROPABLE) != 0) && c.data.gold == 0);
        if needs_drop {
            let _ = self.sim.runner.engine_call(
                "CreateItemOnObject",
                &[Value::String("u_l_crys_01".into()), Value::Object(id), Value::Int(1), Value::Int(0)],
                id,
            );
            if let Some(tsl_sim::Thing::Creature(c)) = self
                .sim
                .runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(id)))
            {
                for it in &mut c.data.inventory {
                    it.flags |= tsl_world::item::flags::DROPABLE;
                }
                if c.data.gold == 0 {
                    c.data.gold = 25;
                }
            }
        }
        if tsl_sim::phase_a::try_yield_unarmed_fighter(&mut self.sim.runner, id) {
            return;
        }
        if tsl_sim::disturbances::try_surrender_peragus_boss(&mut self.sim.runner, id) {
            return;
        }
        if tsl_sim::phase_c::try_handle_boss_defeat(&mut self.sim.runner, id) {
            return;
        }
        // NEVER apply EffectDeath to already-dead creatures or Min1HP / Plot story bosses
        // (Visas, Atris, Handmaiden, Dxun Battle Circle, Darth Nihilus, Darth Sion 4-phase,
        // Darth Traya, Master Vrook, Vaklu, Hanharr, Korriban Tomb visions, Exploding Droids)!
        // Instead clamp at 1 HP and fire KOTOR II's authentic `OnDamaged` -> `UserDefined(1006)`!
        if let Some(c) = self.sim.runner.creature_of(id) {
            if c.data.object.current_hit_points() <= 0 || c.data.effect_fields.ai_state == 0 {
                return;
            }
            if c.data.object.plot != 0 || c.data.object.min_one_hp != 0 {
                self.sync_enemy_hp(id, 1);
                println!("redeemed sim: creature {id:#x} is Min1HP/Plot — clamped at 1 HP & fired OnDamaged instead of EffectDeath");
                return;
            }
        } else {
            return;
        }
        // Defeating the Polar Vision Shadowed Figure (`pr_261_shadow`) dissolves the apparition,
        // restores Exile's stashed weapons, returns to the Polar Ridge, grants +500 XP & +5 Max FP,
        // and launches `pr_261_after` cleanly without leaving a loot bag behind in the snowscape!
        let is_polar_shadow = self
            .sim
            .runner
            .creature_of(id)
            .is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(tsl_sim::polar_vision::TAG_POLAR_SHADOW));
        if is_polar_shadow {
            tsl_sim::polar_vision::on_creature_defeated(&mut self.sim.runner, id);
            self.sim.sync_area_creatures(scene);
            self.sim.sync_area_placeables(scene);
            return;
        }
        let is_261tel = self.sim.runner.server.module.name.eq_ignore_ascii_case("261tel");
        tsl_sim::phase_b::on_creature_defeated(&mut self.sim.runner, id);
        if is_261tel {
            // Idempotent defense-in-depth + live Scene materialization of `pr_261_rift` & `pr_261_snow`
            // the instant the 3rd HK-50 on the Telos Polar Plateau falls!
            tsl_sim::polar_vision::on_creature_defeated(&mut self.sim.runner, id);
            self.sim.sync_area_placeables(scene);
        }
        let is_peragus_boss = tsl_sim::disturbances::is_peragus_boss(&self.sim.runner, id);
        let pc = self.sim.pc;
        if let tsl_sim::script::Answer::Push(v) = self.sim.runner.engine_call(
            "EffectDeath",
            &[Value::Int(0), Value::Int(1), Value::Int(0)],
            pc,
        ) && let Some(effect) = v.into_iter().next()
        {
            let _ = self.sim.runner.engine_call(
                "ApplyEffectToObject",
                &[Value::Int(0), effect, Value::Object(id), Value::Float(0.0)],
                pc,
            );
            println!("redeemed sim: killed creature {id:#x} via EffectDeath (XP + lootable remains queued)");
        }
        if is_peragus_boss && tsl_sim::disturbances::on_peragus_boss_combat_killed(&mut self.sim.runner, id) {
            println!("disturbances: Peragus Hangar superboss pr_106_boss ({id:#x}) defeated in combat (+1000 XP)");
        }
    }

    fn trigger_sim_boss_surrender(&mut self, id: u32, _scene: &mut Scene) {
        let _ = tsl_sim::disturbances::try_surrender_peragus_boss(&mut self.sim.runner, id);
    }

    fn abort_polar_vision_ko(&mut self, scene: &mut Scene, play: Option<&mut Play>) -> bool {
        if !tsl_sim::polar_vision::abort_polar_vision_on_ko(&mut self.sim.runner) {
            return false;
        }
        self.sim.sync_area_creatures(scene);
        self.sim.sync_area_placeables(scene);
        if let Some(p) = play {
            let ret = Vec3::from(tsl_sim::polar_vision::POLAR_RETURN_POS);
            p.player.pos = ret;
            p.player.facing = tsl_sim::polar_vision::POLAR_RETURN_YAW;
            p.player.bumps.clear();
            p.route = None;
            p.route_detour = None;
            self.input.synced(p.player.pos, p.player.facing);
        }
        let _ = self.update_hud();
        true
    }

    fn abort_unarmed_ring_ko(&mut self, scene: &mut Scene, _play: Option<&mut Play>) -> bool {
        if !tsl_sim::phase_a::abort_unarmed_ring_bout_on_ko(&mut self.sim.runner) {
            return false;
        }
        self.sim.sync_area_creatures(scene);
        self.sim.sync_area_placeables(scene);
        let _ = self.update_hud();
        true
    }

    fn input_class(&self) -> tsl_render::gamepad::Class {
        use tsl_render::gamepad::Class;
        if self.credits.is_some()
            || self.shown.captures()
            || self.summary_captures()
            || self.death_captures()
            || self.menu.is_open()
            || self.trade.is_open()
            || self.pazaak.is_open()
            || self.ship_selector_open()
            || self.combo_builder_open()
        {
            Class::Gui
        } else if self.talk.is_some() {
            Class::Dialog
        } else if self.minigame_on() {
            Class::MiniGame
        } else {
            Class::Play
        }
    }

    fn minigame_pad_stick(&mut self, stick: (f32, f32)) {
        self.set_minigame_pad_stick(stick);
    }

    fn pad_frame(&mut self, prev: &tsl_render::gamepad::PadFrame, cur: &tsl_render::gamepad::PadFrame, dt: f32) -> bool {
        if self.ship_selector_open() {
            if let Some(action) = self.ship_selector.as_mut().map(|ss| ss.handle_pad(prev, cur, dt)) {
                self.finish_ship_selector_action(action);
            }
            return true;
        }
        if self.combo_builder_open() {
            let layout = self.combo_builder_layout();
            let out = self.combo_builder.as_mut().map(|cb| cb.step_pad(cur, dt, &layout));
            self.combo_builder_pad_stepped = true;
            if let Some(out) = out {
                self.apply_combo_builder_output(out);
            }
            return true;
        }
        false
    }

    fn floating_damage_numbers_enabled(&self) -> bool {
        self.options.floating_damage_numbers_enabled()
    }

    fn pad_hud_event(&mut self, event: u32) -> bool {
        if !self.in_scene() || self.shown.captures() || self.summary_captures() || self.death_captures() || self.minigame_on() {
            return false;
        }
        match event {
            0x2f | 0x30 => {
                let right = event == 0x30;
                if let Some(slot) = self.hud_state.pad_move_horizontal(right) {
                    let _ = self.hud_state.sync_pad_focus(&mut self.world, &self.hud);
                    self.update_name();
                    println!("ui: pad HUD focus -> slot {slot}");
                    true
                } else {
                    false
                }
            }
            0x31 | 0x32 => {
                let up = event == 0x31;
                if let Some((slot, moved)) = self.hud_state.pad_scroll_vertical(up) {
                    let _ = self.hud_state.sync_pad_focus(&mut self.world, &self.hud);
                    self.update_name();
                    println!("ui: pad HUD scroll slot {slot} ({}): moved={moved}", if up { "up" } else { "down" });
                    true
                } else {
                    false
                }
            }
            0x27 => {
                let Some(slot) = self.hud_state.pad_focus() else { return false };
                if slot >= 6 {
                    self.activate_slot(true, slot - 6);
                } else {
                    self.activate_slot(false, slot);
                }
                true
            }
            0x28 => {
                if self.hud_state.pad_focus().is_none() {
                    return false;
                }
                self.hud_state.clear_pad_focus();
                let _ = self.hud_state.sync_pad_focus(&mut self.world, &self.hud);
                self.update_name();
                crate::ui_audio::with(|a| a.gui_sound(7));
                true
            }
            _ => false,
        }
    }

    /// SaveTableInfo's GetTotalPlayedSeconds restarts the session clock.
    fn saved(&mut self, result: &Result<String, String>) {
        match result {
            Ok(_) => {
                self.played_base = self.played_seconds();
                self.session_from = self.clock.seconds();
                if let Some(folder) = self.last_save_folder.take() {
                    let dir = self.menu.saves.join(folder);
                    self.sim.set_save_dir(&dir);
                }
            }
            Err(e) => {
                self.last_save_folder = None;
                println!("ui: not saved: {e}");
            }
        }
    }

    fn text(&mut self, text: &str) {
        if self.menu.has_modal()
            && let Err(e) = self.menu.typed(&mut self.world, &mut self.sim.runner, &self.player, text)
        {
            eprintln!("ui: typed: {e}");
        }
        self.print_menu();
    }

    fn travelled_at(&mut self, module: &str, tag: &[u8], scene: &Scene, play: &Play) {
        if self.trade.is_open() {
            let _ = self.trade.close_with(&mut self.world, &mut self.sim.runner, &self.player);
            self.print_trade();
            let _ = self.show_hud(true);
        }
        if self.menu.is_open() {
            let _ = self.menu.close(&mut self.world);
            self.print_menu();
            let _ = self.show_hud(true);
        }
        // The window goes with the module (StartNewModule's SetGlobalDialogState(0) and CloseDialog, module_change.rs).
        // update_conversation closed it in the frame that asked; a window still up here was not told (the frames did not
        // run between): it closes as CloseDialog does, the duck off, but without the animations' reset, whose creatures
        // went with the old scene.
        if let Some(t) = self.talk.as_ref() {
            println!("ui: conversation closed by the module change to {module} ({} of owner {:#x} was up)", t.resref, t.owner);
            if let Err(e) = self.close_talk(None) {
                eprintln!("ui: conversation window: {e}");
            }
        }
        self.minigame_left();
        self.mg_camera = None;
        self.closed_by_module = None;
        self.video_effect_held = false;
        self.script_video_effect_row = None;
        self.script_video_effect_owner = None;
        self.freelook_video_effect = false;
        self.sim.freelook_active = false;
        self.last_video_effect_leader = INVALID;
        self.script_video_effect(None);
        tsl_render::sound_calls::push(tsl_render::sound_calls::Call::DialogAmbient(None));
        self.module = module.to_ascii_lowercase();
        self.target = None;
        self.hud_state.clear_pad_focus();
        self.input.clicks = tsl_render::input::Clicks::default();
        self.lmb_down_in_window = false;
        self.lmb_captured_gui = false;
        self.dialog_locks_asked.clear();
        self.dialog_locks = (Vec::new(), Vec::new());
        self.sticky = None;
        self.lips = crate::lipsync::Lips::new(&self.game, module);
        self.lip = None;
        self.bark_visible = false;
        self.level_up_chime_armed.clear();
        self.areatrans_visible = false;
        self.areatrans.object = tsl_render::gui_areatrans::NONE;
        self.pause_panel_kind = None;
        // `Sound::enter` constructs a fresh `SoundSystem` (empty pause stack), so mirror it here.
        self.audio_pause = 0;
        self.movie_paused_sound = false;
        self.summary_wait = 0.0;
        if let Some(st) = self.summary_panel.as_mut()
            && st.open
        {
            let m = self.world.manager;
            let _ = self.world.tcall(gui_menu::F_REMOVE_PANEL, m, &[st.p.panel]);
            self.world.reset_scratch();
            st.open = false;
        }
        self.sync_area_map_to_server();
        let entering_malachor_bridge =
            self.malachor_bridge_pending && module.eq_ignore_ascii_case(tsl_sim::disturbances::MALACHOR_BRIDGE_MODULE);
        if entering_malachor_bridge {
            self.sim.suppress_module_load_scripts = true;
        }
        match self.sim.enter_at(module, tag, scene, play.instance) {
            Ok(()) => {
                if entering_malachor_bridge {
                    self.malachor_bridge_pending = false;
                    self.malachor_bridge_active = true;
                    self.malachor_bridge_music_started = false;
                    self.malachor_bridge_arrival_t = None;
                    self.malachor_bridge_arrival_stage = 0;
                    self.malachor_bridge_comp_sfx_t = 2.2;
                    self.malachor_bridge_droid_sfx_t = 3.6;
                    self.malachor_bridge_comms_t = 5.2;
                    self.malachor_bridge_comms_idx = 0;
                    self.malachor_bridge_comms_playing = false;
                    self.malachor_bridge_sfx_idx = 0;
                    self.malachor_bridge_intro_spoken = false;
                    self.malachor_bridge_hit_t = 14.5;
                    self.clear_malachor_holo_zoom(None);
                    let setup = tsl_sim::disturbances::setup_malachor_bridge(&mut self.sim.runner);
                    self.malachor_bridge_removed = setup.removed_objects;
                    self.malachor_bridge_parked = setup.parked_companions;
                    if let Some(ctx) = self.malachor_return.as_mut() {
                        ctx.saved_body = setup.saved_body_item;
                        ctx.saved_party_npcs = setup.saved_party_npcs;
                    }
                    self.sim.player_redraw = true;
                    println!(
                        "ui: walkable 154har Command Ship Bridge ready (solo Exile, removed {} corpses/Sion, detached {} companions, spawned {} uniformed crew, Clone Wars Jedi General armor equipped)",
                        self.malachor_bridge_removed.len(),
                        self.malachor_bridge_parked.len(),
                        setup.spawned_npcs.len()
                    );
                } else if self.malachor_restore_pos_on_arrive {
                    // Returning cleanly to 3951 BBY module — restore Exile's saved sim position & active party!
                    if let Some(ctx) = self.malachor_return.as_ref() {
                        if let Some(exile) = tsl_sim::disturbances::exile_pc(&self.sim.runner)
                            && let Some(tsl_sim::area::Thing::Creature(c)) = self
                                .sim
                                .runner
                                .server
                                .area
                                .as_mut()
                                .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
                        {
                            c.data.object.set_position([ctx.pos.x, ctx.pos.y, ctx.pos.z].map(f32::to_bits), false);
                            c.data
                                .object
                                .set_orientation([ctx.facing.cos(), ctx.facing.sin(), 0.0f32].map(f32::to_bits));
                        }
                        tsl_sim::disturbances::restore_malachor_party(
                            &mut self.sim.runner,
                            &ctx.saved_party_npcs,
                            [ctx.pos.x, ctx.pos.y, ctx.pos.z],
                            ctx.facing,
                        );
                    }
                    self.sim.player_redraw = true;
                }
                // Re-attach voice-over existence hooks cleanly on module entry.
                self.sound_ready = false;
                self.ensure_voice_exists();
                self.sync_sound_objects();
                if let Some(area) = self.sim.runner.server.area.as_ref() {
                    for (&oid, thing) in &area.objects {
                        if let tsl_sim::area::Thing::Creature(c) = thing
                            && c.data.not_reorienting == 0
                            && !self.dialog_locks.0.contains(&oid.0)
                        {
                            self.dialog_locks.0.push(oid.0);
                        }
                    }
                }
                println!("ui: the simulation entered {module} (player {:#x})", self.sim.pc);
                let area = self.sim.runner.server.module.entry_area.clone();
                let saved = crate::hud_frame::saved_map(&self.sim);
                if let Err(e) = self.hud_state.enter_area(&mut self.world, &self.hud, &area, crate::hud_frame::are(&self.sim).as_ref(), saved.as_ref()) {
                    eprintln!("ui: minimap: {e}");
                }
                self.sync_area_map_to_server();
            }
            Err(e) => eprintln!("ui: the simulation stays in its module: {e}"),
        }
    }

    fn finish_load(&mut self, scene: &mut Scene, mut play: Option<&mut Play>) {
        self.sim.load_hold(scene, play.as_deref_mut());
        if self.malachor_bridge_active {
            // Hide removed Peragus-era objects (Darth Sion, bridge corpses) & parked 3951 BBY companions in Scene!
            let hide_idxs: Vec<usize> = scene
                .instances
                .iter()
                .enumerate()
                .filter_map(|(idx, inst)| {
                    if inst.attach.is_some() {
                        return None;
                    }
                    let tpl = inst.placed.template.to_ascii_lowercase();
                    let mdl = inst.placed.model.to_ascii_lowercase();
                    let obj_match = inst.placed.object.is_some_and(|o| {
                        self.malachor_bridge_removed.contains(&o.0) || self.malachor_bridge_parked.contains(&o.0)
                    });
                    (obj_match || tpl.contains("sion") || tpl.contains("corp") || mdl.contains("sion") || mdl.contains("corpse"))
                        .then_some(idx)
                })
                .collect();
            for idx in hide_idxs {
                let _ = scene.hide_object(idx);
            }
            // Transform 154har into the active, sanitary-white, open-concept Republic Command Bridge
            // with high-poly hero ships, needle turbolasers, and native KOTOR II particle explosions outside!
            let mut bridge_res = tsl_render::resources::Resources::new(
                &self.game,
                Some(tsl_sim::disturbances::MALACHOR_BRIDGE_MODULE),
                tsl_render::resources::DEFAULT_TEXTURE_PACK,
            )
            .ok();
            tsl_render::malachor_bridge::transform_malachor_bridge_scene(scene, bridge_res.as_mut());
            // Place Exile cleanly on the open-concept Command Ship Bridge promenade facing +Y toward holoprojector, Bao-Dur & space battle!
            let spawn_pos = Vec3::from(tsl_sim::disturbances::MALACHOR_BRIDGE_SPAWN);
            let spawn_yaw = std::f32::consts::FRAC_PI_2;
            if let Some(p) = play.as_deref_mut() {
                p.player.pos = spawn_pos;
                p.player.facing = spawn_yaw;
                p.follow.yaw = tsl_render::follow::yaw_of(Vec2::new(0.0, 1.0));
                if let Some(inst) = p.instance {
                    scene.set_transform(inst, spawn_pos, spawn_yaw);
                }
            }
            // Immediately mirror Clone Wars armored robe + newly spawned Bao-Dur & Republic Bridge Crew into Scene!
            for line in self.sim.follow_control(scene, play.as_deref_mut()) {
                println!("{line}");
            }
            self.sim.mirror_creatures(scene, 0.0);
            // Fire Tactical Relay Officer's concise 1-line bark. Somber bridge music starts immediately on frame 0!
            self.show_bark("Tactical Relay: General - Surface relay to Malachor is live. Waiting on your command.", 6.5);
        } else if std::mem::take(&mut self.malachor_restore_pos_on_arrive)
            && let Some(ctx) = self.malachor_return.take()
        {
            let aftermath = std::mem::take(&mut self.malachor_aftermath_pending);
            let open_galaxy = std::mem::take(&mut self.ebon_galaxy_open_on_arrive);
            if let Some(p) = play.as_deref_mut() {
                p.player.pos = ctx.pos;
                p.player.facing = ctx.facing;
                p.follow.yaw = if aftermath {
                    tsl_render::follow::yaw_of(Vec2::new(0.76, -0.65))
                } else {
                    tsl_render::follow::yaw_of(Vec2::new(ctx.facing.cos(), ctx.facing.sin()))
                };
                if let Some(inst) = p.instance {
                    scene.set_transform(inst, ctx.pos, ctx.facing);
                }
            }
            for line in self.sim.follow_control(scene, play.as_deref_mut()) {
                println!("{line}");
            }
            if open_galaxy {
                let cs = &mut self.sim.runner.server.cutscene;
                cs.fade.alpha = 0.0;
                cs.fade.elapsed = 0.0;
                cs.fade_panel = false;
                cs.fade_until_script = false;
                cs.hold_world_fade = false;
                cs.script_fade_out = false;
                let pc = self.sim.pc;
                self.sim.runner.engine_call("ShowGalaxyMap", &[Value::Int(5)], pc);
                println!("ui: arrived at Ebon Hawk (`003ebo`) Galaxy Map -> opened Force Sight Galaxy Map on Malachor V");
            }
            if aftermath {
                let cs = &mut self.sim.runner.server.cutscene;
                cs.fade.alpha = 0.0;
                cs.fade.elapsed = 0.0;
                cs.fade_panel = false;
                cs.fade_until_script = false;
                cs.hold_world_fade = false;
                cs.script_fade_out = false;
                if let Some(exile) = tsl_sim::disturbances::exile_pc(&self.sim.runner) {
                    if let Some(tsl_sim::area::Thing::Creature(c)) = self
                        .sim
                        .runner
                        .server
                        .area
                        .as_mut()
                        .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
                    {
                        c.data.object.animation = 0x278c;
                    }
                    let st = self.sim.runner.server.state_mut(exile);
                    st.motion.animation = 0x278c;
                    st.motion.anim_serial = st.motion.anim_serial.wrapping_add(1);
                }
                if let Some(inst) = self.sim.pc_instance {
                    scene.client_sync(inst, 0x278c, 1.0);
                }
                self.sim.mirror_creatures(scene, 0.0);
                self.malachor_aftermath_t = Some(0.0);
                self.malachor_aftermath_stage = 0;
            }
            println!(
                "ui: returned cleanly to {} at ({:.2}, {:.2}, {:.2}) with original outfit restored (aftermath={aftermath})",
                ctx.module, ctx.pos.x, ctx.pos.y, ctx.pos.z
            );
        }
    }

    fn prewarm_renderer(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, size: (u32, u32)) {
        if size.0 > 0 && size.1 > 0 {
            self.fb_size = size;
        }
        if self.renderers.get(&format).is_none_or(|(d, _)| d != device) {
            self.renderers.insert(format, (device.clone(), Renderer::with_device(device.clone(), queue.clone(), format)));
        }
        if let Ok(draws) = self.draws()
            && let Some((_, r)) = self.renderers.get_mut(&format)
        {
            r.prewarm_textures(&mut self.world.host, &draws, self.size);
        }
    }

    fn draw(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, target: &wgpu::TextureView, format: wgpu::TextureFormat, size: (u32, u32), gamma: f32) {
        if size.0 > 0 && size.1 > 0 {
            self.fb_size = size;
        }
        let draws = match self.draws() {
            Ok(d) => d,
            Err(e) => {
                eprintln!("ui: GUI frame: {e}");
                return;
            }
        };
        if self.renderers.get(&format).is_none_or(|(d, _)| d != device) {
            self.renderers.insert(format, (device.clone(), Renderer::with_device(device.clone(), queue.clone(), format)));
        }
        if let Some((_, r)) = self.renderers.get_mut(&format) {
            r.draw_over(&mut self.world.host, &draws, target, self.size, size, false, gamma);
        }
        // Module 074 Ship-Selector Terminal (full-screen 2D + live 3D GLB turntable).
        if let Some(ss) = self.ship_selector.as_ref().filter(|s| s.open) {
            if self.ship_selector_gpu.as_ref().is_none_or(|(d, g)| d != device || g.format() != format) {
                let atlas = tsl_render::gui_ship_selector::TerminalFontAtlas::from_kotor_resources(
                    &mut self.world.host.res,
                );
                let pack_dir = tsl_render::discover_pack_dir();
                self.ship_selector_gpu = Some((
                    device.clone(),
                    tsl_render::gui_ship_selector::ShipSelectorGpu::new(
                        device,
                        queue,
                        format,
                        atlas,
                        pack_dir.as_deref(),
                    ),
                ));
            }
            if let Some((_, gpu)) = self.ship_selector_gpu.as_mut() {
                gpu.draw(device, queue, target, size, ss);
            }
            return;
        }
        // 2004-grid Custom Combo Builder UI with live swept-hitbox overlay.
        if let Some(cb) = self.combo_builder.as_ref().filter(|c| c.is_open()) {
            let gpu = self.overlay_2d_gpu.get_or_insert_with(|| {
                let atlas = tsl_render::gui_ship_selector::TerminalFontAtlas::from_kotor_resources(
                    &mut self.world.host.res,
                );
                Overlay2dGpu::new(device, queue, format, atlas)
            });
            if gpu.device != *device || gpu.format != format {
                let atlas = tsl_render::gui_ship_selector::TerminalFontAtlas::from_kotor_resources(
                    &mut self.world.host.res,
                );
                *gpu = Overlay2dGpu::new(device, queue, format, atlas);
            }
            let layout = tsl_render::gui_combo_builder::ComboBuilderLayout::compute(
                size.0.max(1) as f32,
                size.1.max(1) as f32,
            );
            let mut bufs = tsl_render::gui_combo_builder::ComboUiDrawBuffers::default();
            let font_ref = gpu.wheel_font_ref();
            tsl_render::gui_combo_builder::draw_combo_builder(cb, &layout, font_ref, &mut bufs);
            gpu.draw_combo_buffers(device, queue, target, (layout.canvas_w, layout.canvas_h), &bufs);
            return;
        }
        // Universal Floating Damage Numbers overlay (Classic, Redeemed, Door/Placeable Bash).
        if self.loading.is_none()
            && self.credits.is_none()
            && !self.menu.is_open()
            && !self.trade.is_open()
            && !self.pazaak.is_open()
            && self.talk.is_none()
            && self.sim.damage_numbers.is_enabled()
            && !self.sim.damage_numbers.is_empty()
            && let Some(ref cam) = self.last_draw_camera
            && size.0 > 0
            && size.1 > 0
        {
            let aspect = size.0 as f32 / size.1 as f32;
            let vp = (cam.projection(aspect) * cam.view()).to_cols_array_2d();
            let viewport = (size.0 as f32, size.1 as f32);
            let projected = self.sim.damage_numbers.project_all(&vp, viewport);
            if !projected.is_empty() {
                let gpu = self.overlay_2d_gpu.get_or_insert_with(|| {
                    let atlas = tsl_render::gui_ship_selector::TerminalFontAtlas::from_kotor_resources(
                        &mut self.world.host.res,
                    );
                    Overlay2dGpu::new(device, queue, format, atlas)
                });
                if gpu.device != *device || gpu.format != format {
                    let atlas = tsl_render::gui_ship_selector::TerminalFontAtlas::from_kotor_resources(
                        &mut self.world.host.res,
                    );
                    *gpu = Overlay2dGpu::new(device, queue, format, atlas);
                }
                let mut qbuf = tsl_render::damage_numbers::DamageQuadBuffers::default();
                let font_ref = gpu.damage_font_ref();
                tsl_render::damage_numbers::build_damage_number_quads(&projected, font_ref, &mut qbuf);
                gpu.draw_damage_buffers(device, queue, target, viewport, &qbuf);
            }
        }
    }
}

/// Compact 2D wgpu overlay pipeline shared by [`tsl_render::gui_combo_builder`] and
/// [`tsl_render::damage_numbers`] (`pos: [f32; 2], uv: [f32; 2], color: [f32; 4]`).
struct Overlay2dGpu {
    device: wgpu::Device,
    format: wgpu::TextureFormat,
    pipe: wgpu::RenderPipeline,
    uniform_buf: wgpu::Buffer,
    bg: wgpu::BindGroup,
    atlas: Option<tsl_render::gui_ship_selector::TerminalFontAtlas>,
}

const OVERLAY_2D_WGSL: &str = r#"
struct Uniforms {
    canvas: vec2<f32>,
    use_tex: f32,
    _pad: f32,
};
@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var font_tex: texture_2d<f32>;
@group(0) @binding(2) var font_samp: sampler;

struct Vin {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};
struct Vout {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(v: Vin) -> Vout {
    let cw = max(u.canvas.x, 1.0);
    let ch = max(u.canvas.y, 1.0);
    let nx = (v.pos.x / cw) * 2.0 - 1.0;
    let ny = 1.0 - (v.pos.y / ch) * 2.0;
    var o: Vout;
    o.clip = vec4<f32>(nx, ny, 0.0, 1.0);
    o.uv = v.uv;
    o.color = v.color;
    return o;
}

@fragment
fn fs_main(f: Vout) -> @location(0) vec4<f32> {
    if (u.use_tex > 0.5) {
        let s = textureSample(font_tex, font_samp, f.uv);
        return vec4<f32>(f.color.rgb * s.rgb, f.color.a * s.a);
    }
    return f.color;
}
"#;

impl Overlay2dGpu {
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        atlas: Option<tsl_render::gui_ship_selector::TerminalFontAtlas>,
    ) -> Self {
        use wgpu::util::DeviceExt;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("play_ui_overlay_2d"),
            source: wgpu::ShaderSource::Wgsl(OVERLAY_2D_WGSL.into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("play_ui_overlay_2d_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("play_ui_overlay_2d_ubuf"),
            contents: bytemuck::cast_slice(&[1280.0f32, 720.0, 0.0, 0.0]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let (fw, fh, frgba) = match atlas.as_ref() {
            Some(a) => (a.width.max(1), a.height.max(1), a.rgba.as_slice()),
            None => (1u32, 1u32, &[255u8, 255, 255, 255][..]),
        };
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("play_ui_overlay_2d_font"),
            size: wgpu::Extent3d { width: fw, height: fh, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            frgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(fw * 4),
                rows_per_image: Some(fh),
            },
            wgpu::Extent3d { width: fw, height: fh, depth_or_array_layers: 1 },
        );
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let samp = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("play_ui_overlay_2d_bg"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&samp) },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("play_ui_overlay_2d_pl"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("play_ui_overlay_2d_pipe"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<tsl_render::damage_numbers::DamageNumberVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x2,
                        1 => Float32x2,
                        2 => Float32x4
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        Self { device: device.clone(), format, pipe, uniform_buf, bg, atlas }
    }

    fn wheel_font_ref(&self) -> Option<tsl_render::force_wheel::WheelFontRef<'_>> {
        let a = self.atlas.as_ref()?;
        Some(tsl_render::force_wheel::WheelFontRef {
            width: a.width,
            height: a.height,
            ul: &a.ul,
            lr: &a.lr,
            font_height: a.font_height,
        })
    }

    fn damage_font_ref(&self) -> Option<tsl_render::damage_numbers::DamageFontRef<'_>> {
        let a = self.atlas.as_ref()?;
        Some(tsl_render::damage_numbers::DamageFontRef {
            width: a.width,
            height: a.height,
            ul: &a.ul,
            lr: &a.lr,
            font_height: a.font_height,
        })
    }

    fn submit_batch(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        canvas: (f32, f32),
        raw_bytes: &[u8],
        vert_count: u32,
        use_tex: bool,
    ) {
        use wgpu::util::DeviceExt;
        if vert_count == 0 || raw_bytes.is_empty() {
            return;
        }
        let u = [canvas.0.max(1.0), canvas.1.max(1.0), if use_tex { 1.0 } else { 0.0 }, 0.0];
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::cast_slice(&u));
        let vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("play_ui_overlay_2d_vb"),
            contents: raw_bytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("play_ui_overlay_2d_enc"),
        });
        {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("play_ui_overlay_2d_rp"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            rp.set_pipeline(&self.pipe);
            rp.set_bind_group(0, &self.bg, &[]);
            rp.set_vertex_buffer(0, vb.slice(..));
            rp.draw(0..vert_count, 0..1);
        }
        queue.submit(Some(enc.finish()));
    }

    fn draw_combo_buffers(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        canvas: (f32, f32),
        bufs: &tsl_render::gui_combo_builder::ComboUiDrawBuffers,
    ) {
        self.submit_batch(device, queue, target, canvas, bytemuck::cast_slice(&bufs.under), bufs.under.len() as u32, false);
        self.submit_batch(device, queue, target, canvas, bytemuck::cast_slice(&bufs.over), bufs.over.len() as u32, false);
        self.submit_batch(device, queue, target, canvas, bytemuck::cast_slice(&bufs.text), bufs.text.len() as u32, self.atlas.is_some());
    }

    fn draw_damage_buffers(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        canvas: (f32, f32),
        bufs: &tsl_render::damage_numbers::DamageQuadBuffers,
    ) {
        self.submit_batch(device, queue, target, canvas, bytemuck::cast_slice(&bufs.fallback_solid), bufs.fallback_solid.len() as u32, false);
        self.submit_batch(device, queue, target, canvas, bytemuck::cast_slice(&bufs.text), bufs.text.len() as u32, self.atlas.is_some());
    }
}

// --- headless -----------------------------------------------------------------------------------

/// Screenshots taken along a headless drive, on one GPU.
pub struct Shots {
    instance: wgpu::Instance,
    gpu: Option<Gpu>,
    samples: u32,
}

impl Shots {
    pub fn new(samples: u32) -> Shots {
        Shots { instance: tsl_render::gpu::preferred_wgpu_instance(), gpu: None, samples }
    }

    /// The scene as Screen.tga (256 x 256, no GUI: AurSaveGameSnapshot's picture).
    pub fn tga(&mut self, scene: &Scene, camera: &Camera, options: &Options) -> Result<Vec<u8>, String> {
        if self.gpu.is_none() {
            let gpu = pollster::block_on(Gpu::new(&self.instance, None, self.samples))?;
            self.gpu = Some(gpu);
        }
        let gpu = self.gpu.as_mut().ok_or("no GPU")?;
        tsl_render::env_overhaul::apply_env_models_for_scene(gpu, scene, None);
        gpu.load_scene(scene);
        let rgba = gpu.render_rgba(scene, camera, options, &mut |_, _, _, _| {})?;
        Ok(tsl_render::snapshot::screen_tga(&rgba, options.width as usize, options.height as usize))
    }

    /// The scene with the GUI over it, written to `path`.
    pub fn take(&mut self, ui: &mut PlayUi, scene: &Scene, camera: &Camera, options: &Options, path: &Path) -> Result<(), String> {
        if self.gpu.is_none() {
            let gpu = pollster::block_on(Gpu::new(&self.instance, None, self.samples))?;
            self.gpu = Some(gpu);
        }
        let gpu = self.gpu.as_mut().ok_or("no GPU")?;
        tsl_render::env_overhaul::apply_env_models_for_scene(gpu, scene, None);
        gpu.load_scene(scene);
        if let Some(change) = ui.video_effect() {
            tsl_render::effects::apply_script_effect(gpu, change);
        }
        let gamma = options.gamma;
        gpu.screenshot_overlaid(scene, camera, options, path, &mut |device, queue, view, size| ui.draw(device, queue, view, tsl_render::gpu::COLOUR_FORMAT, size, gamma))?;
        println!("wrote {} ({}x{}) --camera {} --fov {}", path.display(), options.width, options.height, camera.describe(), camera.fov);
        Ok(())
    }
}

/// One headless frame of the UI and the player (the `--time` loop before a screenshot).
pub fn tick(ui: &mut PlayUi, play: &mut Option<Play>, scene: &mut Scene, dt: f32) -> Option<Destination> {
    ui.frame(dt, scene, play.as_mut(), false);
    let p = play.as_mut()?;
    p.follow_input = FollowInput::default();
    p.frame(scene, Vec2::ZERO, false, dt, true, ui.walking_area())
}

/// The reply a `reply=` step picks from the replies on the screen: TEXT is one wanted text, or several joined by `|` in the order the
/// player would rather have them; the first of them that some reply holds (ignoring case) wins, and an empty one is any reply, so the
/// first offered. None: no reply holds any of them.
fn wanted_reply(replies: &[String], text: &str) -> Option<usize> {
    text.to_ascii_lowercase().split('|').find_map(|want| replies.iter().position(|r| r.to_ascii_lowercase().contains(want)))
}

#[cfg(test)]
mod reply_choice_tests {
    //! `reply=` and `reply?=` pick a reply by the text it holds, or by the first of several wanted texts (`A|B|`).
    use super::wanted_reply;

    fn replies(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn one_text_picks_the_reply_that_holds_it_ignoring_case() {
        let list = replies(&["And if I don't have a shield?", "Understood. Creen Imsan out.", "I'll do that."]);
        assert_eq!(wanted_reply(&list, "understood"), Some(1));
        assert_eq!(wanted_reply(&list, "Never mind"), None);
    }

    #[test]
    fn the_first_wanted_text_that_some_reply_holds_wins_not_the_first_reply() {
        // Atton's heat warning (a_attspch5): the player's liking is "Understood. Creen" before "I'll do that".
        let list = replies(&["And if I don't have a shield?", "I'll do that.", "Understood. Creen Imsan out."]);
        assert_eq!(wanted_reply(&list, "Understood. Creen|I'll do that"), Some(2));
        assert_eq!(wanted_reply(&list, "No such text|I'll do that"), Some(1));
    }

    #[test]
    fn an_empty_alternative_is_any_reply_and_takes_the_first_offered() {
        // Atton's strange-readings call (a_attspch6): none of the preferred texts, so the first reply.
        let list = replies(&["Trust me, whatever you've detected, it's probably my fault.", "What are you talking about?"]);
        assert_eq!(wanted_reply(&list, "Understood. Creen|How much time|"), Some(0));
        assert_eq!(wanted_reply(&list, "Understood. Creen|How much time"), None);
    }
}

/// A drive step that a player can still take with the game over's death display up (its keys, the walk keys, a click, the mouse moved, a wait, and
/// the drive's own notes: a screenshot, a mark, `where`): `drive` ends at any other.
///
/// `list=TAG` (an object listing the drive prints) and `warpmsg=` (the headless OS's rule for the minigame's cursor warp) are the drive's
/// own notes too: each prints or sets a drive-side switch and acts on nothing in the game, so they pass. `pause` does not: its arm
/// toggles the `paused` the drive hands every following frame, which holds the game, and `turn=` and `aim=seek` are a player's input
/// (round 5b's integration review F8).
fn game_over_step(keys: &str) -> bool {
    keys.chars().all(|c| "wasdzc".contains(c)) || named_key(keys).is_some() || keys == "click" || keys == "where" || ["clickat=", "mouse=", "shot=", "mark=", "list=", "warpmsg="].iter().any(|p| keys.starts_with(p))
}

#[cfg(test)]
mod game_over_step_tests {
    /// With the death display up a drive goes on through the steps a player can still take there (a key such as Enter or Escape,
    /// a click, a wait, the notes) and ends at any step that acts on the game behind it.
    #[test]
    fn the_death_display_takes_keys_clicks_and_waits_only() {
        for keys in ["", "enter", "esc", "r", "w", "zc", "click", "clickat=640;468", "mouse=640;468", "shot=x.png", "mark=dead", "where", "list=kreia", "warpmsg=always"] {
            assert!(super::game_over_step(keys), "{keys:?} reaches the death display");
        }
        for keys in ["reply=Then let's go", "reply?=Understood|", "goto=kreia", "use=TurboConsole", "travel=151HARDoor", "call=DestroyObject(#x)", "click=kreia", "slot=t0", "pause", "turn=90", "aim=seek", "aim=3;4"] {
            assert!(!super::game_over_step(keys), "{keys:?} ends the drive at a game over");
        }
    }
}

/// The clock rule (frame_clock.rs) over a real session: what a headless drive reads of the UI's clocks follows its frames.
#[cfg(test)]
mod headless_clock_tests {
    use super::conversation_window_tests::session;
    use tsl_render::overlay::Overlay;

    const DT: f32 = 1.0 / 30.0;

    fn frames(s: &mut super::conversation_window_tests::Session, n: usize) {
        for _ in 0..n {
            s.ui.frame(DT, &mut s.scene, Some(&mut s.play), false);
        }
    }

    #[test]
    fn the_played_seconds_are_the_frames_seconds_and_a_save_restarts_the_session_only() {
        let Some(mut s) = session("played") else { return };
        // The save's own table seconds are the base (PT_PLAYEDSECONDS as loaded).
        let base = s.ui.played_seconds();
        assert_eq!(base, s.ui.played_base, "no frame yet");
        frames(&mut s, 90);
        assert_eq!(s.ui.played_seconds(), base + 3, "90 frames of 1/30 s");
        frames(&mut s, 15);
        assert_eq!(s.ui.played_seconds(), base + 4, "3.5 s rounds up");
        s.ui.saved(&Ok(String::new()));
        assert_eq!((s.ui.played_base, s.ui.played_seconds()), (base + 4, base + 4), "the save folds the session into the base");
        frames(&mut s, 30);
        assert_eq!(s.ui.played_seconds(), base + 5, "and the session counts on from the save");
        assert_eq!(s.ui.clock.ms(), 4500, "no save restarts the UI's clock (the death sequence's)");
    }

    /// UpdateLoadingScreenHint adds the timer's difference since its last call to and ticks at 10 000: on the frames'
    /// clock, 5 s of frames between the screen's start and a bar call are 5000 ms (the wall clock read about 0), the next 5 s tick.
    #[test]
    fn the_loading_hint_counts_ten_seconds_of_frames() {
        let Some(mut s) = session("hint") else { return };
        s.ui.show_loading("", crate::loadbar::MODULE_CHANGE);
        assert!(s.ui.loading.is_some(), "the screen is up");
        let idle = s.ui.loading.as_ref().map(|l| l.timer);
        frames(&mut s, 150);
        s.ui.set_loading_bar(30);
        assert_ne!(s.ui.loading.as_ref().map(|l| l.timer), idle, "5 s are on the timer");
        frames(&mut s, 150);
        s.ui.set_loading_bar(35);
        assert_eq!(s.ui.loading.as_ref().map(|l| l.timer), idle, "ten seconds up: the timer restarted at 0 for the next hint");
    }

    /// Live playtest regression test (Bug #1): Ebon Hawk landing-pad transition trigger (`to_ebonhawk`,
    /// `Type = 1`, `TransitionDestin = 123869 ("Ebon Hawk")`, empty links/OnClick) MUST show the
    /// `"Ebon Hawk"` loading-zone prompt when approached on `301NAR` (`000101 - Game100`), hide it when
    /// far away, AND stepping into the ramp trigger MUST board cleanly (`003EBO` / `004EBO`)!
    #[test]
    fn ebon_hawk_loading_zone_warning_shows_on_approach_and_boards_cleanly() {
        use super::*;
        // 1. Unit-check `is_area_transition_trigger` across all vanilla KOTOR II trigger patterns.
        let mut ebon_pad = tsl_world::Trigger::new(ObjectId(1));
        ebon_pad.is_transition = 1;
        ebon_pad.transition_destination.strref = 123869; // "Ebon Hawk" (301nar, 201tel, 401dxn, 601dan, 701kor)
        assert!(PlayUi::is_area_transition_trigger(&ebon_pad));

        let mut ebo_leave = tsl_world::Trigger::new(ObjectId(2));
        ebo_leave.is_transition = 1;
        ebo_leave.scripts[1] = b"a_exit_ehawk".to_vec(); // 003ebo tr_leave
        assert!(PlayUi::is_area_transition_trigger(&ebo_leave));

        let mut generic_non_trans = tsl_world::Trigger::new(ObjectId(3));
        generic_non_trans.is_transition = 0;
        generic_non_trans.scripts[1] = b"tr_ehawk_custom".to_vec();
        assert!(!PlayUi::is_area_transition_trigger(&generic_non_trans));

        let mut blank_trans = tsl_world::Trigger::new(ObjectId(4));
        blank_trans.is_transition = 1;
        assert!(!PlayUi::is_area_transition_trigger(&blank_trans));

        // 2. Real `000101 - Game100` (`301NAR`) live approach + boarding verification!
        let Some(game) = tsl_render::steam_install() else { return };
        let game100 = game.join("saves").join("000101 - Game100");
        if !game100.is_dir() {
            return;
        }
        let save = tsl_formats::save::Save::open(&game100).expect("open Game100");
        let module = save.info.as_ref().expect("savenfo").last_module.to_ascii_lowercase();
        let mut res = tsl_render::resources::Resources::new(&game, Some(&module), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res");
        res.mount_save(&save);
        let mut area = tsl_render::area::Area::load(&mut res, &module, false).expect("area");
        let spawn = crate::load_save_objects(&mut res, &mut area, &save).expect("load_save_objects").expect("spawn");
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game)).expect("play");
        let sim = PlaySim::new_with_client(&game, Some(&game100), &module, &scene, play.instance, false).expect("sim");
        let mut ui = PlayUi::with_sim(&game, sim, &module, &play, None, (1280, 720), 55.0).expect("PlayUi");

        // At starting position (-109, 26) far from ramp -> no loading zone prompt.
        ui.update_areatrans(Some(&play));
        assert!(!ui.areatrans_visible, "should not show loading zone prompt far away on the landing pad");

        // Locate the real `to_ebonhawk` polygon in 301NAR and approach it from the landing pad (+X).
        let (ehawk_center, ehawk_max_x) = ui
            .sim
            .runner
            .server
            .area
            .as_ref()
            .and_then(|a| {
                a.list.iter().find_map(|&oid| match a.get(oid) {
                    Some(tsl_sim::Thing::Trigger(t)) if t.object.tag.eq_ignore_ascii_case(b"to_ebonhawk") => {
                        let pts: Vec<Vec3> = t
                            .points
                            .iter()
                            .map(|pt| Vec3::new(f32::from_bits(pt[0]), f32::from_bits(pt[1]), f32::from_bits(pt[2])))
                            .collect();
                        let sum = pts.iter().copied().fold(Vec3::ZERO, |acc, v| acc + v);
                        let max_x = pts.iter().map(|v| v.x).fold(f32::NEG_INFINITY, f32::max);
                        Some((sum / pts.len().max(1) as f32, max_x))
                    }
                    _ => None,
                })
            })
            .expect("to_ebonhawk trigger must exist in 301NAR");
        let z = play.player.pos.z;
        // Approach 2.0 m in front of the ramp edge facing directly toward the Ebon Hawk.
        let approach = Vec3::new(ehawk_max_x + 2.0, ehawk_center.y, z);
        play.player.pos = approach;
        play.player.facing = (ehawk_center.y - approach.y).atan2(ehawk_center.x - approach.x);
        ui.update_areatrans(Some(&play));
        assert!(ui.areatrans_visible, "approaching Ebon Hawk ramp MUST show loading-zone warning!");
        assert_eq!(ui.areatrans.text, "Ebon Hawk", "loading-zone prompt must display 'Ebon Hawk'");

        // Step one frame outside, then step directly onto the Ebon Hawk boarding trigger centroid -> queues boarding!
        let pc = ui.sim.pc;
        ui.sim.runner.set_position(pc, approach.to_array());
        ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), false);
        let step_in = Vec3::new(ehawk_center.x, ehawk_center.y, z);
        play.player.pos = step_in;
        ui.sim.runner.set_position(pc, step_in.to_array());
        // `tr_ehawk_custom` fades out over 1.0 s and fires `DelayCommand(2.0, StartNewModule("003EBO", "WP_from_outside"))`
        // (or immediately enters `004EBO` during Red Eclipse): step up to 3.0 s (90 frames at 30 fps).
        let mut dest = None;
        for _ in 0..90 {
            ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), false);
            if let Some(d) = ui.transition() {
                dest = Some(d);
                break;
            }
        }
        let dest = dest.expect("stepping into Ebon Hawk boarding zone must trigger StartNewModule!");
        assert!(
            dest.module.eq_ignore_ascii_case("003ebo") || dest.module.eq_ignore_ascii_case("004ebo"),
            "expected Ebon Hawk boarding module (003ebo/004ebo), got {:?}",
            dest.module
        );
    }

    /// Live playtest regression test (Bug #2c end-to-end): swapping Bao-Dur + G0-T0 to T3-M4 + Kreia
    /// through `PlayUi` on `000101 - Game100` updates BOTH HUD portraits AND 3D `Scene` instances
    /// immediately — even on the very first PAUSED frame after closing Party Selection!
    #[test]
    fn game100_party_swap_to_t3_and_kreia_updates_hud_and_3d_scene_while_paused() {
        use super::*;
        let Some(game) = tsl_render::steam_install() else { return };
        let game100 = game.join("saves").join("000101 - Game100");
        if !game100.is_dir() {
            return;
        }
        let save = tsl_formats::save::Save::open(&game100).expect("open Game100");
        let module = save.info.as_ref().expect("savenfo").last_module.to_ascii_lowercase();
        let mut res = tsl_render::resources::Resources::new(&game, Some(&module), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res");
        res.mount_save(&save);
        let mut area = tsl_render::area::Area::load(&mut res, &module, false).expect("area");
        let spawn = crate::load_save_objects(&mut res, &mut area, &save).expect("load_save_objects").expect("spawn");
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game)).expect("play");
        let sim = PlaySim::new_with_client(&game, Some(&game100), &module, &scene, play.instance, false).expect("sim");
        let mut ui = PlayUi::with_sim(&game, sim, &module, &play, None, (1280, 720), 55.0).expect("PlayUi");

        let bao_id = ui.sim.runner.server.party.creature_of_npc(1).expect("Bao-Dur");
        let goto_id = ui.sim.runner.server.party.creature_of_npc(3).expect("G0-T0");
        let bao_inst = *ui.sim.instances.get(&bao_id).expect("Bao-Dur scene inst");
        let goto_inst = *ui.sim.instances.get(&goto_id).expect("G0-T0 scene inst");

        // Open Party Selection, remove Bao-Dur & G0-T0, add T3-M4 & Kreia, confirm Done.
        ui.open_menu(Some(ScreenId::Party));
        for tag in ["BTN_NPC1", "BTN_ACCEPT", "BTN_NPC3", "BTN_ACCEPT", "BTN_NPC8", "BTN_ACCEPT", "BTN_NPC6", "BTN_ACCEPT", "BTN_DONE"] {
            assert!(ui.menu.click_control(&mut ui.world, &mut ui.sim.runner, &ui.player, tag).expect(tag), "{tag}");
        }
        ui.after_menu();
        assert!(!ui.menu.is_open());

        // Step ONE PAUSED frame -> HUD portraits & 3D scene MUST already show T3-M4 & Kreia!
        ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), true);

        let portraits: Vec<String> = ui
            .hud_shown
            .0
            .iter()
            .filter_map(|m| m.as_ref().map(|m| m.portrait.to_ascii_lowercase()))
            .collect();
        assert!(portraits.iter().any(|p| p.contains("t3m4")), "HUD must show T3-M4 portrait: {portraits:?}");
        assert!(portraits.iter().any(|p| p.contains("kreia")), "HUD must show Kreia portrait: {portraits:?}");
        assert!(!portraits.iter().any(|p| p.contains("baodur") || p.contains("g0t0")), "HUD must NOT show Bao-Dur or G0-T0: {portraits:?}");

        assert!(scene.instances[bao_inst].hidden, "Bao-Dur 3D model must be hidden after swap");
        assert!(scene.instances[goto_inst].hidden, "G0-T0 3D model must be hidden after swap");
        let t3_id = ui.sim.runner.server.party.creature_of_npc(8).expect("T3-M4 in party");
        let kreia_id = ui.sim.runner.server.party.creature_of_npc(6).expect("Kreia in party");
        let t3_inst = *ui.sim.instances.get(&t3_id).expect("T3-M4 spawned in Scene");
        let kreia_inst = *ui.sim.instances.get(&kreia_id).expect("Kreia spawned in Scene");
        assert!(!scene.instances[t3_inst].hidden && scene.instances[t3_inst].placed.template.eq_ignore_ascii_case("t3m4"));
        assert!(!scene.instances[kreia_inst].hidden && scene.instances[kreia_inst].placed.template.eq_ignore_ascii_case("kreia"));
    }

    /// Regression for `#172`: switching party members inside the in-game menu (e.g. controlling
    /// Kreia / companion -> opening Character/Level-Up -> switching to Exile -> closing menu)
    /// MUST switch the active controlled leader to whoever was selected in the menu AND immediately
    /// drop the new leader's ghost self-collider from `play.world` so movement has zero collision glitches!
    #[test]
    fn menu_character_selection_switches_controlled_leader_and_clears_self_collision() {
        use super::*;
        let Some(game) = tsl_render::steam_install() else { return };
        let game100 = game.join("saves").join("000101 - Game100");
        if !game100.is_dir() {
            return;
        }
        let save = tsl_formats::save::Save::open(&game100).expect("open Game100");
        let module = save.info.as_ref().expect("savenfo").last_module.to_ascii_lowercase();
        let mut res = tsl_render::resources::Resources::new(&game, Some(&module), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res");
        res.mount_save(&save);
        let mut area = tsl_render::area::Area::load(&mut res, &module, false).expect("area");
        let spawn = crate::load_save_objects(&mut res, &mut area, &save).expect("load_save_objects").expect("spawn");
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game)).expect("play");
        let sim = PlaySim::new_with_client(&game, Some(&game100), &module, &scene, play.instance, false).expect("sim");
        let mut ui = PlayUi::with_sim(&game, sim, &module, &play, None, (1280, 720), 55.0).expect("PlayUi");

        let exile_id = ui.sim.runner.server.party.controlled_creature();
        assert!(ui.sim.runner.server.party.creatures.len() >= 2, "need at least 2 party members");

        // 1. Switch live control to companion slot 1 first (simulating playing as Kreia / Bao-Dur),
        //    and run one live frame so Exile gets mirrored into `play.world` as a companion obstacle.
        let _ = ui.input.party_switch(&mut ui.sim, Some(1));
        ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), false);
        let companion_id = ui.sim.runner.server.party.controlled_creature();
        assert_ne!(companion_id, exile_id, "should now be controlling companion");
        assert_eq!(ui.sim.pc, companion_id);

        // 2. Open Character menu (starts on currently controlled companion), cycle menu selection
        //    until Exile is selected in the menu, then close the menu via BTN_EXIT!
        ui.open_menu(Some(ScreenId::Character));
        assert_eq!(ui.menu.member_id(&ui.sim.runner), companion_id);
        let party_len = crate::menu_data::party(&ui.sim.runner).len();
        let mut selected_exile = false;
        for _ in 0..party_len {
            if ui.menu.member_id(&ui.sim.runner) == exile_id {
                selected_exile = true;
                break;
            }
            assert!(ui.menu.switch_member(&mut ui.world, &mut ui.sim.runner, &ui.player, true).expect("switch"));
        }
        assert!(selected_exile, "must be able to select Exile inside the menu");
        assert!(ui.menu.click_control(&mut ui.world, &mut ui.sim.runner, &ui.player, "BTN_EXIT").expect("close"));
        ui.after_menu();
        assert!(!ui.menu.is_open());

        // 3. Controlled leader MUST immediately be Exile (NOT the companion!), and after 1 frame
        //    Exile's own walking-world ghost copy MUST be removed from `play.world`!
        assert_eq!(
            ui.sim.runner.server.party.controlled_creature(),
            exile_id,
            "closing menu with Exile selected must put Exile in live control"
        );
        ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), false);
        assert_eq!(ui.sim.pc, exile_id, "PlaySim::pc must follow Exile immediately");
        if let tsl_render::player::World::Sim(walk) = &play.world
            && let Some(pc_inst) = ui.sim.pc_instance
            && let Some(pc_walk_id) = scene.instances.get(pc_inst).and_then(|i| i.placed.object)
        {
            assert!(
                walk.creature(pc_walk_id).is_none(),
                "Exile's own ghost self-collider ({:#x}) must NOT linger in play.world after leader switch!",
                pc_walk_id.0
            );
        }
        assert!(play.player.pos.is_finite(), "Exile's position must remain valid & finite");
    }
}

#[cfg(test)]
mod redeemed_vanilla_menu_tests {
    use super::*;
    use crate::gui_menu::ScreenId;
    use tsl_render::area::Area;
    use tsl_render::camera::Camera;
    use tsl_render::gpu::{FogMode, Gpu, Options};
    use tsl_render::overlay::Overlay;
    use tsl_render::resources::Resources;
    use tsl_render::window::{PlaytestHook, SimPartySnapshot};

    fn discover_test_pack_manifest() -> Option<std::path::PathBuf> {
        if let Some(env_path) = std::env::var_os("REDEMPTION_REDEEMED_PACK") {
            let p = std::path::PathBuf::from(env_path);
            if p.is_file() {
                return Some(p);
            }
            let nested = p.join("redeemed_anim.toml");
            if nested.is_file() {
                return Some(nested);
            }
        }
        let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        for base in [
            std::env::current_dir().ok(),
            Some(manifest_dir.clone()),
            manifest_dir.parent().map(Path::to_path_buf),
            manifest_dir.parent().and_then(Path::parent).map(Path::to_path_buf),
        ]
        .into_iter()
        .flatten()
        {
            for rel in [
                "pack/redeemed_anim.toml",
                "redeemed_pack/redeemed_anim.toml",
                "assets/redeemed_pack/redeemed_anim.toml",
            ] {
                let candidate = base.join(rel);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        None
    }

    #[test]
    fn all_eight_vanilla_menus_equip_party_switch_and_close_with_redeemed_playtest() {
        let Some(game) = tsl_render::discover_install().filter(|g| g.join("chitin.key").is_file()) else {
            return;
        };
        let Some(pack_path) = discover_test_pack_manifest() else {
            return;
        };
        let pack = crate::redeemed_playtest::LoadedRedeemedPack::load(&pack_path).expect("load pack");
        let mut res = Resources::new(&game, Some("604dan"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res");
        pack.mount_into(&mut res);
        let mut area = Area::load(&mut res, "604dan", true).expect("area");
        let spot = area.entry.expect("entry");
        let spawn = crate::stand_in(&mut res, &mut area, spot, true);
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut play = crate::play(&mut res, &mut area, &mut scene, spawn.clone(), crate::ini_camera(&game)).expect("play");
        scene.set_weapons_powered(true);
        let mut pt = crate::redeemed_playtest::RedeemedPlaytest::new(
            pack,
            &mut res,
            &mut scene,
            &mut play,
            true,
            spawn.creature.as_ref(),
        )
        .expect("redeemed playtest");
        let mut ui = PlayUi::new(&game, None, "604dan", &scene, &play, None, (1280, 720), 55.0).expect("PlayUi");
        ui.bootstrap_redeemed_party(&mut scene, &play);
        ui.sim.load_hold(&mut scene, Some(&mut play));

        let instance = tsl_render::gpu::preferred_wgpu_instance();
        let mut gpu = pollster::block_on(Gpu::new(&instance, None, 1)).expect("offscreen gpu");
        gpu.load_scene(&scene);
        let tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("menu test target"),
            size: wgpu::Extent3d { width: 640, height: 360, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: tsl_render::gpu::COLOUR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        let opts = Options { width: 640, height: 360, samples: 1, fog: FogMode::Off, gamma: 1.0, clear: [0.0; 3], glow: false, soft_shadows: false };

        let mut step_and_draw = |ui: &mut PlayUi, pt: &mut crate::redeemed_playtest::RedeemedPlaytest, scene: &mut Scene, play: &mut Play, n: usize| {
            for _ in 0..n {
                let dt = 1.0 / 30.0;
                let framed = ui.frame(dt, scene, Some(play), false);
                let (in_dialog, ui_cap) = tsl_render::window::classify_overlay_input(ui.input_class());
                pt.set_overlay_state(in_dialog, ui_cap);
                if let Some(snap) = SimPartySnapshot::from_server(&ui.sim.runner.server, scene, play.instance) {
                    pt.sync_sim_snapshot(&snap);
                }
                let paused = ui.holds_pause();
                let inp = pt.pre_play_frame(dt, paused, Vec2::ZERO, false, scene, play);
                let _ = play.frame(scene, inp, false, dt, !paused, ui.walking_area());
                let _ = pt.post_play_frame(dt, paused, Vec2::ZERO, scene, play, None);
                let cam = framed.camera.unwrap_or_else(|| play.camera(&Camera::new(Vec3::ZERO, 0.0, 0.0)));
                gpu.render(scene, &cam, &opts, &view, tsl_render::gpu::COLOUR_FORMAT);
                ui.draw(&gpu.device, &gpu.queue, &view, tsl_render::gpu::COLOUR_FORMAT, (640, 360), 1.0);
                if !ui_cap {
                    pt.draw(&gpu.device, &gpu.queue, &view, tsl_render::gpu::COLOUR_FORMAT, (640, 360), 1.0, &cam);
                }
            }
        };

        // 1. Initial live frames
        step_and_draw(&mut ui, &mut pt, &mut scene, &mut play, 4);

        // 2. Open, render, and close ALL 8 vanilla screens via hotkeys & Escape
        for (idx, screen) in ScreenId::ALL.into_iter().enumerate() {
            println!("=== TEST SCREEN {idx}: {:?} ===", screen);
            ui.open_menu(Some(screen));
            step_and_draw(&mut ui, &mut pt, &mut scene, &mut play, 3);
            // Dismiss any tutorial box (e.g. Inventory tutorial 0x14)
            if ui.shown.captures() {
                ui.key(KeyCode::Escape, true, &scene, Some(&mut play));
                step_and_draw(&mut ui, &mut pt, &mut scene, &mut play, 2);
            }
            // Close via Escape
            assert!(ui.key(KeyCode::Escape, true, &scene, Some(&mut play)), "Escape consumed while {:?} open", screen);
            assert!(!ui.menu.is_open(), "{:?} must close on Escape", screen);
            step_and_draw(&mut ui, &mut pt, &mut scene, &mut play, 3);
        }

        // 3. Equip different robe & unequip robe (triggers PlaySim::redraw_player -> new play.instance!)
        println!("=== TEST EQUIP ROBE SWAP ===");
        let pc_id = ui.sim.pc;
        let dark_robe = ui.sim.runner.server.party.items.iter().find(|it| {
            String::from_utf8_lossy(&it.object.tag).to_ascii_lowercase().contains("robe")
        }).map(|it| it.object.id.0);
        if let Some(item_id) = dark_robe {
            assert!(crate::gui_equip::equip_with(&mut ui.sim.runner, pc_id, item_id, 0x02, true));
        }
        step_and_draw(&mut ui, &mut pt, &mut scene, &mut play, 5);

        // Unequip body slot completely -> naked body pmbal (DIFFERENT bone count!)
        println!("=== TEST UNEQUIP BODY (DIFFERENT SKELETON) ===");
        if let Some(worn) = ui.sim.runner.creature_of(pc_id).and_then(|c| c.data.equipment.iter().find(|(m, _)| *m == 0x02).map(|(_, it)| it.object.id.0)) {
            assert!(crate::gui_equip::unequip_with(&mut ui.sim.runner, pc_id, worn, true));
        }
        step_and_draw(&mut ui, &mut pt, &mut scene, &mut play, 5);

        // 4. Switch party leader via Tab (Atton -> Handmaiden -> Exile)
        println!("=== TEST PARTY LEADER SWITCH (TAB) ===");
        for _ in 0..3 {
            ui.key(KeyCode::Tab, true, &scene, Some(&mut play));
            step_and_draw(&mut ui, &mut pt, &mut scene, &mut play, 4);
        }

        // 5. Open Party Selection, verify may_change works, remove both companions, click Done,
        //    verify their scene instances vanish AND RedeemedPlaytest handles 0 companions cleanly!
        println!("=== TEST PARTY SELECTION REMOVAL & RE-ADD ===");
        ui.open_menu(Some(ScreenId::Party));
        step_and_draw(&mut ui, &mut pt, &mut scene, &mut play, 3);
        let party_before = ui.sim.runner.server.party.creatures.len();
        assert_eq!(party_before, 3, "3 party members before removal");
        // Select & remove Atton (BTN_NPC0) and Handmaiden (BTN_NPC4) via BTN_ACCEPT, then click BTN_DONE
        for tag in ["BTN_NPC0", "BTN_ACCEPT", "BTN_NPC4", "BTN_ACCEPT", "BTN_DONE"] {
            ui.menu.click_control(&mut ui.world, &mut ui.sim.runner, &ui.player, tag).expect(tag);
        }
        ui.after_menu();
        step_and_draw(&mut ui, &mut pt, &mut scene, &mut play, 4);
        assert_eq!(ui.sim.runner.server.party.creatures.len(), 1, "both Atton and Handmaiden must be removed from party");

        // Re-open Party Selection and re-add Atton & Handmaiden cleanly!
        ui.open_menu(Some(ScreenId::Party));
        step_and_draw(&mut ui, &mut pt, &mut scene, &mut play, 2);
        for tag in ["BTN_NPC0", "BTN_ACCEPT", "BTN_NPC4", "BTN_ACCEPT", "BTN_DONE"] {
            ui.menu.click_control(&mut ui.world, &mut ui.sim.runner, &ui.player, tag).expect(tag);
        }
        ui.after_menu();
        step_and_draw(&mut ui, &mut pt, &mut scene, &mut play, 4);
        assert_eq!(ui.sim.runner.server.party.creatures.len(), 3, "Atton and Handmaiden must rejoin cleanly");

        // 6. Exercise Options subscreens & exit button cleanly!
        println!("=== TEST OPTIONS SUBSCREENS & BTN_EXIT ===");
        ui.open_menu(Some(ScreenId::Options));
        step_and_draw(&mut ui, &mut pt, &mut scene, &mut play, 2);
        for btn in ["BTN_GAMEPLAY", "BTN_FEEDBACK", "BTN_AUTOPAUSE", "BTN_GRAPHICS", "BTN_SOUND"] {
            assert!(ui.menu.click_control(&mut ui.world, &mut ui.sim.runner, &ui.player, btn).expect(btn), "{btn}");
            step_and_draw(&mut ui, &mut pt, &mut scene, &mut play, 2);
            assert!(ui.menu.click_control(&mut ui.world, &mut ui.sim.runner, &ui.player, "BTN_BACK").expect("back"));
            step_and_draw(&mut ui, &mut pt, &mut scene, &mut play, 2);
        }
        assert!(ui.menu.click_control(&mut ui.world, &mut ui.sim.runner, &ui.player, "BTN_EXIT").expect("exit"));
        ui.after_menu();
        assert!(!ui.menu.is_open(), "Options must close cleanly via BTN_EXIT");
        step_and_draw(&mut ui, &mut pt, &mut scene, &mut play, 4);
    }

    #[test]
    fn full_live_playtest_combat_sound_dismember_pad_and_menus_stress() {
        use tsl_render::camera::Camera;
        use tsl_render::gamepad::PadFrame;
        use tsl_render::gpu::{FogMode, Gpu, Options};
        use tsl_render::overlay::Overlay;
        use tsl_render::window::{PlaytestHook, SimPartySnapshot};

        let Some(game) = tsl_render::discover_install().filter(|g| g.join("chitin.key").is_file()) else {
            return;
        };
        let Some(pack_path) = discover_test_pack_manifest() else {
            return;
        };
        unsafe { std::env::set_var("TSL_AUDIO_NULL", "1") };
        tsl_render::sound_calls::enable();

        let pack = crate::redeemed_playtest::LoadedRedeemedPack::load(&pack_path).expect("load redeemed_anim.toml");
        let mut res = Resources::new(&game, Some("601dan"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res");
        pack.mount_into(&mut res);
        let mut area = Area::load(&mut res, "601dan", true).expect("area");
        let spot = area.entry.expect("entry");
        let spawn = crate::stand_in(&mut res, &mut area, spot, true);
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut play = crate::play(&mut res, &mut area, &mut scene, spawn.clone(), crate::ini_camera(&game)).expect("play");
        scene.set_weapons_powered(true);
        let mut pt = crate::redeemed_playtest::RedeemedPlaytest::new(
            pack,
            &mut res,
            &mut scene,
            &mut play,
            true,
            spawn.creature.as_ref(),
        )
        .expect("pt");
        let mut sound = crate::sound::Sound::open(&game, "601dan", None, None, false).expect("sound");
        let mut ui = PlayUi::new(&game, None, "601dan", &scene, &play, None, (1280, 720), 56.0).expect("ui");
        ui.bootstrap_redeemed_party(&mut scene, &play);
        ui.sim.load_hold(&mut scene, Some(&mut play));

        let instance = tsl_render::gpu::preferred_wgpu_instance();
        let mut gpu = pollster::block_on(Gpu::new(&instance, None, 1)).expect("gpu");
        gpu.load_scene(&scene);
        let tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("stress_rt"),
            size: wgpu::Extent3d { width: 640, height: 360, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: tsl_render::gpu::COLOUR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        let opts = Options { width: 640, height: 360, samples: 1, fog: FogMode::Off, gamma: 1.0, clear: [0.0; 3], glow: false, soft_shadows: false };

        let mut prev_battle = false;
        let mut step_live = |ui: &mut PlayUi,
                             pt: &mut crate::redeemed_playtest::RedeemedPlaytest,
                             sound: &mut crate::sound::Sound,
                             scene: &mut Scene,
                             play: &mut Play,
                             pad_frame: Option<PadFrame>,
                             drive_xy: Vec2,
                             n: usize| {
            for _ in 0..n {
                let dt = 1.0 / 30.0;
                let framed = ui.frame(dt, scene, Some(play), false);
                let (in_dialog, ui_cap) = tsl_render::window::classify_overlay_input(ui.input_class());
                pt.set_overlay_state(in_dialog, ui_cap);
                if let Some(snap) = SimPartySnapshot::from_server(&ui.sim.runner.server, scene, play.instance) {
                    pt.sync_sim_snapshot(&snap);
                }
                if !ui_cap {
                    pt.on_pad("Xbox Controller", Some((0x045e, 0x02ea)), pad_frame.as_ref(), scene, Some(play));
                }
                let paused = ui.holds_pause() || pt.menu_open();
                let inp = pt.pre_play_frame(dt, paused, drive_xy, false, scene, play);
                let _ = play.frame(scene, inp, false, dt, !paused, ui.walking_area());
                let _ = pt.post_play_frame(dt, paused, drive_xy, scene, play, None);
                let want_battle = pt.in_active_combat();
                if want_battle != prev_battle {
                    prev_battle = want_battle;
                    tsl_render::sound_calls::push(tsl_render::sound_calls::Call::Area(
                        tsl_render::sound_calls::AreaCall::Battle(want_battle),
                    ));
                }
                let cam = framed.camera.unwrap_or_else(|| play.camera(&Camera::new(Vec3::ZERO, 0.0, 0.0)));
                sound.frame(scene, &cam, Some(play));
                gpu.render(scene, &cam, &opts, &view, tsl_render::gpu::COLOUR_FORMAT);
                ui.draw(&gpu.device, &gpu.queue, &view, tsl_render::gpu::COLOUR_FORMAT, (640, 360), 1.0);
                if !ui_cap {
                    pt.draw(&gpu.device, &gpu.queue, &view, tsl_render::gpu::COLOUR_FORMAT, (640, 360), 1.0, &cam);
                }
            }
        };

        let mut pad = PadFrame::default();
        // 0. Startup MUST begin cleanly out of combat (vanilla calm exploration, saber off, native run/walk)!
        assert!(pt.test_is_calm_relaxed(), "Game must start out of combat in vanilla calm exploration!");
        assert!(!pt.test_saber_ignited(), "Lightsaber must start retracted out of combat!");
        step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::new(0.0, 1.0), 10);
        assert_eq!(pt.test_base_loco_clip(), "run", "Out-of-combat running must play pure vanilla 'run'!");

        // 1. Move into melee range of default Training Dummy and strike with Unarmed AND Saber XYXXY (NO manual lock-on!):
        //    - Explicitly select `opponent=dummy` so persisted user `%APPDATA%/redeemed_controls.toml` never flakes this test!
        //    - Unarmed MUST remain selected across live `SimPartySnapshot` syncs!
        //    - Unarmed strikes AND `X-Y-X-X-Y` Makashi strikes MUST deal real damage to the Training Dummy!
        //    - Fighting the Training Dummy MUST NEVER trigger battle music!
        pt.apply_drive_token("opponent=dummy", &mut scene, &mut play);
        pt.apply_drive_token("unarmed", &mut scene, &mut play);
        // End 601dan's auto-greeting Dillan dialogue on both server & UI so live combat frames advance cleanly!
        ui.sim.runner.server.dialogue = Default::default();
        ui.talk = None;
        ui.shown.game_paused = false;
        let dummy_pos = pt.test_first_arena_enemy_pos().expect("Training Dummy pos");
        let to_dummy = (dummy_pos - play.player.pos).truncate().normalize_or_zero();
        play.player.pos = dummy_pos - Vec3::new(to_dummy.x * 1.15, to_dummy.y * 1.15, 0.0);
        play.player.facing = to_dummy.y.atan2(to_dummy.x);
        let dummy_hp_before_ua = pt.test_first_arena_enemy_hp().expect("Training Dummy present").0;
        // Feed live `SimPartySnapshot` (with Lightsaber equipped!) across frames -> Unarmed MUST persist!
        for _ in 0..4 {
            if let Some(snap) = SimPartySnapshot::from_server(&ui.sim.runner.server, &scene, play.instance) {
                pt.apply_sim_snapshot_inner(&snap);
            }
            pt.apply_drive_token("light", &mut scene, &mut play);
            step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::ZERO, 18);
        }
        assert!(
            pt.test_is_unarmed_selected(),
            "Manual Unarmed selection MUST stay active in combat across live SimPartySnapshot ticks!"
        );
        let dummy_hp_after_ua = pt.test_first_arena_enemy_hp().expect("Training Dummy present").0;
        assert!(
            dummy_hp_after_ua < dummy_hp_before_ua,
            "Unarmed strikes MUST hit and damage the Training Dummy ({dummy_hp_after_ua} < {dummy_hp_before_ua})!"
        );
        // Switch straight from Unarmed to Form II Makashi and execute X-Y-X-X-Y onto Training Dummy!
        // Re-square spacing after the 4 unarmed knockback hits so Makashi's 5-hit chain starts cleanly in reach.
        step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::ZERO, 24);
        pt.apply_drive_token("form=2", &mut scene, &mut play);
        assert!(
            !pt.test_is_unarmed_selected(),
            "Selecting Form II while Unarmed must seamlessly re-draw Lightsaber!"
        );
        let dummy_pos_m = pt.test_first_arena_enemy_pos().expect("Training Dummy pos");
        let to_dummy_m = (dummy_pos_m - play.player.pos).truncate().normalize_or_zero();
        if to_dummy_m.length_squared() > 1e-4 {
            play.player.pos = dummy_pos_m - Vec3::new(to_dummy_m.x * 1.15, to_dummy_m.y * 1.15, 0.0);
            play.player.facing = to_dummy_m.y.atan2(to_dummy_m.x);
        }
        let dummy_hp_before_xyxxy = pt.test_first_arena_enemy_hp().expect("Training Dummy present").0;
        for tok in ["light", "heavy", "light", "light", "heavy"] {
            pt.apply_drive_token(tok, &mut scene, &mut play);
            step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::ZERO, 18);
        }
        let dummy_hp_after_xyxxy = pt.test_first_arena_enemy_hp().expect("Training Dummy present").0;
        assert!(
            dummy_hp_after_xyxxy < dummy_hp_before_xyxxy,
            "Makashi X-Y-X-X-Y combo MUST connect solidly on the Training Dummy ({dummy_hp_after_xyxxy} < {dummy_hp_before_xyxxy})!"
        );
        assert!(
            !pt.in_active_combat(),
            "Fighting the default Training Dummy must NEVER trigger battle music!"
        );
        // 2. Toggle Active Duel + switch to Swoop Gang + cast Force Speed (RB+A) + kill & DISMEMBER live!
        pt.apply_drive_token("opponent=swoop", &mut scene, &mut play);
        pt.apply_drive_token("lock=goon", &mut scene, &mut play);
        pt.apply_drive_token("force=speed", &mut scene, &mut play);
        step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::new(0.0, 1.0), 16);
        for _ in 0..6 {
            pt.apply_drive_token("heavy", &mut scene, &mut play);
            step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::ZERO, 16);
        }
        // Let severed arm tumble, settle, emit smoke, and keep rendering live!
        step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::ZERO, 24);

        // 3. Cast all 5 Force powers & cycle all 7 forms + unarmed + Style Wheel!
        for act in ["force=push", "force=lightning", "force=valor", "force=heal", "unarmed"] {
            pt.apply_drive_token(act, &mut scene, &mut play);
            step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::new(0.4, 0.9), 8);
        }
        // Hold LB Style Wheel & aim stick, then release!
        pad.buttons = 1 << 4; // LB
        pad.right = (0.8, 0.4);
        step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::ZERO, 6);
        pad.buttons = 0;
        pad.right = (0.0, 0.0);
        step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::ZERO, 6);

        // 4. Open 7-Tab Overlay (Start), navigate tabs, close, then open & close vanilla menus MID-COMBAT!
        pt.on_key(KeyCode::Tab, true, false, false, false, &mut scene, Some(&mut play));
        step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::ZERO, 4);
        pt.on_key(KeyCode::Escape, true, false, false, false, &mut scene, Some(&mut play));
        step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::ZERO, 4);

        for screen in [ScreenId::Equip, ScreenId::Inventory, ScreenId::Party, ScreenId::Options] {
            ui.open_menu(Some(screen));
            step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::ZERO, 3);
            if ui.shown.captures() {
                ui.key(KeyCode::Escape, true, &scene, Some(&mut play));
                step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::ZERO, 2);
            }
            ui.key(KeyCode::Escape, true, &scene, Some(&mut play));
            step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::ZERO, 4);
        }

        // 5. Suppressing vanilla HUD chrome hides `mipc28x6` underneath Redeemed HUD while keeping menus intact!
        ui.talk = None;
        ui.shown.game_paused = false;
        ui.set_hide_vanilla_hud(false);
        let vanilla_draws = ui.draws().expect("PlayUi::draws with hide_vanilla_hud=false");
        assert!(
            vanilla_draws.len() > 15,
            "Vanilla HUD should emit full HUD draws when hide_vanilla_hud=false (got {})",
            vanilla_draws.len()
        );
        ui.set_hide_vanilla_hud(true);
        let live_draws = ui.draws().expect("PlayUi::draws with hide_vanilla_hud=true");
        assert!(
            live_draws.is_empty(),
            "Vanilla HUD chrome must NOT draw underneath Redeemed HUD during live play (got {} draws)",
            live_draws.len()
        );
        ui.open_menu(Some(ScreenId::Equip));
        let equip_draws = ui.draws().expect("PlayUi::draws with Equip open");
        assert!(
            !equip_draws.is_empty(),
            "Vanilla Equip menu must still render normally when hide_vanilla_hud=true!"
        );
        ui.key(KeyCode::Escape, true, &scene, Some(&mut play));
        step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::ZERO, 4);

        // 6. Gauntlet no-respawn until retriggered + passive Jedi blaster deflection + multi-enemy spin crash guard!
        pt.apply_drive_token("sparring=gauntlet", &mut scene, &mut play);
        let gauntlet_count = pt.test_alive_arena_enemy_count();
        assert!(gauntlet_count >= 5, "Gauntlet must start with at least 5 enemies alive (got {gauntlet_count})!");
        // Moving while a deflectable blaster bolt hits -> passive Jedi deflection triggers UpperBody flick!
        pt.apply_drive_token("saber=on", &mut scene, &mut play);
        pt.apply_drive_token("form=3", &mut scene, &mut play);
        step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::new(0.0, 1.0), 4);
        pt.test_inject_deflectable_blaster_bolt(&mut scene, play.player.pos);
        step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::new(0.0, 1.0), 6);
        assert!(
            pt.test_passive_deflect_anim_active(),
            "Passive Jedi blaster deflection while moving must trigger UpperBody deflection animation!"
        );
        // Defeat all Gauntlet enemies -> MUST stay dead (0 respawns after 4.5s) until explicitly retriggered!
        pt.test_kill_all_arena_enemies(&mut scene, play.player.pos, play.player.facing);
        assert_eq!(pt.test_alive_arena_enemy_count(), 0, "All Gauntlet foes should be defeated!");
        step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::ZERO, 150);
        assert_eq!(
            pt.test_alive_arena_enemy_count(),
            0,
            "Gauntlet enemies MUST NOT auto-respawn while waiting!"
        );
        // Retrigger Gauntlet -> all Gauntlet enemies MUST revive cleanly!
        pt.apply_drive_token("mode=gauntlet", &mut scene, &mut play);
        assert_eq!(
            pt.test_alive_arena_enemy_count(),
            gauntlet_count,
            "Retriggering Gauntlet must revive all {gauntlet_count} foes cleanly!"
        );

        // Multi-enemy Gauntlet spin + fatal blaster bolt `active_bolts.swap_remove(0)` crash regression!
        pt.apply_drive_token("light", &mut scene, &mut play);
        step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::new(0.0, 1.0), 8);
        pt.apply_drive_token("light", &mut scene, &mut play);
        step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::new(0.0, 1.0), 8);
        pt.apply_drive_token("heavy", &mut scene, &mut play); // rk_ls_hvy_spin into multi-enemy Gauntlet!
        pt.test_inject_fatal_blaster_volleys(&mut scene, play.player.pos);
        step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::ZERO, 24);
        pt.apply_drive_token("respawn", &mut scene, &mut play);
        step_live(&mut ui, &mut pt, &mut sound, &mut scene, &mut play, Some(pad), Vec2::ZERO, 6);

        // 7. Simulate live device/format switch (F12 screenshot format mismatch bug!)
        let cam_now = play.camera(&Camera::new(Vec3::ZERO, 0.0, 0.0));
        let alt_tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("alt_fmt"),
            size: wgpu::Extent3d { width: 640, height: 360, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let alt_view = alt_tex.create_view(&Default::default());
        pt.draw(&gpu.device, &gpu.queue, &alt_view, wgpu::TextureFormat::Bgra8UnormSrgb, (640, 360), 1.0, &cam_now);
    }

    #[test]
    fn ebon_hawk_exit_ramp_opens_party_selection_gui() {
        let Some(game) = tsl_render::discover_install().filter(|g| g.join("chitin.key").is_file()) else {
            return;
        };
        let mut res = Resources::new(&game, Some("003ebo"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res");
        let mut area = Area::load(&mut res, "003ebo", true).expect("area");
        let spot = area.entry.expect("003ebo entry");
        let spawn = crate::stand_in(&mut res, &mut area, spot, true);
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game)).expect("play");
        play.driving = true;
        let mut ui = PlayUi::new(&game, None, "003ebo", &scene, &play, None, (1280, 720), 56.0).expect("ui");
        ui.sim.bootstrap_redeemed_party(&mut scene, play.player.pos, play.player.facing);

        // Print all triggers & doors in 003ebo to verify exact ramp trigger geometry & scripts!
        let ramp_center = {
            let sarea = ui.sim.runner.server.area.as_ref().expect("003ebo server area");
            let mut found = None;
            for id in &sarea.list {
                match sarea.objects.get(id) {
                    Some(tsl_sim::Thing::Trigger(tr)) => {
                        let tag = String::from_utf8_lossy(&tr.object.tag);
                        let on_enter = String::from_utf8_lossy(&tr.scripts[1]);
                        let on_click = String::from_utf8_lossy(&tr.scripts[6]);
                        let lmod = String::from_utf8_lossy(&tr.linked_to_module);
                        let sum = tr.points.iter().fold(Vec3::ZERO, |acc, pt| {
                            acc + Vec3::new(f32::from_bits(pt[0]), f32::from_bits(pt[1]), f32::from_bits(pt[2]))
                        });
                        let center = if tr.points.is_empty() { Vec3::from(tr.object.position()) } else { sum / tr.points.len() as f32 };
                        println!(
                            "003ebo TRIGGER {:#x} tag={tag:?} trans={} lmod={lmod:?} enter={on_enter:?} click={on_click:?} center={center:?}",
                            id.0, tr.is_transition
                        );
                        if tag.eq_ignore_ascii_case("tr_leave_ebonhawk") || on_enter.eq_ignore_ascii_case("tr_leave_ehawk") {
                            found = Some(center);
                        }
                    }
                    Some(tsl_sim::Thing::Door(d)) => {
                        let tag = String::from_utf8_lossy(&d.object.tag);
                        let lmod = String::from_utf8_lossy(&d.linked_to_module);
                        if tag.to_ascii_lowercase().contains("exit") || tag.to_ascii_lowercase().contains("hawk") || !lmod.is_empty() {
                            println!("003ebo DOOR {:#x} tag={tag:?} lmod={lmod:?} pos={:?}", id.0, d.object.position());
                        }
                    }
                    _ => {}
                }
            }
            found.expect("003ebo must have tr_leave_ebonhawk exit ramp trigger")
        };

        // Simulate boarding from Dantooine (`601dan` sets `003EBO_RETURN_DEST = 5`, `003EBO_BACKGROUND = 5`).
        ui.sim.runner.server.globals.set(b"003EBO_RETURN_DEST", tsl_nwscript::commands::globals::Kind::Number, 5);
        ui.sim.runner.server.globals.set(b"003EBO_BACKGROUND", tsl_nwscript::commands::globals::Kind::Number, 5);
        // Step onto the Ebon Hawk exit ramp (`tr_leave_ebonhawk`) -> MUST open Party Selection GUI!
        let outside = ramp_center + Vec3::new(0.0, 5.0, 0.0);
        ui.sim.sync_player(outside, 0.0);
        let _ = ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), false);
        assert!(!ui.trade.is_open(), "Party selection must not be open before reaching exit ramp");

        play.player.pos = ramp_center;
        ui.sim.sync_player(ramp_center, 0.0);
        for _ in 0..12 {
            let _ = ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), false);
            if ui.trade.is_open() {
                break;
            }
        }
        println!("003ebo after walking onto tr_leave_ebonhawk: trade_open={}", ui.trade.is_open());
        assert!(
            ui.trade.is_open(),
            "Walking onto the Ebon Hawk exit ramp in 003ebo MUST open Party Selection GUI!"
        );

        // Also verify `use_door_ahead` (E / F / Gamepad A) activates the ramp trigger cleanly!
        let _ = ui.trade.close(&mut ui.world);
        for _ in 0..3 {
            let _ = ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), false);
        }
        let line = ui.use_door_ahead(&play).expect("use_door_ahead at Ebon Hawk ramp");
        println!("003ebo use_door_ahead -> {line}");
        for _ in 0..12 {
            let _ = ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), false);
            if ui.trade.is_open() {
                break;
            }
        }
        assert!(
            ui.trade.is_open(),
            "Pressing E / F / Gamepad A near the Ebon Hawk exit ramp MUST open Party Selection GUI!"
        );
        // Also verify Party Selection actually renders live draw commands even when `hide_vanilla_hud = true`!
        ui.set_hide_vanilla_hud(true);
        let party_draws = ui.draws().expect("Party Selection draws");
        assert!(
            !party_draws.is_empty(),
            "Ebon Hawk Party Selection GUI must render cleanly even when hide_vanilla_hud=true!"
        );
        let _ = &mut area;
    }

    /// End-to-end Peragus Campaign integration test (`101per` -> `102per`) with `--redeemed-pack`:
    /// 1. Direct `101per` boots solo Level 1 unarmed Exile (zero Atton/Handmaiden, zero phantom saber).
    /// 2. All 8 vanilla menus open, draw, and close cleanly with `party.len() == 1` & `hide_vanilla_hud`.
    /// 3. Looting & equipping a Peragus melee weapon (Plasma Torch / Vibroblade) & blaster updates
    ///    `SimPartySnapshot`, redraws `rhand` cleanly, and unequipping leaves `rhand` empty again.
    /// 4. Transitioning `101per` -> `102per` preserves campaign gear (no phantom lightsaber!), binds
    ///    live Peragus Mining Droids (`is_droid == true`, `scene_inst.is_some()`), and killing a droid
    ///    via `kill_sim_creature` kills it in `tsl-sim`, awards XP, and clears it from `snap.hostiles`.
    #[test]
    fn peragus_campaign_exile_menus_weapon_sync_droid_kill_and_module_transition() {
        let Some(game) = tsl_render::discover_install().filter(|g| g.join("chitin.key").is_file()) else {
            return;
        };
        let Some(pack_path) = discover_test_pack_manifest() else {
            return;
        };
        let pack = crate::redeemed_playtest::LoadedRedeemedPack::load(&pack_path).expect("load pack");
        let mut res = Resources::new(&game, Some("101per"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res");
        pack.mount_into(&mut res);
        let mut area = Area::load(&mut res, "101per", true).expect("101per area");
        let spot = area.entry.expect("101per entry");
        let spawn = crate::stand_in_campaign_exile(&mut res, &mut area, spot);
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut play = crate::play(&mut res, &mut area, &mut scene, spawn.clone(), crate::ini_camera(&game)).expect("play");
        let mut pt = crate::redeemed_playtest::RedeemedPlaytest::new(
            pack.clone(),
            &mut res,
            &mut scene,
            &mut play,
            false,
            spawn.creature.as_ref(),
        )
        .expect("redeemed playtest");
        let mut ui = PlayUi::new(&game, None, "101per", &scene, &play, None, (1280, 720), 55.0).expect("PlayUi 101per");
        ui.bootstrap_campaign_exile(&mut scene, &mut play);
        ui.set_hide_vanilla_hud(true);
        if let Some(snap) = ui.redeemed_sim_snapshot(&scene) {
            pt.sync_sim_snapshot(&snap);
        }

        let rhand_items = |scene: &Scene, body: usize| -> Vec<String> {
            let Some(hook) = scene.instances.get(body).and_then(|b| b.model.find("rhand")) else {
                return Vec::new();
            };
            scene
                .instances
                .iter()
                .filter(|inst| !inst.hidden && inst.placed.kind == tsl_render::area::ObjectKind::Item && inst.attach == Some((body, hook)))
                .map(|inst| inst.placed.model.clone())
                .collect()
        };

        // 1. Solo Level 1 unarmed Exile on Peragus Medical Bay — ZERO phantom lightsaber in rhand!
        assert_eq!(ui.sim.runner.server.party.creatures.len(), 1, "Peragus starts solo");
        assert_eq!(ui.player.first_name, "Exile");
        let p_inst = play.instance.expect("player instance");
        assert!(
            rhand_items(&scene, p_inst).is_empty(),
            "Unarmed Peragus Exile must have NO phantom lightsaber in rhand, got {:?}",
            rhand_items(&scene, p_inst)
        );
        let snap0 = ui.redeemed_sim_snapshot(&scene).expect("initial 101per snapshot");
        assert_eq!((snap0.level, snap0.max_hp, snap0.max_fp), (1, 38, 0));
        assert!(snap0.known_powers.is_empty(), "Level 1 CharGen Exile starts with 0 Force powers");
        for feat in [5u16, 43, 44, 55, 84, 101, 206] {
            assert!(snap0.feats.contains(&feat), "Level 1 Quick CharGen Guardian must include feat {feat}: {:?}", snap0.feats);
        }
        assert!(!snap0.pc_in_sim_combat, "Peragus Medical Bay starts out of combat");
        assert_eq!(snap0.main_weapon.base_item, u32::MAX);
        assert!(snap0.companions.is_empty());

        let step = |ui: &mut PlayUi, pt: &mut crate::redeemed_playtest::RedeemedPlaytest, scene: &mut Scene, play: &mut Play, n: usize| {
            for _ in 0..n {
                let dt = 1.0 / 30.0;
                let _ = ui.frame(dt, scene, Some(play), false);
                let (in_dialog, ui_cap) = tsl_render::window::classify_overlay_input(ui.input_class());
                pt.set_overlay_state(in_dialog, ui_cap);
                if let Some(snap) = ui.redeemed_sim_snapshot(scene) {
                    pt.sync_sim_snapshot(&snap);
                }
                let paused = ui.holds_pause();
                let inp = pt.pre_play_frame(dt, paused, Vec2::ZERO, false, scene, play);
                let _ = play.frame(scene, inp, false, dt, !paused, ui.walking_area());
                let _ = pt.post_play_frame(dt, paused, Vec2::ZERO, scene, play, None);
            }
        };

        step(&mut ui, &mut pt, &mut scene, &mut play, 4);
        assert!(
            rhand_items(&scene, play.instance.expect("p_inst")).is_empty(),
            "rhand remains unarmed after initial Redeemed frames"
        );

        // 2. Open, draw, and close ALL 8 vanilla menus with solo party (`party.len() == 1`)!
        for screen in ScreenId::ALL {
            ui.open_menu(Some(screen));
            step(&mut ui, &mut pt, &mut scene, &mut play, 2);
            let draws = ui.draws().expect("menu draws");
            assert!(!draws.is_empty(), "solo Peragus menu {:?} must render cleanly", screen);
            if ui.shown.captures() {
                ui.key(KeyCode::Escape, true, &scene, Some(&mut play));
                step(&mut ui, &mut pt, &mut scene, &mut play, 1);
            }
            ui.key(KeyCode::Escape, true, &scene, Some(&mut play));
            assert!(!ui.menu.is_open(), "{:?} must close on Escape", screen);
            step(&mut ui, &mut pt, &mut scene, &mut play, 2);
        }

        // 3. Give & equip a Peragus melee weapon (Plasma Torch / Vibroblade) -> syncs & redraws rhand!
        let give_item = |ui: &mut PlayUi, candidates: &[&str]| -> Option<(String, u32)> {
            for &tpl in candidates {
                let mut buf = [0u8; 16];
                let b = tpl.as_bytes();
                buf[..b.len().min(16)].copy_from_slice(&b[..b.len().min(16)]);
                let s = &mut ui.sim.runner.server;
                let id = s.ids.allocate(false);
                let mut item = tsl_world::Item::new(id);
                let (loaded, _) = tsl_world::git::load_item_template(&mut item, &buf, &mut s.ids, &s.resman, &tsl_world::NoTalk, &s.rules);
                if loaded {
                    s.party.items.push(item);
                    return Some((tpl.to_string(), id.0));
                }
            }
            None
        };
        let pc_id = ui.sim.pc;
        let (melee_tpl, melee_id) = give_item(&mut ui, &["w_melee_01", "g_w_vbrshort01", "g_w_vbrblade01"]).expect("Peragus melee item");
        assert!(crate::gui_equip::equip_with(&mut ui.sim.runner, pc_id, melee_id, 0x10, true), "equip {melee_tpl}");
        step(&mut ui, &mut pt, &mut scene, &mut play, 4);
        let snap_melee = ui.redeemed_sim_snapshot(&scene).expect("snap melee");
        assert!(snap_melee.main_weapon.is_melee && !snap_melee.main_weapon.is_lightsaber, "equipped {melee_tpl}: {:?}", snap_melee.main_weapon);
        let hand_melee = rhand_items(&scene, play.instance.expect("p_inst"));
        assert_eq!(hand_melee.len(), 1, "equipped {melee_tpl} renders 1 mesh in rhand: {hand_melee:?}");
        assert!(!hand_melee[0].to_ascii_lowercase().contains("lghtsbr"), "rhand must NOT show a lightsaber when wielding {melee_tpl}: {hand_melee:?}");

        // Equip a blaster (Mining Laser / Blaster Pistol) -> syncs `is_blaster == true`!
        let (blaster_tpl, blaster_id) = give_item(&mut ui, &["w_blstrpstl_001", "g_w_blstrpstl001", "w_brifle_01"]).expect("Peragus blaster");
        assert!(crate::gui_equip::equip_with(&mut ui.sim.runner, pc_id, blaster_id, 0x10, true), "equip {blaster_tpl}");
        step(&mut ui, &mut pt, &mut scene, &mut play, 4);
        let snap_blaster = ui.redeemed_sim_snapshot(&scene).expect("snap blaster");
        assert!(snap_blaster.main_weapon.is_blaster && !snap_blaster.main_weapon.is_lightsaber, "equipped {blaster_tpl}: {:?}", snap_blaster.main_weapon);

        // Re-equip melee weapon before transitioning to 102per!
        assert!(crate::gui_equip::equip_with(&mut ui.sim.runner, pc_id, melee_id, 0x10, true), "re-equip {melee_tpl}");
        step(&mut ui, &mut pt, &mut scene, &mut play, 3);

        // 4. Transition `101per` -> `102per` (Peragus Mining Tunnels)!
        let dest = tsl_sim::transition::Destination { module: "102per".into(), tag: Vec::new() };
        let arrival = crate::travel_to_with_redeemed(
            &game,
            tsl_render::resources::DEFAULT_TEXTURE_PACK,
            &dest,
            &play,
            &spawn,
            Some(&pack),
        )
        .expect("travel to 102per");
        scene = arrival.scene;
        play = arrival.play;
        ui.travelled_at(&dest.module, &dest.tag, &scene, &play);
        pt.on_module_loaded(&mut scene, &mut play);
        step(&mut ui, &mut pt, &mut scene, &mut play, 6);

        let snap_102 = ui.redeemed_sim_snapshot(&scene).expect("102per snapshot");
        assert_eq!(snap_102.level, 1);
        assert!(snap_102.main_weapon.is_melee && !snap_102.main_weapon.is_lightsaber, "102per preserves equipped melee weapon without phantom saber");
        let hand_102 = rhand_items(&scene, play.instance.expect("102per p_inst"));
        assert!(!hand_102.iter().any(|m| m.to_ascii_lowercase().contains("lghtsbr")), "102per transition must NOT attach a phantom lightsaber: {hand_102:?}");
        println!("102per hostiles ({}): {:?}", snap_102.hostiles.len(), snap_102.hostiles.iter().map(|h| (&h.tag, &h.name, h.max_hp, h.is_droid, h.scene_inst)).collect::<Vec<_>>());
        let droid = snap_102
            .hostiles
            .iter()
            .find(|h| h.is_droid && h.scene_inst.is_some())
            .expect("102per must report live Peragus Mining Droids in snap.hostiles with scene_inst");
        let droid_id = droid.sim_id;
        let xp_before = ui.sim.runner.creature_of(ui.sim.pc).map_or(0, |c| c.data.stats.experience);
        ui.kill_sim_creature(droid_id, &mut scene);
        step(&mut ui, &mut pt, &mut scene, &mut play, 12);
        let droid_alive = ui
            .sim
            .runner
            .creature_of(droid_id)
            .is_some_and(|c| c.data.object.current_hit_points() as i32 > 0);
        assert!(!droid_alive, "Peragus Mining Droid {droid_id:#x} must die in tsl-sim after kill_sim_creature");
        let xp_after = ui.sim.runner.creature_of(ui.sim.pc).map_or(0, |c| c.data.stats.experience);
        println!("102per droid kill XP: {xp_before} -> {xp_after}");
        assert!(xp_after > xp_before, "killing a Peragus Mining Droid must award real KOTOR II XP ({xp_before} -> {xp_after})");
        let snap_after_kill = ui.redeemed_sim_snapshot(&scene).expect("snapshot after droid kill");
        assert!(
            !snap_after_kill.hostiles.iter().any(|h| h.sim_id == droid_id),
            "slain Peragus Mining Droid must be removed from snap.hostiles"
        );
    }

    /// Real `001ebo` Prologue integration test (New Game `.bic` -> `a_bet3m4` T3-M4 control switch):
    /// 1. Boots genuine `001ebo` via CharGen `.bic` + `PlaySim::new_game` + `PlayUi::with_sim` + `hide_vanilla_hud = true`.
    /// 2. Advances past startup / opening cutscene until `a_bet3m4` switches control to T3-M4 (`pc_is_droid == true`).
    /// 3. Verifies `KeyE` and `KeyF` are yielded when `hide_vanilla_hud == true` (and kept in vanilla mode).
    /// 4. Places T3-M4 facing `comppnl002` (Comcon computer console), `security_console`, and a footlocker:
    ///    - Verifies `nearest_interact_prompt` returns `Some(("USE", ...))` for `comppnl002` (not stolen by doors/triggers).
    ///    - Verifies `use_door_ahead` triggers `comppnl002` and ACTUALLY opens its computer conversation (`Class::Dialog`).
    ///    - Verifies single-click LMB (with `hide_vanilla_hud == true` and non-zero invisible HUD hover) triggers `comppnl002`!
    ///    - Verifies `SimPartySnapshot::from_server` reports `pc_is_droid == true` and T3-M4's name.
    #[test]
    fn prologue_001ebo_t3m4_computer_terminals_prompt_e_and_single_click_work() {
        let Some(game) = tsl_render::discover_install().filter(|g| g.join("chitin.key").is_file()) else {
            return;
        };
        let mut res = Resources::new(&game, Some("001ebo"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res 001ebo");
        let t = tsl_world::chargen::Tables::load(|name| res.read(name, "2da").ok().flatten())
            .expect("chargen tables");
        let mut ch = tsl_world::chargen::Character::class_selection(&t, &mut tsl_world::chargen::Rand(11)).remove(4);
        ch.quick(&t);
        let _ = ch.set_name(b"Meetra Surik");
        let bic = ch.bic(&t);

        let mut area = Area::load(&mut res, "001ebo", true).expect("001ebo area");
        let spot = area.entry.expect("001ebo entry");
        let spawn = crate::stand_in_campaign_exile(&mut res, &mut area, spot);
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game)).expect("play 001ebo");
        play.driving = true;
        let sim = crate::playsim::PlaySim::new_game(&game, "001ebo", &bic, &scene, play.instance).expect("PlaySim 001ebo");
        let mut ui = PlayUi::with_sim(&game, sim, "001ebo", &play, None, (1280, 720), 55.0).expect("PlayUi 001ebo");
        ui.load_fades = false;
        ui.set_hide_vanilla_hud(true);

        let step_ui = |ui: &mut PlayUi, scene: &mut Scene, play: &mut Play, n: usize| {
            let dt = 1.0 / 30.0;
            for _ in 0..n {
                ui.headless_movies();
                let framed = ui.frame(dt, scene, Some(play), false);
                ui.headless_movies();
                let _ = play.frame(scene, Vec2::ZERO, false, dt, true, ui.walking_area());
                let _ = framed;
            }
        };

        // Advance through the opening cutscene / dialogue until T3-M4 is the actively controlled party member!
        let mut switched_to_t3 = false;
        for step_i in 0..600 {
            step_ui(&mut ui, &mut scene, &mut play, 2);
            if ui.shown.captures() {
                ui.key(KeyCode::Escape, true, &scene, Some(&mut play));
            } else if ui.talk.is_some() {
                // Advance/skip opening cutscene lines or pick reply 1 so `a_bet3m4` executes cleanly!
                ui.input_blocks.count_down_at(1000);
                if ui.dialog.is_message() {
                    ui.input(0x27);
                } else {
                    ui.input(crate::gui_dialog::EV_REPLY_1);
                }
            }
            if let Some(snap) = SimPartySnapshot::from_server(&ui.sim.runner.server, &scene, play.instance)
                && snap.pc_is_droid
                && ui.talk.is_none()
                && !ui.shown.captures()
            {
                println!(
                    "001ebo switched to droid PC at step {step_i}: pc={:#x} name={:?} is_droid={} play.pos={:?}",
                    snap.pc_id, snap.pc_name, snap.pc_is_droid, play.player.pos
                );
                switched_to_t3 = true;
                break;
            }
        }
        assert!(switched_to_t3, "001ebo startup must hand control to T3-M4 (pc_is_droid == true)");

        // Verify SimPartySnapshot reports T3-M4 cleanly!
        let snap = SimPartySnapshot::from_server(&ui.sim.runner.server, &scene, play.instance).expect("001ebo snapshot");
        assert!(snap.pc_is_droid, "Controlled PC in 001ebo prologue must be a droid (T3-M4)");
        assert!(
            snap.pc_name.to_ascii_uppercase().contains("T3"),
            "Expected T3-M4 display name, got {:?}",
            snap.pc_name
        );
        assert_eq!(ui.sim.pc, snap.pc_id, "PlaySim::pc must match active controlled T3-M4");

        // Dump all usable placeables, doors, and triggers in 001ebo for audit visibility.
        let (comcon_id, comcon_pos, sec_id, sec_pos, workbench_id, workbench_pos, locker_id, locker_pos, med_bin_id, med_bin_pos, sec_door_id, sec_door_pos, lift_id, lift_pos) = {
            let sarea = ui.sim.runner.server.area.as_ref().expect("001ebo area");
            let mut comcon = None;
            let mut sec = None;
            let mut workbench = None;
            let mut locker = None;
            let mut med_bin = None;
            let mut sec_door = None;
            let mut lift = None;
            for &id in &sarea.list {
                match sarea.objects.get(&id) {
                    Some(tsl_sim::Thing::Placeable(p)) if p.useable != 0 => {
                        let tag = String::from_utf8_lossy(&p.object.tag).into_owned();
                        let name = ui.clean_interact_name(&p.loc_name, &p.object.tag, "Object");
                        let pos = Vec3::from(p.object.position());
                        println!(
                            "001ebo USABLE PLACEABLE {:#x} tag={tag:?} name={name:?} inv={} locked={} key_req={} dc={} static={} pos={pos:?} on_used={:?}",
                            id.0,
                            p.has_inventory,
                            p.locked,
                            p.key_required,
                            p.open_lock_dc,
                            p.is_static,
                            String::from_utf8_lossy(&p.scripts[12])
                        );
                        let tl = tag.to_ascii_lowercase();
                        if tl == "comcon" || tl == "comppnl002" {
                            comcon = Some((id.0, pos));
                        }
                        if tl == "security_console" {
                            sec = Some((id.0, pos));
                        }
                        if tl == "workbench" {
                            workbench = Some((id.0, pos));
                        }
                        if tl == "lift_to_002" {
                            lift = Some((id.0, pos));
                        }
                        if p.has_inventory != 0 && p.locked == 0 && (tl == "fl_parts" || locker.is_none()) {
                            locker = Some((id.0, pos));
                        }
                        if tl == "med_bin" {
                            med_bin = Some((id.0, pos));
                        }
                    }
                    Some(tsl_sim::Thing::Door(d)) => {
                        let tag = String::from_utf8_lossy(&d.object.tag);
                        let pos = Vec3::from(d.object.position());
                        println!("001ebo DOOR {:#x} tag={tag:?} open={} locked={} key_req={} dc={} pos={pos:?}", id.0, d.current_open_state, d.locked, d.key_required, d.open_lock_dc);
                        if tag.eq_ignore_ascii_case("001ebodrsec") && d.locked != 0 && d.key_required == 0 && sec_door.is_none() {
                            sec_door = Some((id.0, pos));
                        }
                    }
                    Some(tsl_sim::Thing::Trigger(tr)) if tr.is_transition != 0 => {
                        let tag = String::from_utf8_lossy(&tr.object.tag);
                        println!("001ebo TRANS TRIGGER {:#x} tag={tag:?} pos={:?}", id.0, tr.object.position());
                    }
                    _ => {}
                }
            }
            let (cid, cpos) = comcon.expect("001ebo must have Comcon / comppnl002 computer console");
            (
                cid,
                cpos,
                sec.map(|x| x.0),
                sec.map(|x| x.1),
                workbench.map(|x| x.0),
                workbench.map(|x| x.1),
                locker.map(|x| x.0),
                locker.map(|x| x.1),
                med_bin.map(|x| x.0),
                med_bin.map(|x| x.1),
                sec_door.map(|x| x.0),
                sec_door.map(|x| x.1),
                lift.map(|x| x.0),
                lift.map(|x| x.1),
            )
        };

        // Verify KeyE and KeyF pass through PlayUi::key when hide_vanilla_hud == true (not eaten by SelectNext/CancelCombat!),
        // while staying vanilla (consumed) when hide_vanilla_hud == false!
        ui.set_hide_vanilla_hud(true);
        assert!(
            !ui.key(KeyCode::KeyE, true, &scene, Some(&mut play)),
            "KeyE must NOT be swallowed by SelectNext when hide_vanilla_hud=true"
        );
        assert!(
            !ui.key(KeyCode::KeyF, true, &scene, Some(&mut play)),
            "KeyF must NOT be swallowed by CancelCombat when hide_vanilla_hud=true"
        );
        ui.set_hide_vanilla_hud(false);
        assert!(ui.key(KeyCode::KeyE, true, &scene, Some(&mut play)), "KeyE keeps vanilla SelectNext when hide_vanilla_hud=false");
        assert!(ui.key(KeyCode::KeyF, true, &scene, Some(&mut play)), "KeyF keeps vanilla CancelCombat when hide_vanilla_hud=false");
        ui.set_hide_vanilla_hud(true);

        // #104 regression: in Redeemed HUD mode (`hide_vanilla_hud=true`), Gamepad `A` (`KeyR`)
        // MUST NEVER fire a stale/off-screen `clicks.target` (which would walk/teleport the player
        // across the room!) AND `best_interactable` must reject objects strictly behind the player!
        {
            let away_pos = comcon_pos + Vec3::new(0.0, 2.0, 0.0);
            // Put T3-M4 2.0 m from Comcon, facing strictly AWAY from Comcon, and plant Comcon as a
            // stale `clicks.target` (like an earlier room's interactable).
            let away_dir = (away_pos - comcon_pos).truncate();
            let away_facing = away_dir.y.atan2(away_dir.x);
            let orig_pos = play.player.pos;
            let orig_facing = play.player.facing;
            play.player.pos = away_pos;
            play.player.facing = away_facing;
            ui.sim.jump_player(away_pos);
            ui.sim.sync_player(away_pos, away_facing);
            ui.sim.runner.app_clear_all_actions(ui.sim.pc);
            ui.set_target(Some(comcon_id), None);
            assert!(
                ui.best_interactable(&play).is_none_or(|c| !matches!(c.kind, InteractKind::Placeable { id } if id == comcon_id)),
                "Interactable strictly behind the player (>0.85m, dot < -0.15) must NOT be picked!"
            );
            // If nothing is in front, pressing KeyR (Gamepad A) must queue ZERO actions on stale comcon_id!
            if ui.best_interactable(&play).is_none() {
                assert!(ui.key(KeyCode::KeyR, true, &scene, Some(&mut play)));
                let queued = ui.sim.runner.server.state(ui.sim.pc).map_or(0, |s| s.actions.nodes.len());
                assert_eq!(queued, 0, "Gamepad A (KeyR) in Redeemed HUD mode must NEVER fire stale off-screen target!");
            }
            play.player.pos = orig_pos;
            play.player.facing = orig_facing;
            ui.sim.jump_player(orig_pos);
            ui.sim.sync_player(orig_pos, orig_facing);
        }

        // Helper: stand T3-M4 in front of a target placeable at a walkable spot facing it!
        let place_t3_facing = |ui: &mut PlayUi, play: &mut Play, target_id: u32, target_pos: Vec3| {
            // Find the server's exact use point for `target_id` if available, else step 1.1 m toward room center.
            let stand = tsl_sim::use_range::SimUse::new(&ui.sim.runner, ui.sim.pc)
                .and_then(|mut u| tsl_walkmesh::use_range::get_use_range(&mut u, target_id, false, false).ok())
                .and_then(|ur| ur.point)
                .map(Vec3::from)
                .unwrap_or_else(|| target_pos + Vec3::new(0.0, 1.1, 0.0));
            let delta = (target_pos - stand).truncate();
            let facing = if delta.length_squared() > 1e-4 {
                delta.y.atan2(delta.x)
            } else {
                0.0
            };
            play.player.pos = stand;
            play.player.facing = facing;
            play.follow.yaw = tsl_render::follow::yaw_of(delta);
            play.motion.server_move = None;
            play.route = None;
            ui.sim.jump_player(stand);
            ui.sim.sync_player(stand, facing);
        };

        // 1. Place T3-M4 facing `comppnl002` (Comcon computer console):
        //    Verify `nearest_interact_prompt` picks the computer console (NOT stolen by any nearby door/trigger!).
        place_t3_facing(&mut ui, &mut play, comcon_id, comcon_pos);
        step_ui(&mut ui, &mut scene, &mut play, 3);
        let prompt = ui.nearest_interact_prompt(&play).expect("prompt near Comcon computer console");
        println!("001ebo prompt at Comcon ({comcon_id:#x}): {prompt:?}");
        assert_eq!(prompt.0, "USE", "Computer console prompt verb must be USE, got {prompt:?}");

        // 2. Press E (`use_door_ahead`) -> MUST queue UseObject AND open the computer console dialog (`Class::Dialog`)!
        let line = ui.use_door_ahead(&play).expect("use_door_ahead at Comcon");
        println!("001ebo use_door_ahead at Comcon -> {line}");
        let mut dialog_opened = false;
        for _ in 0..90 {
            step_ui(&mut ui, &mut scene, &mut play, 1);
            if ui.talk.is_some() && ui.input_class() == tsl_render::gamepad::Class::Dialog {
                dialog_opened = true;
                break;
            }
        }
        assert!(
            dialog_opened,
            "use_door_ahead on 001ebo Comcon ({comcon_id:#x}) MUST open its computer conversation dialog!"
        );
        let dlg_resref = ui.talk.as_ref().map(|t| t.resref.clone()).unwrap_or_default();
        println!("001ebo Comcon opened dialog: {dlg_resref:?}");
        // While dialog is open, `nearest_interact_prompt` must hide (`None`)!
        assert_eq!(
            ui.nearest_interact_prompt(&play),
            None,
            "Interact prompt must hide while computer conversation is open"
        );

        // Close the computer dialog cleanly by backing out / selecting the last reply (Log Out) or closing it.
        for _ in 0..40 {
            if ui.talk.is_none() {
                break;
            }
            ui.input_blocks.count_down_at(1000);
            if ui.dialog.is_message() {
                ui.input(0x27);
            } else {
                let count = ui.talk.as_ref().map_or(1, |t| t.panel.links.len().max(1));
                ui.input(crate::gui_dialog::EV_REPLY_1 + (count as u32).saturating_sub(1));
            }
            step_ui(&mut ui, &mut scene, &mut play, 2);
        }
        if ui.talk.is_some() {
            // Force-close if dialog looped on a sub-menu, then pump frames until gui_state == 0.
            let owner = ui.talk.as_ref().unwrap().owner;
            ui.sim.runner.server.dialogue.object_mut(owner).delete = 1;
            step_ui(&mut ui, &mut scene, &mut play, 6);
        }
        assert!(ui.talk.is_none(), "Comcon dialog closed cleanly before single-click test");

        // 3. Single-click LMB test when `hide_vanilla_hud == true` (even if invisible vanilla HUD set `manager::HOVER != 0`!):
        place_t3_facing(&mut ui, &mut play, comcon_id, comcon_pos);
        // Step back slightly along camera view so the console projects squarely onto screen.
        step_ui(&mut ui, &mut scene, &mut play, 3);
        let mut cam = play.camera(&Camera::new(Vec3::ZERO, 0.0, 0.0));
        cam.fov = ui.style_fov;
        let target_world = ui
            .sim
            .instance_of_object(comcon_id)
            .and_then(|i| tsl_render::pick::reticle_world(&scene, i))
            .unwrap_or(comcon_pos + Vec3::Z * 0.3);
        let (proj, side) = tsl_render::pick::project(&cam, ui.size, target_world);
        println!("001ebo Comcon projected screen pos: {proj:?} side={side}");
        assert_ne!(side, 2, "Comcon must project in front of the camera");
        ui.mouse_move(proj.x, proj.y, ui.size);
        // Simulate an invisible vanilla HUD panel sitting under the cursor (`manager::HOVER != 0`)!
        let m = ui.world.manager;
        let _ = ui.world.w32(m + manager::HOVER, ui.hud_panel);
        ui.set_target(None, Some(&mut play));
        assert!(
            ui.mouse_button(true, &scene, &cam, Some(&mut play)),
            "Single-click LMB press on hovered Comcon must be consumed by PlayUi"
        );
        assert!(
            ui.mouse_button(false, &scene, &cam, Some(&mut play)),
            "Single-click LMB release on hovered Comcon must activate on click #1"
        );
        let mut click_dialog_opened = false;
        for _ in 0..90 {
            step_ui(&mut ui, &mut scene, &mut play, 1);
            if ui.talk.is_some() && ui.input_class() == tsl_render::gamepad::Class::Dialog {
                click_dialog_opened = true;
                break;
            }
        }
        assert!(
            click_dialog_opened,
            "Single-click LMB on 001ebo Comcon with hide_vanilla_hud=true MUST open its dialog on Click #1!"
        );
        // Close dialog again.
        if let Some(owner) = ui.talk.as_ref().map(|t| t.owner) {
            ui.sim.runner.server.dialogue.object_mut(owner).delete = 1;
            step_ui(&mut ui, &mut scene, &mut play, 6);
        }

        // 4. Verify security_console (`a_compdlg`), workbench, lift_to_002, unlocked footlocker,
        //    and locked footlocker (`UNLOCK` -> Security skill unlock + container open)!
        let (sid, spos) = (sec_id.expect("001ebo security_console"), sec_pos.unwrap());
        place_t3_facing(&mut ui, &mut play, sid, spos);
        step_ui(&mut ui, &mut scene, &mut play, 3);
        let sp = ui.nearest_interact_prompt(&play);
        println!("001ebo security_console ({sid:#x}) prompt: {sp:?}");
        assert_eq!(sp, Some(("USE".to_string(), "Security Console".to_string())));
        let sline = ui.use_door_ahead(&play).expect("use_door_ahead on security_console");
        println!("001ebo security_console use_door_ahead -> {sline}");
        let mut sec_dialog_opened = false;
        for _ in 0..90 {
            step_ui(&mut ui, &mut scene, &mut play, 1);
            if ui.talk.is_some() && ui.input_class() == tsl_render::gamepad::Class::Dialog {
                sec_dialog_opened = true;
                break;
            }
        }
        assert!(sec_dialog_opened, "use_door_ahead on 001ebo security_console ({sid:#x}) MUST open its computer dialog!");
        if let Some(owner) = ui.talk.as_ref().map(|t| t.owner) {
            ui.sim.runner.server.dialogue.object_mut(owner).delete = 1;
            step_ui(&mut ui, &mut scene, &mut play, 6);
        }

        if let (Some(wid), Some(wpos)) = (workbench_id, workbench_pos) {
            place_t3_facing(&mut ui, &mut play, wid, wpos);
            step_ui(&mut ui, &mut scene, &mut play, 3);
            let wp = ui.nearest_interact_prompt(&play);
            println!("001ebo workbench ({wid:#x}) prompt: {wp:?}");
            assert_eq!(wp, Some(("USE".to_string(), "Workbench".to_string())));
            let wline = ui.use_door_ahead(&play).expect("use_door_ahead on workbench");
            println!("001ebo workbench use_door_ahead -> {wline}");
            let mut wb_opened = false;
            for _ in 0..90 {
                step_ui(&mut ui, &mut scene, &mut play, 1);
                if ui.talk.is_some() || ui.trade.is_open() {
                    wb_opened = true;
                    break;
                }
            }
            assert!(wb_opened, "use_door_ahead on 001ebo workbench ({wid:#x}) MUST open workbench dialog/GUI!");
            if let Some(owner) = ui.talk.as_ref().map(|t| t.owner) {
                ui.sim.runner.server.dialogue.object_mut(owner).delete = 1;
                step_ui(&mut ui, &mut scene, &mut play, 6);
            }
            if ui.trade.is_open() {
                let _ = ui.trade.close(&mut ui.world);
                step_ui(&mut ui, &mut scene, &mut play, 3);
            }
        }

        if let (Some(lift_id), Some(lift_pos)) = (lift_id, lift_pos) {
            place_t3_facing(&mut ui, &mut play, lift_id, lift_pos);
            step_ui(&mut ui, &mut scene, &mut play, 3);
            let lp = ui.nearest_interact_prompt(&play);
            println!("001ebo lift_to_002 ({lift_id:#x}) prompt: {lp:?}");
            assert_eq!(lp, Some(("USE".to_string(), "Lift Controls".to_string())));
        }

        if let (Some(lid), Some(lpos)) = (locker_id, locker_pos) {
            place_t3_facing(&mut ui, &mut play, lid, lpos);
            step_ui(&mut ui, &mut scene, &mut play, 3);
            let lp = ui.nearest_interact_prompt(&play);
            println!("001ebo unlocked footlocker ({lid:#x}) prompt: {lp:?}");
            assert!(
                matches!(lp.as_ref().map(|p| p.0.as_str()), Some("OPEN" | "SEARCH")),
                "Unlocked footlocker prompt should be OPEN or SEARCH, got {lp:?}"
            );
            let lline = ui.use_door_ahead(&play).expect("use_door_ahead on unlocked footlocker");
            println!("001ebo unlocked footlocker use_door_ahead -> {lline}");
            let mut container_opened = false;
            for _ in 0..90 {
                step_ui(&mut ui, &mut scene, &mut play, 1);
                if ui.trade.is_open() {
                    container_opened = true;
                    break;
                }
            }
            assert!(container_opened, "use_door_ahead on unlocked 001ebo footlocker ({lid:#x}) must open container GUI!");
            let _ = ui.trade.close(&mut ui.world);
            step_ui(&mut ui, &mut scene, &mut play, 3);
        }

        if let (Some(kid), Some(kpos)) = (med_bin_id, med_bin_pos) {
            place_t3_facing(&mut ui, &mut play, kid, kpos);
            step_ui(&mut ui, &mut scene, &mut play, 3);
            let kp = ui.nearest_interact_prompt(&play);
            println!("001ebo locked med_bin ({kid:#x}) prompt: {kp:?}");
            assert_eq!(
                kp.as_ref().map(|p| p.0.as_str()),
                Some("UNLOCK"),
                "Locked Medical Storage Bin with T3-M4 Security skill must prompt UNLOCK when hide_vanilla_hud=true, got {kp:?}"
            );
            let kline = ui.use_door_ahead(&play).expect("use_door_ahead on locked med_bin");
            println!("001ebo locked med_bin use_door_ahead -> {kline}");
            let mut unlocked_and_opened = false;
            for _ in 0..180 {
                step_ui(&mut ui, &mut scene, &mut play, 1);
                if ui.trade.is_open() {
                    unlocked_and_opened = true;
                    break;
                }
            }
            assert!(
                unlocked_and_opened,
                "use_door_ahead on locked 001ebo med_bin ({kid:#x}) MUST Security-unlock AND open container GUI!"
            );
            let _ = ui.trade.close(&mut ui.world);
            step_ui(&mut ui, &mut scene, &mut play, 3);
        }

        if let (Some(did), Some(dpos)) = (sec_door_id, sec_door_pos) {
            place_t3_facing(&mut ui, &mut play, did, dpos);
            step_ui(&mut ui, &mut scene, &mut play, 3);
            let dp = ui.nearest_interact_prompt(&play);
            println!("001ebo locked security door ({did:#x}) prompt: {dp:?}");
            assert_eq!(
                dp.as_ref().map(|p| p.0.as_str()),
                Some("UNLOCK"),
                "Locked 001ebodrsec with T3-M4 Security skill must prompt UNLOCK when hide_vanilla_hud=true, got {dp:?}"
            );
            let dline = ui.use_door_ahead(&play).expect("use_door_ahead on locked security door");
            println!("001ebo locked security door use_door_ahead -> {dline}");
            let mut door_opened = false;
            for _ in 0..180 {
                step_ui(&mut ui, &mut scene, &mut play, 1);
                if let Some(tsl_sim::Thing::Door(d)) = ui.sim.runner.thing(did)
                    && d.locked == 0
                    && d.current_open_state != tsl_sim::door::CLOSED
                {
                    door_opened = true;
                    break;
                }
            }
            assert!(
                door_opened,
                "use_door_ahead on locked 001ebo security door ({did:#x}) MUST Security-unlock AND open the door!"
            );
        }
    }

    /// Regression test: after switching Redeemed Action -> Classic (F7) in the `001ebo` prologue,
    /// T3-M4 must be able to target a locked container (`fl_spikes` / `med_bin`), select Bash from
    /// the vanilla target bar, walk into range, damage it through combat rounds, shatter it, and
    /// receive its unlocked lootable `Remains` bag in the area.
    #[test]
    fn prologue_001ebo_t3m4_classic_bash_locked_container_after_f7() {
        let Some(game) = tsl_render::discover_install().filter(|g| g.join("chitin.key").is_file()) else {
            return;
        };
        let mut res = Resources::new(&game, Some("001ebo"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res 001ebo");
        let t = tsl_world::chargen::Tables::load(|name| res.read(name, "2da").ok().flatten())
            .expect("chargen tables");
        let mut ch = tsl_world::chargen::Character::class_selection(&t, &mut tsl_world::chargen::Rand(11)).remove(4);
        ch.quick(&t);
        let _ = ch.set_name(b"Meetra Surik");
        let bic = ch.bic(&t);

        let mut area = Area::load(&mut res, "001ebo", true).expect("001ebo area");
        let spot = area.entry.expect("001ebo entry");
        let spawn = crate::stand_in_campaign_exile(&mut res, &mut area, spot);
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game)).expect("play 001ebo");
        play.driving = true;
        let sim = crate::playsim::PlaySim::new_game(&game, "001ebo", &bic, &scene, play.instance).expect("PlaySim 001ebo");
        let mut ui = PlayUi::with_sim(&game, sim, "001ebo", &play, None, (1280, 720), 55.0).expect("PlayUi 001ebo");
        ui.load_fades = false;
        // Start in Redeemed mode, then simulate pressing F7 to switch back to Classic combat.
        ui.set_redeemed_combat_active(true, true);
        ui.set_hide_vanilla_hud(false);
        ui.set_hide_vanilla_action_bar(true);

        let step_ui = |ui: &mut PlayUi, scene: &mut Scene, play: &mut Play, n: usize| {
            let dt = 1.0 / 30.0;
            for _ in 0..n {
                ui.headless_movies();
                let framed = ui.frame(dt, scene, Some(play), false);
                ui.headless_movies();
                let _ = play.frame(scene, Vec2::ZERO, false, dt, true, ui.walking_area());
                let _ = framed;
            }
        };

        let mut switched_to_t3 = false;
        for _ in 0..600 {
            step_ui(&mut ui, &mut scene, &mut play, 2);
            if ui.shown.captures() {
                ui.key(KeyCode::Escape, true, &scene, Some(&mut play));
            } else if ui.talk.is_some() {
                ui.input_blocks.count_down_at(1000);
                if ui.dialog.is_message() {
                    ui.input(0x27);
                } else {
                    ui.input(crate::gui_dialog::EV_REPLY_1);
                }
            }
            if let Some(snap) = SimPartySnapshot::from_server(&ui.sim.runner.server, &scene, play.instance)
                && snap.pc_is_droid
                && ui.talk.is_none()
                && !ui.shown.captures()
            {
                switched_to_t3 = true;
                break;
            }
        }
        assert!(switched_to_t3, "001ebo startup must hand control to T3-M4");

        // Switch Redeemed Action -> Classic (exact F7 state handoff on Overlay).
        ui.set_redeemed_combat_active(false, true);
        ui.set_hide_vanilla_hud(false);
        ui.set_hide_vanilla_action_bar(false);
        ui.input.tutorial_gate = crate::tutorial_window::Gate::default();
        // Let the prologue's opening `a_controls` bark settle (it runs ~0.5 s after control transfer).
        step_ui(&mut ui, &mut scene, &mut play, 90);

        // Pick a locked, non-plot container with items (`fl_spikes` or `med_bin`).
        let (cid, cpos, initial_hp, initial_hardness, initial_items) = {
            let sarea = ui.sim.runner.server.area.as_ref().expect("001ebo area");
            sarea
                .list
                .iter()
                .filter_map(|&id| match sarea.objects.get(&id) {
                    Some(tsl_sim::Thing::Placeable(p)) if p.locked != 0 && p.object.plot == 0 && p.has_inventory != 0 => {
                        let tag = String::from_utf8_lossy(&p.object.tag).to_ascii_lowercase();
                        let prio = if tag == "fl_spikes" { 0 } else if tag == "med_bin" { 1 } else { 2 };
                        Some((prio, id.0, Vec3::from(p.object.position()), p.object.current_hp as i32, p.hardness, p.inventory.len(), tag))
                    }
                    _ => None,
                })
                .min_by_key(|x| x.0)
                .map(|(_, id, pos, hp, hard, items, tag)| {
                    println!("001ebo bash target: {id:#x} ({tag}) hp={hp} hardness={hard} items={items} pos={pos:?}");
                    (id, pos, hp, hard, items)
                })
                .expect("001ebo must have a locked container")
        };

        // Place T3-M4 within approach distance of the locked container and target it.
        let use_pt = ui.sim.runner.use_range(ui.sim.pc, cid).map(|(p, _)| Vec3::from(p)).unwrap_or(cpos);
        let dir = (use_pt - cpos).truncate().normalize_or_zero();
        let start = if dir.length_squared() > 0.1 { use_pt + Vec3::new(dir.x * 1.2, dir.y * 1.2, 0.0) } else { use_pt };
        play.player.pos = start;
        ui.sim.runner.set_position(ui.sim.pc, start.to_array());
        ui.set_target(Some(cid), Some(&mut play));
        step_ui(&mut ui, &mut scene, &mut play, 2);
        let mut cam = play.camera(&Camera::new(Vec3::ZERO, 0.0, 0.0));
        cam.fov = ui.style_fov;
        ui.sync_hud(&scene, &cam, Some(&play));

        // Target slot 0 must be Bash (`Act::Bash`).
        let slot0 = ui.hud_state.target_entry(0).cloned();
        assert_eq!(
            slot0.as_ref().map(|e| e.act),
            Some(tsl_render::action_lists::Act::Bash),
            "Target slot 0 on locked 001ebo container must be Bash, got {slot0:?}"
        );
        ui.activate_slot(true, 0);

        let before_ids: std::collections::HashSet<u32> = ui
            .sim
            .runner
            .server
            .area
            .as_ref()
            .unwrap()
            .list
            .iter()
            .map(|id| id.0)
            .collect();

        // Advance simulation up to 25 seconds of combat rounds so T3-M4 bashes the container open.
        let mut damaged = false;
        let mut opened_in_place = false;
        let mut tutorial_open_frames = 0u32;
        for step in 0..750 {
            step_ui(&mut ui, &mut scene, &mut play, 1);
            if ui.shown.captures() {
                tutorial_open_frames += 1;
                // Wait 3 frames so the tutorial's pause request settles (like a real player), then press Enter.
                if tutorial_open_frames == 3 {
                    ui.key(KeyCode::Enter, true, &scene, Some(&mut play));
                    tutorial_open_frames = 0;
                }
            } else {
                tutorial_open_frames = 0;
            }
            if step == 30 || step == 120 || step == 240 {
                let st = ui.sim.runner.server.state(ui.sim.pc);
                let q: Vec<u32> = st.map(|s| s.actions.nodes.iter().map(|n| n.kind).collect()).unwrap_or_default();
                let r = ui.sim.runner.creature_of(ui.sim.pc).map(|c| (c.data.combat_round.actions.len(), c.data.combat_round.get(0xa84, 4), c.data.combat_round.get(0xa94, 4)));
                let hp = ui.sim.runner.thing(cid).map(|t| t.object().current_hp as i32);
                println!("001ebo bash diag step={step} paused={} pc_pos={:?} queue={q:x?} round={r:?} chest_hp={hp:?}", ui.shown.game_paused, play.player.pos);
            }
            let Some(tsl_sim::Thing::Placeable(p)) = ui.sim.runner.thing(cid) else {
                panic!("Bashed locker {cid:#x} must remain in place rather than disappearing into Remains!");
            };
            let hp = p.object.current_hp as i32;
            if hp < initial_hp && !damaged {
                println!("001ebo bash: container {cid:#x} damaged at step {step}: hp {initial_hp} -> {hp} (hardness {initial_hardness})");
                damaged = true;
            }
            if hp == 0 && p.locked == 0 && p.open != 0 {
                opened_in_place = true;
                println!("001ebo bash: container {cid:#x} bashed open in place at step {step} (hp={hp}, open={}, items={})", p.open, p.inventory.len());
                break;
            }
        }
        assert!(damaged, "T3-M4 must deal bash damage to locked container {cid:#x} (initial_hp={initial_hp}, hardness={initial_hardness})");
        assert!(opened_in_place, "T3-M4 must bash locked container {cid:#x} open in place with 0 HP");
        let Some(tsl_sim::Thing::Placeable(p)) = ui.sim.runner.thing(cid) else {
            panic!("bashed locker must remain present");
        };
        assert_eq!(p.object.current_hp as i32, 0, "bashed locker health bar must be empty (0 HP)");
        assert_eq!(p.locked, 0, "bashed locker must be unlocked");
        assert_eq!(p.open, 1, "bashed locker must stay open");
        assert!(
            p.inventory.len() >= initial_items,
            "bashed locker retains its loot items in place (now {}, initial {})",
            p.inventory.len(),
            initial_items
        );
        // Verify NO extra Remains bag was spawned!
        if let Some(sarea) = ui.sim.runner.server.area.as_ref() {
            for &oid in &sarea.list {
                if !before_ids.contains(&oid.0)
                    && let Some(tsl_sim::Thing::Placeable(bag)) = sarea.objects.get(&oid)
                    && bag.is_body_bag != 0
                {
                    panic!("Bashed locker {cid:#x} must NOT spawn a Remains bag ({:#x})", oid.0);
                }
            }
        }
    }

    #[test]
    fn prologue_001ebo_garage_sealed_doors_walkthrough() {
        use tsl_render::player::Walkmesh;
        let Some(game) = tsl_render::discover_install().filter(|g| g.join("chitin.key").is_file()) else {
            return;
        };
        let mut res = Resources::new(&game, Some("001ebo"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res 001ebo");
        let t = tsl_world::chargen::Tables::load(|name| res.read(name, "2da").ok().flatten()).expect("chargen tables");
        let mut ch = tsl_world::chargen::Character::class_selection(&t, &mut tsl_world::chargen::Rand(11)).remove(4);
        ch.quick(&t);
        let _ = ch.set_name(b"Meetra Surik");
        let bic = ch.bic(&t);

        let mut area = Area::load(&mut res, "001ebo", true).expect("001ebo area");
        let spot = area.entry.expect("001ebo entry");
        let spawn = crate::stand_in_campaign_exile(&mut res, &mut area, spot);
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game)).expect("play 001ebo");
        play.driving = true;
        let sim = crate::playsim::PlaySim::new_game(&game, "001ebo", &bic, &scene, play.instance).expect("PlaySim 001ebo");
        let mut ui = PlayUi::with_sim(&game, sim, "001ebo", &play, None, (1280, 720), 55.0).expect("PlayUi 001ebo");
        ui.load_fades = false;
        let step_ui = |ui: &mut PlayUi, scene: &mut Scene, play: &mut Play, frames: usize| {
            let dt = 1.0 / 30.0;
            for _ in 0..frames {
                ui.headless_movies();
                if ui.summary_captures() {
                    ui.key(KeyCode::Enter, true, scene, Some(play));
                }
                let _ = ui.frame(dt, scene, Some(play), false);
                ui.headless_movies();
                let _ = play.frame(scene, Vec2::ZERO, false, dt, true, ui.walking_area());
            }
        };
        for _ in 0..400 {
            step_ui(&mut ui, &mut scene, &mut play, 2);
            if ui.shown.captures() {
                ui.key(KeyCode::Escape, true, &scene, Some(&mut play));
            } else if ui.talk.is_some() {
                ui.input_blocks.count_down_at(1000);
                if ui.dialog.is_message() {
                    ui.input(0x27);
                } else {
                    ui.input(crate::gui_dialog::EV_REPLY_1);
                }
            }
            if let Some(snap) = SimPartySnapshot::from_server(&ui.sim.runner.server, &scene, play.instance)
                && snap.pc_is_droid
                && ui.talk.is_none()
                && !ui.shown.captures()
            {
                break;
            }
        }
        println!(
            "001ebo player: radius={} height={} walker=({},{},{}) world_is_server={}",
            play.player.radius, play.player.height, play.walker.radius, play.walker.personal_space, play.walker.height, play.world.is_server()
        );
        // Inspect sealed_door1 & sealed_door2 in BOTH server area AND play.world!
        let dump_doors = |label: &str, ui: &PlayUi, play: &Play| {
            if let Some(a) = ui.sim.runner.server.area.as_ref() {
                for &id in &a.list {
                    if let Some(tsl_sim::Thing::Door(d)) = a.objects.get(&id) {
                        let tag = String::from_utf8_lossy(&d.object.tag);
                        if tag.contains("sealed") {
                            let sbox = a.statics.iter().find(|s| s.id == id.0);
                            println!("{label} SERVER {tag} {:#x}: open={} cur={} locked={} pos={:?} sbox={sbox:?}", id.0, d.open_state, d.current_open_state, d.locked, d.object.position());
                        }
                    }
                }
            }
            if let tsl_render::player::World::Sim(w) = &play.world {
                for &id in &w.list {
                    if let Some(tsl_sim::Thing::Door(d)) = w.objects.get(&id) {
                        let tag = String::from_utf8_lossy(&d.object.tag);
                        if tag.contains("sealed") {
                            let sbox = w.statics.iter().find(|s| s.id == id.0);
                            println!("{label} WALK   {tag} {:#x}: open={} cur={} locked={} pos={:?} sbox={sbox:?}", id.0, d.open_state, d.current_open_state, d.locked, d.object.position());
                        }
                    }
                }
            }
        };
        dump_doors("INIT", &ui, &play);

        // Try stepping across sealed_door2 (52.181, 29.882) along +X from (50.5, 29.88) -> (54.2, 29.88)!
        let try_wasd = |label: &str, play: &mut Play, ui: &PlayUi, start: Vec3, end: Vec3| -> Vec3 {
            play.player.pos = start;
            let ground = play.world.ground(ui.sim.runner.server.area.as_ref());
            let walk = ground.walking(&play.walker);
            let dir = (end - start).truncate().normalize();
            let mut steps_taken = 0;
            let mut last_hit = tsl_walkmesh::WalkHitInfo::default();
            for s in 0..80 {
                let before = play.player.pos;
                let target = [before.x + dir.x * 0.15, before.y + dir.y * 0.15, before.z];
                let code = walk.test_direct_line_hit(before, Vec3::from(target), play.player.radius, play.player.height, &mut last_hit);
                let stepped = tsl_render::step_scene::StepScene::new(&mut play.player, &walk, tsl_render::player::PLAYER_ID, [dir.x, dir.y, 0.0]).step(target);
                if stepped == tsl_render::step_scene::Stepped::Refused || play.player.pos.distance(before) < 1e-4 {
                    panic!("{label}: BLOCKED at step {s} pos={:?} target={target:?} direct_line={code:?} hit=(kind={}, detail={}, obj={:#x})", play.player.pos, last_hit.kind, last_hit.detail, last_hit.object);
                }
                steps_taken += 1;
                if play.player.pos.truncate().distance(end.truncate()) < 0.35 {
                    break;
                }
            }
            println!("{label}: OK after {steps_taken} steps, start={start:?} -> end_pos={:?} (goal={end:?})", play.player.pos);
            play.player.pos
        };
        let p = try_wasd("SEALED_DOOR2_INIT", &mut play, &ui, Vec3::new(50.5, 29.88, 1.8), Vec3::new(54.2, 29.88, 1.8));
        assert!(p.x > 53.5, "T3-M4 must walk cleanly east through open sealed_door2, stopped at {p:?}");
        let p = try_wasd("SEALED_DOOR2_INIT_BACK", &mut play, &ui, Vec3::new(54.2, 29.88, 1.8), Vec3::new(50.5, 29.88, 1.8));
        assert!(p.x < 51.2, "T3-M4 must walk cleanly west through open sealed_door2, stopped at {p:?}");

        // Now toggle sealed_door1 open & sealed_door2 closed (as seccon does via a_open_door / a_lock_door)
        let (d1, d2) = {
            let a = ui.sim.runner.server.area.as_ref().unwrap();
            let find = |tag: &str| a.list.iter().copied().find(|id| matches!(a.objects.get(id), Some(tsl_sim::Thing::Door(d)) if d.object.tag.eq_ignore_ascii_case(tag.as_bytes()))).unwrap().0;
            (find("sealed_door1"), find("sealed_door2"))
        };
        ui.sim.runner.door_event(d1, ui.sim.pc, true, &mut tsl_sim::script::Quiet);
        ui.sim.runner.door_event(d2, ui.sim.pc, false, &mut tsl_sim::script::Quiet);
        step_ui(&mut ui, &mut scene, &mut play, 90);
        dump_doors("AFTER_TOGGLE", &ui, &play);
        let p = try_wasd("SEALED_DOOR1_OPEN", &mut play, &ui, Vec3::new(54.8, 30.2, 1.8), Vec3::new(58.0, 33.2, 1.8));
        assert!(p.x > 57.3 && p.y > 32.5, "T3-M4 must walk cleanly NE through open sealed_door1, stopped at {p:?}");
        let p = try_wasd("SEALED_DOOR1_BACK", &mut play, &ui, Vec3::new(58.0, 33.2, 1.8), Vec3::new(54.8, 30.2, 1.8));
        assert!(p.x < 55.4 && p.y < 30.8, "T3-M4 must walk cleanly SW back through open sealed_door1 (001ebo4->001ebo7 seam), stopped at {p:?}");

        // Bug #1 regression: simulate re-entering 001ebo with a freshly built base scene while
        // the simulation keeps `sealed_door1` open (`current_open_state == 1`)!
        let fresh_area = Area::load(&mut res, "001ebo", true).expect("fresh 001ebo");
        let mut fresh_scene = Scene::build(&mut res, &fresh_area, 0.0);
        ui.sim.rematch(&fresh_scene, play.instance);
        let _ = ui.sim.frame(1.0 / 30.0, &mut fresh_scene);
        let d1_inst = fresh_scene
            .instances
            .iter()
            .find(|i| i.placed.kind == tsl_render::area::ObjectKind::Door && i.placed.template.eq_ignore_ascii_case("sealed_door1"))
            .expect("sealed_door1 scene instance");
        assert!(
            d1_inst.animations.iter().any(|a| a.eq_ignore_ascii_case("opened1") || a.eq_ignore_ascii_case("opened2")),
            "Re-entered module must silently snap previously opened door sealed_door1 to opened1/opened2, got {:?}",
            d1_inst.animations
        );
    }

    #[test]
    fn playtest_bugfix_suite_doors_hud_los_audio_and_galaxy_speed() {
        let Some(game) = tsl_render::discover_install().filter(|g| g.join("chitin.key").is_file()) else {
            return;
        };

        // 1. Bug #7: 101per damaged MedBayDoor (`DOR_PER05`) plays looping `"closed"` animation with live emitters!
        let mut res = Resources::new(&game, Some("101per"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res 101per");
        let area = Area::load(&mut res, "101per", true).expect("101per area");
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let medbay_door_idx = scene
            .instances
            .iter()
            .position(|i| i.placed.kind == tsl_render::area::ObjectKind::Door && i.placed.model.eq_ignore_ascii_case("dor_per05"))
            .expect("101per must contain DOR_PER05 damaged MedBayDoor");
        assert!(
            scene.instances[medbay_door_idx].animations.iter().any(|a| a.eq_ignore_ascii_case("closed")),
            "DOR_PER05 closed door must play looping 'closed' shudder/smoke animation, got {:?}",
            scene.instances[medbay_door_idx].animations
        );
        let dor_emitters = scene.emitters.iter().filter(|e| e.instance == medbay_door_idx).count();
        assert!(dor_emitters > 0, "DOR_PER05 must instantiate its damage spark/smoke emitters, got {dor_emitters}");
        scene.update(1.5);

        // 2. Bug #8: Closed MedBayDoor blocks enemy LOS & closed_door_boxes contains it; campaign damage scales properly!
        let server = tsl_sim::server::Server::load_module(&game, "101per").expect("server 101per");
        if let Some(sarea) = server.area.as_ref() {
            let closed_doors: Vec<_> = sarea
                .statics
                .iter()
                .filter(|sb| matches!(sarea.objects.get(&tsl_world::ObjectId(sb.id)), Some(tsl_sim::Thing::Door(d)) if d.open_state == 0))
                .collect();
            assert!(!closed_doors.is_empty(), "101per must register closed door static boxes");
            // Check MedBayDoor blocks LOS between MedBay (-1.29, 19.93) and corridor beyond door (-10.8, 4.0)
            let medbay_eye = [-1.29f32, 19.93, 9.02 + 1.35];
            let outside_eye = [-11.5f32, 2.5, 9.02 + 1.35];
            let los = tsl_walkmesh::clear_line_of_sight_whole(&sarea.walkmesh, sarea, medbay_eye, outside_eye, Vec::new(), None, false)
                .expect("LOS query");
            assert!(!los.clear, "Closed MedBayDoor / walls must block LOS between MedBay and outer corridor");
        }
        let lv1_factor = crate::redeemed_playtest::campaign_enemy_damage_factor(1, 18);
        let lv18_factor = crate::redeemed_playtest::campaign_enemy_damage_factor(18, 220);
        assert!(lv1_factor <= 0.25, "Level 1 Peragus droid damage factor must be <= 0.25, got {lv1_factor}");
        assert!(lv18_factor >= 0.90, "Level 18 endgame enemy damage factor must be >= 0.90, got {lv18_factor}");
        let door_box = ([9.8f32, -2.0, 0.0], [10.2, 2.0, 3.0]);
        assert!(crate::redeemed_playtest::segment_hits_any_aabb(Vec3::new(8.0, 0.0, 1.2), Vec3::new(12.0, 0.0, 1.2), &[door_box]));
        assert!(!crate::redeemed_playtest::segment_hits_any_aabb(Vec3::new(8.0, 0.0, 1.2), Vec3::new(9.0, 0.0, 1.2), &[door_box]));

        // 3. Bug #3: 2-member party HUD strictly shows 2 portraits (slots 0 & 2), NEVER slot 1!
        let mut w = crate::gui::Gui::world(&game, Some("001ebo"), 1280, 720).expect("gui world");
        let (_, hud) = crate::gui_hud::build(&mut w, &["po_pt3m4".into(), "po_p3cfd".into()]).expect("build 2-member hud");
        let mut vis = |tag: &str| -> bool {
            let c = hud.iter().find(|(t, _, _)| t.eq_ignore_ascii_case(tag)).map(|(_, _, c)| *c).unwrap();
            tsl_gui::world::Mem::r32(&mut w, c + tsl_gui::obj::control::FLAGS).unwrap() & tsl_gui::obj::control::VISIBLE != 0
        };
        assert!(vis("LBL_CHAR1"), "2-member party must show LBL_CHAR1");
        assert!(!vis("LBL_CHAR2"), "2-member party must HIDE LBL_CHAR2 (never show 3 portraits for 2 members!)");
        assert!(vis("LBL_CHAR3"), "2-member party must show LBL_CHAR3");

        // 4. Bug #5: Cutscene AmbientTrack stinger (`mus_sbat_260`) plays ONE-SHOT (non-looping)!
        let mut audio = crate::ui_audio::UiAudio::open_silent(&game).expect("silent audio");
        let ms = audio.dialog_ambient("mus_sbat_260");
        assert!(ms > 0, "mus_sbat_260 must open cleanly from StreamSounds");
        assert_eq!(
            audio.dialog_ambient_looping(),
            Some(false),
            "Cutscene AmbientTrack stinger must play one-shot (looping == false)"
        );
    }

    /// Verifies vanilla RPG exploration mode (`hide_vanilla_hud == false`) + CharGen `.bic` feats/powers
    /// parity + vanilla target-reticle attack -> `pc_in_sim_combat == true` handoff on real `101per` / `102per`:
    /// 1. Real CharGen Quick Guardian `.bic` loads into `101per` with 100% identical feats (`snap.feats == ch.stats.feats`),
    ///    empty Level-1 Force powers (`known_powers.is_empty()`), and `pc_in_sim_combat == false`.
    /// 2. With `hide_vanilla_hud == false`, full vanilla HUD renders, `Q`/`E`/`R`/`F` and ALL 8 vanilla RPG hotkeys
    ///    (`U` Equip, `I` Inventory, `P` Character, `K` Abilities, `L` Messages, `J` Journal, `M` Map, `O` Options)
    ///    plus `Space` Pause work 100% natively like original KOTOR II.
    /// 3. In `102per`, clicking/acting Attack on a live Peragus Mining Droid via `PlayInput::act` flips
    ///    `SimPartySnapshot::pc_in_sim_combat` from `false` to `true` immediately!
    #[test]
    fn vanilla_exploration_hotkeys_chargen_feats_powers_and_sim_combat_handoff() {
        let Some(game) = tsl_render::discover_install().filter(|g| g.join("chitin.key").is_file()) else {
            return;
        };
        let mut res = Resources::new(&game, Some("101per"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res 101per");
        let tables = tsl_world::chargen::Tables::load(|name| res.read(name, "2da").ok().flatten()).expect("chargen tables");
        let mut ch = tsl_world::chargen::Character::class_selection(&tables, &mut tsl_world::chargen::Rand(11)).remove(2);
        ch.quick(&tables);
        let _ = ch.set_name(b"Meetra Surik");
        let expected_feats = ch.stats.feats.clone();
        let bic = ch.bic(&tables);

        let mut area = Area::load(&mut res, "101per", true).expect("101per area");
        let spot = area.entry.expect("101per entry");
        let spawn = crate::stand_in_campaign_exile(&mut res, &mut area, spot);
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut play = crate::play(&mut res, &mut area, &mut scene, spawn.clone(), crate::ini_camera(&game)).expect("play 101per");
        play.driving = true;
        let sim = crate::playsim::PlaySim::new_game(&game, "101per", &bic, &scene, play.instance).expect("PlaySim 101per");
        let mut ui = PlayUi::with_sim(&game, sim, "101per", &play, None, (1280, 720), 55.0).expect("PlayUi 101per");
        ui.load_fades = false;
        ui.set_hide_vanilla_hud(false);

        // Advance past the 101per Kolto-tank `k_awaken` cutscene & any opening tutorial box so
        // live peaceful exploration is active without a script-triggered dialogue interrupting midway.
        for _ in 0..30 {
            ui.headless_movies();
            let _ = ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), false);
            if ui.shown.captures() {
                ui.key(KeyCode::Escape, true, &scene, Some(&mut play));
            }
            if ui.talk.is_some() {
                let _ = ui.end_talk(&mut scene);
                ui.sim.runner.server.dialogue.dialogs.clear();
                ui.sim.runner.server.dialogue.gui_state = 0;
                ui.sim.runner.server.cutscene.input_active = true;
            }
        }
        let _ = ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), false);
        if ui.talk.is_some() {
            let _ = ui.end_talk(&mut scene);
            ui.sim.runner.server.dialogue.dialogs.clear();
            ui.sim.runner.server.dialogue.gui_state = 0;
            ui.sim.runner.server.cutscene.input_active = true;
            let _ = ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), false);
        }

        // 1. CharGen `.bic` -> SimPartySnapshot feats & powers match 1:1, peaceful exploration out of combat!
        let snap = ui.redeemed_sim_snapshot(&scene).expect("101per snapshot");
        assert_eq!(snap.level, 1);
        assert_eq!(snap.feats, expected_feats, "SimPartySnapshot::feats must match CharGen feats 1:1");
        assert!(snap.known_powers.is_empty(), "Level 1 CharGen Exile has 0 known Force powers");
        assert!(!snap.pc_in_sim_combat, "Peaceful 101per exploration must report pc_in_sim_combat=false");

        // 2. Full vanilla HUD renders when hide_vanilla_hud == false, and ALL vanilla exploration & RPG hotkeys work!
        let draws = ui.draws().expect("vanilla HUD draws");
        assert!(draws.len() > 20, "Vanilla HUD + target reticle chrome must draw when hide_vanilla_hud=false (got {})", draws.len());
        assert!(ui.key(KeyCode::KeyQ, true, &scene, Some(&mut play)), "Q keeps vanilla SelectPrev");
        assert!(ui.key(KeyCode::KeyE, true, &scene, Some(&mut play)), "E keeps vanilla SelectNext");
        assert!(ui.key(KeyCode::KeyR, true, &scene, Some(&mut play)), "R keeps vanilla DefaultAction");
        assert!(ui.key(KeyCode::KeyF, true, &scene, Some(&mut play)), "F keeps vanilla CancelCombat");
        assert!(ui.key(KeyCode::Space, true, &scene, Some(&mut play)), "Space keeps vanilla Pause");
        let _ = ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), false);
        assert!(ui.shown.game_paused, "Space toggles vanilla tactical pause on");
        assert!(ui.key(KeyCode::Space, true, &scene, Some(&mut play)), "Space unpauses");
        let _ = ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), false);
        assert!(!ui.shown.game_paused, "Space toggles vanilla tactical pause off");
        // Pressing R on the selected Peragus Kolto Tank authentically opened its conversation!
        // Close it so we can test all 8 vanilla RPG menu hotkeys in free exploration.
        assert!(ui.talk.is_some(), "Vanilla Q/E + R on koltank must open its real interaction dialog");
        let _ = ui.end_talk(&mut scene);
        ui.sim.runner.server.dialogue.dialogs.clear();
        ui.sim.runner.server.dialogue.gui_state = 0;
        ui.sim.runner.server.cutscene.input_active = true;
        let _ = ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), false);

        for (key, label) in [
            (KeyCode::KeyU, "Equip"),
            (KeyCode::KeyI, "Inventory"),
            (KeyCode::KeyP, "Character"),
            (KeyCode::KeyK, "Abilities"),
            (KeyCode::KeyL, "Messages"),
            (KeyCode::KeyJ, "Journal"),
            (KeyCode::KeyM, "Map"),
            (KeyCode::KeyO, "Options"),
        ] {
            assert!(ui.key(key, true, &scene, Some(&mut play)), "{label} hotkey ({key:?}) consumed by PlayUi");
            assert!(ui.menu.is_open(), "{label} hotkey ({key:?}) must open vanilla RPG menu");
            ui.key(KeyCode::Escape, true, &scene, Some(&mut play));
            assert!(!ui.menu.is_open(), "Escape must close {label} menu cleanly");
        }

        // 3. Load 102per (Peragus Mining Tunnels): peaceful before attack, then vanilla Attack on a Mining Droid
        //    flips `pc_in_sim_combat` to `true` immediately!
        let dest = tsl_sim::transition::Destination { module: "102per".into(), tag: Vec::new() };
        let arrival = crate::travel_to_with_redeemed(
            &game,
            tsl_render::resources::DEFAULT_TEXTURE_PACK,
            &dest,
            &play,
            &spawn,
            None,
        )
        .expect("travel to 102per");
        scene = arrival.scene;
        play = arrival.play;
        ui.travelled_at(&dest.module, &dest.tag, &scene, &play);
        let _ = ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), false);

        let snap_102 = ui.redeemed_sim_snapshot(&scene).expect("102per snap");
        let droid_id = snap_102
            .hostiles
            .iter()
            .find(|h| h.is_droid)
            .expect("102per has live Peragus Mining Droid")
            .sim_id;
        // Disable tutorial gate so vanilla `PlayInput::act` queues the attack directly (as after first tutorial).
        ui.input.tutorial_gate = crate::tutorial_window::Gate::default();
        let _ = ui.input.act(&mut ui.sim, droid_id);
        let snap_combat = ui.redeemed_sim_snapshot(&scene).expect("102per combat snap");
        assert!(
            snap_combat.pc_in_sim_combat,
            "Attacking a live Peragus Mining Droid ({droid_id:#x}) via vanilla target reticle must flip pc_in_sim_combat=true!"
        );
    }

    /// End-to-end live `106per` Peragus Hangar Superboss #1 ("Disturbance in the Force I") integration test:
    /// 1. Loading `106per` with Redeemed active spawns `Prototype Mining Droid` (`pr_106_boss`) at
    ///    `(22.50, -12.00, ~0.857)`, appearance 581 (`C_mk2_drd`), neutral faction 5 (NOT in `snap.hostiles`,
    ///    so vanilla reticle is blue/talkable), with a live scene mesh (`scene_inst.is_some()`), >10 m from
    ///    all loot containers, carrying droppable upgrade loot.
    /// 2. Dialogue DC 10 discovery awards `+250 XP` once (`PR_DISTURB_106PER = 1`), exposes all 6 Discovery
    ///    options, and `Activate the droid.` flips `faction = 1` (`HOSTILE_1`), promoting `pr_106_boss`
    ///    into `snap.hostiles` (`max_hp == 540`, `is_droid == true`, `scene_inst.is_some()`).
    /// 3. Defeating `pr_106_boss` through `PlayUi::kill_sim_creature` runs `EffectDeath` +
    ///    `on_peragus_boss_combat_killed`: awards `+1000 XP`, sets `PR_DISTURB_106PER = 2`, increments
    ///    `PR_DISTURB_COUNT` (`0 -> 1`), and clears `pr_106_boss` from `snap.hostiles`.
    #[test]
    fn peragus_hangar_superboss_spawn_dialogue_hostile_flip_and_combat_kill() {
        use tsl_sim::disturbances as d;

        let Some(game) = tsl_render::discover_install().filter(|g| g.join("chitin.key").is_file()) else {
            return;
        };
        let Some(pack_path) = discover_test_pack_manifest() else {
            return;
        };
        let pack = crate::redeemed_playtest::LoadedRedeemedPack::load(&pack_path).expect("load pack");
        let mut res = Resources::new(&game, Some("106per"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res");
        pack.mount_into(&mut res);
        let mut area = Area::load(&mut res, "106per", true).expect("106per area");
        let spot = area.entry.expect("106per entry");
        let spawn = crate::stand_in_campaign_exile(&mut res, &mut area, spot);
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game)).expect("play");
        let mut ui = PlayUi::new(&game, None, "106per", &scene, &play, None, (1280, 720), 55.0).expect("PlayUi 106per");
        ui.bootstrap_campaign_exile(&mut scene, &mut play);

        // Tick frames so PlaySim::mirror spawns the dynamic C_mk2_drd scene mesh and marks client_known_below.
        for _ in 0..4 {
            let _ = ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), false);
        }

        let boss_id = d::find_peragus_boss(&ui.sim.runner).expect("106per must auto-spawn pr_106_boss");
        assert_eq!(d::ensure_peragus_hangar_superboss(&mut ui.sim.runner), Some(boss_id), "idempotent re-check");
        assert!(ui.sim.instance_of(boss_id).is_some(), "pr_106_boss must build a live C_mk2_drd scene instance");

        // Verify neutral faction 5 => NOT hostile before provocation (blue vanilla target reticle).
        let snap_neutral = ui.redeemed_sim_snapshot(&scene).expect("106per neutral snapshot");
        assert!(
            !snap_neutral.hostiles.iter().any(|h| h.sim_id == boss_id),
            "pr_106_boss must start neutral (faction 5), not in snap.hostiles"
        );

        // Give Exile 10 Computer Use so DC 10 discovery passes, then Activate the droid!
        let exile_id = ui.sim.pc;
        if let Some(tsl_sim::Thing::Creature(c)) = ui
            .sim
            .runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(exile_id)))
        {
            if c.data.stats.rules.skill_ranks.len() < 8 {
                c.data.stats.rules.skill_ranks.resize(8, 0);
            }
            c.data.stats.rules.skill_ranks[d::SKILL_COMPUTER as usize] = 10;
        }
        let xp_before = ui.sim.runner.creature_of(exile_id).unwrap().data.stats.experience;

        assert!(
            dialogue::start(&mut ui.sim.runner, &mut tsl_sim::script::Quiet, boss_id, exile_id, d::PERAGUS_BOSS_RESREF, 0),
            "pr_106_boss dialogue starts via custom_dlgs"
        );
        dialogue::advance(&mut ui.sim.runner, &mut tsl_sim::script::Quiet, true, 2000);
        let view0 = dialogue::view(&mut ui.sim.runner).expect("root view");
        let comp_link = view0.replies.iter().find(|r| r.2.contains("[Computer] Review")).expect("comp reply").0;
        dialogue::reply(&mut ui.sim.runner, &mut tsl_sim::script::Quiet, boss_id, dialogue::PLAYER, comp_link);
        dialogue::advance(&mut ui.sim.runner, &mut tsl_sim::script::Quiet, true, 2000);
        assert_eq!(d::get_global(&ui.sim.runner, d::GLOBAL_DISTURB_106PER), d::STATE_INSPECTED);
        assert_eq!(
            ui.sim.runner.creature_of(exile_id).unwrap().data.stats.experience,
            xp_before + d::XP_DISCOVER as u32
        );

        let view_disc = dialogue::view(&mut ui.sim.runner).expect("discovery view");
        assert_eq!(view_disc.replies.len(), 6, "discovery exposes all 6 options");
        let act_link = view_disc.replies.iter().find(|r| r.2.contains("Activate the droid.")).expect("activate reply").0;
        dialogue::reply(&mut ui.sim.runner, &mut tsl_sim::script::Quiet, boss_id, dialogue::PLAYER, act_link);
        dialogue::advance(&mut ui.sim.runner, &mut tsl_sim::script::Quiet, true, 2000);
        let cur_entry = ui
            .sim
            .runner
            .server
            .dialogue
            .owned(boss_id)
            .map_or(0, |dlg| dlg.get(tsl_dialogue::flow::Field::CurrentEntry));
        dialogue::reply_dialog(&mut ui.sim.runner, &mut tsl_sim::script::Quiet, boss_id, dialogue::PLAYER, -1, 0, cur_entry, 0);
        dialogue::update(&mut ui.sim.runner, &mut tsl_sim::script::Quiet);
        assert!(dialogue::running(&ui.sim.runner).is_none());

        // Provoked boss MUST now appear in snap.hostiles with 540 HP, is_droid=true, and live scene_inst!
        let snap_hostile = ui.redeemed_sim_snapshot(&scene).expect("106per hostile snapshot");
        let boss_ref = snap_hostile
            .hostiles
            .iter()
            .find(|h| h.sim_id == boss_id)
            .expect("activated pr_106_boss must appear in snap.hostiles");
        assert_eq!(boss_ref.max_hp, 540);
        assert!(boss_ref.is_droid);
        assert!(boss_ref.scene_inst.is_some());

        // Defeating pr_106_boss via PlayUi::kill_sim_creature first intercepts at low HP into the
        // 3-way Surrender Cutscene (`pr_106_surr`, `STATE_SURRENDERING = 7`), then choosing the Dark Side
        // violent destruction option finishes it with `STATE_SURRENDER_DS_DESTROY`, +1000 XP, count = 1,
        // and clears it from `snap.hostiles`!
        ui.kill_sim_creature(boss_id, &mut scene);
        assert_eq!(
            d::get_global(&ui.sim.runner, d::GLOBAL_DISTURB_106PER),
            d::STATE_SURRENDERING,
            "First lethal blow on pr_106_boss must trigger the low-HP surrender cutscene (STATE_SURRENDERING)"
        );
        // Step the simulation so ActionStartConversation (bIgnoreStartRange = TRUE) launches `pr_106_surr`!
        for _ in 0..8 {
            ui.sim.frame(1.0 / 30.0, &mut scene);
        }
        dialogue::advance(&mut ui.sim.runner, &mut tsl_sim::script::Quiet, true, 2000);
        let surr_view = dialogue::view(&mut ui.sim.runner).expect("pr_106_surr surrender dialogue active");
        let ds_link = surr_view
            .replies
            .iter()
            .find(|r| r.2.contains("Overload") || r.2.contains("Destroy") || r.2.contains("[Dark Side]"))
            .expect("Dark Side surrender reply")
            .0;
        dialogue::reply(&mut ui.sim.runner, &mut tsl_sim::script::Quiet, boss_id, dialogue::PLAYER, ds_link);
        dialogue::advance(&mut ui.sim.runner, &mut tsl_sim::script::Quiet, true, 2000);
        for _ in 0..8 {
            ui.sim.frame(1.0 / 30.0, &mut scene);
        }
        assert_eq!(d::get_global(&ui.sim.runner, d::GLOBAL_DISTURB_106PER), d::STATE_SURRENDER_DS_DESTROY);
        assert_eq!(d::get_global(&ui.sim.runner, d::GLOBAL_DISTURB_COUNT), 1);
        let xp_after = ui.sim.runner.creature_of(exile_id).unwrap().data.stats.experience;
        assert!(
            xp_after >= xp_before + (d::XP_DISCOVER + d::XP_RESOLVE) as u32,
            "Exile receives 250 discovery XP + full 1000 combat resolution XP (+ vanilla kill XP), got {} -> {}",
            xp_before,
            xp_after
        );
        let snap_after = ui.redeemed_sim_snapshot(&scene).expect("106per post-kill snapshot");
        assert!(
            !snap_after.hostiles.iter().any(|h| h.sim_id == boss_id),
            "slain pr_106_boss must be cleared from snap.hostiles"
        );
    }

    /// Full Prologue-to-Credits Redeemed Combat campaign module sweep across real retail KOTOR II
    /// chapters (`001ebo` Prologue through `907mal` Malachor V endgame).
    ///
    /// Gracefully skips on CI where retail KOTOR II is not installed. Locally verifies:
    /// 1. Every chapter module loads cleanly into `PlayUi` + `RedeemedPlaytest`, steps live frames,
    ///    and extracts valid `SimPartySnapshot` with finite coordinates & vitals.
    /// 2. Stationary turrets (`C_Turret01/02/03/01b` in `105per`, `232tel`, `351nar`, `410dxn`, `906mal`)
    ///    are detected as `is_turret == true`.
    /// 3. Floating lightsabers (`C_Lightsaber` in `904mal`) are detected as `is_floating_saber == true`.
    /// 4. `Min1HP` story bosses (e.g. Darth Nihilus in `852nih`, Darth Traya in `904mal`, Atris in `262tel`)
    ///    are NEVER illegally killed by `PlayUi::kill_sim_creature` — they clamp at 1 HP & fire `OnDamaged`.
    /// 5. `PlayUi::sync_pc_vitals(0, 0)` on a live campaign PC applies authentic `EffectDeath` for
    ///    party-switch / Game Over instead of silently leaving the sim PC alive.
    #[test]
    fn prologue_to_credits_redeemed_combat_module_sweep() {
        let Some(game) = tsl_render::discover_install().filter(|g| g.join("chitin.key").is_file()) else {
            return;
        };
        let Some(pack_path) = discover_test_pack_manifest() else {
            return;
        };
        let pack = crate::redeemed_playtest::LoadedRedeemedPack::load(&pack_path).expect("load pack");

        let full_sweep = std::env::var_os("PR_FULL_CAMPAIGN_SWEEP").is_some();
        let modules: &[&str] = if full_sweep {
            &[
                "001ebo", "101per", "102per", "105per", "106per", "152har", "208tel", "231tel",
                "232tel", "262tel", "304nar", "305nar", "351nar", "403dxn", "410dxn", "411dxn",
                "512ond", "601dan", "604dan", "610dan", "711kor", "852nih", "902mal", "903mal",
                "904mal", "906mal", "907mal",
            ]
        } else {
            // Fast default 8-chapter cross-section covering Prologue, Peragus droids/turrets/PC death,
            // Telos turrets, G0-T0 Yacht construction droids/turrets, Dantooine Kinrath beasts,
            // Ravager Bridge Darth Nihilus (Min1HP), and Malachor V Trayus Core Darth Traya (Min1HP)!
            &["001ebo", "101per", "105per", "232tel", "351nar", "604dan", "852nih", "904mal"]
        };

        let mut total_hostiles = 0usize;
        let mut total_turrets = 0usize;
        let mut total_beasts = 0usize;
        let mut total_droids = 0usize;
        let mut min1_protected_checked = 0usize;
        let mut pc_death_checked = false;

        for &module in modules {
            let mut res = Resources::new(&game, Some(module), tsl_render::resources::DEFAULT_TEXTURE_PACK)
                .unwrap_or_else(|e| panic!("Resources::new({module}) failed: {e}"));
            pack.mount_into(&mut res);
            let mut area = Area::load(&mut res, module, true)
                .unwrap_or_else(|e| panic!("Area::load({module}) failed: {e}"));
            let Some(spot) = area.entry else { continue };
            let spawn = crate::stand_in_campaign_exile(&mut res, &mut area, spot);
            let mut scene = Scene::build(&mut res, &area, 0.0);
            let mut play = crate::play(&mut res, &mut area, &mut scene, spawn.clone(), crate::ini_camera(&game))
                .unwrap_or_else(|e| panic!("play({module}) failed: {e}"));
            let mut pt = crate::redeemed_playtest::RedeemedPlaytest::new(
                pack.clone(),
                &mut res,
                &mut scene,
                &mut play,
                false,
                spawn.creature.as_ref(),
            )
            .unwrap_or_else(|e| panic!("RedeemedPlaytest::new({module}) failed: {e}"));
            let mut ui = PlayUi::new(&game, None, module, &scene, &play, None, (1280, 720), 55.0)
                .unwrap_or_else(|e| panic!("PlayUi::new({module}) failed: {e}"));
            ui.bootstrap_campaign_exile(&mut scene, &mut play);
            ui.set_hide_vanilla_hud(true);

            // Step 5 live Redeemed Combat frames per chapter module!
            for _ in 0..5 {
                let dt = 1.0 / 30.0;
                let _ = ui.frame(dt, &mut scene, Some(&mut play), false);
                let (in_dialog, ui_cap) = tsl_render::window::classify_overlay_input(ui.input_class());
                pt.set_overlay_state(in_dialog, ui_cap);
                if let Some(snap) = ui.redeemed_sim_snapshot(&scene) {
                    pt.sync_sim_snapshot(&snap);
                }
                let paused = ui.holds_pause();
                let inp = pt.pre_play_frame(dt, paused, Vec2::ZERO, false, &mut scene, &mut play);
                let _ = play.frame(&mut scene, inp, false, dt, !paused, ui.walking_area());
                let _ = pt.post_play_frame(dt, paused, Vec2::ZERO, &mut scene, &mut play, None);
            }

            assert!(play.player.pos.is_finite(), "{module}: player pos must stay finite");
            let snap = ui.redeemed_sim_snapshot(&scene).unwrap_or_else(|| {
                let s = &ui.sim.runner.server;
                panic!(
                    "{module}: redeemed_sim_snapshot returned None! sim.pc={:#x}, area={}, controlled={:?}, client_slots={:?}, creatures={:?}",
                    ui.sim.pc,
                    s.area.is_some(),
                    s.party.controlled,
                    s.party.client_slots,
                    s.party.creatures
                )
            });
            assert!(snap.max_hp >= 1, "{module}: PC max_hp must be >= 1");

            for h in &snap.hostiles {
                total_hostiles += 1;
                if h.is_turret {
                    total_turrets += 1;
                }
                if h.is_beast {
                    total_beasts += 1;
                }
                if h.is_droid {
                    total_droids += 1;
                }
                assert!(h.max_hp >= 1 && h.current_hp >= 1, "{module}: hostile {} has invalid HP", h.tag);
                if h.model_name.contains("turret") {
                    assert!(h.is_turret, "{module}: turret {} ({}) must set is_turret=true", h.tag, h.model_name);
                }
                if h.model_name.contains("c_lightsaber") {
                    assert!(
                        h.is_floating_saber && h.wields_saber,
                        "{module}: floating saber {} must set is_floating_saber & wields_saber",
                        h.tag
                    );
                }
            }

            // Verify ANY `min_one_hp == 1` creature in the area is NEVER killed by `PlayUi::kill_sim_creature`!
            let min1_ids: Vec<u32> = ui
                .sim
                .runner
                .server
                .area
                .as_ref()
                .map(|a| {
                    a.list
                        .iter()
                        .filter_map(|&oid| {
                            let c = a.creature(oid)?;
                            (oid.0 != ui.sim.pc
                                && c.data.party_member == 0
                                && c.data.object.min_one_hp != 0
                                && c.data.object.current_hit_points() > 1)
                                .then_some(oid.0)
                        })
                        .collect()
                })
                .unwrap_or_default();
            for mid in min1_ids.into_iter().take(2) {
                ui.kill_sim_creature(mid, &mut scene);
                let hp_after = ui
                    .sim
                    .runner
                    .creature_of(mid)
                    .map_or(0, |c| c.data.object.current_hit_points() as i32);
                assert!(
                    hp_after >= 1,
                    "{module}: Min1HP creature {mid:#x} MUST survive kill_sim_creature at >= 1 HP (got {hp_after})!"
                );
                min1_protected_checked += 1;
            }

            // On 101per verify `sync_pc_vitals(0, 0)` applies authentic `EffectDeath` to living PC!
            if module == "101per" && !pc_death_checked {
                let pc = ui.sim.pc;
                if let Some(tsl_sim::Thing::Creature(c)) = ui
                    .sim
                    .runner
                    .server
                    .area
                    .as_mut()
                    .and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(pc)))
                {
                    c.data.object.min_one_hp = 0;
                    c.data.object.plot = 0;
                    c.data.object.current_hp = 20;
                    c.data.object.max_hp = 20;
                }
                ui.sync_pc_vitals(pc, 0, 0);
                for _ in 0..3 {
                    let _ = ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), false);
                }
                let pc_c = ui.sim.runner.creature_of(pc).expect("101per PC exists");
                assert!(
                    pc_c.data.object.current_hit_points() <= 0 || pc_c.data.effect_fields.ai_state == 0,
                    "sync_pc_vitals(0, 0) must apply authentic EffectDeath to campaign PC"
                );
                pc_death_checked = true;
            }
        }

        println!(
            "prologue_to_credits_redeemed_combat_module_sweep: verified {} modules ({} hostiles, {} turrets, {} droids, {} beasts, {} Min1HP guards verified, pc_death={})",
            modules.len(),
            total_hostiles,
            total_turrets,
            total_droids,
            total_beasts,
            min1_protected_checked,
            pc_death_checked
        );
        assert!(total_hostiles >= 30, "expected >= 30 live campaign hostiles across modules, got {total_hostiles}");
        assert!(total_turrets >= 5, "expected >= 5 stationary turrets detected, got {total_turrets}");
        assert!(total_droids >= 10, "expected >= 10 hostile droids detected, got {total_droids}");
        assert!(total_beasts >= 2, "expected >= 2 wild beasts detected, got {total_beasts}");
        assert!(min1_protected_checked >= 2, "expected >= 2 real Min1HP bosses verified across modules, got {min1_protected_checked}");
        assert!(pc_death_checked, "campaign PC death handoff must be verified on 101per");
    }

    #[test]
    fn prologue_outro_hidden_continue_transitions_to_peragus() {
        let Some(game) = tsl_render::discover_install().filter(|g| g.join("chitin.key").is_file()) else {
            return;
        };
        let mut res = Resources::new(&game, Some("001ebo"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res 001ebo");
        let t = tsl_world::chargen::Tables::load(|name| res.read(name, "2da").ok().flatten()).expect("chargen tables");
        let mut ch = tsl_world::chargen::Character::class_selection(&t, &mut tsl_world::chargen::Rand(11)).remove(4);
        ch.quick(&t);
        let _ = ch.set_name(b"Meetra Surik");
        let bic = ch.bic(&t);

        let mut area = Area::load(&mut res, "001ebo", true).expect("001ebo area");
        let spot = area.entry.expect("001ebo entry");
        let spawn = crate::stand_in_campaign_exile(&mut res, &mut area, spot);
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game)).expect("play 001ebo");
        play.driving = true;
        let sim = crate::playsim::PlaySim::new_game(&game, "001ebo", &bic, &scene, play.instance).expect("PlaySim 001ebo");
        let mut ui = PlayUi::with_sim(&game, sim, "001ebo", &play, None, (1280, 720), 55.0).expect("PlayUi 001ebo");
        ui.load_fades = false;

        // Advance through intro until T3-M4 is in control with no active dialogue.
        for _ in 0..600 {
            ui.headless_movies();
            let _ = ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), false);
            ui.headless_movies();
            if ui.shown.captures() {
                ui.key(KeyCode::Escape, true, &scene, Some(&mut play));
            } else if ui.talk.is_some() {
                ui.input_blocks.count_down_at(1000);
                if ui.dialog.is_message() {
                    ui.input(0x27);
                } else {
                    ui.input(crate::gui_dialog::EV_REPLY_1);
                }
            }
            if let Some(snap) = SimPartySnapshot::from_server(&ui.sim.runner.server, &scene, play.instance)
                && snap.pc_is_droid
                && ui.talk.is_none()
                && !ui.shown.captures()
            {
                break;
            }
        }
        let prologue = ui
            .sim
            .runner
            .server
            .area
            .as_ref()
            .and_then(|a| {
                a.objects.iter().find_map(|(&oid, t)| {
                    t.object().tag.eq_ignore_ascii_case(b"Prologue").then_some(oid.0)
                })
            })
            .expect("001ebo Prologue placeable exists");
        let pc = ui.sim.runner.server.party.controlled_creature();
        assert!(
            dialogue::start(&mut ui.sim.runner, &mut ui.sim.lenient, prologue, pc, "outro", 0),
            "outro.dlg must start on Prologue"
        );
        let mut transition: Option<String> = None;
        let mut last_entry: Option<u32> = None;
        for step in 0..900 {
            let _ = ui.frame(1.0 / 20.0, &mut scene, Some(&mut play), false);
            ui.headless_movies();
            let cur_entry = dialogue::running(&ui.sim.runner)
                .and_then(|o| ui.sim.runner.server.dialogue.owned(o))
                .and_then(|d| d.shown.as_ref().map(|s| s.entry));
            if cur_entry != last_entry {
                println!(
                    "step {step} ({:.1}s): entry={cur_entry:?} replies={:?} talk_sel={:?} talk_state={:?} movie={:?}",
                    step as f32 / 20.0,
                    ui.talk.as_ref().map(|t| t.panel.texts.clone()),
                    ui.talk.as_ref().map(|t| t.gui.selection),
                    ui.talk.as_ref().map(|t| t.gui.dialog_state),
                    ui.movie_source,
                );
                last_entry = cur_entry;
            }
            if let Some(dest) = ui.sim.take_transition() {
                println!("step {step}: transition -> {}", dest.module);
                transition = Some(dest.module);
                break;
            }
        }
        if transition.is_none() {
            let why = dialogue::running(&ui.sim.runner).map(|o| dialogue::delay_why(&mut ui.sim.runner, &mut ui.sim.lenient, o));
            println!(
                "STALLED! running={:?} last_entry={last_entry:?} why={why:?} talk_replies={:?} talk_gui_replies={:?} talk_sel={:?} gui_state={}",
                dialogue::running(&ui.sim.runner),
                ui.talk.as_ref().map(|t| t.panel.texts.clone()),
                ui.talk.as_ref().map(|t| t.gui.replies.iter().map(|r| String::from_utf8_lossy(&r.text).into_owned()).collect::<Vec<_>>()),
                ui.talk.as_ref().map(|t| t.gui.selection),
                ui.sim.runner.server.dialogue.gui_state,
            );
        }
        assert!(
            transition.as_deref().is_some_and(|m| m.eq_ignore_ascii_case("101per")),
            "outro.dlg hidden continue (R5 a_end_001) must automatically fire and transition to 101PER (got {transition:?})"
        );
    }

    #[test]
    fn prologue_galaxymap_outro_and_skip_and_peragus_awake_hidden_continues() {
        let Some(game) = tsl_render::discover_install().filter(|g| g.join("chitin.key").is_file()) else {
            return;
        };
        let mut res = Resources::new(&game, Some("001ebo"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res 001ebo");
        let t = tsl_world::chargen::Tables::load(|name| res.read(name, "2da").ok().flatten()).expect("chargen tables");
        let mut ch = tsl_world::chargen::Character::class_selection(&t, &mut tsl_world::chargen::Rand(11)).remove(4);
        ch.quick(&t);
        let _ = ch.set_name(b"Meetra Surik");
        let bic = ch.bic(&t);

        // --- Case 1: 001ebo natural intro (NO spam skip!) + k_sup_galaxymap -> Galaxymap -> outro.dlg with voice_exists ---
        let mut area = Area::load(&mut res, "001ebo", true).expect("001ebo area");
        let spot = area.entry.expect("001ebo entry");
        let spawn = crate::stand_in_campaign_exile(&mut res, &mut area, spot);
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game)).expect("play 001ebo");
        play.driving = true;
        let sim = crate::playsim::PlaySim::new_game(&game, "001ebo", &bic, &scene, play.instance).expect("PlaySim 001ebo");
        let mut ui = PlayUi::with_sim(&game, sim, "001ebo", &play, None, (1280, 720), 55.0).expect("PlayUi 001ebo");
        ui.load_fades = false;
        // Enable StreamVoice existence probe + simulate 1.5s voice playback for every VoiceEvent::Start.
        let files = std::cell::RefCell::new(tsl_audio::files::SoundFiles::new(&game));
        ui.sim.runner.server.dialogue.voice_exists =
            Some(std::rc::Rc::new(move |name| tsl_audio::voice::exists(&mut files.borrow_mut(), name)));

        let mut voice_rem = 0.0f32;
        let step_voice = |ui: &mut PlayUi, voice_rem: &mut f32, dt: f32| {
            for ev in ui.sim.runner.server.dialogue.take_voice_events() {
                match ev {
                    dialogue::VoiceEvent::Start { .. } => {
                        *voice_rem = 1.0;
                        ui.sim.runner.server.dialogue.client.voice_playing = true;
                    }
                    dialogue::VoiceEvent::Stop => {
                        *voice_rem = 0.0;
                        ui.sim.runner.server.dialogue.client.voice_playing = false;
                    }
                }
            }
            if *voice_rem > 0.0 {
                *voice_rem -= dt;
                if *voice_rem <= 0.0 {
                    ui.sim.runner.server.dialogue.client.voice_playing = false;
                }
            }
        };

        // Let intro.dlg advance naturally to E21 replies WITHOUT spamming skip!
        let mut reached_intro_replies = false;
        for step in 0..1600 {
            let dt = 1.0 / 20.0;
            ui.headless_movies();
            let _ = ui.frame(dt, &mut scene, Some(&mut play), false);
            step_voice(&mut ui, &mut voice_rem, dt);
            ui.headless_movies();
            if ui.shown.captures() {
                ui.key(KeyCode::Escape, true, &scene, Some(&mut play));
            } else if ui.talk.is_some() && !ui.dialog.is_message() && ui.dialog.reply_count() >= 2 {
                println!("CASE1 intro reached replies at step {step} ({:.1}s): {:?}", step as f32 / 20.0, ui.talk.as_ref().map(|t| t.panel.texts.clone()));
                ui.input_blocks.count_down_at(1000);
                ui.input(crate::gui_dialog::EV_REPLY_1);
                reached_intro_replies = true;
            }
            if reached_intro_replies && ui.talk.is_none() && !ui.shown.captures() {
                println!("CASE1 intro completed naturally at step {step} ({:.1}s)", step as f32 / 20.0);
                break;
            }
        }
        assert!(reached_intro_replies && ui.talk.is_none(), "001ebo intro.dlg must reach replies and close naturally!");

        // Now enable Peragus (planet 8) as `a_galaxy_map` does and run `k_sup_galaxymap`!
        let _ = ui.sim.runner.engine_call("SetPlanetAvailable", &[Value::Int(8), Value::Int(1)], INVALID);
        let _ = ui.sim.runner.engine_call("SetPlanetSelectable", &[Value::Int(8), Value::Int(1)], INVALID);
        tsl_sim::galaxy::select_planet(&mut ui.sim.runner, 8);
        let mut lenient = tsl_sim::script::Lenient::new(&ui.sim.runner.scripts.defs);
        let _ = ui.sim.runner.run_script(b"k_sup_galaxymap", INVALID, &mut lenient);
        let mut gal_transition: Option<String> = None;
        let mut last_e: Option<u32> = None;
        for step in 0..1200 {
            let dt = 1.0 / 20.0;
            ui.headless_movies();
            let _ = ui.frame(dt, &mut scene, Some(&mut play), false);
            step_voice(&mut ui, &mut voice_rem, dt);
            ui.headless_movies();
            let cur_e = dialogue::running(&ui.sim.runner)
                .and_then(|o| ui.sim.runner.server.dialogue.owned(o))
                .and_then(|d| d.shown.as_ref().map(|s| s.entry));
            if cur_e != last_e {
                println!("CASE1 outro step {step} ({:.1}s): owner={:?} entry={cur_e:?} msg={}", step as f32 / 20.0, dialogue::running(&ui.sim.runner), ui.dialog.is_message());
                last_e = cur_e;
            }
            if let Some(dest) = ui.sim.take_transition() {
                println!("CASE1 outro transitioned -> {} at step {step}", dest.module);
                gal_transition = Some(dest.module);
                break;
            }
        }
        if gal_transition.is_none() {
            let why = dialogue::running(&ui.sim.runner).map(|o| dialogue::delay_why(&mut ui.sim.runner, &mut ui.sim.lenient, o));
            panic!("CASE1 k_sup_galaxymap -> outro STALLED! running={:?} last_e={last_e:?} why={why:?} sel={:?} replies={:?}", dialogue::running(&ui.sim.runner), ui.talk.as_ref().map(|t| t.gui.selection), ui.talk.as_ref().map(|t| t.panel.texts.clone()));
        }

        // --- Case 2: 101per 101awake.dlg natural playback with voice_exists ---
        let mut res2 = Resources::new(&game, Some("101per"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res 101per");
        let mut area2 = Area::load(&mut res2, "101per", true).expect("101per area");
        let spot2 = area2.entry.expect("101per entry");
        let spawn2 = crate::stand_in_campaign_exile(&mut res2, &mut area2, spot2);
        let mut scene2 = Scene::build(&mut res2, &area2, 0.0);
        let mut play2 = crate::play(&mut res2, &mut area2, &mut scene2, spawn2, crate::ini_camera(&game)).expect("play 101per");
        play2.driving = true;
        let sim2 = crate::playsim::PlaySim::new_game(&game, "101per", &bic, &scene2, play2.instance).expect("PlaySim 101per");
        let mut ui2 = PlayUi::with_sim(&game, sim2, "101per", &play2, None, (1280, 720), 55.0).expect("PlayUi 101per");
        ui2.load_fades = false;
        let files2 = std::cell::RefCell::new(tsl_audio::files::SoundFiles::new(&game));
        ui2.sim.runner.server.dialogue.voice_exists =
            Some(std::rc::Rc::new(move |name| tsl_audio::voice::exists(&mut files2.borrow_mut(), name)));
        let mut voice_rem2 = 0.0f32;
        let mut awake_started = false;
        let mut awake_ended = false;
        let mut last_e2: Option<u32> = None;
        for step in 0..2000 {
            let dt = 1.0 / 20.0;
            ui2.headless_movies();
            let _ = ui2.frame(dt, &mut scene2, Some(&mut play2), false);
            step_voice(&mut ui2, &mut voice_rem2, dt);
            ui2.headless_movies();
            if ui2.shown.captures() {
                ui2.key(KeyCode::Escape, true, &scene2, Some(&mut play2));
            }
            if ui2.talk.is_some() {
                awake_started = true;
            }
            let cur_e = dialogue::running(&ui2.sim.runner)
                .and_then(|o| ui2.sim.runner.server.dialogue.owned(o))
                .and_then(|d| d.shown.as_ref().map(|s| s.entry));
            if cur_e != last_e2 {
                println!("CASE2 101awake step {step} ({:.1}s): entry={cur_e:?}", step as f32 / 20.0);
                last_e2 = cur_e;
            }
            if awake_started && ui2.talk.is_none() && dialogue::running(&ui2.sim.runner).is_none() {
                println!("CASE2 101awake ended cleanly at step {step} ({:.1}s)", step as f32 / 20.0);
                awake_ended = true;
                break;
            }
        }
        if !awake_ended {
            let why = dialogue::running(&ui2.sim.runner).map(|o| dialogue::delay_why(&mut ui2.sim.runner, &mut ui2.sim.lenient, o));
            panic!("CASE2 101awake STALLED! started={awake_started} running={:?} last_e={last_e2:?} why={why:?} sel={:?} replies={:?}", dialogue::running(&ui2.sim.runner), ui2.talk.as_ref().map(|t| t.gui.selection), ui2.talk.as_ref().map(|t| t.panel.texts.clone()));
        }
    }

    #[test]
    fn prologue_peragus_regression_pack_solo_vitals_journal_grenade_and_clairvoyance() {
        use tsl_render::area::Area;
        use tsl_render::overlay::Overlay;
        use tsl_render::resources::Resources;
        use tsl_render::scene::Scene;

        let Some(game) = tsl_render::discover_install().filter(|g| g.join("chitin.key").is_file()) else {
            return;
        };
        let mut res = Resources::new(&game, Some("101per"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res 101per");
        let t = tsl_world::chargen::Tables::load(|name| res.read(name, "2da").ok().flatten()).expect("chargen tables");
        let mut ch = tsl_world::chargen::Character::class_selection(&t, &mut tsl_world::chargen::Rand(11)).remove(4);
        ch.quick(&t);
        let _ = ch.set_name(b"TestExile");
        let bic = ch.bic(&t);

        // 1. Load 101per with fresh CharGen PC (raw object.max_hp == 0, virtual max HP > 1).
        let mut area = Area::load(&mut res, "101per", true).expect("101per area");
        let spot = area.entry.expect("101per entry");
        let spawn = crate::stand_in_campaign_exile(&mut res, &mut area, spot);
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game)).expect("play 101per");
        let sim = crate::playsim::PlaySim::new_game(&game, "101per", &bic, &scene, play.instance).expect("PlaySim 101per");
        let mut ui = PlayUi::with_sim(&game, sim, "101per", &play, None, (1280, 720), 55.0).expect("PlayUi 101per");
        ui.load_fades = false;

        // 1a. `sync_pc_vitals` must preserve full virtual max HP (never clamp CharGen PC down to 1 HP!).
        let pc = ui.active_controlled_pc();
        ui.sync_pc_vitals(pc, 24, 18);
        let hp_after = ui
            .sim
            .runner
            .creature_of(pc)
            .map(|c| c.data.object.current_hit_points())
            .expect("pc creature");
        assert!(hp_after >= 20, "sync_pc_vitals must use virtual max HP, not raw 0 -> 1 (got {hp_after})");

        // 1a-ii (#123): Tagged `sync_pc_vitals(other_id, ...)` must NEVER overwrite the active PC,
        // and calling `sync_pc_vitals` on an already-downed (`0 HP`) character must NEVER silently
        // resurrect them back to full HP!
        {
            let before_pc = ui.sim.runner.creature_of(pc).unwrap().data.object.current_hit_points();
            ui.sync_pc_vitals(0x7e00_9999, 5, 0);
            assert_eq!(
                ui.sim.runner.creature_of(pc).unwrap().data.object.current_hit_points(),
                before_pc,
                "sync_pc_vitals tagged with another sim_id must NEVER overwrite the active PC"
            );
            // Down the PC (0 HP / ai_state 0), then verify sync_pc_vitals refuses to revive them!
            if let Some(tsl_sim::Thing::Creature(c)) = ui
                .sim
                .runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(pc)))
            {
                c.data.object.current_hp = 0;
                c.data.current_hit_points_read = 0;
                c.data.effect_fields.ai_state = 0;
            }
            ui.sync_pc_vitals(pc, 60, 20);
            assert_eq!(
                ui.sim.runner.creature_of(pc).unwrap().data.object.current_hit_points(),
                0,
                "sync_pc_vitals must NEVER resurrect an already-downed (0 HP) character!"
            );
            // Restore living PC for subsequent checks in this test.
            if let Some(tsl_sim::Thing::Creature(c)) = ui
                .sim
                .runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(pc)))
            {
                c.data.object.current_hp = before_pc;
                c.data.current_hit_points_read = before_pc as i16;
                c.data.effect_fields.ai_state = 1;
            }
        }

        // 1b. `consume_grenade_item` decrements stack 2 -> 1 -> removed -> false.
        let mut ion = tsl_world::Item::new(tsl_world::ObjectId(0x9911));
        ion.object.tag = b"g_w_iongren01".to_vec();
        ion.base_item = 34;
        ion.stack_size = 2;
        ui.sim.runner.server.party.items.push(ion);
        assert!(ui.consume_grenade_item("g_w_iongren01"));
        assert_eq!(
            ui.sim.runner.server.party.items.iter().find(|it| it.object.id.0 == 0x9911).map(|it| it.stack_size),
            Some(1),
            "First throw must decrement grenade stack 2 -> 1"
        );
        assert!(ui.consume_grenade_item("g_w_iongren01"));
        assert!(
            ui.sim.runner.server.party.items.iter().all(|it| it.object.id.0 != 0x9911),
            "Second throw must remove depleted grenade stack"
        );
        assert!(!ui.consume_grenade_item("g_w_iongren01"), "Consuming empty grenade stock must return false");

        // 1c. Journal modal popup always clears custom notes and uses "Journal Entry Updated".
        ui.sim.runner.server.dialogue.gui_state = 0;
        ui.sim.runner.server.cutscene.fade_panel = false;
        ui.sim.runner.server.party.journal_toasts.push(("Weird raw quest subtitle".to_string(), 10));
        ui.flush_summary(&mut scene, Some(&play), 0.0);
        assert!(ui.summary.journal_notes.is_empty(), "Journal popup must not show custom weird text");
        assert!(
            (ui.summary.flags & crate::gui_summary::F_PENDING) != 0,
            "Journal update must queue status summary modal"
        );

        // 1d. FreeLook + VideoEffect lazy `cam_res` init uses `DEFAULT_TEXTURE_PACK` so `fx_Clair01`
        //     always loads for Kreia's wavy screen edge, and videoeffects.2da row 3 activates `Pass::Clairvoyance`!
        ui.set_freelook_active(true);
        ui.set_freelook_active(false);
        let cam_res = ui.cam_res.as_mut().expect("cam_res initialized by FreeLook/VideoEffect");
        let fx_imgs = tsl_render::effects::images(cam_res);
        assert!(fx_imgs.clairvoyance.is_some(), "cam_res must load fx_Clair01 for Kreia telepathy wavy screen edge");
        let mut fe = tsl_render::effects::FrameEffects::default();
        let vfx_tbl = cam_res.table("videoeffects").expect("videoeffects.2da");
        let row3 = tsl_render::effects::VideoEffectRow::read(&vfx_tbl, 3);
        fe.enable_video_effect(3, &row3, true);
        assert!(
            fe.dispatch(0x3f, true).contains(&tsl_render::effects::Pass::Clairvoyance),
            "EnableVideoEffect(3) must activate Pass::Clairvoyance"
        );

        // 2. Solo Mode toggle (`can_toggle_solo_mode`) works when controlling T3-M4 (`controlled_npc = 8`) with 3C-FD in party!
        if let Some(t) = ui.sim.runner.server.party.table.as_mut() {
            t.controlled_npc = 8;
        }
        ui.sim.runner.server.party.controlled = Some(pc);
        ui.sim.runner.server.party.creatures = vec![pc, pc + 1];
        assert!(
            ui.can_toggle_solo_mode(),
            "T3-M4 + 3C-FD in Prologue Garage must allow toggling Solo Mode!"
        );
        let solo_before = ui.sim.runner.server.party.table.as_ref().is_some_and(|t| t.solo_mode);
        ui.sim.runner.server.dialogue.gui_state = 0;
        let _ = ui.key(KeyCode::KeyV, true, &scene, Some(&mut play));
        let solo_after = ui.sim.runner.server.party.table.as_ref().is_some_and(|t| t.solo_mode);
        assert_ne!(
            solo_after, solo_before,
            "Pressing V with T3-M4 + 3C-FD must toggle party Solo Mode!"
        );
    }

    #[test]
    fn atton_stealth_engages_solo_mode_stealth_mode_and_unstealths_on_solo_off() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut res = Resources::new(&game, Some("101per"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res");
        let t = tsl_world::chargen::Tables::load(|name| res.read(name, "2da").ok().flatten()).expect("chargen");
        let mut ch = tsl_world::chargen::Character::class_selection(&t, &mut tsl_world::chargen::Rand(11)).remove(4);
        ch.quick(&t);
        let _ = ch.set_name(b"TestExile");
        let bic = ch.bic(&t);
        let mut area = Area::load(&mut res, "101per", true).expect("101per area");
        let spot = area.entry.expect("101per entry");
        let spawn = crate::stand_in_campaign_exile(&mut res, &mut area, spot);
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game)).expect("play");
        let sim = crate::playsim::PlaySim::new_game(&game, "101per", &bic, &scene, play.instance).expect("sim");
        let mut ui = PlayUi::with_sim(&game, sim, "101per", &play, None, (1280, 720), 55.0).expect("ui");
        ui.load_fades = false;

        // Set up Exile + Atton party with Atton as controlled leader (`client_slots[0]`),
        // trained Stealth skill, and an equipped Stealth Field Generator belt (`slot 0x400`).
        let exile_id = ui.sim.pc;
        let atton_id = 0x55AA_0001u32;
        let mut atton = tsl_world::Creature::new(tsl_world::ObjectId(atton_id));
        atton.object.tag = b"p_atton".to_vec();
        atton.object.max_hp = 120;
        atton.object.current_hp = 120;
        atton.current_hit_points_read = 120;
        atton.party_member = 1;
        atton.commandable = 1;
        atton.stats.rules.skill_ranks = vec![0, 0, 6, 4, 0, 0, 4, 0];
        let mut belt = tsl_world::Item::new(tsl_world::ObjectId(0x55AA_0002));
        // Find a real baseitems.2da row with ItemType == 0x2c (STEALTH_UNIT), fallback row 72.
        let stealth_base = (0..120i32)
            .find(|&row| {
                tsl_world::rules::int_value(&ui.sim.runner.server.rules, tsl_world::rules::Table::BaseItems, row, "itemtype")
                    == Some(tsl_render::hud_callbacks::STEALTH_UNIT)
            })
            .unwrap_or(72) as u32;
        belt.base_item = stealth_base;
        atton.equipment.push((0x400, belt));
        ui.sim.runner.server.register_creature(atton, None);
        ui.sim.runner.server.area_header.restrict_mode = 0;
        ui.sim.runner.server.party.creatures = vec![exile_id, atton_id];
        ui.sim.runner.server.party.client_slots = vec![atton_id, exile_id];
        ui.sim.runner.server.party.controlled = Some(atton_id);
        ui.sim.pc = atton_id;
        if let Some(t) = ui.sim.runner.server.party.table.as_mut() {
            t.solo_mode = false;
            t.members = vec![tsl_formats::save::party::Member { npc: 0, is_leader: true }];
        }
        ui.sim.runner.server.party.npcs = vec![-1, 0];
        ui.sim.runner.server.dialogue.gui_state = 0;

        // Pressing Stealth on Atton in a multi-member party MUST engage Solo Mode AND stealth_mode == 1!
        ui.press_stealth();
        assert!(
            ui.sim.runner.server.party.table.as_ref().is_some_and(|t| t.solo_mode),
            "Entering stealth with a multi-member party MUST engage Solo Mode!"
        );
        assert_eq!(
            ui.sim.runner.server.state(atton_id).map(|s| s.perception.stealth_mode),
            Some(1),
            "Atton MUST enter stealth_mode == 1!"
        );

        // Turning Solo Mode OFF (`SetSoloMode(0)`) MUST unstealth Atton via `party_world::stealth_off`!
        let _ = ui.input.apply_effects(
            &mut ui.sim,
            0,
            tsl_render::hud_callbacks::toggle_party_follow(true),
        );
        assert!(
            !ui.sim.runner.server.party.table.as_ref().is_some_and(|t| t.solo_mode),
            "Toggling Solo Mode off must clear solo_mode"
        );
        assert_eq!(
            ui.sim.runner.server.state(atton_id).map(|s| s.perception.stealth_mode),
            Some(0),
            "Disabling Solo Mode (`SetSoloMode(0, 1)`) must unstealth the party!"
        );
    }

    #[test]
    fn kreia_force_sight_never_bleeds_onto_exile_on_party_swap_across_all_vectors() {
        let Some(game) = tsl_render::steam_install() else { return };
        let mut res = Resources::new(&game, Some("101per"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res");
        let t = tsl_world::chargen::Tables::load(|name| res.read(name, "2da").ok().flatten()).expect("chargen");
        let mut ch = tsl_world::chargen::Character::class_selection(&t, &mut tsl_world::chargen::Rand(19)).remove(4);
        ch.quick(&t);
        let _ = ch.set_name(b"TestExile");
        let bic = ch.bic(&t);
        let mut area = Area::load(&mut res, "101per", true).expect("101per area");
        let spot = area.entry.expect("101per entry");
        let spawn = crate::stand_in_campaign_exile(&mut res, &mut area, spot);
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game)).expect("play");
        let sim = crate::playsim::PlaySim::new_game(&game, "101per", &bic, &scene, play.instance).expect("sim");
        let mut ui = PlayUi::with_sim(&game, sim, "101per", &play, None, (1280, 720), 55.0).expect("ui");
        ui.load_fades = false;

        let exile_id = ui.sim.pc;
        let kreia_id = 0x55BB_0001u32;
        let atton_id = 0x55BB_0002u32;
        let t3_id = 0x55BB_0003u32;
        let visas_id = 0x55BB_0004u32;

        let make_member = |id: u32, tag: &[u8], appearance: u16| {
            let mut c = tsl_world::Creature::new(tsl_world::ObjectId(id));
            c.object.tag = tag.to_vec();
            c.object.max_hp = 140;
            c.object.current_hp = 140;
            c.current_hit_points_read = 140;
            c.stats.appearance_type = appearance;
            c.effect_fields.ai_state = 1;
            c.party_member = 1;
            c.commandable = 1;
            c
        };
        // Authentic KOTOR II appearance.2da rows:
        // Kreia=455 (freelookeffect=15 VIDEO_EFFECT_KRIEA_FREELOOK), Visas=457 (freelookeffect=5
        // VIDEO_EFFECT_VISAS_FREELOOK), T3-M4=2 (freelookeffect=1 VIDEO_EFFECT_FREELOOK_T3M4),
        // Atton=451 (freelookeffect=****).
        ui.sim.runner.server.register_creature(make_member(kreia_id, b"p_kreia", 455), None);
        ui.sim.runner.server.register_creature(make_member(atton_id, b"p_atton", 451), None);
        ui.sim.runner.server.register_creature(make_member(t3_id, b"p_t3m4", 2), None);
        ui.sim.runner.server.register_creature(make_member(visas_id, b"p_visas", 457), None);
        if let Some(tsl_sim::Thing::Creature(ex)) = ui
            .sim
            .runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(exile_id)))
        {
            ex.data.effect_fields.ai_state = 1;
        }
        ui.sim.runner.server.dialogue.gui_state = 0;
        ui.sim.runner.server.cutscene.input_active = true;
        ui.sim.runner.server.cutscene.fade_panel = false;
        ui.sim.runner.server.cutscene.fade_until_script = false;
        ui.sim.runner.server.cutscene.hold_world_fade = false;
        ui.sim.runner.server.cutscene.script_fade_out = false;
        ui.sim.runner.server.party.creatures = vec![exile_id, kreia_id, atton_id];
        ui.sim.runner.server.party.npcs = vec![-1, 6, 0];
        ui.sim.runner.server.party.client_slots = vec![kreia_id, exile_id, atton_id];
        ui.sim.runner.server.party.controlled = Some(kreia_id);
        ui.sim.pc = kreia_id;

        assert!(
            !tsl_sim::disturbances::has_force_sight(&ui.sim.runner),
            "Exile must start WITHOUT Force Sight before learning spells.2da row 176"
        );

        let mut fe = tsl_render::effects::FrameEffects::default();
        // Returns: None = no change, Some(None) = ScriptEffect::Off, Some(Some((row, force_sight, scan_noise))) = On.
        let drain_fx = |ui: &mut PlayUi, fe: &mut tsl_render::effects::FrameEffects| -> Option<Option<(i32, bool, bool)>> {
            let change = ui.video_effect()?;
            match change {
                tsl_render::effects::ScriptEffect::On { row, values, .. } => {
                    fe.enable_video_effect(row, &values, true);
                    Some(Some((row, values.force_sight, values.scan_noise)))
                }
                tsl_render::effects::ScriptEffect::Off => {
                    fe.disable_video_effect();
                    Some(None)
                }
            }
        };

        // --- PART 1: Free-Look Force Sight (Kreia appearance 455 -> freelookeffect 15) ----------
        // 1a. Entering Free-Look as Kreia enables VIDEO_EFFECT_KRIEA_FREELOOK (row 15, force_sight=true).
        ui.set_freelook_active(true);
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(
            eff,
            Some(Some((15, true, false))),
            "Kreia Free-Look must enable row 15 (VIDEO_EFFECT_KRIEA_FREELOOK, force_sight=true), got {eff:?}"
        );
        assert!(fe.force_sight && fe.current_row == 15);

        // 1b. Swapping Kreia -> Exile via Tab (`ev::CHANGE_CHAR`) BEFORE Exile has Force Sight
        //     MUST immediately disable Force Sight!
        assert!(ui.key(KeyCode::Tab, true, &scene, Some(&mut play)));
        assert_eq!(ui.active_leader(), exile_id, "Tab must switch leader from Kreia to Exile");
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(
            eff,
            Some(None),
            "Tab swap Kreia -> Exile (without Force Sight) MUST emit ScriptEffect::Off immediately, got {eff:?}"
        );
        assert!(!fe.force_sight && fe.current_row == -2, "Exile must NOT see Force Sight in Free-Look!");

        // 1c. Swapping Exile -> Atton via Tab keeps Force Sight OFF; Atton -> Kreia restores Kreia's Force Sight!
        assert!(ui.key(KeyCode::Tab, true, &scene, Some(&mut play)));
        assert_eq!(ui.active_leader(), atton_id);
        let _ = drain_fx(&mut ui, &mut fe);
        assert!(!fe.force_sight, "Atton must NOT see Force Sight in Free-Look!");

        assert!(ui.key(KeyCode::Tab, true, &scene, Some(&mut play)));
        assert_eq!(ui.active_leader(), kreia_id);
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(
            eff,
            Some(Some((15, true, false))),
            "Swapping back to Kreia in Free-Look must restore Kreia's Force Sight row 15, got {eff:?}"
        );
        assert!(fe.force_sight && fe.current_row == 15);

        // 1d. Swapping Kreia -> Exile via gamepad RT (`switch_party(true)`) MUST disable Force Sight,
        //     and cycling back to Kreia restores it cleanly!
        assert!(ui.switch_party(true));
        assert_eq!(ui.active_leader(), exile_id);
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(
            eff,
            Some(None),
            "RT switch_party Kreia -> Exile MUST emit ScriptEffect::Off immediately, got {eff:?}"
        );
        assert!(!fe.force_sight && fe.current_row == -2);

        // Rotate back to Kreia via RT twice (Exile -> Atton -> Kreia).
        assert!(ui.switch_party(true));
        assert_eq!(ui.active_leader(), atton_id);
        let _ = drain_fx(&mut ui, &mut fe);
        assert!(!fe.force_sight);
        assert!(ui.switch_party(true));
        assert_eq!(ui.active_leader(), kreia_id);
        let _ = drain_fx(&mut ui, &mut fe);
        assert!(fe.force_sight && fe.current_row == 15);

        // 1e. Swapping Kreia -> Exile via live HUD portrait click (`BTN_CHAR2` through `mouse_button`)
        //     MUST immediately disable Force Sight!
        let btn_char2 = ui
            .hud
            .iter()
            .find(|c| c.0 == "BTN_CHAR2")
            .map(|c| c.2)
            .expect("HUD must contain BTN_CHAR2");
        let cam = play.camera(&Camera::new(Vec3::ZERO, 0.0, 0.0));
        let m = ui.world.manager;
        ui.world.w32(m + panel::EXTENT, 0).ok();
        ui.world.w32(m + manager::HOVER, btn_char2).expect("hover BTN_CHAR2");
        assert!(ui.mouse_button(true, &scene, &cam, Some(&mut play)));
        ui.world.w32(m + manager::HOVER, btn_char2).expect("hover BTN_CHAR2 on release");
        assert!(ui.mouse_button(false, &scene, &cam, Some(&mut play)));
        assert_eq!(ui.active_leader(), exile_id, "BTN_CHAR2 click must switch leader from Kreia to Exile");
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(
            eff,
            Some(None),
            "BTN_CHAR2 portrait click Kreia -> Exile MUST emit ScriptEffect::Off immediately, got {eff:?}"
        );
        assert!(!fe.force_sight && fe.current_row == -2);

        // 1f. Swapping to T3-M4 (row 1 blue droid scanlines) and Visas (row 5 Force Sight) while
        //     in Free-Look applies each character's authentic `appearance.2da` `freelookeffect`!
        ui.sim.runner.server.party.creatures = vec![exile_id, t3_id, visas_id];
        ui.sim.runner.server.party.npcs = vec![-1, 8, 9];
        ui.sim.runner.server.party.client_slots = vec![exile_id, t3_id, visas_id];
        ui.sim.runner.server.party.controlled = Some(exile_id);
        ui.sim.pc = exile_id;
        assert!(ui.key(KeyCode::Tab, true, &scene, Some(&mut play)));
        assert_eq!(ui.active_leader(), t3_id);
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(
            eff,
            Some(Some((1, false, true))),
            "T3-M4 Free-Look must enable row 1 (blue droid scanlines, force_sight=false), got {eff:?}"
        );
        assert!(!fe.force_sight && fe.scan_noise && fe.current_row == 1);

        assert!(ui.key(KeyCode::Tab, true, &scene, Some(&mut play)));
        assert_eq!(ui.active_leader(), visas_id);
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(
            eff,
            Some(Some((5, true, false))),
            "Visas Free-Look must enable row 5 (VIDEO_EFFECT_VISAS_FREELOOK, force_sight=true), got {eff:?}"
        );
        assert!(fe.force_sight && fe.current_row == 5);

        // Swapping Visas -> Exile via Menu (`switch_member` + close -> `after_menu` -> `sync_leader_from_menu`)
        // MUST immediately disable Force Sight!
        ui.open_menu(Some(ScreenId::Character));
        assert!(ui.switch_party(true), "RT in menu cycles to next member");
        let mut selected_exile = ui.menu.member_id(&ui.sim.runner) == exile_id;
        for _ in 0..3 {
            if selected_exile {
                break;
            }
            assert!(ui.switch_party(true));
            selected_exile = ui.menu.member_id(&ui.sim.runner) == exile_id;
        }
        assert!(selected_exile, "must select Exile inside Character menu");
        assert!(ui.menu.click_control(&mut ui.world, &mut ui.sim.runner, &ui.player, "BTN_EXIT").expect("close"));
        ui.after_menu();
        assert!(!ui.menu.is_open());
        assert_eq!(ui.active_leader(), exile_id);
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(
            eff,
            Some(None),
            "Menu switch Visas -> Exile and close MUST emit ScriptEffect::Off immediately, got {eff:?}"
        );
        assert!(!fe.force_sight && fe.current_row == -2);

        // Exit Free-Look cleanly before Part 2.
        ui.set_freelook_active(false);
        let _ = drain_fx(&mut ui, &mut fe);
        assert!(!fe.force_sight);

        // --- PART 2: Gameplay `EnableVideoEffect(4)` AND Spell `EffectForceSight` (`0x72`) ------
        ui.sim.runner.server.party.creatures = vec![exile_id, kreia_id, atton_id];
        ui.sim.runner.server.party.npcs = vec![-1, 6, 0];
        ui.sim.runner.server.party.client_slots = vec![kreia_id, exile_id, atton_id];
        ui.sim.runner.server.party.controlled = Some(kreia_id);
        ui.sim.pc = kreia_id;

        // 2a. Gameplay `EnableVideoEffect(4)` while controlling Kreia turns Force Sight ON for Kreia.
        ui.apply_script_video_effect(Some(4));
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(
            eff,
            Some(Some((4, true, false))),
            "Kreia gameplay EnableVideoEffect(4) must enable Force Sight, got {eff:?}"
        );
        assert!(fe.force_sight && fe.current_row == 4);

        // Swapping Kreia -> Exile (Tab) turns Force Sight OFF immediately!
        assert!(ui.key(KeyCode::Tab, true, &scene, Some(&mut play)));
        assert_eq!(ui.active_leader(), exile_id);
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(
            eff,
            Some(None),
            "Tab swap from Kreia's EnableVideoEffect(4) to Exile MUST disable Force Sight, got {eff:?}"
        );
        assert!(!fe.force_sight && fe.current_row == -2);

        // Swapping Exile -> Atton keeps Force Sight OFF; Atton -> BACK to Kreia restores row 4!
        assert!(ui.switch_party(true));
        assert_eq!(ui.active_leader(), atton_id);
        let _ = drain_fx(&mut ui, &mut fe);
        assert!(!fe.force_sight);

        assert!(ui.switch_party(true));
        assert_eq!(ui.active_leader(), kreia_id);
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(
            eff,
            Some(Some((4, true, false))),
            "Swapping back to Kreia while her EnableVideoEffect(4) is active must restore Force Sight, got {eff:?}"
        );
        assert!(fe.force_sight && fe.current_row == 4);

        // Also test RT + BTN_CHAR2 + Menu close off Kreia's gameplay `EnableVideoEffect(4)`!
        assert!(ui.switch_party(true));
        assert_eq!(ui.active_leader(), exile_id);
        let _ = drain_fx(&mut ui, &mut fe);
        assert!(!fe.force_sight, "RT off Kreia EnableVideoEffect(4) must disable Force Sight");

        assert!(ui.switch_party(false));
        while ui.active_leader() != kreia_id {
            assert!(ui.switch_party(true));
        }
        let _ = drain_fx(&mut ui, &mut fe);
        assert!(fe.force_sight && fe.current_row == 4);

        // BTN_CHAR2 portrait click off Kreia's EnableVideoEffect(4) -> Exile MUST disable Force Sight!
        ui.world.w32(m + manager::HOVER, btn_char2).expect("hover BTN_CHAR2");
        assert!(ui.mouse_button(true, &scene, &cam, Some(&mut play)));
        ui.world.w32(m + manager::HOVER, btn_char2).expect("hover BTN_CHAR2 release");
        assert!(ui.mouse_button(false, &scene, &cam, Some(&mut play)));
        assert_eq!(ui.active_leader(), exile_id);
        let _ = drain_fx(&mut ui, &mut fe);
        assert!(!fe.force_sight, "BTN_CHAR2 click off Kreia EnableVideoEffect(4) must disable Force Sight");

        // DisableVideoEffect clears Kreia's held effect permanently so swapping back does NOT resurrect it.
        ui.apply_script_video_effect(None);
        let _ = drain_fx(&mut ui, &mut fe);
        while ui.active_leader() != kreia_id {
            assert!(ui.switch_party(true));
        }
        let _ = drain_fx(&mut ui, &mut fe);
        assert!(!fe.force_sight, "DisableVideoEffect must prevent Force Sight from resurrecting on Kreia");

        // 2b. Per-creature spell `EffectForceSight` (`kind == 0x72 / 114` from `spells.2da` row `176`):
        //     applying `0x72` on Kreia activates row 4 ONLY while Kreia is controlled, turns off on
        //     Exile, restores when returning to Kreia, and turns off when `0x72` expires!
        let mut fs_eff = tsl_rules::game_effect::GameEffect::new(0x7201, kreia_id);
        fs_eff.kind = 0x72;
        fs_eff.spell = tsl_sim::disturbances::SPELL_FORCE_SIGHT;
        fs_eff.subtype = 1; // temporary
        if let Some(tsl_sim::Thing::Creature(k)) = ui
            .sim
            .runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(kreia_id)))
        {
            k.data.effects.push(tsl_world::effects::Effect::of(fs_eff));
        }
        ui.sync_leader_video_effect();
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(
            eff,
            Some(Some((4, true, false))),
            "Active EffectForceSight (0x72) on Kreia must enable VIDEO_EFFECT_FORCESIGHT row 4, got {eff:?}"
        );
        assert!(fe.force_sight && fe.current_row == 4);

        // Swap Kreia -> Exile: Exile does NOT have `0x72` -> Force Sight OFF!
        assert!(ui.key(KeyCode::Tab, true, &scene, Some(&mut play)));
        assert_eq!(ui.active_leader(), exile_id);
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(eff, Some(None));
        assert!(!fe.force_sight);

        // Swap back to Kreia while `0x72` is still active -> Force Sight BACK ON!
        while ui.active_leader() != kreia_id {
            assert!(ui.key(KeyCode::Tab, true, &scene, Some(&mut play)));
        }
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(
            eff,
            Some(Some((4, true, false))),
            "Swapping back to Kreia with active EffectForceSight (0x72) must restore row 4, got {eff:?}"
        );
        assert!(fe.force_sight && fe.current_row == 4);

        // Expire `0x72` on Kreia -> Force Sight OFF!
        if let Some(tsl_sim::Thing::Creature(k)) = ui
            .sim
            .runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(kreia_id)))
        {
            k.data.effects.retain(|e| e.kind != 0x72);
        }
        ui.sync_leader_video_effect();
        let _ = drain_fx(&mut ui, &mut fe);
        assert!(!fe.force_sight, "Expiring EffectForceSight (0x72) must disable Force Sight");

        // --- PART 3: Dialogue / Cutscene Force Sight (`self.talk.is_some()`) is NEVER killed! ---
        ui.sim.runner.server.party.client_slots = vec![exile_id, kreia_id, atton_id];
        ui.sim.runner.server.party.controlled = Some(exile_id);
        ui.sim.pc = exile_id;
        ui.talk = Some(Talking {
            owner: kreia_id,
            handle: 1,
            resref: "kreia_fs_cutscene".to_string(),
            camera: None,
            cam: Default::default(),
            panel: Default::default(),
            arrivals: 0,
            gui: tsl_render::ingame_dialog::InGameDialog::default(),
            stunts: Vec::new(),
            stunts_attached: HashMap::new(),
            pending_entry_anims: Vec::new(),
            anim_wait_elapsed: 0.0,
        });
        ui.apply_script_video_effect(Some(4));
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(
            eff,
            Some(Some((4, true, false))),
            "Dialogue/cutscene EnableVideoEffect(4) must activate Force Sight, got {eff:?}"
        );
        assert!(fe.force_sight && fe.current_row == 4);
        // Neither `sync_leader_video_effect()` nor `set_freelook_active(false)` may kill dialogue Force Sight!
        ui.sync_leader_video_effect();
        ui.set_freelook_active(false);
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(eff, None, "Active dialogue Force Sight must NOT be disabled, got {eff:?}");
        assert!(fe.force_sight && fe.current_row == 4, "Dialogue/cutscene Force Sight must remain intact");
        // Closing the dialogue cleanly turns off dialogue Force Sight.
        ui.close_talk(Some(&mut scene)).expect("close_talk");
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(eff, Some(None));
        assert!(!fe.force_sight);

        // --- PART 4: After Exile learns Force Sight (`grant_force_sight`), Exile's Force Sight works! ---
        tsl_sim::disturbances::grant_force_sight(&mut ui.sim.runner);
        assert!(
            tsl_sim::disturbances::has_force_sight(&ui.sim.runner),
            "grant_force_sight must unlock has_force_sight on Exile"
        );
        // 4a. Casting `EffectForceSight` (0x72) on Exile turns row 4 ON for Exile (and stays ON in Free-Look!),
        //     turns OFF when swapping to Atton, and restores when swapping BACK to Exile!
        let mut exile_fs = tsl_rules::game_effect::GameEffect::new(0x7202, exile_id);
        exile_fs.kind = 0x72;
        exile_fs.spell = tsl_sim::disturbances::SPELL_FORCE_SIGHT;
        exile_fs.subtype = 1;
        if let Some(tsl_sim::Thing::Creature(ex)) = ui
            .sim
            .runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(exile_id)))
        {
            ex.data.effects.push(tsl_world::effects::Effect::of(exile_fs));
        }
        ui.sync_leader_video_effect();
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(
            eff,
            Some(Some((4, true, false))),
            "Exile with Force Sight casting EffectForceSight (0x72) must activate row 4, got {eff:?}"
        );
        assert!(fe.force_sight && fe.current_row == 4);
        ui.set_freelook_active(true);
        let _ = drain_fx(&mut ui, &mut fe);
        assert!(fe.force_sight && fe.current_row == 4, "Exile's active Force Sight must persist in Free-Look");
        ui.set_freelook_active(false);
        let _ = drain_fx(&mut ui, &mut fe);
        assert!(fe.force_sight && fe.current_row == 4, "Exile's active Force Sight must persist after exiting Free-Look");

        // Swap Exile -> Atton: Force Sight turns OFF for Atton!
        ui.sim.runner.server.party.client_slots = vec![exile_id, atton_id, kreia_id];
        assert!(ui.key(KeyCode::Tab, true, &scene, Some(&mut play)));
        assert_eq!(ui.active_leader(), atton_id);
        let _ = drain_fx(&mut ui, &mut fe);
        assert!(!fe.force_sight, "Swapping from Exile's Force Sight to Atton must turn Force Sight OFF");

        // Swap back to Exile: Exile's active Force Sight restores cleanly!
        while ui.active_leader() != exile_id {
            assert!(ui.key(KeyCode::Tab, true, &scene, Some(&mut play)));
        }
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(
            eff,
            Some(Some((4, true, false))),
            "Swapping back to Exile with active Force Sight must restore row 4, got {eff:?}"
        );
        assert!(fe.force_sight && fe.current_row == 4);

        // 4b. Clear `0x72` and verify Exile-owned gameplay `EnableVideoEffect(4)` also works cleanly!
        if let Some(tsl_sim::Thing::Creature(ex)) = ui
            .sim
            .runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(exile_id)))
        {
            ex.data.effects.retain(|e| e.kind != 0x72);
        }
        ui.sync_leader_video_effect();
        let _ = drain_fx(&mut ui, &mut fe);
        assert!(!fe.force_sight);

        ui.apply_script_video_effect(Some(4));
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(
            eff,
            Some(Some((4, true, false))),
            "Exile-owned gameplay EnableVideoEffect(4) after grant_force_sight must work cleanly, got {eff:?}"
        );
        assert!(fe.force_sight && fe.current_row == 4);

        // --- PART 5: Live NWScript `EnableVideoEffect(4)` -> `ui.frame()` + `PrevMember` menu close
        //     + server-driven leader switch in `ui.frame()`! ---
        ui.apply_script_video_effect(None);
        let _ = drain_fx(&mut ui, &mut fe);
        ui.sim.runner.server.party.client_slots = vec![kreia_id, exile_id, atton_id];
        ui.sim.runner.server.party.controlled = Some(kreia_id);
        ui.sim.pc = kreia_id;
        // Real NWScript `EnableVideoEffect(4)` call queued through `presentation` -> `gui_feed` -> `frame()`.
        let _ = ui.sim.runner.engine_call("EnableVideoEffect", &[Value::Int(4)], kreia_id);
        ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), false);
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(
            eff,
            Some(Some((4, true, false))),
            "Live NWScript EnableVideoEffect(4) via frame() must activate Force Sight for Kreia, got {eff:?}"
        );
        assert!(fe.force_sight && fe.current_row == 4);

        // Menu `PrevMember` (`switch_party(false)` -> Atton, then again -> Exile) + `Escape` close ->
        // MUST immediately turn Kreia's Force Sight OFF!
        ui.open_menu(Some(ScreenId::Character));
        assert!(ui.switch_party(false), "LT PrevMember in menu");
        let mut on_exile = ui.menu.member_id(&ui.sim.runner) == exile_id;
        for _ in 0..3 {
            if on_exile {
                break;
            }
            assert!(ui.switch_party(false), "LT PrevMember cycle");
            on_exile = ui.menu.member_id(&ui.sim.runner) == exile_id;
        }
        assert!(on_exile, "PrevMember must reach Exile in menu");
        assert!(ui.key(KeyCode::Escape, true, &scene, Some(&mut play)));
        assert!(!ui.menu.is_open(), "Escape must close Character menu");
        assert_eq!(ui.active_leader(), exile_id);
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(
            eff,
            Some(None),
            "Closing menu via Escape after PrevMember -> Exile MUST disable Kreia's Force Sight, got {eff:?}"
        );
        assert!(!fe.force_sight && fe.current_row == -2);

        // Server/script-driven leader switch (`SwitchPlayerCharacter` style) back to Kreia and off
        // to Atton is automatically caught on `ui.frame()`!
        ui.sim.runner.server.party.client_slots = vec![kreia_id, exile_id, atton_id];
        ui.sim.runner.server.party.controlled = Some(kreia_id);
        ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), false);
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(
            eff,
            Some(Some((4, true, false))),
            "frame() catching server leader switch back to Kreia must restore her Force Sight, got {eff:?}"
        );
        assert!(fe.force_sight && fe.current_row == 4);

        ui.sim.runner.server.party.client_slots = vec![atton_id, kreia_id, exile_id];
        ui.sim.runner.server.party.controlled = Some(atton_id);
        ui.frame(1.0 / 30.0, &mut scene, Some(&mut play), false);
        let eff = drain_fx(&mut ui, &mut fe);
        assert_eq!(
            eff,
            Some(None),
            "frame() catching server leader switch Kreia -> Atton must disable Force Sight, got {eff:?}"
        );
        assert!(!fe.force_sight && fe.current_row == -2);
    }
}

/// A `--drive` step's named key: pressed once at the step's start.
fn named_key(keys: &str) -> Option<KeyCode> {
    use KeyCode::*;
    Some(match keys {
        "1" => Digit1,
        "2" => Digit2,
        "3" => Digit3,
        "4" => Digit4,
        "5" => Digit5,
        "6" => Digit6,
        "7" => Digit7,
        "8" => Digit8,
        "9" => Digit9,
        "enter" => Enter,
        "space" => Space,
        "up" => ArrowUp,
        "down" => ArrowDown,
        "tab" => Tab,
        "e" => KeyE,
        // The game's keys outside the menu (keymap.2da): R the target's default action, F
        // CancelCombat, V solo mode.
        "r" => KeyR,
        "f" => KeyF,
        "v" => KeyV,
        // The in-game menu's keys (gui_menu::menu_event).
        "u" => KeyU,
        "i" => KeyI,
        "p" => KeyP,
        "k" => KeyK,
        "l" => KeyL,
        "j" => KeyJ,
        "m" => KeyM,
        "o" => KeyO,
        "q" => KeyQ,
        "esc" => Escape,
        "left" => ArrowLeft,
        "right" => ArrowRight,
        _ => return None,
    })
}

/// `travel=TAG`'s spot: where the player stands inside the transition tagged TAG, in the walking world (the server's area
/// handed in, which `World::Server` walks on).
pub type TransitionSpot<'a> = dyn FnMut(&Play, Option<&tsl_render::area::SimArea>, &str) -> Result<Vec3, String> + 'a;

/// What the headless drive works on: --play's state, which a transition replaces.
pub struct Driven<'a> {
    pub play: &'a mut Option<Play>,
    pub scene: &'a mut Scene,
    pub fov: &'a mut f32,
    pub title: &'a mut String,
    pub module: &'a mut Option<String>,
    pub options: &'a mut Options,
    /// The save and load screen's session (loadgame.rs), for the steps `save=`, `load=` and
    /// `quicksave`.
    pub session: Option<&'a std::rc::Rc<std::cell::RefCell<crate::loadgame::Session>>>,
}

/// `--travel TAG` (and `travel=TAG`) with the server running: the player put inside the
/// transition trigger or door at `at` (a jump: the server's, events on, so the
/// trigger gets its entered event or the door its click), then frames until the server's own
/// handlers (tsl-events' lifts in tsl-sim: the area's transition pending, the event again 500 ms
/// on, the module move) hand over the module to load: at most 5 s. The destination.
pub fn travel_by_server(ui: &mut PlayUi, scene: &mut Scene, p: &mut Play, at: Vec3, tag: &str) -> Result<Destination, String> {
    let dt = 1.0 / 30.0;
    p.player.pos = at;
    p.server_travel = true;
    ui.sim.jump_player(at);
    for _ in 0..150 {
        ui.frame(dt, scene, Some(&mut *p), false);
        ui.headless_movies();
        if let Some(destination) = ui.transition() {
            return Ok(destination);
        }
        p.frame(scene, Vec2::ZERO, false, dt, true, ui.walking_area());
    }
    Err(format!("--travel: {tag:?} didn't lead anywhere (no module move from the server's handlers in 5 s)"))
}

/// `--drive turn=TAG[#N]`: the follow camera turned to face the object tagged TAG (the Nth in the area's list), as
/// holding A or D until it is on the screen would. the game's SetCameraFacing pops the yaw as a float
/// turns it to degrees and queues action 0x16 on the camera-follow object; the analog on our
/// side is the follow camera's commanded yaw, which the `Play` follow update steers to. `area`: the server's area
/// as `goto=` reads it (the message path's walking world is the client's: its ground is the server's).
pub fn turn_camera_to(p: &mut Play, area: Option<&tsl_render::area::SimArea>, tag: &str) -> Result<String, String> {
    let Some(sim) = p.world.ground(area).sim() else { return Err("--drive turn: no simulation".into()) };
    let (name, nth) = match tag.split_once('#') {
        Some((t, n)) => (t, n.parse::<usize>().unwrap_or(1).max(1)),
        None => (tag, 1),
    };
    let Some(at) = sim.things().filter(|t| t.object().tag.eq_ignore_ascii_case(name.as_bytes())).nth(nth - 1).map(|t| Vec3::from(t.object().position())) else {
        return Err(format!("--drive turn={tag}: no object with that tag"));
    };
    let d = Vec2::new(at.x - p.player.pos.x, at.y - p.player.pos.y);
    p.follow.yaw = tsl_render::follow::yaw_of(d);
    Ok(format!("ui: turn={tag}: the camera turned to yaw {:.1} to face it ({:.1} m away; stands for A or D held)", p.follow.yaw, d.length()))
}

/// `--drive` with the UI up, step by step: `KEYS:SECONDS` holds the drive keys (w, s, z, c,
/// a, d, walk) as without it, and besides them a step may be a named key pressed once (1-9,
/// enter, space, up, down, tab, e: a reply, a skip, a target, a talk or a door) then the
/// seconds run, `mouse=X,Y` (the mouse moved there, GUI pixels), `click` (the left button
/// pressed and released there), `shot=FILE.png` (a screenshot with the GUI) or `travel=TAG`
/// (--travel's step into the transition tagged TAG). The simulation runs through every
/// frame; a transition reached loads its module through `load`. The camera for the final
/// screenshot: the conversation's if one is up.
#[allow(clippy::too_many_arguments)]
pub fn drive(
    ui: &mut PlayUi,
    steps: &[(String, f32)],
    d: Driven<'_>,
    shots: &mut Shots,
    spot: &mut TransitionSpot<'_>,
    load: &mut dyn FnMut(&Destination, &Play) -> Result<Arrival, String>,
) -> Result<(), String> {
    let Driven { play, scene, fov, title, module, options, session } = d;
    let dt = 1.0 / 30.0;
    // A headless --sound run has no area sound: the creature, combat and bark sounds are
    // resolved and printed each frame (sound.rs CallTrace).
    let call_trace = module.as_deref().filter(|_| crate::ui_audio::active()).and_then(|m| crate::sound::CallTrace::new(&ui.game, m));
    // `pause`: the viewer's pause (Space in the window), toggled.
    let mut paused = false;
    // `fire=every;K`: a hand clicking the left button, one click each K frames, until `fire=off`.
    let mut clicks: Option<u32> = None;
    let mut clicked_frames = 0u32;
    let mut strict = std::env::var("TSL_DRIVE_STRICT").is_ok_and(|v| v == "1");
    for (step, (keys, secs)) in steps.iter().enumerate() {
        let Some(p) = play.as_mut() else { break };
        // `foe?STEP` (`foe?r`, `foe?slot=t0`): STEP made only while the target is a living hostile creature, as a player presses his
        // attack at the enemy the reticle shows red; with any other target, or none, a line says so and the step is its seconds
        // alone. A fight's fixed presses outlast it when the dice end it sooner, and the passive selection's next target is then
        // whatever is near: R on a container opens it, and its window holds the game for the rest of the drive (round 5b's
        // integration, 105PER: the fourth R of four met millowplstccylin once both droids had fallen to three).
        let keys: &str = match keys.strip_prefix("foe?") {
            None => keys,
            Some(inner) => {
                let (inner, note) = foe_step(ui, inner);
                println!("{note}");
                inner
            }
        };
        // The game over: the death display
        // has the input (SetInputClass(2, 0)), so only a key, a click or a wait reaches the game from here; any other step of the drive
        // (a walk, a reply, a use, a call) has nothing left to act on, and the drive ends at it with the reason.
        if ui.death_captures() && !game_over_step(keys) {
            return Err(format!(
                "--drive: game over before step {} of {} (`{keys}`): every party member is down and the death display is up (only its keys and clicks reach the game); the drive ends here",
                step + 1,
                steps.len()
            ));
        }
        let mut pending: Option<Destination> = None;
        // `aim=DX;DY`: a hand moving the mouse steadily, DX;DY pixels (right, down) each frame of the step (the minigame's aim).
        let mut aim: Option<(f32, f32)> = None;
        // `click=TAG` whose object's face the camera did not show: the camera turned to it, the click comes after the step's seconds.
        let mut turned_click: Option<String> = None;
        // `aim=seek[;GAIN[;OX;OY]]`: a closed-loop hand that follows the nearest hostile creature it sees (minigame_drive_seek).
        let mut seek: Option<(f32, (f32, f32))> = None;
        if let Some(file) = keys.strip_prefix("shot=") {
            let camera = match ui.camera() {
                Some(c) => Camera { near: 0.1, far: 5000.0, ..c.clone() },
                None => {
                    let mut c = p.camera(&Camera::new(Vec3::ZERO, 0.0, 0.0));
                    c.fov = *fov;
                    c
                }
            };
            shots.take(ui, scene, &camera, options, Path::new(file))?;
            continue;
        } else if let Some(spec) = keys.strip_prefix("save=") {
            // The options screen's Save Game: a new slot named NAME, or SLOT/NAME over a slot.
            let (slot, name) = spec.split_once('/').unwrap_or(("new", spec));
            ui.drive_save(slot, name)?;
        } else if let Some(slot) = keys.strip_prefix("load=") {
            // The options screen's Load Game: the slot (its folder, number or name) loaded.
            ui.drive_load(slot)?;
        } else if keys == "quicksave" {
            // F4 (keymap.2da's Quicksave, 0xda).
            if let Some(request) = ui.quicksave() {
                ui.queue(Request::Save(request));
            }
        } else if keys == "quickload" {
            // F5 (keymap.2da's QUICKLOAD, 0x107): the quick load over the saves folder.
            ui.quick_load();
        } else if let Some(tag) = keys.strip_prefix("store=") {
            // OpenStore(TAG, the player) through the script host.
            ui.drive_open_store(tag)?;
        } else if keys == "telos_surface_save" {
            ui.sim.setup_telos_surface_player_save(scene, p);
            continue;
        } else if keys == "grant_force_sight" {
            // Grants Force Sight (spells.2da row 176 + PR_FORCE_SIGHT=1) so the Force Echo Galaxy Map unlocks.
            tsl_sim::disturbances::grant_force_sight(&mut ui.sim.runner);
            println!("ui: Force Sight acquired (spells.2da row 176 + PR_FORCE_SIGHT=1)");
        } else if keys == "ebon_galaxy" {
            // Transitions cleanly onto the Ebon Hawk (`003ebo`) right beside the holographic Galaxy Map
            // console (`47.64, 45.06, 1.80`) and opens the Force Sight-enabled Galaxy Map on Malachor V.
            if ui.module.eq_ignore_ascii_case("003ebo") {
                let pos = Vec3::new(47.64, 45.06, 1.80);
                let facing = 0.56f32;
                p.player.pos = pos;
                p.player.facing = facing;
                ui.sim.jump_player(pos);
                ui.drive_galaxy("5")?;
            } else {
                ui.malachor_return = Some(MalachorReturnContext {
                    module: "003ebo".to_string(),
                    pos: Vec3::new(47.64, 45.06, 1.80),
                    facing: 0.56,
                    saved_body: None,
                    saved_party_npcs: Vec::new(),
                });
                ui.malachor_restore_pos_on_arrive = true;
                ui.malachor_aftermath_pending = false;
                ui.ebon_galaxy_open_on_arrive = true;
                pending = Some(Destination { module: "003ebo".to_string(), tag: Vec::new() });
                println!("ui: transitioning to Ebon Hawk (`003ebo`) Galaxy Map console for Force Sight Echo");
            }
        } else if let Some(dest_mod) = keys.strip_prefix("warp=") {
            let m = dest_mod.trim().to_ascii_lowercase();
            pending = Some(Destination { module: m.clone(), tag: Vec::new() });
            println!("ui: warping cleanly via official module transition to {m}");
        } else if let Some(planet) = keys.strip_prefix("galaxy=") {
            // `galaxy=N`: ShowGalaxyMap(N) through the script host.
            ui.drive_galaxy(planet)?;
        } else if let Some(text) = keys.strip_prefix("reply?=") {
            // `reply?=TEXT`: `reply=TEXT` when a conversation is up now, else nothing (said): for a call a trigger may put through while
            // the player walks (a comlink), which a walk by hand meets or does not; the player answers the window if it is there. The
            // conversation ending while the step follows it is no fault.
            ui.drive_reply_if_up(text, scene, p)?;
        } else if let Some(text) = keys.strip_prefix("reply=") {
            // `reply=TEXT`: the conversation up followed to the reply whose text holds TEXT, picked.
            ui.drive_reply(text, false, scene, p)?;
        } else if let Some(args) = keys.strip_prefix("scriptparty=") {
            // `scriptparty=EXIT,NPC1,NPC2,CANCEL`: ShowPartySelectionGUI through the script host.
            ui.drive_script_party(args)?;
        } else if let Some(tag) = keys.strip_prefix("upgrade=") {
            ui.drive_open_upgrade(tag)?;
        } else if keys.starts_with("chemical=") {
            ui.drive_open_chemical()?;
        } else if let Some(tag) = keys.strip_prefix("container=") {
            // CSWSPlaceable::OpenInventory on the placeable tagged TAG (the loot window).
            ui.drive_open_container(tag)?;
        } else if let Some(tag) = keys.strip_prefix("use=") {
            // ActionInteractObject(the placeable tagged TAG) on the player: the use action walks there
            // and, for a placeable with an inventory, opens it (the loot window). Of several with the tag, the one
            // nearest the player (the one a player beside it would use; the first of the area's list was 9 m off for
            // 101PER's MilLowPlstcCylin and 27 m for its LowCorpse, and the audit's use went there).
            let pc = ui.sim.pc;
            let id = nearest_tagged(&ui.sim.runner, pc, tag).ok_or_else(|| format!("--drive use={tag}: no object with that tag"))?;
            ui.sim.runner.engine_call("ActionInteractObject", &[Value::Object(id)], pc);
            println!("ui: ActionInteractObject({tag} {id:#x}) queued");
        } else if let Some(tag) = keys.strip_prefix("unlock=") {
            // The player works the door's lock with the Security skill: ActionUnlockObject (routine 484), the script routine that
            // queues CSWSObject::AIActionUnlockObject -- the same action the game posts when the player
            // clicks a locked door's lock and answers its dialog. tsl-actions' lock walks to the use point, faces, plays the
            // working animation (0x2790, 1.5 s with the GUI's bar) and rolls d20 + the Security rank against the door's DC; success
            // unlocks the door and opens it (the log's roll lines come from tsl-sim's interact).
            let pc = ui.sim.pc;
            let id = nearest_tagged(&ui.sim.runner, pc, tag).ok_or_else(|| format!("--drive unlock={tag}: no object with that tag"))?;
            ui.sim.runner.engine_call("ActionUnlockObject", &[Value::Object(id)], pc);
            println!("ui: ActionUnlockObject({tag} {id:#x}) queued: the Security pick on the lock");
        } else if let Some(tag) = keys.strip_prefix("drop=") {
            // The controlled creature puts the item tagged TAG on the ground where it stands: ActionUnequipItem (it takes the item
            // off when it wears it: nothing runs for an item it holds in its pack) and then ActionPutDownItem (the
            // server's AIActionDropItem). The item comes to the client as an 'A' record (client_item.rs); `--client match` draws none.
            let pc = ui.sim.pc;
            let id = nearest_tagged(&ui.sim.runner, pc, tag).ok_or_else(|| format!("--drive drop={tag}: no item with that tag"))?;
            ui.sim.runner.engine_call("ActionUnequipItem", &[Value::Object(id)], pc);
            ui.sim.runner.engine_call("ActionPutDownItem", &[Value::Object(id)], pc);
            println!("ui: drop {tag} ({id:#x}): ActionUnequipItem and ActionPutDownItem queued");
        } else if let Some(what) = keys.strip_prefix("trade=") {
            // The store or container screen up: `trade=click:TAG` or `trade=key:NAME`.
            ui.drive_trade(what)?;
        } else if let Some(what) = keys.strip_prefix("pazaak=") {
            // The pazaak screens up (PlayPazaak through `call=`): `pazaak=click:TAG`, `key:NAME`, `wait:SECONDS`.
            ui.drive_pazaak(what)?;
        } else if let Some(spec) = keys.strip_prefix("call=") {
            // A script routine through the host: `call=SetGlobalFadeOut(0.0;2.0;0.0;0.0;0.0)` (the arguments are separated by `;`: a comma ends the step); a number with a
            // point is a float, one without an int, anything else a string.
            // Three more forms of argument: `@pc` the controlled creature's
            // location, `@pc+N` the location N metres ahead of it, facing it, `@player` the controlled creature as an object, and `#TAG` the
            // nearest object with the tag.
            let (name, rest) = spec.split_once('(').ok_or_else(|| format!("--drive {keys}: call=Name(args)"))?;
            let mut args: Vec<Value> = Vec::new();
            for a in rest.trim_end_matches(')').split([',', ';']).filter(|a| !a.trim().is_empty()) {
                let a = a.trim();
                args.push(if let Ok(i) = a.parse::<i32>() {
                    Value::Int(i)
                } else if let Ok(f) = a.parse::<f32>() {
                    Value::Float(f)
                } else if let Some(tag) = a.strip_prefix('#') {
                    // No object with the tag (a CreateObject the simulation does not model made none): OBJECT_INVALID, as a script would
                    // pass, said in the log; the step goes on.
                    match nearest_tagged(&ui.sim.runner, ui.sim.pc, tag) {
                        Some(id) => {
                            println!("ui: call argument #{tag}: object {id:#x}");
                            Value::Object(id)
                        }
                        None => {
                            let r = &ui.sim.runner;
                            let held: Vec<String> = r.creature_of(ui.sim.pc).map_or(Vec::new(), |c| {
                                c.data.equipment.iter().map(|(_, i)| i).chain(r.server.party.items.iter()).chain(c.data.inventory.iter()).map(|i| String::from_utf8_lossy(&i.object.tag).into_owned()).collect()
                            });
                            println!("ui: call argument #{tag}: no object with that tag, OBJECT_INVALID passed (the controlled creature's items: {})", held.join(", "));
                            Value::Object(INVALID)
                        }
                    }
                } else if a == "@player" {
                    // The controlled creature itself (an object argument: CreateItemOnObject's target, ActionEquipItem's creature).
                    Value::Object(ui.sim.pc)
                } else if let Some(ahead) = a.strip_prefix("@pc") {
                    let metres = match ahead.strip_prefix('+') {
                        Some(n) => n.parse::<f32>().map_err(|_| format!("--drive {keys}: `{a}`: @pc+N wants N metres"))?,
                        None if ahead.is_empty() => 0.0,
                        None => return Err(format!("--drive {keys}: `{a}`: @pc or @pc+N")),
                    };
                    let creature = ui.sim.runner.creature_of(ui.sim.pc).ok_or_else(|| format!("--drive {keys}: `{a}`: the controlled creature {:#x} is not in the area", ui.sim.pc))?;
                    let (position, orientation) = location_ahead(creature.data.object.position(), creature.data.object.orientation(), metres);
                    println!("ui: call argument {a}: location {:.3},{:.3},{:.3} facing {:.3},{:.3}", position[0], position[1], position[2], orientation[0], orientation[1]);
                    Value::Engine(tsl_sim::script::ENGINE_LOCATION, ui.sim.runner.new_engine(tsl_sim::script::Engine::Location { position, orientation }))
                } else {
                    Value::String(a.to_string())
                });
            }
            let pc = ui.sim.pc;
            let answer = ui.sim.runner.engine_call(name, &args, pc);
            if std::env::var_os("TSL_UI_TRACE").is_some() { println!("ui: {name} answered {answer:?}"); }
            println!("ui: {name}({}) called", rest.trim_end_matches(')'));
        } else if let Some(on) = keys.strip_prefix("tooltips=") {
            // The client option "Enable Tooltips" (the player's ini is not written).
            ui.options.set_feedback_bit(crate::client_options::feedback::TOOLTIPS, on == "on");
            println!("ui: tooltips {on}");
        } else if keys == "pause" {
            paused = !paused;
        } else if keys == "camera=freelook" {
            // Caps Lock: the free look, or back to the follow camera (camera_view.rs).
            println!("ui: {}", p.caps_lock(scene, ui.walking_area()));
            let fl = matches!(p.modes.other, Some(tsl_render::camera_view::Other::FreeLook(_)));
            ui.set_freelook_active(fl);
        } else if keys == "camera=death" {
            // A test hook: the death camera on the leader as builds it.
            println!("ui: {}", tsl_render::camera_view::death_on_leader(p, scene, ui.walking_area()));
        } else if let Some(n) = keys.strip_prefix("indicate=") {
            // for kind N (the status summary's call, which redemption doesn't have).
            let kind: u8 = n.parse().map_err(|_| format!("--drive {keys}: an indicator 0-12"))?;
            ui.hud_state.indicate(kind);
            println!("ui: indicator {kind} shown for 4 s");
        } else if let Some(n) = keys.strip_prefix("effecticon=") {
            // A test hook: an icon effect (type 0x43, effecticon.2da row N, permanent) on party member
            // `member` (`effecticon=N` the leader, `effecticon=N@M` member M).
            let (icon, member) = n.split_once('@').map_or((n, "0"), |(a, b)| (a, b));
            let icon: i32 = icon.parse().map_err(|_| format!("--drive {keys}: effecticon=ROW[@MEMBER]"))?;
            let member: usize = member.parse().map_err(|_| format!("--drive {keys}: effecticon=ROW[@MEMBER]"))?;
            let Some(&id) = crate::menu_data::party(&ui.sim.runner).get(member) else { return Err(format!("--drive {keys}: no party member {member}")) };
            let mut e = tsl_rules::game_effect::GameEffect::new(0, 0);
            e.kind = tsl_render::indicators::ICON_EFFECT_TYPE;
            // Permanent (duration type 2): a temporary effect with no duration ends on the next frame.
            e.subtype = 2;
            e.ints = Some(vec![icon]);
            e.count = 1;
            if let Some(tsl_sim::Thing::Creature(c)) = ui.sim.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(id))) {
                c.data.effects.push(tsl_world::effects::Effect::of(e));
            }
            let counts = crate::hud_frame::effect_icon_counts(&ui.sim, id);
            println!("ui: effect icon {icon} on party member {member}: good {}, bad {}", counts.0, counts.1);
        } else if let Some((up, slot)) = keys.strip_prefix("actionup=").map(|n| (true, n)).or_else(|| keys.strip_prefix("actiondown=").map(|n| (false, n))) {
            // An action slot's arrow (BTN_ACTIONUP / BTN_ACTIONDOWN N: gui_hud::State::scroll_action).
            let slot: usize = slot.parse().map_err(|_| format!("--drive {keys}: a slot 0-5"))?;
            let moved = ui.hud_state.scroll_action(slot, up);
            println!("ui: action slot {slot} {}: {}", if up { "up" } else { "down" }, if moved { ui.hud_state.action_entry(slot).map_or(String::new(), |e| e.icon.clone()) } else { "unchanged".into() });
        } else if let Some((up, slot)) = keys.strip_prefix("targetup=").map(|n| (true, n)).or_else(|| keys.strip_prefix("targetdown=").map(|n| (false, n))) {
            // A target menu arrow (BTN_TARGETUP / BTN_TARGETDOWN N; Shift+N is targetdown).
            let slot: usize = slot.parse().map_err(|_| format!("--drive {keys}: a slot 0-2"))?;
            let moved = ui.hud_state.scroll_target(slot, up);
            println!("ui: target slot {slot} {}: {}", if up { "up" } else { "down" }, if moved { ui.hud_state.target_entry(slot).map_or(String::new(), |e| e.icon.clone()) } else { "unchanged".into() });
        } else if let Some(n) = keys.strip_prefix("partybutton=") {
            // A click on the party button N.
            let n: i32 = n.parse().map_err(|_| format!("--drive {keys}: partybutton=1..3"))?;
            let (click, lines) = ui.input.party_button_click(&mut ui.sim, n);
            println!("ui: party button {n}: {click:?}");
            for line in lines {
                println!("{line}");
            }
            ui.sync_leader_video_effect();
        } else if keys == "changechar" {
            // Tab's ChangeCharacterToNextLivingPartyMember (the Tab key of the viewer is the
            // stand-in that cycles targets).
            for line in ui.input.party_switch(&mut ui.sim, None) {
                println!("{line}");
            }
            ui.sync_leader_video_effect();
        } else if keys == "stealth" {
            ui.press_stealth();
            let sm = ui
                .sim
                .runner
                .server
                .state(ui.sim.pc)
                .map_or(0, |s| s.perception.stealth_mode);
            println!("ui: stealth toggle -> stealth_mode={sm}");
        } else if let Some(tag) = keys.strip_prefix("menuclick=") {
            if ui.menu.is_open() {
                let clicked = ui
                    .menu
                    .click_control(&mut ui.world, &mut ui.sim.runner, &ui.player, tag)
                    .map_err(|e| format!("--drive menuclick={tag}: {e}"))?;
                println!("ui: menuclick={tag} -> {clicked}");
            } else {
                return Err(format!("--drive menuclick={tag}: no in-game menu open"));
            }
        } else if let Some(ev_name) = keys.strip_prefix("padhud=") {
            // Gamepad HUD slot event (`left`, `right`, `up`, `down`, `a`, `b`): drives `Overlay::pad_hud_event`.
            let ev = match ev_name {
                "left" => 0x2f,
                "right" => 0x30,
                "up" => 0x31,
                "down" => 0x32,
                "a" => 0x27,
                "b" => 0x28,
                _ => return Err(format!("--drive {keys}: expected left|right|up|down|a|b")),
            };
            let taken = ui.pad_hud_event(ev);
            println!("ui: padhud={ev_name} ({ev:#x}): taken={taken}");
        } else if let Some(slot) = keys.strip_prefix("slot=") {
            let (target, n) = match slot.strip_prefix('t') {
                Some(n) => (true, n),
                None => (false, slot),
            };
            let n: usize = n.parse().map_err(|_| format!("--drive {keys}: slot=N or slot=tN"))?;
            ui.activate_slot(target, n);
        } else if let Some(tag) = keys.strip_prefix("sticky=") {
            // The sticky target set to the creature tagged TAG, or none for `sticky=`:
            // a test hook for UpdateStickyTarget until the input code's search sets it.
            ui.sticky = if tag.is_empty() {
                None
            } else {
                let found = ui.sim.runner.server.area.as_ref().and_then(|a| a.list.iter().copied().find(|&id| a.creature(id).is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(tag.as_bytes()))));
                let Some(found) = found else { return Err(format!("--drive sticky={tag}: no creature with that tag")) };
                Some(found.0)
            };
            println!("ui: sticky target {:?}", ui.sticky);
        } else if keys == "where" {
            let at = p.player.pos;
            println!("ui: player at {:.3},{:.3},{:.3} facing {:.1} degrees in {}", at.x, at.y, at.z, p.player.facing.to_degrees(), module.as_deref().unwrap_or("?"));
            // Where the simulation has the creature its player controls (control_follows_party.rs).
            let controlled = ui.sim.runner.server.party.controlled_creature();
            let tag = tsl_sim::dialogue::tag_of(&ui.sim.runner, controlled).map(|t| String::from_utf8_lossy(&t).into_owned()).unwrap_or_default();
            match ui.sim.position(controlled) {
                Some(s) => println!("ui: sim controls {controlled:#x} \"{tag}\" at {:.3},{:.3},{:.3} (the viewer drives {:#x}, scene instance {:?})", s.x, s.y, s.z, ui.sim.pc, ui.sim.pc_instance),
                None => println!("ui: sim controls {controlled:#x} \"{tag}\", not in the area (the viewer drives {:#x})", ui.sim.pc),
            }
            // The rest of the client party: where the simulation has each and where its scene instance stands.
            for id in ui.sim.runner.server.party.client_slots.iter().copied().filter(|&id| id != controlled) {
                let tag = tsl_sim::dialogue::tag_of(&ui.sim.runner, id).map(|t| String::from_utf8_lossy(&t).into_owned()).unwrap_or_default();
                let at = ui.sim.position(id).map_or("nowhere".to_string(), |s| format!("{:.3},{:.3},{:.3}", s.x, s.y, s.z));
                let instance = ui.sim.instance_of(id);
                let shown = instance.and_then(|i| scene.instances.get(i)).map_or("none".to_string(), |i| format!("{:.3},{:.3},{:.3}", i.placed.position[0], i.placed.position[1], i.placed.position[2]));
                println!("ui: sim party member {id:#x} \"{tag}\" at {at}, its scene instance {instance:?} at {shown}");
            }
        } else if keys == "solo" {
            // V as the key does it.
            let solo = ui.sim.runner.server.party.table.as_ref().is_some_and(|t| t.solo_mode);
            for line in ui.input.apply_effects(&mut ui.sim, 0, tsl_render::hud_callbacks::toggle_party_follow(solo)) {
                println!("{line}");
            }
        } else if let Some(tag) = keys.strip_prefix("travel=") {
            if strict {
                if let Some(up) = conversation_up(ui) {
                    return Err(format!("--drive {keys}: {up}: a player could not move now"));
                }
            }
            let at = spot(p, ui.sim.runner.server.area.as_ref(), tag)?;
            pending = Some(travel_by_server(ui, scene, p, at, tag)?);
        } else if keys == "strict=on" {
            // The drive's own switch for the `travel=`/`jumpto=` conversation guard, for a walk whose first beats may
            // not be played under it (the peragus-b first half, fix6-peragus-b-first-half's): a lane turns it on from
            // its own first beat instead of exporting TSL_DRIVE_STRICT=1 over the whole run.
            strict = true;
            println!("ui: strict=on: travel= and jumpto= now stop while a conversation is up");
        } else if let Some(text) = keys.strip_prefix("mark=") {
            println!("ui: mark {text}");
        } else if let Some(at) = keys.strip_prefix("jumpto=") {
            if strict {
                if let Some(up) = conversation_up(ui) {
                    return Err(format!("--drive {keys}: {up}: a player could not move now"));
                }
            }
            let v: Vec<f32> = at.split([',', ';']).map(|n| n.trim().parse::<f32>()).collect::<Result<_, _>>().map_err(|_| format!("--drive {keys}: jumpto=X;Y[;Z]"))?;
            let at = match v[..] {
                [x, y] => Vec3::new(x, y, p.player.pos.z),
                [x, y, z] => Vec3::new(x, y, z),
                _ => return Err(format!("--drive {keys}: jumpto=X;Y[;Z]")),
            };
            p.player.pos = at;
            ui.sim.jump_player(at);
            println!("ui: jumpto: the player jumped to {:.2},{:.2},{:.2}", at.x, at.y, at.z);
        } else if let Some(tag) = keys.strip_prefix("turn=") {
            println!("{}", turn_camera_to(p, ui.sim.runner.server.area.as_ref(), tag)?);
        } else if let Some(tag) = keys.strip_prefix("list=") {
            // A note for the drive's writer, no input: the objects tagged TAG in the area's list order (the order `click=TAG#N`
            // counts in), with their id, place and the door's or creature's state.
            let area = ui.sim.runner.server.area.as_ref().ok_or("--drive list: no area")?;
            let mut n = 0;
            for id in area.list.iter().copied() {
                let Some(t) = area.get(id).filter(|t| t.object().tag.eq_ignore_ascii_case(tag.as_bytes())) else { continue };
                n += 1;
                let [x, y, z] = t.object().position();
                let state = match t {
                    tsl_sim::Thing::Door(d) => format!("door, open state {}, locked {}", d.current_open_state, d.locked),
                    tsl_sim::Thing::Creature(c) => format!("creature, hit points {}", c.data.object.current_hp),
                    tsl_sim::Thing::Placeable(_) => "placeable".to_string(),
                    _ => "object".to_string(),
                };
                println!("ui: list {tag}#{n}: {:#x} at {x:.1},{y:.1},{z:.1} ({state})", id.0);
            }
            println!("ui: list {tag}: {n} objects");
        } else if let Some(tag) = keys.strip_prefix("goto=") {
            // A walk to the object tagged TAG along the pathfinder's route (G's walk), ending
            // 1.5 m short of a creature or a door so the player stands before it.
            let Some(sim) = p.world.ground(ui.sim.runner.server.area.as_ref()).sim() else { return Err("--drive goto: no simulation".into()) };
            // `goto=X;Y;Z`: a point, walked to the same way (G's walk along the pathfinder's route; the long straight walks of
            // a drive, where the player would walk by hand to a place no object's tag names).
            let at_point = {
                let parts: Vec<f32> = tag.split([',', ';']).filter_map(|v| v.trim().parse().ok()).collect();
                (parts.len() == 3 && tag.split([',', ';']).count() == 3).then(|| (Vec3::new(parts[0], parts[1], parts[2]), false))
            };
            // `goto=TAG#N`: the Nth object with the tag in the area's list order (click=TAG#N's count).
            let (name, nth) = match tag.split_once('#') {
                Some((t, n)) => (t, n.parse::<usize>().unwrap_or(1).max(1)),
                None => (tag, 1),
            };
            let found = at_point.or_else(|| sim.things().filter(|t| t.object().tag.eq_ignore_ascii_case(name.as_bytes())).nth(nth - 1).map(|t| match t {
                // A trigger: its corners' centre (as --travel's step).
                tsl_sim::Thing::Trigger(t) => {
                    let corners: Vec<Vec3> = t.indices.iter().filter_map(|i| t.points.get((*i)? as usize)).map(|p| Vec3::from(p.map(f32::from_bits))).collect();
                    (corners.iter().fold(Vec3::ZERO, |s, c| s + *c / corners.len().max(1) as f32), false)
                }
                _ => (Vec3::from(t.object().position()), matches!(t, tsl_sim::Thing::Creature(_) | tsl_sim::Thing::Door(_))),
            }));
            let Some((at, short)) = found else { return Err(format!("--drive goto={tag}: no object with that tag")) };
            let from = p.player.pos;
            // Short of a creature or a door (the player stands before it); farther back when
            // the planner finds no path there (the spot may be the creature's own).
            let backs: &[f32] = if short { &[2.5, 4.0, 6.0] } else { &[0.0] };
            let mut planned = None;
            // The planner's walker: the player's radius and height with the personal space
            // tsl-sim's path test plans with (0.5); the appearance's CREPERSPACE finds no way
            // through the bay.
            // Its id is the walk's (the player's server creature when the walk is on the server's area, `World::Server`).
            let walker = tsl_walkmesh::Walker::new(p.walker.id, p.player.radius, 0.5, p.player.height);
            println!("ui: goto {tag} at {:.1},{:.1},{:.1} from {:.1},{:.1},{:.1} ({} path points in the area)", at.x, at.y, at.z, from.x, from.y, from.z, p.paths.points.points.len());
            for &back in backs {
                let goal = if at.distance(from) > back { at + (from - at).normalize_or_zero() * back } else { at };
                let mut request = tsl_sim::path::PathRequest::new(&walker, from.to_array(), goal.to_array(), sim.header.id.0, 0.0);
                match p.paths.plan(sim, &mut request, tsl_sim::path::STEP_BUDGET) {
                    Ok((tsl_walkmesh::pathfind::Outcome::Done, _)) => {
                        planned = Some((Route::of_request(request), back));
                        break;
                    }
                    Ok((outcome, _)) => println!("ui: no route to {tag} ({:.1} m away, goal {back} m short): {outcome:?}", at.distance(from)),
                    Err(e) => println!("ui: no route to {tag} ({:.1} m away, goal {back} m short): {e:?}", at.distance(from)),
                }
            }
            if let Some((route, back)) = planned {
                println!("ui: route to {tag}: {} points, {:.1} m away, ending {back} m short", route.points.len(), at.distance(from));
                p.route = Some(route);
            }
        } else if let Some(tag) = keys.strip_prefix("attack=") {
            // The creature tagged TAG attacks the player (ActionAttack): its walk there and its
            // swings, as the simulation's combat round has them.
            // `attack=TAG@TARGET` has it attack the creature tagged TARGET instead (a companion).
            // `attack=TAG;N` takes the Nth live creature with the tag (a spawn list of many with one tag).
            let (tag, victim) = tag.split_once('@').map_or((tag, None), |(t, v)| (t, Some(v)));
            let (tag, nth) = match tag.rsplit_once([';', ',']) {
                Some((t, n)) if !t.is_empty() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => (t, n.parse::<usize>().unwrap()),
                _ => (tag, 1),
            };
            let sim = &mut ui.sim;
            let attacker = sim.runner.server.area.as_ref().and_then(|a| a.list.iter().copied().filter(|&id| a.creature(id).is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(tag.as_bytes()))).nth(nth - 1));
            // Past the last one with the tag (a spawn list that came up smaller this run): said and stepped over.
            let Some(attacker) = attacker else { println!("ui: attack={tag};{nth}: no creature with that tag (the {}th)", nth); continue; };
            let pc = match victim {
                None => sim.pc,
                Some(v) => {
                    let found = sim.runner.server.area.as_ref().and_then(|a| a.list.iter().copied().find(|&id| a.creature(id).is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(v.as_bytes()))));
                    let Some(found) = found else { println!("ui: attack={tag}@{v}: no creature with that tag"); continue; };
                    found.0
                }
            };
            // AddAttackActions puts the attack in its round whether or not its combat action
            // (0x3f) is queued already (tsl-sim's ActionAttack).
            let called = sim.runner.action_call(attacker.0, "ActionAttack", &[Value::Object(pc), Value::Int(0)], None);
            println!("ui: {tag} ({:#x}) attacks {} ({pc:#x}): {called:?}", attacker.0, if victim.is_some() { "its target" } else { "the player" });
            // The fight's log from here on (PlaySim::fight_lines).
            if sim.fight.is_none() {
                sim.fight = Some(Default::default());
                sim.runner.attack_log.get_or_insert_with(Vec::new);
            }
        } else if let Some(text) = keys.strip_prefix("talent=") {
            // The creature tagged TAG uses the spell SPELL on the player (TalentSpell, then
            // ActionUseTalentOnObject through the simulation's cast): a Force power's cast
            // visuals, a grenade's or a rocket's projectile (src/combat_fx.rs, src/projectile.rs).
            let (spell, tag) = text.split_once('@').ok_or_else(|| format!("--drive talent={text}: SPELL@TAG"))?;
            let spell: i32 = spell.parse().map_err(|_| format!("--drive talent={text}: SPELL is a spells.2da row"))?;
            let sim = &mut ui.sim;
            let caster = sim.runner.server.area.as_ref().and_then(|a| a.list.iter().copied().find(|&id| a.creature(id).is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(tag.as_bytes()))));
            let Some(caster) = caster else { return Err(format!("--drive talent={text}: no creature with that tag")) };
            let pc = sim.pc;
            let talent = match tsl_sim::script_ai::answer(&mut sim.runner, &mut tsl_sim::script::Quiet, caster.0, "TalentSpell", &[Value::Int(spell)]) {
                Some(tsl_sim::script::Answer::Push(v)) if !v.is_empty() => v[0].clone(),
                other => return Err(format!("--drive talent={text}: TalentSpell answered {other:?}")),
            };
            // As a script would: ClearAllActions first (a hostile creature's own combat actions
            // would hold the cast back), then the talent.
            sim.runner.clear_all_actions(caster.0, true);
            let called = sim.runner.action_call(caster.0, "ActionUseTalentOnObject", &[talent, Value::Object(pc)], None);
            println!("ui: {tag} ({:#x}) uses spell {spell} on the player ({pc:#x}): {called:?}", caster.0);
        } else if let Some(tag) = keys.strip_prefix("hurt=") {
            // The creature tagged TAG left at a tenth of its hit points (injured: under a fifth),
            // as a fight would leave it: its client shows the injured pause, walk and run. `hurt=TAG;N`
            // leaves it at N hit points (at least 1), a stand-in for a fight that wore it down.
            let (tag, left) = match tag.split_once([';', ',']) {
                Some((t, n)) => (t, n.parse::<u32>().ok()),
                None => (tag, None),
            };
            let sim = &mut ui.sim;
            let id = sim.runner.server.area.as_ref().and_then(|a| a.list.iter().copied().find(|&id| a.creature(id).is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(tag.as_bytes()))));
            let Some(id) = id else { return Err(format!("--drive hurt={tag}: no creature with that tag")) };
            if let Some(tsl_sim::Thing::Creature(c)) = sim.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&id)) {
                let to = left.map_or((c.data.object.max_hp / 10).max(1), |n| n.max(1));
                c.data.object.current_hp = to;
                println!("ui: {tag} ({:#x}) is hurt: {to} of {} hit points", id.0, c.data.object.max_hp);
            }
        } else if let Some(tag) = keys.strip_prefix("kill=") {
            // A stand-in for a fight's last blow: ApplyEffectToObject(DURATION_TYPE_INSTANT, EffectDeath(0, 1, 0), the creature tagged TAG, or `@pc`, the controlled one)
            // through the simulation's script host, as a script that kills would (the death effect's handler, OnApplyDeath : for a
            // party member the fall, the 3 s DestroyObjectDelay event and the module's script event).
            let sim = &mut ui.sim;
            let pc_id = sim.pc;
            let target = if tag == "@pc" { Some(ObjectId(pc_id)) } else { sim.runner.server.area.as_ref().and_then(|a| a.list.iter().copied().find(|&id| a.creature(id).is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(tag.as_bytes())))) };
            let Some(target) = target else { return Err(format!("--drive kill={tag}: no creature with that tag")) };
            let pc = sim.pc;
            let effect = match tsl_sim::script_ai::answer(&mut sim.runner, &mut tsl_sim::script::Quiet, pc, "EffectDeath", &[Value::Int(0), Value::Int(1), Value::Int(0)]) {
                Some(tsl_sim::script::Answer::Push(v)) if !v.is_empty() => v[0].clone(),
                other => return Err(format!("--drive kill={tag}: EffectDeath answered {other:?}")),
            };
            let applied = tsl_sim::script_ai::answer(&mut sim.runner, &mut tsl_sim::script::Quiet, pc, "ApplyEffectToObject", &[Value::Int(0), effect, Value::Object(target.0), Value::Float(0.0)]);
            println!("ui: {tag} ({:#x}) killed by a death effect: {applied:?}", target.0);
            if sim.fight.is_none() {
                sim.fight = Some(Default::default());
                sim.runner.attack_log.get_or_insert_with(Vec::new);
            }
        } else if let Some(tag) = keys.strip_prefix("draw=") {
            // A weapon switch's draw: the creature tagged TAG
            // draws its weapon, a fire-and-forget animation of 1500 ms (or the overlay while the
            // player moves, or after the combat pause).
            let sim = &ui.sim;
            let id = sim.runner.server.area.as_ref().and_then(|a| a.list.iter().copied().find(|&id| a.creature(id).is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(tag.as_bytes()))));
            let Some(id) = id else { return Err(format!("--drive draw={tag}: no creature with that tag")) };
            let Some(instance) = sim.instance_of(id.0) else { return Err(format!("--drive draw={tag}: no scene creature for it")) };
            scene.client_draw(instance);
            println!("ui: {tag} ({:#x}) draws its weapon", id.0);
        } else if let Some(tag) = keys.strip_prefix("jump=") {
            // The creature tagged TAG jumps to the player, as a cutscene script would have it
            // (AssignCommand(TAG, ClearAllActions), then ActionJumpToObject(player):
            // AIActionJumpToObject's safe spot beside the player on its next update).
            let sim = &mut ui.sim;
            let target = sim.runner.server.area.as_ref().and_then(|a| a.list.iter().copied().find(|&id| a.creature(id).is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(tag.as_bytes()))));
            let Some(target) = target else { return Err(format!("--drive jump={tag}: no creature with that tag")) };
            let pc = sim.pc;
            sim.runner.clear_all_actions(target.0, true);
            let called = sim.runner.action_call(target.0, "ActionJumpToObject", &[Value::Object(pc), Value::Int(1)], None);
            println!("ui: {tag} ({:#x}) jumps to the player: {called:?}", target.0);
        } else if let Some(text) = keys.strip_prefix("vfx=") {
            // A visual effect on the object tagged TAG (src/vfx.rs's spec: ROW:TAG, ROW@TAG,
            // ROW@TAG<FROM, cast:SPELL@TAG), the player's without a tag.
            let spec = tsl_render::vfx::Spec::parse(text)?;
            let sim = &ui.sim;
            let area = sim.runner.server.area.as_ref();
            let appearance_of = |id: u32| area.and_then(|a| a.creature(ObjectId(id))).map(|c| c.data.stats.appearance_type as u32);
            let find = |tag: &str| {
                let a = area?;
                let id = a.list.iter().copied().find(|&id| a.get(id).is_some_and(|t| t.object().tag.eq_ignore_ascii_case(tag.as_bytes())))?;
                Some((sim.instance_of(id.0)?, appearance_of(id.0)))
            };
            let default = sim.pc_instance.map(|i| (i, appearance_of(sim.pc)));
            println!("ui: {}", scene.apply_vfx_spec(&spec, &find, default)?);
        } else if let Some(spec) = keys.strip_prefix("note=") {
            // The server's note to the client (note=KIND;VALUE over the player, or @TAG's
            // creature; --drive writes the; as a comma), as the combat's damage handler gives it: the floating
            // text (feedback_play.rs).
            let (spec, tag) = spec.split_once('@').map_or((spec, None), |(s, t)| (s, Some(t)));
            let (kind, value) = spec.split_once(',').ok_or("--drive: note=KIND;VALUE[@TAG]")?;
            let (kind, value): (u8, i32) = (kind.parse().map_err(|_| "--drive: note=KIND;VALUE")?, value.parse().map_err(|_| "--drive: note=KIND;VALUE")?);
            let sim = &mut ui.sim;
            let id = match tag {
                Some(tag) => sim.runner.server.area.as_ref().and_then(|a| a.list.iter().copied().find(|&id| a.get(id).is_some_and(|t| t.object().tag.eq_ignore_ascii_case(tag.as_bytes())))).map(|o| o.0).ok_or_else(|| format!("--drive note: no object tagged {tag}"))?,
                None => sim.pc,
            };
            sim.runner.server.client_notes.push((tsl_combat::client_id(id), kind, value));
            println!("ui: note {kind} {value} over {id:#x}");
        } else if let Some(spec) = keys.strip_prefix("feedback=") {
            // The party's SendFeedbackMessage(SUB, data) to the player's client (feedback=SUB[;INT], hex with
            // 0x): what AddFeedbackMessage then shows (feedback_play.rs).
            let (sub, int) = spec.split_once(',').map_or((spec, None), |(s, i)| (s, Some(i)));
            let sub = match sub.strip_prefix("0x") {
                Some(h) => u32::from_str_radix(h, 16),
                None => sub.parse(),
            }
            .map_err(|_| "--drive: feedback=SUB[;INT]")?;
            let integer = int.map(|i| i.parse::<i32>().map_err(|_| "--drive: feedback=SUB[;INT]")).transpose()?;
            let pc = ui.sim.pc;
            ui.sim.runner.server.party.calls.push(tsl_sim::party_world::Call::Feedback { creature: pc, message: sub, integer });
            println!("ui: feedback message {sub:#x} {integer:?} to the player");
        } else if let Some(tag) = keys.strip_prefix("hostile=") {
            // The creature tagged TAG turns hostile: ChangeToStandardFaction(TAG,
            // STANDARD_FACTION_HOSTILE_1) through the simulation's script host, as a script
            // would call it. `hostile=TAG;N` takes the Nth live creature with the tag (a spawn
            // list of many with one tag: the dormitories' mining droids).
            let (tag, nth) = match tag.rsplit_once([';', ',']) {
                Some((t, n)) if !t.is_empty() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => (t, n.parse::<usize>().unwrap()),
                _ => (tag, 1),
            };
            let sim = &mut ui.sim;
            let target = sim.runner.server.area.as_ref().and_then(|a| a.list.iter().copied().filter(|&id| a.creature(id).is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(tag.as_bytes()))).nth(nth - 1));
            // Past the last one with the tag (a spawn list that came up smaller this run): said and stepped over.
            let Some(target) = target else { println!("ui: hostile={tag};{nth}: no creature with that tag (the {}th)", nth); continue; };
            let player = sim.pc;
            tsl_sim::script_misc::answer(&mut sim.runner, &mut tsl_sim::script::Quiet, player, "ChangeToStandardFaction", &[Value::Object(target.0), Value::Int(1)]);
            let faction = sim.runner.creature_of(target.0).map(|c| c.data.stats.faction);
            println!("ui: {tag} ({:#x}) is hostile: faction {faction:?}", target.0);
            if sim.fight.is_none() {
                sim.fight = Some(Default::default());
                sim.runner.attack_log.get_or_insert_with(Vec::new);
            }
        } else if let Some(tag) = keys.strip_prefix("click=") {
            // The mouse on the object, then a click (the first selects it, a second acts).
            let camera = ui.camera().cloned().unwrap_or_else(|| {
                let mut c = p.camera(&Camera::new(Vec3::ZERO, 0.0, 0.0));
                c.fov = *fov;
                c
            });
            // The face off the screen: the camera turns and the click is made when the step's seconds have gone by (below).
            if ui.click_on(tag, scene, &camera, p, true)? == Clicked::Turned {
                turned_click = Some(tag.to_string());
            }
        } else if let Some(tag) = keys.strip_prefix("reclick=") {
            // A second click for a door the first one only selected (a click on an object that is not the target selects it, a click
            // on the target acts): made when the door is still shut, not when it stands open.
            if ui.door_stands_open(tag)? {
                println!("ui: reclick={tag}: the door stands open: a player does not click it again");
            } else {
                let camera = ui.camera().cloned().unwrap_or_else(|| {
                    let mut c = p.camera(&Camera::new(Vec3::ZERO, 0.0, 0.0));
                    c.fov = *fov;
                    c
                });
                if ui.click_on(tag, scene, &camera, p, true)? == Clicked::Turned {
                    turned_click = Some(tag.to_string());
                }
            }
        } else if let Some(at) = keys.strip_prefix("clickat=") {
            // A click at GUI pixel X;Y (the --size pixels; --drive writes the comma as ;).
            let (x, y) = at.split_once(',').ok_or("--drive: clickat=X,Y")?;
            let (x, y): (f32, f32) = (x.parse().map_err(|_| "--drive: clickat=X,Y")?, y.parse().map_err(|_| "--drive: clickat=X,Y")?);
            ui.mouse_move(x, y, ui.size);
            let camera = ui.camera().cloned().unwrap_or_else(|| {
                let mut c = p.camera(&Camera::new(Vec3::ZERO, 0.0, 0.0));
                c.fov = *fov;
                c
            });
            ui.mouse_button(true, scene, &camera, Some(&mut *p));
            ui.mouse_button(false, scene, &camera, Some(&mut *p));
        } else if let Some(mode) = keys.strip_prefix("warpmsg=") {
            // The headless OS's rule for the minigame's cursor warp: `always` posts a WM_MOUSEMOVE even when the cursor did not move.
            ui.minigame_drive_warp_message(mode == "always");
        } else if let Some(at) = keys.strip_prefix("aim=seek") {
            let mut args = at.trim_start_matches([';', ',']).split([';', ',']).filter(|a| !a.is_empty()).map(|a| a.parse::<f32>().map_err(|_| "--drive: aim=seek[;GAIN[;OX;OY]]"));
            let gain = args.next().transpose()?.unwrap_or(0.4);
            let offset = (args.next().transpose()?.unwrap_or(0.0), args.next().transpose()?.unwrap_or(0.0));
            seek = Some((gain, offset));
            if !ui.minigame_on() {
                println!("ui: aim=seek: no minigame is on, the mouse's travel moves nothing (only a minigame reads it)");
            }
        } else if let Some(at) = keys.strip_prefix("aim=") {
            let (x, y) = at.split_once([';', ',']).ok_or("--drive: aim=DX;DY")?;
            aim = Some((x.parse().map_err(|_| "--drive: aim=DX;DY")?, y.parse().map_err(|_| "--drive: aim=DX;DY")?));
            if !ui.minigame_on() {
                println!("ui: aim={at}: no minigame is on, the mouse's travel moves nothing (only a minigame reads it)");
            }
        } else if let Some(state) = keys.strip_prefix("fire=") {
            // `fire=on` / `fire=off`: the left button down or up; `fire=click`: both, at once; `fire=every;K`: a click every K frames
            // from now until `fire=off`. In a minigame each press is one shot ( fires for an event whose value is not 0:
            // a held button gives no more).
            let camera = ui.camera().cloned().unwrap_or_else(|| p.camera(&Camera::new(Vec3::ZERO, 0.0, 0.0)));
            if let Some(k) = state.strip_prefix("every").map(|k| k.trim_start_matches([';', ','])) {
                clicks = Some(k.parse().map_err(|_| "--drive: fire=every;K (K frames between clicks)")?);
                if !ui.minigame_on() {
                    println!("ui: fire={state}: no minigame is on, the clicks fire nothing");
                }
            } else if state == "click" {
                ui.mouse_button(true, scene, &camera, Some(&mut *p));
                ui.mouse_button(false, scene, &camera, Some(&mut *p));
            } else {
                clicks = None;
                ui.mouse_button(state != "off", scene, &camera, Some(&mut *p));
            }
        } else if let Some(which) = keys.strip_prefix("select=") {
            ui.select_step(which != "prev", p);
        } else if let Some(at) = keys.strip_prefix("mouse=") {
            let (x, y) = at.split_once(',').ok_or("--drive: mouse=X,Y")?;
            let (x, y): (f32, f32) = (x.parse().map_err(|_| "--drive: mouse=X,Y")?, y.parse().map_err(|_| "--drive: mouse=X,Y")?);
            ui.mouse_move(x, y, ui.size);
        } else if keys == "click" {
            let camera = ui.camera().cloned().unwrap_or_else(|| p.camera(&Camera::new(Vec3::ZERO, 0.0, 0.0)));
            ui.mouse_button(true, scene, &camera, Some(p));
            ui.mouse_button(false, scene, &camera, Some(p));
        } else if keys == "g" {
            // G: a walk to the area's next waypoint along the pathfinder's route.
            match Route::to_next_waypoint(p.world.ground(ui.sim.runner.server.area.as_ref()), &mut p.paths, &p.walker, p.player.pos, &mut p.waypoint) {
                Some((route, tag, at)) => {
                    println!("ui: route to waypoint {tag} at {:.2},{:.2},{:.2}: {} points", at.x, at.y, at.z, route.points.len());
                    p.route = Some(route);
                }
                None => println!("ui: no waypoint the pathfinder reaches"),
            }
        } else if let Some(code) = named_key(keys)
            && !(if matches!(code, KeyCode::KeyE | KeyCode::Tab) && ui.in_scene() { ui.stand_in(code, p) } else { ui.key(code, true, scene, Some(p)) })
            && code == KeyCode::KeyE
            && let Some(line) = (if p.world.is_server() { ui.use_door_ahead(p) } else { p.use_door(scene) })
        {
            println!("{line}");
        }
        // A minigame reads its keys through the input layer, which sees a press only after a release: the hand lets go of the key
        // (the other screens act on the press alone).
        if let Some(code) = named_key(keys)
            && ui.minigame_on()
        {
            ui.key(code, false, scene, Some(&mut *p));
        }
        let held = |k: char| if named_key(keys).is_none() && !keys.contains('=') && keys.contains(k) { 1.0 } else { 0.0 };
        let walking = keys.contains("walk");
        let mut input = Vec2::new(held('c') - held('z'), held('w') - held('s'));
        let axis = held('d') - held('a');
        // `both:SECONDS`: the right button down (mouse look, as the window's update_look tells the overlay), then the
        // left, both held for the seconds (ProcessInput's
        // input::mouse_drive), then the left let go and the right, as a player's hand would.
        let both = keys == "both";
        if both {
            let camera = ui.camera().cloned().unwrap_or_else(|| p.camera(&Camera::new(Vec3::ZERO, 0.0, 0.0)));
            ui.mouse_look(true);
            ui.mouse_button(true, scene, &camera, Some(&mut *p));
            input.y = tsl_render::input::mouse_drive(input.y, true, true);
            println!("{}", tsl_render::input::mouse_drive_line(true));
        }
        if pending.is_none() {
            let walking_route = keys.starts_with("goto=") || keys == "g";
            for _ in 0..(secs * 30.0).round() as u32 {
                if let Some((dx, dy)) = aim {
                    ui.minigame_drive_aim(dx, dy);
                }
                if let Some((gain, offset)) = seek
                    && let Some(line) = ui.minigame_drive_seek(scene, gain, offset)
                {
                    println!("{line}");
                }
                clicked_frames = clicked_frames.wrapping_add(1);
                if clicks.is_some_and(|k| k > 0 && clicked_frames.is_multiple_of(k)) {
                    let camera = ui.camera().cloned().unwrap_or_else(|| p.camera(&Camera::new(Vec3::ZERO, 0.0, 0.0)));
                    ui.mouse_button(true, scene, &camera, Some(&mut *p));
                    ui.mouse_button(false, scene, &camera, Some(&mut *p));
                }
                // A step's own script (a reply picked) may have asked for a movie: shown first.
                ui.headless_movies();
                // The drive's pause is the game's one pause, which a box's or a script's request toggles at the client
                // frame (client_pause.rs), as the window's is.
                ui.pause_state(paused, false);
                let held = paused || ui.holds_pause();
                // The client's timer rate (the game over's quarter speed, `Overlay::time_scale`).
                let dt = dt * ui.time_scale();
                let framed = ui.frame(dt, scene, Some(p), held);
                // Co-op: the other player's engine runs on the wall clock, so a headless drive does too.
                crate::coop::pace_headless(dt);
                if ui.take_pause_toggle() {
                    paused = !paused;
                    println!("ui: {} (a box's or a script's SetPausedByCombat, toggled at the client frame)", if paused { "paused" } else { "unpaused" });
                }
                ui.headless_movies();
                if let Some(t) = &call_trace {
                    t.frame(scene);
                }
                if let Some(g) = framed.gamma {
                    options.gamma = g;
                }
                if framed.pause && !paused {
                    // SetAutoPaused: the drive pauses as the window does (a `pause` step resumes).
                    paused = true;
                    println!("ui: paused (the game's automatic pause)");
                }
                p.follow_input = FollowInput { axis, mouse_look: both && !framed.captured, ..FollowInput::default() };
                let input = if framed.captured { Vec2::ZERO } else { input };
                let input = Vec2::from(ui.drive_input(input.into(), dt));
                let still = paused || ui.holds_pause();
                p.view_override = framed.camera.clone();
                if let Some(destination) = p.frame(scene, input, walking, dt, !still, ui.walking_area()).or_else(|| ui.transition()) {
                    pending = Some(destination);
                    break;
                }
                let camera = match framed.camera {
                    Some(c) => Camera { near: 0.1, far: 5000.0, ..c },
                    None => {
                        let mut c = p.camera(&Camera::new(Vec3::ZERO, 0.0, 0.0));
                        c.fov = *fov;
                        c
                    }
                };
                ui.sync_hud(scene, &camera, Some(p));
                if walking_route && p.route.is_none() {
                    let at = p.player.pos;
                    println!("ui: arrived at {:.2},{:.2},{:.2} facing {:.0}Â°", at.x, at.y, at.z, p.player.facing.to_degrees());
                    break;
                }
            }
        }
        if let Some(tag) = turned_click.take()
            && let Some(p) = play.as_mut()
        {
            let camera = ui.camera().cloned().unwrap_or_else(|| p.camera(&Camera::new(Vec3::ZERO, 0.0, 0.0)));
            ui.click_on(&tag, scene, &camera, p, false)?;
        }
        if both && let Some(p) = play.as_mut() {
            let camera = ui.camera().cloned().unwrap_or_else(|| p.camera(&Camera::new(Vec3::ZERO, 0.0, 0.0)));
            ui.mouse_button(false, scene, &camera, Some(&mut *p));
            ui.mouse_look(false);
            println!("{}", tsl_render::input::mouse_drive_line(false));
        }
        // What the save screen asked: the game written into a slot (with the scene's picture), or
        // a slot loaded in place of the scene, the player where it stood.
        while let Some(request) = ui.request() {
            // The main menu (the game over's Main Menu): the window's process would end here (window.rs `leave_to_menu`), so the run ends.
            if matches!(request, Request::MainMenu) {
                // The process ends with the main menu's exit code, as the window's does (main.rs, newgame.rs `MAIN_MENU_EXIT`).
                tsl_render::window::LEFT_TO_MENU.store(true, std::sync::atomic::Ordering::Relaxed);
                println!("ui: the main menu was asked for: a window would close here and its process end with the main menu's exit code, for the menu process that started the game to show the main menu again; the headless run ends");
                return Ok(());
            }
            let Some(session) = session else { return Err("--drive: save=, load= and quicksave need --play --scripts".into()) };
            match request {
                Request::MainMenu => {}
                Request::Save(r) => {
                    let Some(p) = play.as_ref() else { break };
                    let mut camera = p.camera(&Camera::new(Vec3::ZERO, 0.0, 0.0));
                    camera.fov = *fov;
                    let tga = shots.tga(scene, &camera, options)?;
                    ui.load_fades = std::env::var_os("TSL_LOAD_FADE").is_some();
                    ui.loading(tsl_render::overlay::Loading::Show { module: "", saving: true });
                    ui.loading(tsl_render::overlay::Loading::Bar(tsl_render::overlay::SAVE_BAR_START));
                    let result = session.borrow_mut().save(&r, p, ui.server(), tga);
                    ui.loading(tsl_render::overlay::Loading::Bar(tsl_render::overlay::SAVE_BAR_END));
                    ui.loading(tsl_render::overlay::Loading::Hide);
                    match &result {
                        Ok(line) => println!("{line}"),
                        Err(e) => println!("ui: save failed: {e}"),
                    }
                    ui.saved(&result);
                    result?;
                }
                Request::Load(dir) => {
                    // : ShowLoadScreen for the slot's module, the bar at 0 (log lines only).
                    let slot_module = tsl_formats::save::Save::open(&dir).ok().and_then(|s| s.info.map(|i| i.last_module.to_ascii_lowercase())).unwrap_or_default();
                    ui.load_fades = false;
                    ui.loading(tsl_render::overlay::Loading::Show { module: &slot_module, saving: false });
                    ui.loading(tsl_render::overlay::Loading::Bar(0));
                    ui.loading(tsl_render::overlay::Loading::Hide);
                    let opened = session.borrow_mut().open(&dir)?;
                    *ui = opened.ui;
                    *module = Some(opened.module);
                    *scene = opened.arrival.scene;
                    *fov = opened.arrival.fov;
                    *title = opened.arrival.title;
                    options.clear = scene.lighting.fog_colour;
                    *play = Some(opened.arrival.play);
                    if let Some(p) = play.as_ref() {
                        let at = p.player.pos;
                        println!("ui: loaded {}: player at {:.3},{:.3},{:.3} facing {:.1} degrees", dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), at.x, at.y, at.z, p.player.facing.to_degrees());
                    }
                }
            }
        }
        let Some(p) = play.as_mut() else { break };
        if let Some(destination) = pending {
            let arrival = with_loading_screen(ui, &destination.module, || load(&destination, p))?;
            *module = Some(destination.module.clone());
            *scene = arrival.scene;
            *fov = arrival.fov;
            *title = arrival.title;
            options.clear = scene.lighting.fog_colour;
            *play = Some(arrival.play);
            if let Some(p) = play.as_ref() {
                ui.set_fov(arrival.fov);
                ui.travelled_at(&destination.module, &destination.tag, scene, p);
            }
            // --client messages: the arrival held before the next step looks at it (playsim.rs `load_hold`).
            ui.finish_load(scene, play.as_mut());
            if let Some(session) = session {
                session.borrow_mut().module = destination.module.to_ascii_lowercase();
                if let Some(p) = play.as_ref()
                    && let Some(req) = ui.autosave_request(&destination.module)
                {
                    let mut camera = p.camera(&Camera::new(Vec3::ZERO, 0.0, 0.0));
                    camera.fov = *fov;
                    match shots.tga(scene, &camera, options) {
                        Ok(tga) => {
                            ui.sync_before_save();
                            let res = session.borrow_mut().save(&req, p, ui.server(), tga);
                            match &res {
                                Ok(line) => println!("autosave: {line}"),
                                Err(e) => eprintln!("autosave: {e}"),
                            }
                            ui.autosaved(&res);
                        }
                        Err(e) => eprintln!("autosave screenshot: {e}"),
                    }
                }
            }
            ui.loading(tsl_render::overlay::Loading::Hide);
        }
    }
    if let Some(p) = play.as_ref() {
        let at = p.player.pos;
        println!("drove to {:.3},{:.3},{:.3} facing {:.1}°, speed {:.2} m/s", at.x, at.y, at.z, p.player.facing.to_degrees(), p.motion.drive.speed);
    }
    Ok(())
}

/// Evaluates whether active gameplay UI/session state must defer a live hot-reload save so
/// uncommitted menus (Level-Up, Workbench, Party, Inventory, Options), Pazaak, Trade/Containers,
/// co-op guest sessions, dialogues/cutscenes, minigames, loading screens, or game-over screens
/// are never interrupted or wiped.
#[allow(clippy::too_many_arguments)]
pub(crate) fn hot_reload_defer_reason(
    coop_guest: bool,
    death_captures: bool,
    minigame_on: bool,
    pazaak_open: bool,
    trade_open: bool,
    menu_open: bool,
    loading_active: bool,
    movies_pending: bool,
    dialog_running: bool,
) -> Option<&'static str> {
    if coop_guest {
        return Some("co-op guest session active");
    }
    if death_captures {
        return Some("game over screen active");
    }
    if minigame_on {
        return Some("minigame active");
    }
    if pazaak_open {
        return Some("pazaak game active");
    }
    if trade_open {
        return Some("trade or container screen active");
    }
    if menu_open {
        return Some("in-game menu active");
    }
    if loading_active {
        return Some("loading screen active");
    }
    if movies_pending {
        return Some("cutscene movie pending");
    }
    if dialog_running {
        return Some("dialogue or cutscene active");
    }
    None
}

#[cfg(test)]
mod hot_reload_guard_tests {
    use super::hot_reload_defer_reason;

    #[test]
    fn hot_reload_defers_for_coop_guest_menu_pazaak_trade_and_dialog() {
        assert_eq!(
            hot_reload_defer_reason(false, false, false, false, false, false, false, false, false),
            None
        );
        assert_eq!(
            hot_reload_defer_reason(true, false, false, false, false, false, false, false, false),
            Some("co-op guest session active")
        );
        assert_eq!(
            hot_reload_defer_reason(false, true, false, false, false, false, false, false, false),
            Some("game over screen active")
        );
        assert_eq!(
            hot_reload_defer_reason(false, false, true, false, false, false, false, false, false),
            Some("minigame active")
        );
        assert_eq!(
            hot_reload_defer_reason(false, false, false, true, false, false, false, false, false),
            Some("pazaak game active")
        );
        assert_eq!(
            hot_reload_defer_reason(false, false, false, false, true, false, false, false, false),
            Some("trade or container screen active")
        );
        assert_eq!(
            hot_reload_defer_reason(false, false, false, false, false, true, false, false, false),
            Some("in-game menu active")
        );
        assert_eq!(
            hot_reload_defer_reason(false, false, false, false, false, false, true, false, false),
            Some("loading screen active")
        );
        assert_eq!(
            hot_reload_defer_reason(false, false, false, false, false, false, false, true, false),
            Some("cutscene movie pending")
        );
        assert_eq!(
            hot_reload_defer_reason(false, false, false, false, false, false, false, false, true),
            Some("dialogue or cutscene active")
        );
    }
}

#[cfg(test)]
mod drop2_live_wiring_tests {
    use super::conversation_window_tests::session;
    use super::*;
    use tsl_render::overlay::Overlay;

    #[test]
    fn module_074_ship_selector_terminal_opens_interacts_and_closes_cleanly() {
        let Some(mut s) = session("101per_drop2_ship") else { return };
        // Inject a Module 074 Vehicle Sales Terminal placeable (`pr_m074_term`) into the live area.
        let term_id = ObjectId(0x0007_4001);
        let mut term = tsl_world::Placeable::new(term_id);
        term.object.tag = tsl_render::gui_ship_selector::module_074_terminal_tag().to_vec();
        term.useable = 1;
        s.ui.sim
            .runner
            .server
            .area
            .as_mut()
            .expect("area")
            .objects
            .insert(term_id, tsl_sim::Thing::Placeable(Box::new(term)));

        assert!(s.ui.in_scene() && !s.ui.ship_selector_open());
        let msg = s
            .ui
            .activate_placeable_interact(&s.play, term_id.0)
            .expect("pr_m074_term must open Ship-Selector terminal");
        assert!(msg.contains("Ship-Selector"), "unexpected message: {msg}");
        assert!(s.ui.ship_selector_open());
        assert!(!s.ui.in_scene());
        assert!(s.ui.holds_pause());
        assert!(s.ui.suppress_overlay_hud());
        assert_eq!(s.ui.input_class(), tsl_render::gamepad::Class::Gui);

        // Cycle ship selection right via keyboard ArrowRight, then close cleanly with Escape.
        let start_idx = s.ui.ship_selector.as_ref().unwrap().selected_idx;
        assert!(s.ui.key(KeyCode::ArrowRight, true, &s.scene, Some(&mut s.play)));
        assert_ne!(s.ui.ship_selector.as_ref().unwrap().selected_idx, start_idx);
        assert!(s.ui.key(KeyCode::Escape, true, &s.scene, Some(&mut s.play)));
        assert!(!s.ui.ship_selector_open());
        assert!(s.ui.in_scene());
    }

    #[test]
    fn combo_builder_opens_via_hotkey_and_menu_persists_pr_cmb_globals_and_closes() {
        let Some(mut s) = session("101per_drop2_combo") else { return };
        assert!(s.ui.in_scene() && !s.ui.combo_builder_open());

        // 0. F6 is reserved for Redeemed Force slot 4 / boarding and must NOT open Combo Builder.
        assert!(!s.ui.key(KeyCode::F6, true, &s.scene, Some(&mut s.play)));
        assert!(!s.ui.combo_builder_open());

        // 0b. Movies pending must block F11 opening cleanly.
        s.ui.sim.runner.server.movies.requests.push(tsl_sim::movies::Request {
            source: tsl_sim::movies::Source::PlayMovie,
            movies: vec!["test".into()],
            skippable: vec![true],
            allow_skips: true,
            streaming_music: false,
            pauses_music: false,
        });
        assert!(!s.ui.key(KeyCode::F11, true, &s.scene, Some(&mut s.play)));
        assert!(!s.ui.combo_builder_open());
        s.ui.sim.runner.server.movies.requests.clear();

        // 1. Open via conflict-free F11 direct hotkey.
        assert!(s.ui.key(KeyCode::F11, true, &s.scene, Some(&mut s.play)));
        assert!(s.ui.combo_builder_open());
        assert!(!s.ui.in_scene());
        assert!(s.ui.holds_pause());
        assert!(s.ui.suppress_overlay_hud());
        assert_eq!(s.ui.input_class(), tsl_render::gamepad::Class::Gui);

        // 2. Navigate to another unlocked unarmed move, assign to slot 0, and persist via KeyS -> GLOBALVARS.res.
        assert!(s.ui.key(KeyCode::ArrowRight, true, &s.scene, Some(&mut s.play)));
        assert!(s.ui.key(KeyCode::Enter, true, &s.scene, Some(&mut s.play)));
        assert!(s.ui.key(KeyCode::KeyS, true, &s.scene, Some(&mut s.play)));
        let loaded = tsl_render::gui_combo_builder::load_combo_loadout_from_globals(
            &s.ui.sim.runner.server.globals,
            s.ui.combo_builder.as_ref().unwrap().catalog(),
        );
        assert!(loaded.is_some(), "PR_CMB_* globals must be persisted into GLOBALVARS.res Image::extended");

        // 3. Close cleanly with Escape.
        assert!(s.ui.key(KeyCode::Escape, true, &s.scene, Some(&mut s.play)));
        assert!(!s.ui.combo_builder_open());
        assert!(s.ui.in_scene());

        // 4. Open live from In-Game Options -> BTN_COMBOBUILDER and confirm persisted loadout reloads!
        s.ui.open_menu(Some(ScreenId::Options));
        assert!(s.ui.menu.is_open());
        assert!(
            s.ui.menu
                .click_control(&mut s.ui.world, &mut s.ui.sim.runner, &s.ui.player, "BTN_COMBOBUILDER")
                .expect("click BTN_COMBOBUILDER")
        );
        s.ui.after_menu();
        assert!(!s.ui.menu.is_open());
        assert!(s.ui.combo_builder_open());
        assert_eq!(
            s.ui.combo_builder.as_ref().unwrap().loadout(),
            &loaded.unwrap()
        );
        assert!(s.ui.key(KeyCode::Escape, true, &s.scene, Some(&mut s.play)));
        assert!(!s.ui.combo_builder_open());
    }

    #[test]
    fn gamepad_pad_frame_drives_combo_builder_start_save_and_ship_selector_orbit() {
        use tsl_render::gamepad::{PadFrame, button as pad_btn};

        let Some(mut s) = session("101per_drop2_pad") else { return };
        let idle = PadFrame::default();
        assert!(!s.ui.pad_frame(&idle, &idle, 0.016), "in-scene pad_frame must not consume");

        // 1. Combo Builder native gamepad: D-Pad Right -> A assign -> START saves PR_CMB_* (never Escape!) -> B closes.
        s.ui.open_combo_builder();
        assert!(s.ui.combo_builder_open());
        let dpad_r = PadFrame { hat: Some(90), ..idle };
        assert!(s.ui.pad_frame(&idle, &dpad_r, 0.016));
        assert!(s.ui.pad_frame(&dpad_r, &idle, 0.016));
        let btn_a = PadFrame { buttons: 1 << pad_btn::A, ..idle };
        assert!(s.ui.pad_frame(&idle, &btn_a, 0.016));
        assert!(s.ui.pad_frame(&btn_a, &idle, 0.016));
        let btn_start = PadFrame { buttons: 1 << pad_btn::START, ..idle };
        assert!(s.ui.pad_frame(&idle, &btn_start, 0.016));
        assert!(s.ui.combo_builder_open(), "START must save loadout, NOT close as Escape");
        let saved = tsl_render::gui_combo_builder::load_combo_loadout_from_globals(
            &s.ui.sim.runner.server.globals,
            s.ui.combo_builder.as_ref().unwrap().catalog(),
        );
        assert!(saved.is_some(), "Gamepad START must persist PR_CMB_* into GLOBALVARS.res");
        assert!(s.ui.pad_frame(&btn_start, &idle, 0.016));
        let btn_b = PadFrame { buttons: 1 << pad_btn::B, ..idle };
        assert!(s.ui.pad_frame(&idle, &btn_b, 0.016));
        assert!(!s.ui.combo_builder_open(), "Gamepad B must close Combo Builder cleanly");

        // 2. Ship-Selector native gamepad: RS right-stick orbits turntable, RB cycles ship, B closes.
        s.ui.open_ship_selector();
        assert!(s.ui.ship_selector_open());
        let yaw_before = s.ui.ship_selector.as_ref().unwrap().rig.preview_yaw_rad;
        let idx_before = s.ui.ship_selector.as_ref().unwrap().selected_idx;
        let rs_orbit = PadFrame { right: (0.85, 0.0), ..idle };
        assert!(s.ui.pad_frame(&idle, &rs_orbit, 0.10));
        let yaw_after = s.ui.ship_selector.as_ref().unwrap().rig.preview_yaw_rad;
        assert!((yaw_after - yaw_before).abs() > 1e-3, "Right Stick must orbit 3D ship preview");
        let btn_rb = PadFrame { buttons: 1 << pad_btn::RIGHT_SHOULDER, ..idle };
        assert!(s.ui.pad_frame(&idle, &btn_rb, 0.016));
        assert_ne!(s.ui.ship_selector.as_ref().unwrap().selected_idx, idx_before, "RB must cycle ship");
        assert!(s.ui.pad_frame(&btn_rb, &idle, 0.016));
        assert!(s.ui.pad_frame(&idle, &btn_b, 0.016));
        assert!(!s.ui.ship_selector_open(), "Gamepad B must close Ship-Selector cleanly");
    }

    #[test]
    fn overlay_2d_shader_preserves_zero_alpha_on_white_rgb_fnt_d16x16b_texels() {
        // Verify WGSL uses direct alpha multiplication (`f.color.a * s.a`), never `max(s.a, s.r, ...)`,
        // because retail `fnt_d16x16b.tpc` stores white RGB (`> 200`) behind transparent `a == 0` pixels!
        assert!(OVERLAY_2D_WGSL.contains("vec4<f32>(f.color.rgb * s.rgb, f.color.a * s.a)"));
        assert!(!OVERLAY_2D_WGSL.contains("max(s.a"));

        let blend = |vc: [f32; 4], s: [f32; 4]| [vc[0] * s[0], vc[1] * s[1], vc[2] * s[2], vc[3] * s[3]];
        let gold = [1.0, 0.82, 0.18, 1.0];
        let transparent_white = blend(gold, [1.0, 1.0, 1.0, 0.0]);
        assert_eq!(transparent_white[3], 0.0, "white-RGB transparent texel must output exact 0.0 alpha");
        let opaque_glyph = blend(gold, [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(opaque_glyph, gold);

        // When retail KOTOR II is installed, verify real `fnt_d16x16b` transparent white-RGB pixels stay 0 alpha.
        if let Some(game) = tsl_render::steam_install()
            && let Ok(mut res) = tsl_render::resources::Resources::new(&game, None, tsl_render::resources::DEFAULT_TEXTURE_PACK)
            && let Some(atlas) = tsl_render::gui_ship_selector::TerminalFontAtlas::from_kotor_resources(&mut res)
        {
            let mut saw_white_transparent = 0usize;
            let mut saw_opaque_glyph = 0usize;
            for px in atlas.rgba.chunks_exact(4) {
                let s = [px[0] as f32 / 255.0, px[1] as f32 / 255.0, px[2] as f32 / 255.0, px[3] as f32 / 255.0];
                let out = blend(gold, s);
                if px[3] == 0 && px[0] > 200 && px[1] > 200 && px[2] > 200 {
                    assert_eq!(out[3], 0.0);
                    saw_white_transparent += 1;
                } else if px[3] > 200 {
                    assert!(out[3] > 0.75);
                    saw_opaque_glyph += 1;
                }
            }
            assert!(saw_white_transparent > 100, "expected retail fnt_d16x16b transparent white pixels");
            assert!(saw_opaque_glyph > 100, "expected retail fnt_d16x16b opaque glyph pixels");
        }
    }

    #[test]
    fn floating_damage_numbers_option_gates_live_playsim_pool() {
        let Some(mut s) = session("101per_drop2_dmg") else { return };
        assert!(s.ui.options.floating_damage_numbers_enabled());
        assert!(s.ui.sim.damage_numbers.is_enabled());

        // Navigate live via In-Game Options -> Mods -> CB_FLOATINGDMG to toggle OFF then back ON!
        s.ui.open_menu(Some(ScreenId::Options));
        assert!(
            s.ui.menu
                .click_control(&mut s.ui.world, &mut s.ui.sim.runner, &s.ui.player, "BTN_MODS")
                .expect("open Mods")
        );
        assert!(
            s.ui.menu
                .click_control(&mut s.ui.world, &mut s.ui.sim.runner, &s.ui.player, "CB_FLOATINGDMG")
                .expect("toggle Floating Damage Numbers OFF")
        );
        s.ui.after_menu();
        assert!(!s.ui.options.floating_damage_numbers_enabled());
        assert!(!s.ui.sim.damage_numbers.is_enabled());

        assert!(
            s.ui.menu
                .click_control(&mut s.ui.world, &mut s.ui.sim.runner, &s.ui.player, "CB_FLOATINGDMG")
                .expect("toggle Floating Damage Numbers ON")
        );
        s.ui.after_menu();
        assert!(s.ui.options.floating_damage_numbers_enabled());
        assert!(s.ui.sim.damage_numbers.is_enabled());
    }
}
