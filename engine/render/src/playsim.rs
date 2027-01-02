//! tsl-sim running beside `--play` for the HUD and the conversation window (play_ui.rs): the
//! server for the save (or the module from its templates), its load run, then each frame the
//! server's frame (events, AI updates: scripts and action queues) for the frame's time, with
//! the scene's creatures and doors following the simulation as main.rs's `scripted_world` has
//! them follow it for `--scripts` alone (the matching is the same: the two should become one
//! once the UI is the only path). The player's own creature in the simulation follows --play's
//! player, so the scripts and the conversation see the player where the keys put it.

//! **Two clients**:
//! `match` (the default) pairs the scene's instances with the simulation's objects by position at each load
//! (`rematch`) and follows the simulation by direct reads; `messages` makes the simulation send its client
//! updates (`Runner::enable_client_updates`: the 5/1, 5/2 and 3/8 frames of the game's server, rc-sim-link and
//! rc-sim-visit) and draws what tsl-render's `RenderClient` makes of them: the client is pumped first in each
//! frame, the maps below are the
//! RenderClient's table (`sync_from_client`), the per-frame mirror runs over them, and each load is held until the
//! client has the area (`load_hold`).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use glam::Vec3;
use tsl_nwscript::commands::INVALID;
use tsl_render::area::ObjectKind;
use tsl_render::render_client::{AreaInfo, ClientIo, Control, Kind, RenderClient};
use tsl_render::scene::Scene;
use tsl_render::server_peek::RunnerPeek;
use tsl_render::window::Play;
#[allow(unused_imports)]
pub use tsl_render::window::{SimCompanionRef, SimHostileRef, SimPartySnapshot, SimWeaponInfo};
use tsl_sim::Thing;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

/// Which client draws the game (`--client`, `TSL_CLIENT`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientMode {
    /// Today's path: the scene's instances paired with the simulation's objects by position, followed by direct
    /// reads (rematch, the mirror, follow_control's polling).
    Match,
    /// The render client: the simulation's own messages draw the objects.
    Messages,
}

impl ClientMode {
    pub fn parse(text: &str) -> Option<ClientMode> {
        match text.trim().to_ascii_lowercase().as_str() {
            "match" => Some(ClientMode::Match),
            "messages" => Some(ClientMode::Messages),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ClientMode::Match => "match",
            ClientMode::Messages => "messages",
        }
    }
}

/// The process's client, set by main.rs from `--client` / `TSL_CLIENT` where there is a server to take
/// messages from (`--play` with `--scripts` or `--talk`); `0` = `Match` (default), `1` = `Messages`.
/// Resettable via [`reset_session_overrides`] between in-process single-window sessions (Entry #84).
static MODE: AtomicU8 = AtomicU8::new(0);

/// Sets the active session's client mode (`Match` or `Messages`).
pub fn set_client_mode(mode: ClientMode) {
    MODE.store(match mode { ClientMode::Match => 0, ClientMode::Messages => 1 }, Ordering::Relaxed);
}

/// The render client draws the game (`--client messages` with a server).
pub fn messages() -> bool {
    MODE.load(Ordering::Relaxed) == 1
}

/// Sentinel encoding "no explicit `--seed` override" in [`SEED`].
const NO_SEED: u64 = u64::MAX;

/// The active session's dice seed (`--seed N`, main.rs); `NO_SEED` uses entropy per session.
/// Resettable via [`reset_session_overrides`] between in-process single-window sessions (Entry #84).
static SEED: AtomicU64 = AtomicU64::new(NO_SEED);

/// Sets the active session's dice seed.
pub fn set_play_seed(seed: u32) {
    SEED.store(u64::from(seed), Ordering::Relaxed);
}

/// The dice seed `--seed` gave, if it did.
pub fn play_seed() -> Option<u32> {
    let raw = SEED.load(Ordering::Relaxed);
    (raw != NO_SEED).then_some(raw as u32)
}

/// Optional explicit initial Redeemed Combat active state set by `main.rs` before `PlaySim::new`
/// (`0` = unset, `1` = Classic, `2` = Redeemed Live). Uses an atomic instead of `OnceLock` so
/// single-window in-process session handoffs (Entry #84) can toggle modes cleanly across sessions.
static INITIAL_REDEEMED_LIVE: AtomicU8 = AtomicU8::new(0);
/// When set true (`--no-redeemed`), forces strict Classic Vanilla mode even if `REDEMPTION_REDEEMED_PACK`
/// is present in the environment.
static CLASSIC_VANILLA_ONLY: AtomicBool = AtomicBool::new(false);

pub fn set_initial_redeemed_live(active: bool) {
    INITIAL_REDEEMED_LIVE.store(if active { 2 } else { 1 }, Ordering::Relaxed);
}

pub fn set_classic_vanilla_only(strict_vanilla: bool) {
    CLASSIC_VANILLA_ONLY.store(strict_vanilla, Ordering::Relaxed);
}

/// Clears all per-session static overrides (`MODE`, `SEED`, `INITIAL_REDEEMED_LIVE`,
/// `CLASSIC_VANILLA_ONLY`) before launching a new single-window in-process gameplay session.
pub fn reset_session_overrides() {
    MODE.store(0, Ordering::Relaxed);
    SEED.store(NO_SEED, Ordering::Relaxed);
    INITIAL_REDEEMED_LIVE.store(0, Ordering::Relaxed);
    CLASSIC_VANILLA_ONLY.store(false, Ordering::Relaxed);
}

/// 5 s of game time in frames of 1/30 s: the longest load hold ( section 3, "a load hold", and
/// "Wave 1 as built"). The first full update (a 'W' of stage 0xe) took at most 3133 ms over the fifteen test saves that
/// load and the 101per stretch's four exits (105PER by PERDoor105: 94 frames, 226 'A' records; 851NIH 3033 ms, 213):
/// a 5/1 stops at 2000 bytes and goes out every 200 ms, about 10 KB of records a second, so 5 s holds about 1.6 times
/// the biggest module measured. The 2 s of step 1b stopped 105PER at 150 'A' records.
const HOLD_FRAMES: u32 = 150;
/// `HOLD_FRAMES` in milliseconds (the log's).
const HOLD_MS: u64 = 5000;
/// The hold's frame (the headless drive's and the load run's 1/30 s).
const HOLD_DT: f32 = 1.0 / 30.0;
/// The last stage of a 5/1.
const LAST_STAGE: u8 = 0xe;

/// The render client's side of the viewer (`--client messages`): the RenderClient and what the viewer keeps for it.
pub struct ClientSide {
    pub rc: RenderClient,
    /// The client's clock: game microseconds its frames have run (the fade machine's world time).
    clock_us: u64,
    /// A load waits for its hold (set at a load and at a module change, run by `load_hold`).
    hold: bool,
    /// Frames and bytes the pump handed to the client.
    pub frames: u64,
    pub bytes: u64,
}

/// The frames a pump of the client's layer hands on (the client's owner, `CClientExoApp`'s HandleMessage), kept to
/// be applied one by one after the pump (the RenderClient borrows the scene and the server's peek).
struct Pumped(Vec<Vec<u8>>);

impl tsl_session::owner::Owner for Pumped {
    fn player_list_change(&mut self, _out: &mut dyn tsl_session::owner::Outbound, _player: tsl_net::ids::PlayerId, _joined: bool, _flags: u32) -> u32 {
        0
    }
    fn handle_message(&mut self, _out: &mut dyn tsl_session::owner::Outbound, _player: tsl_net::ids::PlayerId, frame: &[u8], _flags: u32) -> u32 {
        self.0.push(frame.to_vec());
        1
    }
}

pub struct PlaySim {
    pub runner: Runner,
    /// Routines the simulation doesn't model answer empty values instead of stopping their
    /// scripts.
    pub lenient: Lenient,
    save: Option<PathBuf>,
    /// The simulation's creatures by their scene instance (the ids differ: the scene numbers
    /// its objects without the module's and the area's own, so each simulated creature took
    /// the nearest unclaimed creature of the scene within half a metre).
    pub(crate) instances: HashMap<u32, usize>,
    /// The doors likewise, with the open state last shown.
    doors: HashMap<u32, (usize, u8)>,
    /// The placeables likewise (play_input.rs's mouse pick names them by instance).
    placeables: HashMap<u32, usize>,
    /// The tables a door's opening and closing sounds come from (door_client.rs), when the install has them.
    door_sounds: Option<tsl_render::door_client::DoorSounds>,
    /// The client placeables (placeable_client.rs): the open state the simulation keeps shown by their animations.
    placeable_driver: tsl_render::object_base::PlaceableDriver,
    /// The server animations last shown: tsl-sim's two fields for (`motion.animation`
    /// `object.animation`) plus `motion.anim_serial` (`SetDirtyFlag(0)` re-sync on same-ID re-set).
    pub(crate) shown: HashMap<u32, (u32, u32, u32)>,
    /// The server animation each creature was last asked to show: it stays the client's until
    /// the server sets another (the game's client keeps playing the an update sent; a
    /// PlayAnimation's looping animation lasts the action's duration).
    pub(crate) requested: HashMap<u32, u32>,
    /// The items in each creature's hands (right, left) as last seen: a change is a weapon
    /// switch, which draws it.
    hands: HashMap<u32, (u32, u32)>,
    /// IsInjured as last asked, by creature, with the hit points it was asked at.
    injured: HashMap<u32, (i16, bool)>,
    /// `--client messages`: the swings' targets whose hit points were read from the server (their client creature never
    /// had a 'U' 0x400 bit: an enemy's), counted for the exit line.
    hit_points_read: u64,
    /// Once a drive step starts a fight (`attack=`): each creature's hit points and combat
    /// state as last printed, for the fight's log lines (`fight_lines`).
    pub fight: Option<HashMap<u32, (i32, bool)>>,
    /// The player's creature (the party's first) and its scene instance (--play's).
    pub pc: u32,
    pub pc_instance: Option<usize>,
    /// `--client messages`: the tag `pc` had when the viewer's control last moved to it (`take_client_control`). The
    /// object ids repeat per module, so after
    /// `enter_at` the new module's creature list can answer that id with a different creature: the next 5/2's `was`
    /// line names the tag the driven creature really had, not the look-up in the module it is no longer part of.
    /// Keeping `pc`/`pc_tag` across a module change is a viewer choice, not an exe fact: the game's own client clears
    /// its player creature at unload (`UnloadModule` calls `SetPlayerCreature(0x7f000000)`), so it holds no
    /// such record between modules.
    pub(crate) pc_tag: Option<String>,
    /// `--client messages`: the render client (None: today's path, `match`).
    pub client: Option<ClientSide>,
    /// The player's creature's as the server's last update carried it to its client creature
    /// (the player, its instance, the animation): a change is ClientServerSyncHandler_Animation's.
    pc_animation: Option<(u32, usize, (u32, u32, u32))>,
    /// A module change under `match` gave the player the scene's own body (the traveller the viewer carries since
    /// it started: the new game's character), not the creature the simulation made: `follow_control` draws the
    /// player from that creature at the next frame (control_follows_party.rs `redraw_player`).
    pub(crate) player_redraw: bool,
    /// Last `(module_name, pc_id, pos)` synced from client `--play` into server `tsl-sim`:
    /// lets `sync_player` detect an out-of-band server teleport (e.g. dialogue `S_UFC_RING_RET` /
    /// `S_UFC_ENTER` / Polar Vision warp running inside `dialogue::reply` or `dialogue::update`)
    /// so the stale client `play.player.pos` NEVER overwrites the server back before `follow_server`!
    last_synced_pc: Option<(String, u32, Vec3)>,
    /// One-shot `(pos, facing)` snap queued whenever `ensure_phase_a()` / save-load migration
    /// relocates `self.pc` on the server (e.g. `000020 - Game19` legacy ring rescue from
    /// `[27.468, -12.078]` -> `TEL_RING_ENTRY_LAND` `[28.5, -8.3, 10.20]`). Consumed in
    /// `load_hold` and at the top of `PlayUi::frame` BEFORE `sync_player` so Frame 1 never
    /// overwrites the migrated PC back onto off-walkmesh coordinates!
    pending_pc_snap: Option<(Vec3, f32)>,
    /// The appearance & worn body/head signature the scene's body for the driven creature was last drawn from:
    /// `(creature, appearance_type, slot_body (item_id, body_var, tex_var), slot_head item_id)`.
    pub(crate) pc_look: Option<(u32, u16, Option<(u32, u8, u8)>, Option<u32>)>,
    /// The appearance row each other creature of the scene had when last looked at (`follow_control`, `match`).
    pub(crate) looks_seen: HashMap<u32, u16>,
    /// Worn body/head/appearance signature for non-PC creatures under `match` mode so equipping armor on
    /// party members rebuilds their scene model too.
    body_looks: HashMap<u32, (u16, Option<(u32, u8, u8)>, Option<u32>)>,
    /// Doors currently in `runner.swinging` whose walkmesh commit deadline has already been synced to their
    /// scene opening animation length (`sync_door_swing_timings`).
    door_timed: HashSet<u32>,
    /// True right after `rematch` when restored simulation door states differ from the freshly built
    /// base-module scene (e.g. re-entering `001ebo` from `002ebo`), so `mirror_doors_placeables`
    /// silently snaps them to `opened1`/`opened2`/`closed` without replaying swing sounds/animations.
    doors_need_snap: bool,
    /// Base-module door instances that were destroyed on an earlier visit (absent from restored `area.list`)
    /// and should be hidden on the first `mirror_doors_placeables` tick.
    stale_scene_instances: Vec<usize>,
    /// Trap triggers currently mirrored into `scene.trap_model_add` under `Match` mode (R2-50).
    traps: HashSet<u32>,
    /// Cache key for `use_client(scene)` so `open_lengths` and creature animation lookups are only
    /// rebuilt when the area/instances/party leader actually change rather than every frame.
    use_client_key: Option<(u32, usize, usize, usize, usize, u32, Option<usize>, bool)>,
    /// Last mirrored stealth visual `(instance, stealthed)` per creature (`perception.stealth_mode != 0`).
    stealth_shown: HashMap<u32, (usize, bool)>,
    /// Scene instances currently hidden because a stealthed non-party creature is undetected.
    stealth_hidden: HashMap<u32, Vec<usize>>,
    /// Party companion sim IDs currently driven by `RedeemedPlaytest` in live combat (`(pos, facing)`)
    /// so `mirror_creatures` and `tsl-sim`'s `ClientFollow` never overwrite their combat transforms.
    external_combat_companions: HashMap<u32, (Vec3, f32)>,
    /// Last mirrored server position per creature ID so `mirror_creatures` detects actual world-space
    /// XY translation speed during dialogues/cutscenes and drives `walk` vs `run` (zero skating).
    last_creature_pos: HashMap<u32, Vec3>,
    /// Sim creature IDs whose dynamic `scene.add_sim_creature` spawn failed in `Match` mode
    /// (e.g. invisible script helper creatures with no model), avoiding per-frame retry churn.
    spawn_failed: HashSet<u32>,
    /// When set before `enter_at`, clears the arriving area's vanilla `OnEnter` / `OnHeartbeat` /
    /// trigger scripts prior to `run_load` (used for the walkable `154har` Malachor V flashback).
    pub(crate) suppress_module_load_scripts: bool,
    /// Dynamic live state of Redeemed Combat mode (starts from initial pack/env state and flips
    /// instantaneously on live Action <-> Classic switches without restarting).
    pub(crate) redeemed_live_active: bool,
    /// True while first-person free-look (`CapsLock` / `R3`) is active, hiding the active PC's
    /// mesh (and attached parts) so their own dome/head never clips into the first-person lens.
    pub(crate) freelook_active: bool,
    /// Number of active beneficial buffs currently running in Redeemed Action Combat (e.g.
    /// Knight Speed, Valor, Energy/Force Resistance, Stims) for the vanilla portrait buff icon.
    pub(crate) redeemed_good_buffs: u8,
    /// Per-creature active beneficial Redeemed buff counts keyed by `sim_id` so bottom-right party
    /// member portraits (e.g. Kreia <-> Exile Force Chain) show blue up-arrows independently.
    pub(crate) redeemed_good_buffs_by_id: HashMap<u32, u8>,
    /// Whether Project Redemption's expansion pack overlay is mounted (stays true across `F7`
    /// combat-mode switches so Phase A content works in both Redeemed Action and Classic combat
    /// while leaving pure vanilla parity tests 100% untouched).
    pub pack_mounted: bool,
    /// Last module for which Phase A dynamic atmospheric point lights were injected into `Scene::lights`.
    phase_a_lights_module: Option<String>,
    /// Live blend `[0.0..1.0]` for the `204tel` Ithorian Compound red-alert emergency lighting
    /// during the Czerka mercenary attack (`0.0` = calm Citadel cyan-white, `1.0` = pulsing red).
    ithorian_alert_blend: f32,
    /// Whether `sync_204tel_ithorian_emergency_lights` has tinted `204telf`/`204tele` lights/strips
    /// and needs to restore them cleanly once Chodo Habat is saved.
    ithorian_alert_active_applied: bool,
    /// Dialogue owner last checked for Space Quest NPC discovery / Flexible Boarding Umbilical grant.
    last_space_quest_dialog_owner: u32,
    /// Last `(umbilical_installed, has_force_sight)` snapshot pushed into `space_quests` arcade context.
    last_arcade_rpg_ctx: Option<(bool, bool)>,
    /// Fractional microsecond remainder for `Runner::frame` so sub-microsecond rounding never drifts at high FPS.
    sim_dt_us_rem: f64,
    /// Fractional millisecond remainder for `placeable_driver` so >1000 FPS frames (`dt < 1 ms`)
    /// never truncate `(dt * 1000.0) as u32` to `0` and freeze placeable animations/timers.
    placeable_dt_ms_rem: f64,
    /// Live Telos Surface (`231tel`/`233tel`) + Military Base (`232tel`) overhaul runtime
    /// (ocean ripple bridge, mercenary tactics, swoop drive-bys, HK-50 deathtrap, Tank Droid boss).
    pub(crate) telos: crate::telos_runtime::TelosOverhaulRuntime,
    /// Exile scene body instance currently rendered as a cyan hologram during the `101per`
    /// Admin Console -> T3-M4 holocall (`101t3m4.dlg`), cleared when the comm call ends.
    t3m4_holocall_pc_inst: Option<usize>,
    /// Universal world-projected floating combat damage numbers & callouts (Entry #135: Classic
    /// creature hits, crits, misses, parries, and Door/Placeable bash hits).
    pub damage_numbers: tsl_render::damage_numbers::DamageNumberPool,
    /// Monotonic counter alternating bash impact SFX variants across consecutive strikes.
    bash_hit_seq: u32,
}

/// Vanilla `CClientExoApp::StartServices` seeds the CRT RNG from `GetTickCount()` so every live
/// playthrough rolls fresh dice instead of repeating a fixed `0` sequence (Entry #105).
fn entropy_seed() -> u32 {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0u128, |d| d.as_nanos());
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut x = (nanos as u64)
        ^ ((nanos >> 64) as u64).rotate_left(17)
        ^ (u64::from(std::process::id()).wrapping_mul(0x9e37_79b9_7f4a_7c15))
        ^ seq.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    // SplitMix64 finalizer for crisp bit dispersion on adjacent millisecond calls.
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 31;
    let seed = (x as u32) ^ ((x >> 32) as u32);
    if seed == 0 { 1 } else { seed }
}

impl PlaySim {
    /// Synthetic `PlaySim` constructor for unit tests in sibling modules (`hud_frame::tests`).
    #[cfg(test)]
    pub(crate) fn for_test_runner(runner: Runner, pc: u32, redeemed_live_active: bool) -> PlaySim {
        let lenient = Lenient::new(&runner.scripts.defs);
        PlaySim {
            runner,
            lenient,
            save: None,
            instances: HashMap::new(),
            doors: HashMap::new(),
            placeables: HashMap::new(),
            door_sounds: None,
            placeable_driver: Default::default(),
            shown: HashMap::new(),
            requested: HashMap::new(),
            hands: HashMap::new(),
            injured: HashMap::new(),
            hit_points_read: 0,
            fight: None,
            pc,
            pc_instance: None,
            pc_tag: None,
            client: None,
            pc_animation: None,
            player_redraw: false,
            last_synced_pc: None,
            pending_pc_snap: None,
            pc_look: None,
            looks_seen: HashMap::new(),
            body_looks: HashMap::new(),
            door_timed: HashSet::new(),
            doors_need_snap: false,
            stale_scene_instances: Vec::new(),
            traps: HashSet::new(),
            use_client_key: None,
            stealth_shown: HashMap::new(),
            stealth_hidden: HashMap::new(),
            external_combat_companions: HashMap::new(),
            last_creature_pos: HashMap::new(),
            spawn_failed: HashSet::new(),
            suppress_module_load_scripts: false,
            redeemed_live_active,
            freelook_active: false,
            redeemed_good_buffs: 0,
            redeemed_good_buffs_by_id: HashMap::new(),
            pack_mounted: redeemed_live_active,
            phase_a_lights_module: None,
            ithorian_alert_blend: 0.0,
            ithorian_alert_active_applied: false,
            last_space_quest_dialog_owner: INVALID,
            last_arcade_rpg_ctx: None,
            sim_dt_us_rem: 0.0,
            placeable_dt_ms_rem: 0.0,
            telos: crate::telos_runtime::TelosOverhaulRuntime::new(),
            t3m4_holocall_pc_inst: None,
            damage_numbers: tsl_render::damage_numbers::DamageNumberPool::new(),
            bash_hit_seq: 0,
        }
    }

    pub fn new(game: &Path, save: Option<&Path>, module: &str, scene: &Scene, pc_instance: Option<usize>) -> Result<PlaySim, String> {
        PlaySim::new_with_client(game, save, module, scene, pc_instance, messages())
    }

    /// `new` with the client chosen by the caller (the process's `--client` for `new`; the tests choose it).
    pub fn new_with_client(game: &Path, save: Option<&Path>, module: &str, scene: &Scene, pc_instance: Option<usize>, client: bool) -> Result<PlaySim, String> {
        PlaySim::new_seeded(game, save, module, scene, pc_instance, client, play_seed())
    }

    /// `new_with_client` with the dice seed chosen by the caller (the process's `--seed` for `new_with_client`; the
    /// tests choose it): None keeps what the load left (0).
    pub fn new_seeded(game: &Path, save: Option<&Path>, module: &str, scene: &Scene, pc_instance: Option<usize>, client: bool, seed: Option<u32>) -> Result<PlaySim, String> {
        let classic = !Self::pack_mounted_for(scene);
        let server = match save {
            Some(save) => Server::load_save_with_classic(game, save, classic)?,
            None => Server::load_module_with_classic(game, module, classic)?,
        };
        PlaySim::with_server(game, server, save, scene, pc_instance, client, seed)
    }

    /// A new game's simulation: `module` from its templates with the player character the
    /// character file `bic` makes.
    pub fn new_game(game: &Path, module: &str, bic: &[u8], scene: &Scene, pc_instance: Option<usize>) -> Result<PlaySim, String> {
        let classic = !Self::pack_mounted_for(scene);
        let server = Server::new_game_with_classic(game, module, bic, 0, classic)?;
        PlaySim::with_server(game, server, None, scene, pc_instance, messages(), play_seed())
    }

    fn pack_mounted_for(scene: &Scene) -> bool {
        if CLASSIC_VANILLA_ONLY.load(Ordering::Relaxed) {
            return false;
        }
        let redeemed_live_active = Self::redeemed_mode_active_initial(scene);
        scene.vfx.source.as_ref().is_some_and(|s| s.anim_packs.is_some())
            || std::env::var_os("REDEMPTION_REDEEMED_PACK").is_some_and(|v| !v.is_empty())
            || redeemed_live_active
    }

    fn with_server(game: &Path, mut server: Server, save: Option<&Path>, scene: &Scene, pc_instance: Option<usize>, client: bool, seed: Option<u32>) -> Result<PlaySim, String> {
        // --seed: deterministic seed when explicitly provided; otherwise mirror vanilla KOTOR II's
        // `CClientExoApp::StartServices` `srand(GetTickCount())` with non-zero wall-clock entropy
        // so live playthroughs never replay identical RNG sequences (Entry #105).
        server.rand_seed = seed.unwrap_or_else(entropy_seed);
        let pack_mounted = Self::pack_mounted_for(scene);
        server.classic_vanilla_only = !pack_mounted;
        let defs = tsl_sim::script::definitions(game)?;
        let runner = Runner::new(server, defs);
        let lenient = Lenient::new(&runner.scripts.defs);
        let redeemed_live_active = if pack_mounted { Self::redeemed_mode_active_initial(scene) } else { false };
        // Expansion content (Phases A-D & Peragus Superboss) mounts whenever the pack is present,
        // independent of whether the player starts in Classic or Redeemed Action combat mode!
        let mut sim = PlaySim { runner, lenient, save: save.map(Path::to_path_buf), instances: HashMap::new(), doors: HashMap::new(), placeables: HashMap::new(), door_sounds: None, placeable_driver: Default::default(), shown: HashMap::new(), requested: HashMap::new(), hands: HashMap::new(), injured: HashMap::new(), hit_points_read: 0, fight: None, pc: INVALID, pc_instance, pc_tag: None, client: None, pc_animation: None, player_redraw: false, last_synced_pc: None, pending_pc_snap: None, pc_look: None, looks_seen: HashMap::new(), body_looks: HashMap::new(), door_timed: HashSet::new(), doors_need_snap: false, stale_scene_instances: Vec::new(), traps: HashSet::new(), use_client_key: None, stealth_shown: HashMap::new(), stealth_hidden: HashMap::new(), external_combat_companions: HashMap::new(), last_creature_pos: HashMap::new(), spawn_failed: HashSet::new(), suppress_module_load_scripts: false, redeemed_live_active, freelook_active: false, redeemed_good_buffs: 0, redeemed_good_buffs_by_id: HashMap::new(), pack_mounted, phase_a_lights_module: None, ithorian_alert_blend: 0.0, ithorian_alert_active_applied: false, last_space_quest_dialog_owner: INVALID, last_arcade_rpg_ctx: None, sim_dt_us_rem: 0.0, placeable_dt_ms_rem: 0.0, telos: crate::telos_runtime::TelosOverhaulRuntime::new(), t3m4_holocall_pc_inst: None, damage_numbers: tsl_render::damage_numbers::DamageNumberPool::new(), bash_hit_seq: 0 };
        if client {
            // The server's client updates from the load's first frame on (its 5/1 and 5/2 wait in the client's ring
            // for the load hold's first pump); the RenderClient with the viewer's area as its module's.
            sim.runner.enable_client_updates();
            let module = sim.runner.server.module.name.to_ascii_lowercase();
            sim.client = Some(ClientSide { rc: RenderClient::new(AreaInfo { module: module.clone() }), clock_us: 0, hold: true, frames: 0, bytes: 0 });
            println!("ui: client: messages: the simulation's client updates draw {module}'s creatures, doors and placeables (the render client); the scene's own load drew none of them");
        } else {
            sim.rematch(scene, pc_instance);
        }
        // --play: enable encounters BEFORE `run_load` (matching CSWSEncounter's constructor AddObject)
        // so module OnLoad / OnEnter scripts calling `SetEncounterActive` (e.g. Telos 204tel/209tel,
        // Onderon 504ond/506ond) and arrival spawns work on initial loads, save loads, and new games.
        sim.runner.enable_encounters();
        // Record dialogue GUI arrivals BEFORE `run_load` so `OnEnter` calls to
        // `SetLockOrientationInDialog` / `SetLockHeadFollowInDialog` (e.g. `107per`'s `a_106per_cut`
        // locking Atton toward the pilot console) and immediate entry conversations are preserved
        // on initial loads and save loads, matching module transitions (`server.rs`).
        sim.runner.server.dialogue.gui_feed = Some(Default::default());
        // Register custom dialogue NWScript hooks for the Telos party speeder (`pr_baodur_spdr`)
        // and Awakened Tank Golem / Kreia / Epiphany dialogues (`pr_tel_golem75`, `pr_tel_kreia_g`,
        // `pr_tel_kreia_m`, `pr_tel_epi1..3`) so player choices execute real scripts with zero Escape exploits!
        fn speeder_dlg_hook(r: &mut Runner, name: &str, _obj: u32) -> Option<Option<i32>> {
            tsl_render::player_speeder::eval_speeder_dialogue_script(r, name)
        }
        fn golem_dlg_hook(r: &mut Runner, name: &str, _obj: u32) -> Option<Option<i32>> {
            tsl_render::telos_tank_golem_narrative::run_golem_dialogue_script_vm(r, name)
        }
        sim.runner.server.dialogue.register_script_hook(speeder_dlg_hook);
        sim.runner.server.dialogue.register_script_hook(golem_dlg_hook);
        tsl_sim::load::run_load(&mut sim.runner, 0, &mut sim.lenient);
        sim.ensure_peragus_disturbance(scene);
        sim.ensure_phase_a();
        sim.sync_room_replacement_colliders(scene);
        sim.pc = sim.runner.server.party.controlled_creature();
        sim.retire_promoted_pc_instance(true);
        sim.pc_look = sim.creature_look_sig(sim.pc).map(|(app, body, head)| (sim.pc, app, body, head));
        // The followers walk: the client party's follow movement runs each frame
        // (tsl-sim's `ClientFollow`) and the server's quick walk takes the party's members along it.
        sim.runner.server.party.client_follow.on = true;
        // The subareas the player starts in, without events.
        sim.player_subareas(false);
        println!("scripts: {} creatures of the scene follow the simulation (the player's creature {:#x})", sim.instances.len(), sim.pc);
        Ok(sim)
    }

    /// Handles the case where `run_load` promoted a companion (e.g. Bao-Dur or Atton in a save
    /// written with `PT_IS_LEADER = 1`) to `controlled_creature()` AFTER `rematch` already paired
    /// that companion's `load_save_objects` scene instance into `self.instances`.
    ///
    /// Retires the previously-paired scene instance via `stale_scene_instances` so it is hidden
    /// on Frame 1 instead of being dropped on the floor as a frozen duplicate companion statue,
    /// triggers `player_redraw` to dress `pc_instance` as the real controlled companion, and
    /// optionally queues `pending_pc_snap` to that companion's saved coordinates so it does not
    /// spawn overlapping the Exile (`Mod_PlayerList[0]`).
    fn retire_promoted_pc_instance(&mut self, snap_to_sim_pos: bool) {
        let Some(dup_inst) = self.instances.remove(&self.pc) else {
            return;
        };
        if self.pc_instance != Some(dup_inst) {
            self.stale_scene_instances.push(dup_inst);
        }
        // Clear any stale stealth/weapon-hand state keyed on the promoted PC so the retired
        // instance leaves zero floating weapons or stale stealth cloak tracking behind.
        self.hands.remove(&self.pc);
        self.stealth_shown.remove(&self.pc);
        if let Some(hidden_children) = self.stealth_hidden.remove(&self.pc) {
            for child in hidden_children {
                if self.pc_instance != Some(child) {
                    self.stale_scene_instances.push(child);
                }
            }
        }
        self.player_redraw = true;
        if snap_to_sim_pos
            && self.pending_pc_snap.is_none()
            && let Some(c) = self.runner.creature_of(self.pc)
        {
            let p = Vec3::from(c.data.object.position());
            let o = c.data.object.orientation();
            let facing = if o[0] == 0.0 && o[1] == 0.0 {
                0.0
            } else {
                o[1].atan2(o[0])
            };
            self.pending_pc_snap = Some((p, facing));
        }
    }

    /// The save the simulation started from (the HUD reads its explored map).
    pub fn save_dir(&self) -> Option<&Path> {
        self.save.as_deref()
    }

    /// Returns `true` when Redeemed combat mode is initially active via explicit startup mode,
    /// mounted animation pack, or env var.
    fn redeemed_mode_active_initial(scene: &Scene) -> bool {
        match INITIAL_REDEEMED_LIVE.load(Ordering::Relaxed) {
            1 => return false,
            2 => return true,
            _ => {}
        }
        scene.vfx.source.as_ref().is_some_and(|s| s.anim_packs.is_some())
            || std::env::var_os("REDEMPTION_REDEEMED_PACK").is_some_and(|v| !v.is_empty())
    }

    /// Resolves the attacker's coarse weapon class for Door/Placeable bash audio & floating feedback.
    fn bash_weapon_class_for(&self, attacker: u32, is_ranged: bool) -> tsl_render::damage_numbers::kotor_adapter::BashWeaponClass {
        use tsl_render::damage_numbers::kotor_adapter::BashWeaponClass;
        let base_item = self
            .runner
            .creature_of(attacker)
            .and_then(|c| {
                c.data
                    .equipment
                    .iter()
                    .find(|(slot, _)| *slot == 0x10)
                    .map(|(_, it)| it.base_item)
            });
        let mat = base_item.map_or(0, |b| if tsl_audio::combat::is_lightsaber(b) { 1 } else { 2 });
        BashWeaponClass::from_base_item(base_item, mat, is_ranged)
    }

    /// Builds a [`tsl_world::breakable::Breakable`] snapshot for a Door or Placeable object in the
    /// active area (preserving `hardness`, `plot`, and `min_one_hp` clamp flags verbatim).
    pub(crate) fn breakable_snapshot(&self, id: u32) -> Option<tsl_world::breakable::Breakable> {
        let area = self.runner.server.area.as_ref()?;
        match area.objects.get(&ObjectId(id))? {
            Thing::Door(d) => Some(tsl_world::breakable::Breakable {
                kind: tsl_world::breakable::TYPE_DOOR,
                position: d.object.position(),
                area: d.object.area.0,
                plot: d.object.plot,
                hit_points: d.object.current_hp as i32,
                max_hit_points: d.object.max_hp as i32,
                bonus_hit_points: d.object.bonus_hp as i32,
                min_one_hp: d.object.min_one_hp,
                open_state: d.open_state,
                locked: d.locked,
                animation: d.object.animation,
                hardness: d.hardness,
                open_on_bash: false,
            }),
            Thing::Placeable(p) => Some(tsl_world::breakable::Breakable {
                kind: tsl_world::breakable::TYPE_PLACEABLE,
                position: p.object.position(),
                area: p.object.area.0,
                plot: p.object.plot,
                hit_points: p.object.current_hp as i32,
                max_hit_points: p.object.max_hp as i32,
                bonus_hit_points: p.object.bonus_hp as i32,
                min_one_hp: p.object.min_one_hp,
                open_state: p.open as u8,
                locked: p.locked,
                animation: p.object.animation,
                hardness: p.hardness,
                open_on_bash: p.has_inventory != 0 && p.is_body_bag == 0 && p.die_when_empty == 0,
            }),
            _ => None,
        }
    }

    /// Evaluates a Door/Placeable bash hit against [`tsl_world::breakable::Breakable`] (honoring
    /// `hardness`, `plot`, and `min_one_hp` clamps) and emits floating damage / `RESIST` feedback.
    pub fn record_breakable_bash(
        &mut self,
        attacker: u32,
        target: u32,
        raw_damage: i32,
        is_crit: bool,
        is_ranged: bool,
    ) -> Option<tsl_render::damage_numbers::kotor_adapter::BashFeedbackPlan> {
        use tsl_render::damage_numbers::kotor_adapter::{
            BashMaterial, bash_input_from_breakable, solve_bash_feedback,
        };
        let breakable = self.breakable_snapshot(target)?;
        let attacker_pos = self
            .position(attacker)
            .map(|v| v.to_array())
            .unwrap_or(breakable.position);
        let weapon = self.bash_weapon_class_for(attacker, is_ranged);
        let seq = self.bash_hit_seq;
        self.bash_hit_seq = self.bash_hit_seq.wrapping_add(1);
        let input = bash_input_from_breakable(
            attacker,
            attacker_pos,
            target,
            &breakable,
            None,
            raw_damage,
            is_crit,
            BashMaterial::Metal,
            weapon,
            seq,
        )?;
        solve_bash_feedback(&mut self.damage_numbers, &input)
    }

    /// Routes one Classic `tsl-net` [`tsl_net::update::Attack`] into [`PlaySim::damage_numbers`]:
    /// - Door / Placeable targets route through [`Self::record_breakable_bash`] (`Breakable::min_one_hp` clamp).
    /// - Creature targets (when `!suppress_creature_fx`) route through `ingest_classic_net_attack`.
    pub fn record_classic_attack(
        &mut self,
        attacker: u32,
        attack: &tsl_net::update::Attack,
        suppress_creature_fx: bool,
    ) -> Option<u64> {
        let tid = attack.target.server().raw();
        let target_is_object = matches!(
            self.runner.server.area.as_ref().and_then(|a| a.objects.get(&ObjectId(tid))),
            Some(Thing::Door(_) | Thing::Placeable(_))
        );
        if target_is_object {
            // Only actual landed hits (1=hit, 2=crit, 3=auto, 5=special hit) trigger breakable
            // bash damage / hardness-resist callouts; misses (4/6) and 0-result entries stay silent.
            if !matches!(attack.b5c, 1 | 2 | 3 | 5) {
                return None;
            }
            let hardness = self.breakable_snapshot(tid).map_or(0, |b| i32::from(b.hardness));
            let dmg = i32::from(attack.damage);
            // `tsl-combat` already applied object hardness before writing `attack.damage`:
            // reconstruct `raw_damage` so `solve_bash_feedback` emits exact post-hardness damage
            // on penetrating hits and `RESIST` when `attack.damage == 0`.
            let raw_damage = if dmg > 0 { dmg.saturating_add(hardness) } else { 0 };
            let is_crit = attack.b5c == 2;
            let is_ranged = attack.b40 != 0;
            return self
                .record_breakable_bash(attacker, tid, raw_damage, is_crit, is_ranged)
                .and_then(|plan| plan.spawned_number_id);
        }
        if suppress_creature_fx {
            return None;
        }
        let target_pos = self
            .runner
            .server
            .area
            .as_ref()
            .and_then(|a| a.creature(ObjectId(tid)))
            .map(|c| c.data.object.position())?;
        let target_is_player = tid == self.pc || self.runner.server.party.creatures.contains(&tid);
        tsl_render::damage_numbers::kotor_adapter::ingest_classic_net_attack(
            &mut self.damage_numbers,
            attacker,
            attack,
            target_pos,
            target_is_player,
        )
    }

    /// Ensures Superboss #1 (`pr_106_boss`) and its custom in-memory dialogue are wired whenever
    /// Peragus Hangar (`106per`) loads (fresh module, save load, or module transition).
    fn ensure_peragus_disturbance(&mut self, _scene: &Scene) {
        if !tsl_sim::disturbances::is_peragus_hangar(&self.runner) {
            return;
        }
        if self.pack_mounted {
            if let Some(id) = tsl_sim::disturbances::ensure_peragus_hangar_superboss(&mut self.runner) {
                println!("disturbances: Peragus Hangar superboss pr_106_boss active ({id:#x})");
            }
        } else if tsl_sim::disturbances::find_peragus_boss(&self.runner).is_some() {
            tsl_sim::disturbances::register_peragus_dialogue(&mut self.runner);
        }
    }

    /// Ensures Expansion Phase A + Phase B content (HoloNet News Network, Nar Shaddaa Center Ring
    /// Bazaar + Pickpocket, Galactic Unarmed Circuit, Docks Black Market & GenoHaradan, Onderon
    /// Washed-Up Musician, and Space Piracy IGBC Conspiracy) is active when the expansion pack is mounted.
    pub(crate) fn ensure_phase_a(&mut self) {
        tsl_sim::undivided::ensure_module_hooks(&mut self.runner);
        if !self.pack_mounted {
            return;
        }
        let pc_id = {
            let ctrl = self.runner.server.party.controlled_creature();
            if ctrl != INVALID && self.runner.creature_of(ctrl).is_some() {
                ctrl
            } else if self.pc != INVALID && self.runner.creature_of(self.pc).is_some() {
                self.pc
            } else {
                self.runner.server.party.creatures.first().copied().unwrap_or(INVALID)
            }
        };
        let before_pc_pos = (pc_id != INVALID).then(|| self.position(pc_id)).flatten();
        let na = tsl_sim::phase_a::ensure_module_spawns(&mut self.runner);
        let nb = tsl_sim::phase_b::ensure_module_spawns(&mut self.runner);
        let nc = tsl_sim::phase_c::ensure_module_spawns(&mut self.runner);
        let nd = tsl_sim::phase_d::ensure_module_spawns(&mut self.runner);
        let nt = tsl_sim::telos_ambush::ensure_module_hooks(&mut self.runner);
        if pc_id != INVALID
            && let Some(before) = before_pc_pos
            && let Some(after) = self.position(pc_id)
            && before.distance(after) > 0.25
        {
            let facing = self
                .runner
                .creature_of(pc_id)
                .map(|c| {
                    let o = c.data.object.orientation();
                    if o[0] == 0.0 && o[1] == 0.0 { 0.0 } else { o[1].atan2(o[0]) }
                })
                .unwrap_or(0.0);
            self.pending_pc_snap = Some((after, facing));
            self.last_synced_pc = Some((self.runner.server.module.name.clone(), pc_id, before));
        }
        if na > 0 || nb > 0 || nc > 0 || nd > 0 || nt > 0 {
            let m = tsl_sim::phase_a::active_module_lower(&self.runner);
            println!("expansion: spawned {na} Phase A + {nb} Phase B + {nc} Phase C + {nd} Phase D + {nt} Telos Ambush entities in {m}");
        }
        self.ensure_space_quests();
    }

    /// Installs non-saved synthetic walkmesh colliders from `pack/env_models.toml`
    /// `[[room_replacements]]` (`colliders = [...]`) into `server.area` so the player, party,
    /// and NPCs physically collide with added architectural planters, tree trunks, cubicles, and props.
    pub fn sync_room_replacement_colliders(&mut self, scene: &Scene) {
        let Some(area) = self.runner.server.area.as_mut() else {
            return;
        };
        let boxes = tsl_render::env_overhaul::load_room_replacement_colliders_for_scene(scene);
        area.set_extra_colliders(&boxes);
    }

    /// Applies any one-shot PC relocation queued by `ensure_phase_a()` save migration (e.g.
    /// `000020 - Game19` legacy ring rescue) directly onto `play.player` + `scene` BEFORE Frame 1
    /// `sync_player` runs, returning the snapped `(pos, facing)` so `PlayInput::synced` stays aligned.
    pub fn apply_pending_pc_snap(&mut self, scene: &mut Scene, play: &mut Play) -> Option<(Vec3, f32)> {
        let (snap_pos, snap_facing) = self.pending_pc_snap.take()?;
        play.player.pos = snap_pos;
        play.player.facing = snap_facing;
        play.player.bumps.clear();
        play.route = None;
        play.route_detour = None;
        play.motion.server_move = None;
        play.motion.drive.reset();
        play.motion.control.reset_drive_acceleration();
        play.motion.player = tsl_render::motion::Mover {
            last: Some(snap_pos),
            facing: glam::Vec2::from_angle(snap_facing),
        };
        if let Some(inst) = play.instance {
            scene.set_transform(inst, snap_pos, snap_facing - std::f32::consts::FRAC_PI_2);
            scene.set_mover(inst, play.motion.player);
        }
        let pc_id = if self.pc != INVALID {
            self.pc
        } else {
            self.runner.server.party.controlled_creature()
        };
        self.last_synced_pc = Some((self.runner.server.module.name.clone(), pc_id, snap_pos));
        Some((snap_pos, snap_facing))
    }

    /// Initializes persistent `space_quests` globals (`PR_SPC_UMBILICAL`, `PR_SPC_END_0..8`),
    /// discovers regional Space Mission contracts for the loaded module, and syncs live umbilical
    /// and Force Sight context to `phase_d_arcade`.
    fn ensure_space_quests(&mut self) {
        tsl_render::space_quests::ensure_quest_globals(&mut self.runner);
        self.last_space_quest_dialog_owner = INVALID;
        let module = tsl_sim::phase_a::active_module_lower(&self.runner);
        let newly = tsl_render::space_quests::discover_for_module_and_npc(&mut self.runner, &module, None);
        for m in newly {
            let spec = tsl_render::space_quests::mission_quest_spec(m);
            println!(
                "space_quests: discovered {:?} in {} (origin: {} - {})",
                m, module, spec.questgiver_name, spec.unique_objective_title
            );
        }
        // If TSF Ambush was already accepted/triggered in an older save, ensure the Flexible Boarding Umbilical is armed.
        if tsl_sim::telos_ambush::get_global(&self.runner, tsl_sim::telos_ambush::GLOBAL_TSF_AMBUSH) != 0
            && !tsl_render::space_quests::has_umbilical_installed(&self.runner)
        {
            tsl_render::space_quests::install_umbilical(&mut self.runner);
        }
        // Assume HK-47 is assembled in post-Peragus expansion saves so BOTH Bao-Dur (dorsal) and
        // HK-47 (ventral) turrets + AI HK-47 voice lines operate out of the box.
        if !matches!(
            module.as_str(),
            "001ebo" | "101per" | "102per" | "103per" | "104per" | "105per" | "106per" | "107per"
        ) {
            self.ensure_hk47_turret_ready();
        }
        self.sync_space_quest_context();
    }

    /// Marks HK-47 assembled (`000_HK_Alive`) so `tsl_sim::phase_d::is_hk47_assembled` and
    /// `current_space_loadout().hk47_assembled` are `true` (enabling BOTH dorsal & ventral turrets).
    pub fn ensure_hk47_turret_ready(&mut self) {
        if tsl_sim::phase_d::is_hk47_assembled(&self.runner) {
            return;
        }
        let key = b"000_HK_Alive";
        if tsl_nwscript::commands::globals::find(&self.runner.server.globals, key).is_none() {
            let _ = tsl_nwscript::commands::globals::add(
                &mut self.runner.server.globals,
                key,
                tsl_nwscript::commands::globals::KIND_BOOLEAN,
            );
        }
        tsl_nwscript::commands::globals::set_value_boolean(&mut self.runner.server.globals, key, 1);
    }

    /// Opens KOTOR II's native vanilla `partyselect_p.gui` (`gui_party::PartySelection`) so the
    /// player selects their 2 boarding companions before launching a boarding-capable space sortie.
    #[allow(dead_code)]
    pub fn open_vanilla_boarding_party_select(
        &mut self,
        mission: tsl_sim::phase_d::StarfighterMission,
    ) -> bool {
        self.ensure_hk47_turret_ready();
        self.sync_space_quest_context();
        let exit_script = format!(
            "{}{}",
            crate::gui_party::SPACE_BOARDING_PARTY_PREFIX,
            crate::gui_party::space_mission_cli_slug(mission)
        );
        self.runner
            .server
            .client_party_selections
            .push(tsl_sim::galaxy::PartySelectionOpen {
                exit_script,
                forced: [-1, -1],
                can_cancel: true,
            });
        true
    }

    /// Pushes live RPG `(umbilical_installed, has_force_sight)` state into `space_quests` so any
    /// space sortie launched from the Ebon Hawk Flight Deck, Galaxy Map, or questgiver sees the
    /// exact campaign state.
    pub fn sync_space_quest_context(&mut self) {
        let ctx = (
            tsl_render::space_quests::has_umbilical_installed(&self.runner),
            tsl_sim::disturbances::has_force_sight(&self.runner),
        );
        if self.last_arcade_rpg_ctx != Some(ctx) {
            tsl_render::space_quests::set_arcade_rpg_context(ctx.0, ctx.1);
            self.last_arcade_rpg_ctx = Some(ctx);
        }
    }

    /// Per-frame RPG <-> Space Quest bridge:
    /// 1. Drains completed arcade `BoardingResult` / `EndingDialogueOutcome` resolutions into `GLOBALVARS.res`.
    /// 2. Detects active KOTOR II NPC questgiver dialogues (`pr_pir_varek`, `mandalore`, `vogga`, `g0t0`,
    ///    `t3m4`, `tienn_tubb`, etc.) to discover their exact mission and grant the Flexible Boarding Umbilical.
    /// 3. Keeps live `(umbilical, force_sight)` arcade context synchronized.
    fn poll_space_quests(&mut self) {
        let applied = tsl_render::space_quests::drain_pending_rpg_resolutions(&mut self.runner);
        if applied > 0 {
            let econ = tsl_sim::phase_d::galactic_economy(&self.runner);
            println!(
                "space_quests: persisted {applied} post-sortie resolution(s) (Rep Stability {}%, Dominant: {})",
                econ.republic_stability,
                econ.dominant_faction().short_label()
            );
        }

        let owner = self.runner.server.dialogue.gui_owner;
        if owner == 0 || owner == INVALID {
            self.last_space_quest_dialog_owner = INVALID;
        } else if owner != self.last_space_quest_dialog_owner {
            self.last_space_quest_dialog_owner = owner;
            let module = tsl_sim::phase_a::active_module_lower(&self.runner);
            let npc_tag = tsl_sim::dialogue::tag_of(&self.runner, owner)
                .map(|t| String::from_utf8_lossy(&t).trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty());
            let dlg_resref = self
                .runner
                .server
                .dialogue
                .owned(owner)
                .map(|d| d.resref.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty());
            if let Some(tag) = npc_tag.as_deref().or(dlg_resref.as_deref()) {
                let _ = self.trigger_npc_space_quest_hook(&module, tag);
            }
        }
        self.sync_space_quest_context();
    }

    /// Runs exact `(module, npc_tag)` questgiver discovery + Varek free umbilical installation.
    pub fn trigger_npc_space_quest_hook(
        &mut self,
        module: &str,
        npc_tag: &str,
    ) -> Vec<tsl_sim::phase_d::StarfighterMission> {
        let _ = tsl_sim::phase_d::handle_companion_space_intro(&mut self.runner, npc_tag);
        let had_umb = tsl_render::space_quests::has_umbilical_installed(&self.runner);
        let newly = tsl_render::space_quests::discover_for_module_and_npc(
            &mut self.runner,
            module,
            Some(npc_tag),
        );
        let now_umb = tsl_render::space_quests::has_umbilical_installed(&self.runner);
        if !had_umb && now_umb {
            println!("space_quests: Flexible Boarding Umbilical installed via {npc_tag} in {module} (PR_SPC_UMBILICAL=1)");
        }
        for &m in &newly {
            let spec = tsl_render::space_quests::mission_quest_spec(m);
            println!(
                "space_quests: NPC {npc_tag} ({module}) unlocked {:?} -- {}",
                m, spec.unique_objective_title
            );
        }
        self.sync_space_quest_context();
        newly
    }

    /// Alternate Nar Shaddaa (`301NAR`) Flexible Boarding Umbilical purchase via Tienn Tubb (`750 CR`).
    #[allow(dead_code)]
    pub fn try_purchase_tienn_umbilical(&mut self) -> Result<(), &'static str> {
        let res = tsl_render::space_quests::purchase_umbilical_from_tienn(&mut self.runner);
        if res.is_ok() {
            self.sync_space_quest_context();
        }
        res
    }

    /// Registers a mission's post-sortie multi-beat Questgiver Ending Dialogue as a native KOTOR II
    /// `.dlg` (`pr_sq_end_<idx>`) inside `runner.server.dialogue` via `gui_dialog::build_space_quest_ending_dlg`.
    #[allow(dead_code)]
    pub fn register_space_quest_ending_dlg(
        &mut self,
        mission: tsl_sim::phase_d::StarfighterMission,
        sortie: &tsl_render::space_combat::SortieOutcomeSummary,
        boarding: Option<&tsl_render::space_boarding::BoardingResult>,
    ) -> String {
        let state = tsl_render::space_quests::ending_dialogue_for(mission, sortie, boarding);
        let dlg = crate::gui_dialog::build_space_quest_ending_dlg(&state);
        let resref = format!("pr_sq_end_{}", tsl_render::space_quests::mission_index(mission));
        self.runner.server.dialogue.register_custom_dlg(&resref, dlg);
        resref
    }

    /// Starts a genuine multi-beat native KOTOR II conversation (`ActionStartConversation`) with the
    /// mission's questgiver in the active area (or holocomm fallback via PC) using `pr_sq_end_<idx>`.
    #[allow(dead_code)]
    pub fn start_space_quest_ending_conversation(
        &mut self,
        mission: tsl_sim::phase_d::StarfighterMission,
        sortie: &tsl_render::space_combat::SortieOutcomeSummary,
        boarding: Option<&tsl_render::space_boarding::BoardingResult>,
    ) -> bool {
        use tsl_nwscript::vm::Value;
        let resref = self.register_space_quest_ending_dlg(mission, sortie, boarding);
        let Some(pc) = tsl_sim::disturbances::exile_pc(&self.runner) else {
            return false;
        };
        let spec = tsl_render::space_quests::mission_quest_spec(mission);
        let owner = self
            .runner
            .server
            .area
            .as_ref()
            .and_then(|area| {
                area.list.iter().find_map(|&oid| {
                    let tag = area.get(oid)?.object().tag.as_slice();
                    tag.eq_ignore_ascii_case(spec.questgiver_tag.as_bytes()).then_some(oid.0)
                })
            })
            .unwrap_or(pc);
        let mut args = vec![
            Value::Object(pc),
            Value::String(resref),
            Value::Int(0),
            Value::Int(0),
            Value::Int(0),
        ];
        args.extend((0..6).map(|_| Value::String(String::new())));
        args.extend([Value::Int(0), Value::Int(-1), Value::Int(-1), Value::Int(0)]);
        self.runner.server.state_mut(owner).commandable = true;
        let _ = self
            .runner
            .engine_call("ActionStartConversation", &args, owner);
        self.runner.server.dialogue.gui_state != 0
            || self
                .runner
                .server
                .state(owner)
                .is_some_and(|s| s.actions.nodes.iter().any(|n| n.kind == 0x26))
    }

    /// Injects warm atmospheric Phase A + Phase B + Phase C dynamic point lights once per module.
    fn sync_phase_a_lights(&mut self, scene: &mut Scene) {
        if !self.pack_mounted {
            return;
        }
        let module = tsl_sim::phase_a::active_module_lower(&self.runner);
        if self.phase_a_lights_module.as_deref() == Some(module.as_str()) {
            return;
        }
        let mut lights = tsl_sim::phase_a::module_lights(&module);
        lights.extend(tsl_sim::phase_b::module_lights(&module));
        lights.extend(tsl_sim::phase_c::module_lights(&module));
        lights.extend(tsl_sim::phase_d::module_lights(&module));
        lights.extend(tsl_sim::telos_ambush::module_lights(&module));
        for l in &lights {
            let col = Vec3::from(l.colour);
            scene.lights.push(tsl_render::scene::Light {
                position: Vec3::from(l.position),
                colour: col,
                plain: col,
                radius: l.radius,
                ambient_only: false,
                lights_objects: true,
                affect_dynamic: true,
                dynamic_type: true,
                shadow: false,
                dyn_type: 1,
                priority: 5,
                fading: false,
                shadow_radius: 0.0,
                vertical: 0.0,
                owner: usize::MAX,
                node: None,
                base: (col, l.radius, 1.0),
                ..Default::default()
            });
        }
        if !lights.is_empty() {
            println!("phase_a: injected {} atmospheric point lights for {module}", lights.len());
        }
        self.phase_a_lights_module = Some(module);
    }

    /// Drives the `204tel` Ithorian Compound recessed Star Wars color-changing lights (`204telf`
    /// `mesh52`/`mesh48` and `204tele` `mesh41`/`mesh35`) plus all Ithorian Compound room lights:
    /// shifts smoothly to pulsing crimson emergency RED during the Czerka mercenary attack
    /// (`203TEL_Czerka_Attack == 1 && 204TEL_Mercs_Dead < 3`) and restores calm sanctuary cyan-white
    /// automatically the moment Chodo Habat is saved!
    fn sync_204tel_ithorian_emergency_lights(&mut self, scene: &mut Scene, dt: f32) {
        if !scene.area_module.eq_ignore_ascii_case("204tel") {
            return;
        }
        let want_alert = tsl_sim::ithorian_attack::is_ithorian_attack_active(&self.runner);
        if want_alert && !self.ithorian_alert_active_applied && scene.time < 0.35 {
            // Entering 204tel while the attack is already underway: begin directly in red alert!
            self.ithorian_alert_blend = 1.0;
        } else {
            let target = if want_alert { 1.0f32 } else { 0.0f32 };
            let step = (dt.clamp(0.0, 0.25) * 0.85).max(0.0);
            if self.ithorian_alert_blend < target {
                self.ithorian_alert_blend = (self.ithorian_alert_blend + step).min(target);
            } else if self.ithorian_alert_blend > target {
                self.ithorian_alert_blend = (self.ithorian_alert_blend - step).max(target);
            }
        }

        let blend = self.ithorian_alert_blend;
        let is_ith_light_strip = |inst_model: &str, node_name: &str| -> bool {
            (inst_model.eq_ignore_ascii_case("204telf")
                && (node_name.eq_ignore_ascii_case("mesh52") || node_name.eq_ignore_ascii_case("mesh48")))
                || (inst_model.eq_ignore_ascii_case("204tele")
                    && (node_name.eq_ignore_ascii_case("mesh41") || node_name.eq_ignore_ascii_case("mesh35")))
        };
        let is_ith_room = |inst_model: &str| -> bool {
            inst_model.eq_ignore_ascii_case("204telf") || inst_model.eq_ignore_ascii_case("204tele")
        };

        if blend > 0.001 {
            self.ithorian_alert_active_applied = true;
            let wave = 0.5 + 0.5 * (scene.time * std::f32::consts::TAU * 1.15).sin();
            let light_pulse = 0.68 + 0.62 * wave;
            let strip_boost = 1.60 + 2.20 * wave;
            let normal_strip = Vec3::new(0.86, 0.98, 0.98);
            let red_strip = Vec3::new(1.0, 0.05, 0.03);
            let strip_col = normal_strip.lerp(red_strip, blend);
            let boost = 1.0 + (strip_boost - 1.0) * blend;

            for item in &mut scene.items {
                let Some(inst) = scene.instances.get(item.instance) else { continue };
                if is_ith_light_strip(&inst.model.name, &item.name) {
                    item.material.self_illum = strip_col;
                    item.material.diffuse = strip_col;
                    item.material.neon_emissive_boost = boost;
                }
            }
            let red_light = Vec3::new(1.0, 0.09, 0.05) * light_pulse;
            for light in &mut scene.lights {
                let Some(inst) = scene.instances.get(light.owner) else { continue };
                if is_ith_room(&inst.model.name) {
                    let c = light.base.0.lerp(red_light, blend);
                    light.plain = c;
                    light.colour = c * light.base.2;
                }
            }
        } else if self.ithorian_alert_active_applied {
            for item in &mut scene.items {
                let Some(inst) = scene.instances.get(item.instance) else { continue };
                if is_ith_light_strip(&inst.model.name, &item.name) {
                    item.material.self_illum = Vec3::ONE;
                    item.material.diffuse = Vec3::ONE;
                    item.material.neon_emissive_boost = 1.0;
                }
            }
            for light in &mut scene.lights {
                let Some(inst) = scene.instances.get(light.owner) else { continue };
                if is_ith_room(&inst.model.name) {
                    light.plain = light.base.0;
                    light.colour = light.base.0 * light.base.2;
                }
            }
            self.ithorian_alert_active_applied = false;
        }
    }

    /// Updates the set of party companions currently owned by an external real-time combat
    /// controller, keeping their `tsl-sim` server positions and orientations synchronized so
    /// triggers, follow handoffs, and saves see their exact live locations without rubber-banding.
    /// When a companion leaves external combat control, resets its stale `ClientFollow` trail slot
    /// and re-queues `ActionFollowLeader` (`0x3d`) if not in Solo Mode/dialog so follow resumes
    /// immediately.
    pub fn set_external_companions(&mut self, overrides: &[(u32, Vec3, f32)]) {
        let prev: Vec<u32> = self.external_combat_companions.keys().copied().collect();
        self.external_combat_companions.clear();
        for &(sim_id, pos, facing) in overrides {
            if sim_id == INVALID || sim_id == self.pc || !pos.is_finite() || !facing.is_finite() {
                continue;
            }
            // Never hand a downed/dead party member to external combat control — keep them lying
            // cleanly in their `dead` animation instead of standing up to fight!
            let downed = self.runner.dead_or_dying(sim_id)
                || self
                    .runner
                    .creature_of(sim_id)
                    .is_none_or(|c| c.data.object.current_hit_points() <= 0 || c.data.effect_fields.ai_state == 0);
            if downed {
                continue;
            }
            self.external_combat_companions.insert(sim_id, (pos, facing));
        }
        self.runner.server.party.client_follow.external_combat = self.external_combat_companions.keys().copied().collect();
        self.apply_external_companion_poses();
        let solo = self.runner.server.party.table.as_ref().is_some_and(|t| t.solo_mode);
        let in_dialog = self.runner.server.dialogue.gui_state != 0
            || (self.runner.server.dialogue.gui_owner != 0 && self.runner.server.dialogue.gui_owner != INVALID);
        for cid in prev {
            if self.external_combat_companions.contains_key(&cid) {
                continue;
            }
            if let Some(pos) = self.runner.thing(cid).map(|t| t.object().position()) {
                self.runner.server.party.client_follow.reset_follower_slot(cid, pos);
            }
            if !solo
                && !in_dialog
                && self.runner.creature_of(cid).is_some()
                && !self.runner.dead_or_dying(cid)
                && self.runner.commandable(cid)
                && !self
                    .runner
                    .server
                    .state(cid)
                    .is_some_and(|s| s.actions.has(tsl_nwscript::commands::actions::kind::FOLLOW_LEADER))
            {
                self.runner.queue_mut(cid).add(
                    tsl_nwscript::commands::actions::kind::FOLLOW_LEADER,
                    tsl_nwscript::commands::actions::GROUP_NEW,
                    Vec::new(),
                );
            }
        }
    }

    fn apply_external_companion_poses(&mut self) {
        if self.external_combat_companions.is_empty() {
            return;
        }
        let entries: Vec<(u32, Vec3, f32)> = self
            .external_combat_companions
            .iter()
            .map(|(&id, &(p, y))| (id, p, y))
            .collect();
        for (sim_id, pos, facing) in entries {
            self.runner.set_position(sim_id, pos.to_array());
            if let Some(t) = self.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(sim_id))) {
                t.object_mut().set_orientation([facing.cos(), facing.sin(), 0.0].map(f32::to_bits));
            }
        }
    }

    /// Updates the active save directory after a save succeeds so subsequent module revisits
    /// and map lookups read from the freshly written save folder.
    pub fn set_save_dir(&mut self, dir: &Path) {
        self.save = Some(dir.to_path_buf());
        self.runner.server.save_dir = Some(dir.to_path_buf());
    }

    /// Bootstraps a real 3-member KOTOR II simulation party (Jedi Exile + Atton + Handmaiden) when
    /// launching a raw module directly via `--play --scripts --redeemed-pack` without `--save` or `--bic`.
    /// Fixes `sim.pc == INVALID`, activates live minimap fog-of-war discovery, enables Equipment/Inventory
    /// screens with real gear, and spawns Atton & Handmaiden in formation behind the Exile.
    pub fn bootstrap_redeemed_party(&mut self, scene: &mut Scene, pos: Vec3, facing: f32) {
        if self.pc != INVALID {
            return;
        }
        let resref16 = |s: &str| -> [u8; 16] {
            let mut buf = [0u8; 16];
            let bytes = s.as_bytes();
            let n = bytes.len().min(16);
            buf[..n].copy_from_slice(&bytes[..n]);
            buf
        };
        let load_item = |s: &mut Server, template: &str| -> Option<tsl_world::Item> {
            let id = s.ids.allocate(false);
            let mut item = tsl_world::Item::new(id);
            let name = resref16(template);
            let (loaded, _made) = tsl_world::git::load_item_template(&mut item, &name, &mut s.ids, &s.resman, &tsl_world::NoTalk, &s.rules);
            if loaded { Some(item) } else { None }
        };

        let appearance_row = self
            .runner
            .server
            .resman
            .read("appearance", tsl_formats::ResType(2017))
            .ok()
            .flatten()
            .and_then(|b| tsl_formats::twoda::TwoDA::parse(&b).ok())
            .and_then(|t| (0..t.rows()).find(|&row| t.get(row, "label").is_some_and(|l| l.eq_ignore_ascii_case("P_MAL_A_MED_01"))))
            .unwrap_or(136) as u16;

        let pc_id = self.runner.server.ids.allocate(false);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.object.tag = b"PLAYER".to_vec();
        pc.object.set_position(pos.to_array().map(f32::to_bits), false);
        pc.object.set_orientation([facing.cos(), facing.sin(), 0.0].map(f32::to_bits));
        pc.object.max_hp = 300;
        pc.object.current_hp = 300;
        pc.current_hit_points_read = 300;
        pc.object.portrait = resref16("po_pmha01");
        pc.stats.portrait = resref16("po_pmha01");
        pc.stats.first_name = tsl_world::loc::Loc { strref: u32::MAX, strings: vec![(0, b"Exile".to_vec())], fetched: false };
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.stats.faction = 0; // Player faction 0 (CFactionManager::GetFaction)
        pc.stats.race = 6; // Human
        pc.stats.gender = 0;
        pc.stats.good_evil = 50;
        pc.stats.base_alignment = 50;
        pc.stats.appearance_type = appearance_row;
        pc.appearance.appearance_type = appearance_row;
        pc.stats.head = 1;
        pc.stats.duplicating_head = 0xff;
        pc.stats.force_points = 300;
        pc.stats.rules.current_force_points = 300;
        pc.stats.experience = 200_000;
        // CreatureStats::abilities uses GFF order: [STR, DEX, INT, WIS, CON, CHA].
        pc.stats.abilities = [24, 22, 16, 24, 20, 18];
        // RulesStats::ability_modifiers uses tsl-rules Ability order: [STR, DEX, CON, INT, WIS, CHA].
        pc.stats.rules.ability_modifiers = [7, 6, 5, 3, 7, 4];
        pc.stats.rules.class_count = 1;
        pc.stats.rules.classes[0].class = 3; // Jedi Guardian (3; Consular is 4, Sentinel is 5)
        pc.stats.rules.classes[0].level = 20;
        pc.stats.rules.classes[0].known[0] = vec![
            0x1a, // Force Wave
            0x19, // Force Storm
            0x25, // Master Speed
            0x24, // Master Valor
            0x1c, // Improved Heal
            0x2c, // Stasis Field
            0x1f, // Insanity
            0x20, // Force Kill
        ];
        pc.stats.rules.level_stats = (0..20)
            .map(|_| tsl_world::stats::LevelStats { hit_die: 10, class: 3, force: 8, ..Default::default() })
            .collect();
        pc.stats.rules.skill_ranks = vec![12; 8];
        // Authentic KOTOR II Lv20 Jedi Guardian feats & lightsaber/Force forms.
        pc.stats.rules.feats = vec![
            0x03, // Two-Weapon Fighting
            0x08, // Critical Strike
            0x0b, // Flurry
            0x1c, // Power Attack
            0x24, // Weapon Focus: Lightsaber
            0x2f, // Weapon Proficiency: Lightsaber
            0x32, // Weapon Specialization: Lightsaber
            0x37, // Jedi Defense
            0x5d, // Armor Proficiency: Light
            0x65, // Force Jump I
            0x66, // Force Jump II
            0x67, // Force Jump III
            0x102, // Form I: Shii-Cho
            0x103, // Form II: Makashi
            0x104, // Form III: Soresu
            0x105, // Form IV: Ataru
            0x106, // Form V: Shien / Djem So
            0x108, // Form VII: Juyo
            0x109, // Force Channel
            0xf9,  // Handmaiden's Battle Precognition (WIS mod -> Defense/AC in robes)
        ];
        pc.party_member = 1;
        pc.commandable = 1;

        if let Some(mut robe) = load_item(&mut self.runner.server, "a_robe_04") {
            robe.body_variation = 9;
            robe.texture_variation = 1;
            pc.equipment.push((tsl_render::dress::SLOT_BODY, robe));
        }
        if let Some(saber) = load_item(&mut self.runner.server, "g_w_lghtsbr01") {
            pc.equipment.push((0x10, saber));
        }

        // Starter party inventory so Equipment & Inventory menus have real swappable gear.
        for (tpl, stack) in [("a_robe_09", 1u32), ("g_w_lghtsbr03", 1), ("g_i_medeqpmnt01", 5), ("u_l_crys_01", 1)] {
            if let Some(mut item) = load_item(&mut self.runner.server, tpl) {
                item.stack_size = stack;
                self.runner.server.party.items.push(item);
            }
        }

        if let Ok(mut table) = tsl_sim::server::new_game_party_table(&self.runner.server.resman, &pc) {
            table.solo_mode = false;
            table.xp_pool = 200_000;
            table.controlled_npc = -1;
            self.runner.server.party.table = Some(table);
        }
        self.runner.server.party.creatures.push(pc_id.0);
        self.runner.server.party.npcs.push(-1);
        self.runner.server.party.controlled = Some(pc_id.0);
        self.runner.server.register_creature(pc, None);
        // Ensure Exile is registered in `server.ai` at party AI level 4 so actions, perception,
        // and party follow updates tick cleanly on every frame.
        if !self.runner.server.ai.levels.contains_key(&pc_id.0) {
            self.runner.server.ai.add(pc_id.0, 4);
        } else {
            self.runner.server.ai.set_level(pc_id.0, 4);
        }
        self.runner.server.state_mut(pc_id.0).commandable = true;
        // Put Exile into client_slots[0] BEFORE adding companions so Exile is the client leader
        // and companions take follower slots 1 & 2 with ActionFollowLeader (0x3d).
        self.runner.server.party.client_slots.clear();
        self.runner.client_add(pc_id.0);
        self.runner.server.party.client_ready = true;
        self.runner.server.party.client_follow.on = true;
        self.runner.server.party.client_follow.image = None;
        self.runner.server.party.client_follow.last = None;
        self.runner.server.globals.set(b"G_PC_LEVEL", tsl_nwscript::commands::globals::Kind::Number, 20);
        self.runner.server.globals.set(b"G_PC_Align_Val", tsl_nwscript::commands::globals::Kind::Number, 65);
        // Ensure Ebon Hawk knows it is docked on Dantooine (`5 = 601DAN`) when unset so boarding & leaving
        // `003ebo` via the exit ramp ALWAYS opens Party Selection and returns cleanly to Dantooine!
        if self.runner.server.globals.get(b"003EBO_RETURN_DEST", tsl_nwscript::commands::globals::Kind::Number) == 0 {
            self.runner.server.globals.set(b"003EBO_RETURN_DEST", tsl_nwscript::commands::globals::Kind::Number, 5);
        }
        if self.runner.server.globals.get(b"003EBO_BACKGROUND", tsl_nwscript::commands::globals::Kind::Number) == 0 {
            self.runner.server.globals.set(b"003EBO_BACKGROUND", tsl_nwscript::commands::globals::Kind::Number, 5);
        }
        self.pc = pc_id.0;
        if let Some(inst_idx) = self.pc_instance
            && let Some(inst) = scene.instances.get_mut(inst_idx)
        {
            inst.placed.object = Some(pc_id);
        }

        // Spawn Atton (NPC 0: p_atton) and Handmaiden (NPC 4: p_handmaiden) in formation behind Exile!
        let fwd = Vec3::new(facing.cos(), facing.sin(), 0.0);
        let right = Vec3::new(facing.sin(), -facing.cos(), 0.0);
        let dir = [fwd.x, fwd.y, 0.0];
        let companions: [(i32, &str, Vec3, u32); 2] = [
            (0, "p_atton", pos - fwd * 1.9 - right * 1.25, 220),
            (4, "p_handmaiden", pos - fwd * 1.9 + right * 1.25, 280),
        ];
        for (npc, tpl, spot, min_hp) in companions {
            let _ = self.runner.engine_call(
                "AddAvailableNPCByTemplate",
                &[tsl_nwscript::vm::Value::Int(npc), tsl_nwscript::vm::Value::String(tpl.to_string())],
                pc_id.0,
            );
            let cid = self.runner.spawn_available_npc(npc, spot.to_array(), dir);
            if cid != INVALID {
                let _ = self.runner.add_party_member(npc, cid);
                // Scale Lv20 companion HP & stats so Atton (~220 HP) & Handmaiden (~280 HP) are combat-ready,
                // and guarantee party membership, commandability, and Player faction 0.
                if let Some(Thing::Creature(c)) = self
                    .runner
                    .server
                    .area
                    .as_mut()
                    .and_then(|a| a.objects.get_mut(&ObjectId(cid)))
                {
                    if c.data.stats.rules.classes[0].level < 20 {
                        c.data.stats.rules.classes[0].level = 20;
                    }
                    c.data.stats.experience = c.data.stats.experience.max(200_000);
                    let con_mod = i32::from(c.data.stats.rules.ability_modifiers[2]).max(0);
                    let level = i32::from(c.data.stats.rules.classes[0].level);
                    let target_base = (min_hp as i32 - con_mod * level).max(min_hp as i32 / 2) as u32;
                    if c.data.object.max_hp < target_base {
                        c.data.object.max_hp = target_base;
                    }
                    let full_hp = (c.data.object.max_hp as i32 + con_mod * level).max(min_hp as i32);
                    c.data.object.current_hp = full_hp as u32;
                    c.data.current_hit_points_read = full_hp as i16;
                    c.data.party_member = 1;
                    c.data.commandable = 1;
                    c.data.stats.faction = 0;
                }
                self.runner.server.state_mut(cid).commandable = true;
                if !self.runner.server.ai.levels.contains_key(&cid) {
                    self.runner.server.ai.add(cid, 4);
                } else {
                    self.runner.server.ai.set_level(cid, 4);
                }
                // Queue ActionFollowLeader (0x3d) at the head of each follower's queue so follow_creature ticks cleanly.
                self.runner.clear_all_actions(cid, false);
                let _ = self.runner.engine_call("ActionFollowLeader", &[], cid);
                if let Some(data) = self.runner.creature_of(cid).map(|c| c.data.clone())
                    && let Ok(inst_idx) = scene.add_sim_creature(&data)
                {
                    self.instances.insert(cid, inst_idx);
                    self.body_looks.insert(cid, self.creature_look_sig(cid).unwrap_or((data.stats.appearance_type, None, None)));
                }
            }
        }
        tsl_sim::load::assemble_client_party(&mut self.runner);
        tsl_sim::party_world::drop_follow_action(&mut self.runner, pc_id.0);
        self.pc_look = self.creature_look_sig(self.pc).map(|(app, body, head)| (self.pc, app, body, head));
        println!(
            "redeemed party: bootstrapped 3-member party (Exile {:#x} + Atton + Handmaiden, {} party members active)",
            self.pc,
            self.runner.server.party.creatures.len()
        );
    }

    /// Headless `--drive qa_gear=...` helper: equips the live PC with authentic KOTOR II Jedi robes,
    /// optional headgear (`GoggleHook`), lightsaber, and party companions in formation so live QA
    /// captures showcase proper costumed Jedi & party members instead of a lone underwear stand-in.
    pub fn equip_qa_showcase_party(&mut self, scene: &mut Scene, play: &mut Play, spec: &str) {
        if self.pc == INVALID {
            return;
        }
        let tokens: Vec<String> = spec
            .split('+')
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        let want_robe = tokens.iter().any(|t| matches!(t.as_str(), "robe" | "armor" | "all"));
        let want_helm = tokens.iter().any(|t| matches!(t.as_str(), "helm" | "helmet" | "headgear" | "all"));
        let want_saber = tokens.iter().any(|t| matches!(t.as_str(), "saber" | "lightsaber" | "all"));
        let want_party = tokens.iter().any(|t| matches!(t.as_str(), "party" | "companions" | "all"));
        let want_baodur = tokens.iter().any(|t| t == "baodur");

        let pc_id = ObjectId(self.pc);
        let load_item = |s: &mut Server, template: &str| -> Option<tsl_world::Item> {
            let id = s.ids.allocate(false);
            let mut item = tsl_world::Item::new(id);
            let mut name = [0u8; 16];
            let bytes = template.as_bytes();
            let n = bytes.len().min(16);
            name[..n].copy_from_slice(&bytes[..n]);
            let (loaded, _made) = tsl_world::git::load_item_template(
                &mut item,
                &name,
                &mut s.ids,
                &s.resman,
                &tsl_world::NoTalk,
                &s.rules,
            );
            if loaded { Some(item) } else { None }
        };
        let robe_item = if want_robe {
            load_item(&mut self.runner.server, "a_robe_09")
                .or_else(|| load_item(&mut self.runner.server, "a_robe_04"))
                .map(|mut r| {
                    if r.body_variation == 0 {
                        r.body_variation = 9;
                    }
                    if r.texture_variation == 0 {
                        r.texture_variation = 1;
                    }
                    r
                })
        } else {
            None
        };
        let helm_item = if want_helm {
            load_item(&mut self.runner.server, "a_helmet_02")
                .or_else(|| load_item(&mut self.runner.server, "a_helmet_05"))
                .or_else(|| load_item(&mut self.runner.server, "a_helmet_01"))
        } else {
            None
        };
        let saber_item = if want_saber {
            load_item(&mut self.runner.server, "g_w_lghtsbr01")
                .or_else(|| load_item(&mut self.runner.server, "g_w_lghtsbr03"))
        } else {
            None
        };

        if let Some(Thing::Creature(cr)) = self
            .runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&pc_id))
        {
            if let Some(robe) = robe_item {
                cr.data.equipment.retain(|(slot, _)| *slot != tsl_render::dress::SLOT_BODY);
                cr.data.equipment.push((tsl_render::dress::SLOT_BODY, robe));
            }
            if let Some(helm) = helm_item {
                cr.data.equipment.retain(|(slot, _)| *slot != 0x01);
                cr.data.equipment.push((0x01, helm));
            }
            if let Some(saber) = saber_item {
                cr.data.equipment.retain(|(slot, _)| *slot != 0x10);
                cr.data.equipment.push((0x10, saber));
            }
            cr.data.stats.experience = cr.data.stats.experience.max(55_000);
            if !cr.data.stats.rules.classes.is_empty() && cr.data.stats.rules.classes[0].level < 12 {
                cr.data.stats.rules.classes[0].level = 12;
            }
            if cr.data.object.max_hp < 320 {
                cr.data.object.max_hp = 320;
                cr.data.object.current_hp = 320;
                cr.data.current_hit_points_read = 320;
            }
        }

        if want_party && self.runner.server.party.creatures.len() < 2 {
            let pos = play.player.pos;
            let facing = play.player.facing;
            let fwd = Vec3::new(facing.cos(), facing.sin(), 0.0);
            let right = Vec3::new(facing.sin(), -facing.cos(), 0.0);
            let dir = [fwd.x, fwd.y, 0.0];
            let slots: [(i32, &str, Vec3); 2] = if want_baodur {
                [
                    (1, "p_baodur", pos - fwd * 1.4 - right * 1.35),
                    (0, "p_atton", pos - fwd * 1.4 + right * 1.35),
                ]
            } else {
                [
                    (0, "p_atton", pos - fwd * 1.5 - right * 1.35),
                    (4, "p_handmaiden", pos - fwd * 1.5 + right * 1.35),
                ]
            };
            for (npc, tpl, spot) in slots {
                let _ = self.runner.engine_call(
                    "AddAvailableNPCByTemplate",
                    &[
                        tsl_nwscript::vm::Value::Int(npc),
                        tsl_nwscript::vm::Value::String(tpl.to_string()),
                    ],
                    self.pc,
                );
                let cid = self.runner.spawn_available_npc(npc, spot.to_array(), dir);
                if cid != INVALID {
                    let _ = self.runner.add_party_member(npc, cid);
                    if let Some(Thing::Creature(c)) = self
                        .runner
                        .server
                        .area
                        .as_mut()
                        .and_then(|a| a.objects.get_mut(&ObjectId(cid)))
                    {
                        c.data.object.max_hp = c.data.object.max_hp.max(320);
                        c.data.object.current_hp = c.data.object.max_hp;
                        c.data.current_hit_points_read = c.data.object.max_hp as i16;
                        c.data.party_member = 1;
                        c.data.commandable = 1;
                        c.data.stats.faction = 0;
                    }
                    self.runner.server.state_mut(cid).commandable = true;
                    if !self.runner.server.ai.levels.contains_key(&cid) {
                        self.runner.server.ai.add(cid, 4);
                    }
                    self.runner.clear_all_actions(cid, false);
                    let _ = self.runner.engine_call("ActionFollowLeader", &[], cid);
                    if let Some(data) = self.runner.creature_of(cid).map(|c| c.data.clone())
                        && let Ok(inst_idx) = scene.add_sim_creature(&data)
                    {
                        self.instances.insert(cid, inst_idx);
                        self.body_looks.insert(
                            cid,
                            self.creature_look_sig(cid)
                                .unwrap_or((data.stats.appearance_type, None, None)),
                        );
                    }
                }
            }
            tsl_sim::load::assemble_client_party(&mut self.runner);
            tsl_sim::party_world::drop_follow_action(&mut self.runner, self.pc);
        }

        // Force visual body/headgear/weapon rebuild immediately in Scene!
        // `follow_control` triggers `redraw_player` via `self.player_redraw = true` (whereas
        // setting `self.pc_look = None` skips the diff match).
        self.player_redraw = true;
        for line in self.follow_control(scene, Some(play)) {
            println!("{line}");
        }
    }

    /// Configures an authentic, lore-faithful Level 10 Jedi Guardian Exile + Atton & Kreia
    /// crash-site party right at the canonical `231tel` Telos IV Surface Restoration Zone entry
    /// (with Bao-Dur & Remote untouched 2.3 m ahead so all `231tel` -> `233tel` -> `232tel` ->
    /// `261tel` quests, encounters, swoop drive-bys, gas traps & Tank Droid boss unfold naturally).
    pub fn setup_telos_surface_player_save(&mut self, scene: &mut Scene, play: &mut Play) {
        if self.pc == INVALID {
            return;
        }
        let pc_id = ObjectId(self.pc);
        let load_item = |s: &mut Server, template: &str| -> Option<tsl_world::Item> {
            let id = s.ids.allocate(false);
            let mut item = tsl_world::Item::new(id);
            let mut name = [0u8; 16];
            let bytes = template.as_bytes();
            let n = bytes.len().min(16);
            name[..n].copy_from_slice(&bytes[..n]);
            let (loaded, _made) = tsl_world::git::load_item_template(
                &mut item,
                &name,
                &mut s.ids,
                &s.resman,
                &tsl_world::NoTalk,
                &s.rules,
            );
            if loaded { Some(item) } else { None }
        };

        let robe = load_item(&mut self.runner.server, "a_robe_09").map(|mut r| {
            if r.body_variation == 0 { r.body_variation = 9; }
            if r.texture_variation == 0 { r.texture_variation = 1; }
            r
        });
        let helm = load_item(&mut self.runner.server, "a_helmet_02");
        let saber = load_item(&mut self.runner.server, "g_w_lghtsbr01");

        if let Some(Thing::Creature(cr)) = self
            .runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&pc_id))
        {
            if let Some(r) = robe {
                cr.data.equipment.retain(|(slot, _)| *slot != tsl_render::dress::SLOT_BODY);
                cr.data.equipment.push((tsl_render::dress::SLOT_BODY, r));
            }
            if let Some(h) = helm {
                cr.data.equipment.retain(|(slot, _)| *slot != 0x01);
                cr.data.equipment.push((0x01, h));
            }
            if let Some(s) = saber {
                cr.data.equipment.retain(|(slot, _)| *slot != 0x10);
                cr.data.equipment.push((0x10, s));
            }
            cr.data.stats.experience = 45_000;
            // GFF ability order: [STR, DEX, INT, WIS, CON, CHA]
            cr.data.stats.abilities = [16, 16, 14, 16, 14, 14];
            // RulesStats ability_modifiers order: [STR, DEX, CON, INT, WIS, CHA]
            cr.data.stats.rules.ability_modifiers = [3, 3, 2, 2, 3, 2];
            cr.data.stats.rules.class_count = 1;
            cr.data.stats.rules.classes[0].class = 3; // Jedi Guardian
            cr.data.stats.rules.classes[0].level = 10;
            cr.data.stats.rules.classes[0].known[0] = vec![
                0x17, // Force Push (knock mercs off swoop bikes!)
                0x1a, // Force Wave
                0x2b, // Force Shock
                0x23, // Force Lightning
                0x2f, // Stun Droid (anti-droid / Tank Droid!)
                0x0c, // Disable Droid
                0x0a, // Cure
                0x1c, // Heal
                0x08, // Burst of Speed
                0x22, // Knight Speed
                0x16, // Force Valor
                0x18, // Force Shield
                0x06, // Affect Mind
            ];
            cr.data.stats.rules.level_stats = (0..10)
                .map(|_| tsl_world::stats::LevelStats { hit_die: 10, class: 3, force: 8, ..Default::default() })
                .collect();
            cr.data.stats.rules.skill_ranks = vec![8; 8];
            cr.data.stats.rules.feats = vec![
                0x03, // Two-Weapon Fighting
                0x08, // Critical Strike
                0x0b, // Flurry
                0x1c, // Power Attack
                0x24, // Weapon Focus: Lightsaber
                0x2f, // Weapon Proficiency: Lightsaber
                0x5d, // Armor Proficiency: Light
                0x65, // Force Jump I
                0x102, // Form I: Shii-Cho
                0x103, // Form II: Makashi
                0x104, // Form III: Soresu
                0x105, // Form IV: Ataru
                0x106, // Form V: Shien / Djem So
            ];
            cr.data.object.max_hp = 160;
            cr.data.object.current_hp = 180;
            cr.data.current_hit_points_read = 180;
            cr.data.stats.force_points = 165;
            cr.data.stats.rules.current_force_points = 165;
        }

        // Authentic Telos Surface combat kit (backup weapons, robes, medpacs, grenades, energy shields).
        let kit: [(&str, u32); 14] = [
            ("w_blaste_05", 1),
            ("w_melee_04", 1),
            ("g_w_lghtsbr03", 1),
            ("a_robe_04", 1),
            ("g_i_medeqpmnt01", 8),
            ("g_i_medeqpmnt02", 4),
            ("g_i_drdrepeqp001", 4),
            ("g_w_fraggren01", 6),
            ("g_w_iongren01", 6),
            ("g_w_stungren01", 5),
            ("g_w_sonicgren01", 4),
            ("g_w_cryobgren001", 3),
            ("a_shield_01", 3),
            ("a_shield_02", 3),
        ];
        for (tpl, stack) in kit {
            if let Some(mut item) = load_item(&mut self.runner.server, tpl) {
                item.stack_size = stack;
                self.runner.server.party.items.push(item);
            }
        }
        if let Some(mut item) = load_item(&mut self.runner.server, "a_shield_04") {
            item.stack_size = 2;
            self.runner.server.party.items.push(item);
        }
        let _ = self.runner.engine_call(
            "GiveGoldToCreature",
            &[tsl_nwscript::vm::Value::Object(self.pc), tsl_nwscript::vm::Value::Int(2500)],
            self.pc,
        );

        // Set pre-Surface Telos arrival globals cleanly while keeping all 231/232/233/261 quest
        // flags fresh (`0`) so every encounter, Bao-Dur intro, swoop ambush, gas trap, Tank Droid
        // & Polar Academy sequence triggers organically!
        self.runner.server.globals.set(b"200TEL_Citadel", tsl_nwscript::commands::globals::Kind::Number, 1);
        self.runner.server.globals.set(b"200TEL_Telos", tsl_nwscript::commands::globals::Kind::Number, 1);
        self.runner.server.globals.set(b"G_PC_LEVEL", tsl_nwscript::commands::globals::Kind::Number, 10);
        self.runner.server.globals.set(b"G_PC_Align_Val", tsl_nwscript::commands::globals::Kind::Number, 65);
        if let Some(table) = self.runner.server.party.table.as_mut() {
            table.xp_pool = 45_000;
            table.solo_mode = false;
        }

        // Face east-southeast across the crash plateau toward Bao-Dur, Restoration Shields & valley.
        let pos = play.player.pos;
        let facing = (-25.0_f32).to_radians();
        play.player.facing = facing;
        play.follow.yaw = -25.0 - 90.0;
        play.follow.look_yaw = -25.0 - 90.0;

        // Spawn canonical crash-site companions Atton (0) & Kreia (5) behind Exile in formation,
        // leaving 231tel.git's own Bao-Dur & Remote 2.3 m ahead untouched for authentic intro & join!
        if self.runner.server.party.creatures.len() < 2 {
            let fwd = Vec3::new(facing.cos(), facing.sin(), 0.0);
            let right = Vec3::new(facing.sin(), -facing.cos(), 0.0);
            let dir = [fwd.x, fwd.y, 0.0];
            let slots: [(i32, &str, Vec3, u32, u32); 2] = [
                (0, "p_atton", pos - fwd * 1.5 - right * 1.35, 160, 0),
                (5, "p_kreia", pos - fwd * 1.5 + right * 1.35, 145, 180),
            ];
            for (npc, tpl, spot, hp, fp) in slots {
                let _ = self.runner.engine_call(
                    "AddAvailableNPCByTemplate",
                    &[
                        tsl_nwscript::vm::Value::Int(npc),
                        tsl_nwscript::vm::Value::String(tpl.to_string()),
                    ],
                    self.pc,
                );
                let cid = self.runner.spawn_available_npc(npc, spot.to_array(), dir);
                if cid != INVALID {
                    let _ = self.runner.add_party_member(npc, cid);
                    if let Some(Thing::Creature(c)) = self
                        .runner
                        .server
                        .area
                        .as_mut()
                        .and_then(|a| a.objects.get_mut(&ObjectId(cid)))
                    {
                        if !c.data.stats.rules.classes.is_empty() && c.data.stats.rules.classes[0].level < 10 {
                            c.data.stats.rules.classes[0].level = 10;
                        }
                        c.data.stats.experience = c.data.stats.experience.max(45_000);
                        c.data.object.max_hp = c.data.object.max_hp.max(hp);
                        c.data.object.current_hp = c.data.object.max_hp;
                        c.data.current_hit_points_read = c.data.object.max_hp as i16;
                        if fp > 0 {
                            if (c.data.stats.force_points as u32) < fp {
                                c.data.stats.force_points = fp as _;
                            }
                            if (c.data.stats.rules.current_force_points as u32) < fp {
                                c.data.stats.rules.current_force_points = fp as _;
                            }
                        }
                        c.data.party_member = 1;
                        c.data.commandable = 1;
                        c.data.stats.faction = 0;
                    }
                    self.runner.server.state_mut(cid).commandable = true;
                    if !self.runner.server.ai.levels.contains_key(&cid) {
                        self.runner.server.ai.add(cid, 4);
                    }
                    self.runner.clear_all_actions(cid, false);
                    let _ = self.runner.engine_call("ActionFollowLeader", &[], cid);
                    if let Some(data) = self.runner.creature_of(cid).map(|c| c.data.clone())
                        && let Ok(inst_idx) = scene.add_sim_creature(&data)
                    {
                        self.instances.insert(cid, inst_idx);
                        self.body_looks.insert(
                            cid,
                            self.creature_look_sig(cid)
                                .unwrap_or((data.stats.appearance_type, None, None)),
                        );
                    }
                }
            }
            tsl_sim::load::assemble_client_party(&mut self.runner);
            tsl_sim::party_world::drop_follow_action(&mut self.runner, self.pc);
        }

        self.player_redraw = true;
        for line in self.follow_control(scene, Some(play)) {
            println!("{line}");
        }
        println!("telos save seed: Level 10 Jedi Guardian Exile (a_robe_09 + a_helmet_02 + lightsaber + 13 Force powers + full kit) + Atton + Kreia at 231tel crash plateau");
    }

    /// Bootstraps an authentic solo Level 1 Jedi Exile when launching a campaign module directly
    /// (e.g. `101per` Peragus Medical Bay, `102per`, `001ebo`) via `--play --scripts --redeemed-pack`
    /// without `--save` or `--bic`. Spawns ZERO companions (you wake up alone on Peragus), equips
    /// NO lightsaber or endgame gear (unarmed in wake-up attire), builds exact Level 1 Quick CharGen
    /// Jedi Guardian stats/skills/feats directly via `tsl_world::chargen::Character::quick`
    /// (`HP=38`, `FP=0`, abilities `[14, 14, 14, 12, 14, 10]`, 0 Level-1 Force powers matching
    /// KOTOR II CharGen where Force powers unlock at Level 2+), and registers `self.pc` so minimap,
    /// doors, terminals, containers, dialogues, looting, saves, and module transitions work.
    pub fn bootstrap_campaign_exile(&mut self, scene: &mut Scene, pos: Vec3, facing: f32) {
        if self.pc != INVALID {
            return;
        }
        let resref16 = |s: &str| -> [u8; 16] {
            let mut buf = [0u8; 16];
            let bytes = s.as_bytes();
            let n = bytes.len().min(16);
            buf[..n].copy_from_slice(&bytes[..n]);
            buf
        };

        let appearance_row = self
            .runner
            .server
            .resman
            .read("appearance", tsl_formats::ResType(2017))
            .ok()
            .flatten()
            .and_then(|b| tsl_formats::twoda::TwoDA::parse(&b).ok())
            .and_then(|t| (0..t.rows()).find(|&row| t.get(row, "label").is_some_and(|l| l.eq_ignore_ascii_case("P_MAL_A_MED_01"))))
            .unwrap_or(136) as u16;

        // Build exact Level 1 Quick CharGen Jedi Guardian (class 3) stats, skills, feats, and
        // known powers directly from the game's 2DA tables so the CLI campaign fallback matches
        // Start Menu -> New Game -> Quick Character -> Jedi Guardian 1:1.
        let (abilities, ability_mods, skill_ranks, starter_feats, starter_powers, hit_die) = {
            let resman = &self.runner.server.resman;
            if let Ok(tables) = tsl_world::chargen::Tables::load(|name| {
                resman.read(name, tsl_formats::ResType(2017)).ok().flatten()
            }) {
                let mut ch = tsl_world::chargen::Character::new(&tables);
                ch.stats.gender = 0;
                ch.stats.set_class(0, 3); // Jedi Guardian
                ch.quick(&tables);
                let b = ch.stats.base; // [STR, DEX, CON, INT, WIS, CHA]
                // CreatureStats::abilities uses GFF order: [STR, DEX, INT, WIS, CON, CHA].
                let gff_abil = [b[0], b[1], b[3], b[4], b[2], b[5]];
                // RulesStats::ability_modifiers uses tsl-rules Ability order: [STR, DEX, CON, INT, WIS, CHA].
                let mods = [
                    tsl_world::chargen::modifier(b[0]),
                    tsl_world::chargen::modifier(b[1]),
                    tsl_world::chargen::modifier(b[2]),
                    tsl_world::chargen::modifier(b[3]),
                    tsl_world::chargen::modifier(b[4]),
                    tsl_world::chargen::modifier(b[5]),
                ];
                let skills: Vec<i8> = ch.stats.skill_ranks.iter().map(|&r| r as i8).collect();
                let hd = tables.class(3).map_or(10, |c| c.hit_die);
                (gff_abil, mods, skills, ch.stats.feats, ch.stats.known[0].clone(), hd)
            } else {
                // Exact KOTOR II Level 1 Quick CharGen Male Jedi Guardian fallback when 2DAs are absent.
                let feats = vec![
                    5,   // Armor Proficiency: Light
                    6,   // Armor Proficiency: Medium
                    8,   // Critical Strike
                    11,  // Flurry
                    28,  // Power Attack
                    29,  // Power Blast
                    30,  // Rapid Shot
                    31,  // Sniper Shot
                    39,  // Weapon Proficiency: Blaster Pistol
                    40,  // Weapon Proficiency: Blaster Rifle
                    43,  // Weapon Proficiency: Melee Weapons
                    44,  // Weapon Proficiency: Lightsaber
                    55,  // Jedi Defense
                    101, // Force Jump
                    107, // Jedi Sense
                    207, // Internal granted feat (0xcf)
                    206, // PC starting +25 HP feat (0xce)
                    84,  // Level 1 Quick Guardian chosen feat: Toughness (0x54)
                ];
                ([14, 14, 14, 12, 14, 10], [2, 2, 2, 2, 1, 0], vec![0, 4, 0, 4, 0, 0, 0, 4], feats, Vec::new(), 10u8)
            }
        };
        let toughness_hp = if starter_feats.contains(&0x7c) {
            2
        } else if starter_feats.contains(&0x54) {
            1
        } else {
            0
        };
        let pc_bonus_hp = if starter_feats.contains(&0xce) { 25 } else { 0 };
        // Authentic Level 1 Quick CharGen Guardian HP: HitDie (10) + CON (+2) + Toughness (+1) + 0xce (+25) = 38.
        let starting_hp = (i32::from(hit_die) + i32::from(ability_mods[2])).max(1) + toughness_hp + pc_bonus_hp;

        let pc_id = self.runner.server.ids.allocate(false);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.object.tag = b"PLAYER".to_vec();
        pc.object.set_position(pos.to_array().map(f32::to_bits), false);
        pc.object.set_orientation([facing.cos(), facing.sin(), 0.0].map(f32::to_bits));
        pc.object.max_hp = starting_hp as u32;
        pc.object.current_hp = starting_hp as u32;
        pc.current_hit_points_read = starting_hp as i16;
        pc.object.portrait = resref16("po_pmha01");
        pc.stats.portrait = resref16("po_pmha01");
        pc.stats.first_name = tsl_world::loc::Loc { strref: u32::MAX, strings: vec![(0, b"Exile".to_vec())], fetched: false };
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.stats.faction = 0; // Player faction 0 (CFactionManager::GetFaction)
        pc.stats.race = 6; // Human
        pc.stats.gender = 0;
        pc.stats.good_evil = 50;
        pc.stats.base_alignment = 50;
        pc.stats.appearance_type = appearance_row;
        pc.appearance.appearance_type = appearance_row;
        pc.stats.head = 1;
        pc.stats.duplicating_head = 0xff;
        // Authentic Level 1 CharGen `.bic` starts with 0 Force points and 0 Force powers
        // (Force connection & power selection unlock via Peragus story / Level 2+).
        pc.stats.force_points = 0;
        pc.stats.rules.current_force_points = 0;
        pc.stats.experience = 0;
        pc.stats.abilities = abilities;
        pc.stats.rules.ability_modifiers = ability_mods;
        pc.stats.rules.class_count = 1;
        pc.stats.rules.classes[0].class = 3; // Jedi Guardian
        pc.stats.rules.classes[0].level = 1;
        pc.stats.rules.classes[0].known[0] = starter_powers;
        pc.stats.rules.level_stats = vec![tsl_world::stats::LevelStats {
            hit_die,
            class: 3,
            force: 0,
            feats: starter_feats.clone(),
            ..Default::default()
        }];
        pc.stats.rules.skill_ranks = skill_ranks;
        pc.stats.rules.feats = starter_feats;
        pc.party_member = 1;
        pc.commandable = 1;

        if let Ok(mut table) = tsl_sim::server::new_game_party_table(&self.runner.server.resman, &pc) {
            table.solo_mode = false;
            table.xp_pool = 0;
            table.controlled_npc = -1;
            self.runner.server.party.table = Some(table);
        }
        self.runner.server.party.creatures.push(pc_id.0);
        self.runner.server.party.npcs.push(-1);
        self.runner.server.party.controlled = Some(pc_id.0);
        self.runner.server.register_creature(pc, None);
        if !self.runner.server.ai.levels.contains_key(&pc_id.0) {
            self.runner.server.ai.add(pc_id.0, 4);
        } else {
            self.runner.server.ai.set_level(pc_id.0, 4);
        }
        self.runner.server.state_mut(pc_id.0).commandable = true;
        self.runner.server.party.client_slots.clear();
        self.runner.client_add(pc_id.0);
        self.runner.server.party.client_ready = true;
        self.runner.server.party.client_follow.on = true;
        self.runner.server.party.client_follow.image = None;
        self.runner.server.party.client_follow.last = None;
        self.runner.server.globals.set(b"G_PC_LEVEL", tsl_nwscript::commands::globals::Kind::Number, 1);
        self.pc = pc_id.0;
        if let Some(inst_idx) = self.pc_instance
            && let Some(inst) = scene.instances.get_mut(inst_idx)
        {
            inst.placed.object = Some(pc_id);
        }
        tsl_sim::load::assemble_client_party(&mut self.runner);
        tsl_sim::party_world::drop_follow_action(&mut self.runner, pc_id.0);
        self.player_subareas(false);
        self.pc_look = self.creature_look_sig(self.pc).map(|(app, body, head)| (self.pc, app, body, head));
        // Rebuild the scene player body from the authoritative unarmed Level 1 PC on the first
        // follow_control pass so no stand-in/playtest phantom lightsaber can remain in hand.
        self.player_redraw = true;
        println!(
            "campaign exile: bootstrapped solo Level 1 Quick CharGen Jedi Guardian Exile ({:#x}, HP={starting_hp}, FP=0, {} feats, unarmed, 0 companions)",
            self.pc,
            self.runner.creature_of(self.pc).map_or(0, |c| c.data.stats.rules.feats.len())
        );
    }

    /// The scene's creatures and doors matched to the simulation's objects again (a new
    /// scene: a transition).
    pub fn rematch(&mut self, scene: &Scene, pc_instance: Option<usize>) {
        self.pc_instance = pc_instance;
        self.instances.clear();
        self.looks_seen.clear();
        self.body_looks.clear();
        self.doors.clear();
        self.placeables.clear();
        // The client placeables are per area: a new scene's objects start unseen (no transition shown).
        self.placeable_driver.clear();
        self.shown.clear();
        self.requested.clear();
        self.door_timed.clear();
        self.traps.clear();
        self.stealth_shown.clear();
        self.stealth_hidden.clear();
        self.external_combat_companions.clear();
        self.last_creature_pos.clear();
        self.spawn_failed.clear();
        self.doors_need_snap = false;
        self.stale_scene_instances.clear();
        let mut free: Vec<(usize, Vec3)> = scene
            .instances
            .iter()
            .enumerate()
            .filter(|(i, inst)| inst.attach.is_none() && inst.placed.kind == ObjectKind::Creature && Some(*i) != pc_instance)
            .map(|(i, inst)| (i, Vec3::from(inst.placed.position)))
            .collect();
        let mut free_doors: Vec<(usize, Vec3)> = scene
            .instances
            .iter()
            .enumerate()
            .filter(|(_, inst)| inst.attach.is_none() && inst.placed.kind == ObjectKind::Door)
            .map(|(i, inst)| (i, Vec3::from(inst.placed.position)))
            .collect();
        let mut free_placeables: Vec<(usize, Vec3)> = scene
            .instances
            .iter()
            .enumerate()
            .filter(|(_, inst)| {
                inst.attach.is_none()
                    && inst.placed.kind == ObjectKind::Placeable
                    && inst.placed.object.is_some()
            })
            .map(|(i, inst)| (i, Vec3::from(inst.placed.position)))
            .collect();
        let mut pending_placeables: Vec<(ObjectId, Vec3, Option<String>, String)> = Vec::new();
        let Some(area) = self.runner.server.area.as_ref() else { return };
        let members: Vec<u32> = self.runner.server.party.creatures.iter().skip(1).copied().collect();
        // A party member's scene copy MUST be the one built for it (its template matches the member's tag):
        // after a Party Selection swap + module transition, `travel_to` may have placed the old party's
        // bodies (e.g. Bao-Dur & G0-T0) at formation slots 1 & 2 while the simulation now has T3-M4 & Kreia.
        // Never bind a party member to a different creature's body (or let a non-party NPC steal a stale
        // companion body): unmatched stale bodies go to `stale_scene_instances` to be hidden, and the real
        // companions are spawned via `scene.add_sim_creature`.
        let is_companion_tpl = |tpl: &str| {
            matches!(
                tpl.to_ascii_lowercase().as_str(),
                "atton" | "baodur" | "mandalore" | "g0t0" | "handmaiden" | "hk47"
                    | "kreia" | "mira" | "t3m4" | "visasmarr" | "hanharr" | "disciple" | "remote"
            )
        };
        let own = |i: usize, tag: &[u8]| scene.instances[i].placed.template.as_bytes().eq_ignore_ascii_case(tag);
        let candidates = |free: &[(usize, Vec3)], id: u32, tag: &[u8]| -> Vec<(usize, usize, Vec3)> {
            let is_member = members.contains(&id);
            free.iter()
                .enumerate()
                .filter(|&(_, &(i, _))| {
                    if is_member && !tag.is_empty() {
                        own(i, tag)
                    } else {
                        let tpl = &scene.instances[i].placed.template;
                        !is_companion_tpl(tpl) || own(i, tag)
                    }
                })
                .map(|(k, &(i, p))| (k, i, p))
                .collect()
        };
        let controlled = self.runner.server.party.controlled_creature();
        let is_pc = |cid: u32| {
            (self.pc != INVALID && cid == self.pc)
                || (controlled != INVALID && cid == controlled)
                || (self.pc == INVALID && controlled == INVALID && self.runner.server.party.creatures.first().copied() == Some(cid))
        };
        for &id in &area.list {
            match area.get(id) {
                Some(Thing::Creature(c)) => {
                    // NEVER bind the controlled PC (`self.pc`) to another creature's scene instance!
                    // `pc_instance` is already excluded from `free` and driven directly by `Play`;
                    // matching `self.pc` here would steal any NPC standing within 0.5 m of the
                    // arrival waypoint (e.g. leaving Czerka `209tel` -> `202tel`) into
                    // `self.instances[&self.pc]`, gluing that NPC's 3D model onto the player's body
                    // every frame in `mirror_creatures`.
                    if is_pc(id.0) {
                        continue;
                    }
                    let at = Vec3::from(c.data.object.position());
                    let nearest = candidates(&free, id.0, &c.data.object.tag).into_iter().min_by(|a, b| a.2.distance(at).total_cmp(&b.2.distance(at)));
                    if let Some((k, i, p)) = nearest
                        && p.distance(at) < 0.5
                    {
                        self.instances.insert(id.0, i);
                        free.remove(k);
                    }
                }
                Some(Thing::Door(d)) => {
                    let at = Vec3::from(d.object.position());
                    let k = free_doors
                        .iter()
                        .enumerate()
                        .filter(|&(_, &(_, p))| p.distance(at) < 0.01)
                        .min_by(|&(_, &(ia, pa)), &(_, &(ib, pb))| {
                            let ma = scene.instances[ia].placed.object == Some(id);
                            let mb = scene.instances[ib].placed.object == Some(id);
                            mb.cmp(&ma).then_with(|| pa.distance(at).total_cmp(&pb.distance(at)))
                        })
                        .map(|(k, _)| k);
                    if let Some(k) = k {
                        let inst_idx = free_doors.remove(k).0;
                        let scene_shown = match scene.instances.get(inst_idx) {
                            Some(inst) if inst.animations.iter().any(|a| a.eq_ignore_ascii_case("opened1") || a.eq_ignore_ascii_case("opening1")) => tsl_sim::door::OPEN_FRONT,
                            Some(inst) if inst.animations.iter().any(|a| a.eq_ignore_ascii_case("opened2") || a.eq_ignore_ascii_case("opening2")) => tsl_sim::door::OPEN_BACK,
                            _ => tsl_sim::door::CLOSED,
                        };
                        if scene_shown != d.current_open_state {
                            self.doors_need_snap = true;
                        }
                        self.doors.insert(id.0, (inst_idx, scene_shown));
                    }
                }
                Some(Thing::Placeable(p)) => {
                    let at = Vec3::from(p.object.position());
                    let model = tsl_world::rules::Rules::string(&self.runner.server.rules, tsl_world::rules::Table::Placeables, p.appearance as i32, "ModelName")
                        .filter(|(_, found)| *found)
                        .map(|(b, _)| String::from_utf8_lossy(&b).trim().to_ascii_lowercase());
                    let end = p.template.iter().position(|&b| b == 0).unwrap_or(p.template.len());
                    let p_tpl = std::str::from_utf8(&p.template[..end]).unwrap_or("").trim().to_ascii_lowercase();
                    pending_placeables.push((id, at, model, p_tpl));
                }
                _ => {}
            }
        }
        // Two-pass placeable matching:
        // During live module transitions (`Area::load` retail `.git` vs `server.area` loaded from
        // `SAVEGAME.sav` / `GAMEINPROGRESS`), `scene.instances[i].placed.object` and `server.area`
        // live in COMPLETELY SEPARATE `ObjectId` namespaces that overlap numerically! Matching by
        // raw `ObjectId` first scrambles unrelated placeables (`plc_infoterm` -> `plc_bed1`,
        // `plc_comppnl` -> `plc_fntnmrbl`, `plc_invis` walkway triggers -> `plc_lockerlg`).
        //
        // Pass 1: Match ALL unmoved placeables by exact position (`< 0.01 m`) AND compatible
        //         `placeables.2da` `ModelName` first (tiebreaking by template, ObjectId, distance).
        // Pass 2: For any still-unmatched placeable (e.g. legacy `207tel` save migration moving
        //         `pr_tel_ring_rm` / `pr_tel_ring_ex` on cold save load where IDs share one space),
        //         fall back to exact `ObjectId` ONLY when BOTH `ModelName` AND template agree!
        let mut unmatched_placeables: Vec<(ObjectId, Vec3, Option<String>, String)> = Vec::new();
        for (id, at, model, p_tpl) in pending_placeables {
            let k = free_placeables
                .iter()
                .enumerate()
                .filter(|&(_, &(ia, q))| {
                    q.distance(at) < 0.01
                        && Self::placeable_model_matches(model.as_deref(), &scene.instances[ia])
                })
                .min_by(|&(_, &(ia, pa)), &(_, &(ib, pb))| {
                    let ta = !p_tpl.is_empty()
                        && Self::strip_vanilla_guard(&scene.instances[ia].placed.template)
                            .eq_ignore_ascii_case(&p_tpl);
                    let tb = !p_tpl.is_empty()
                        && Self::strip_vanilla_guard(&scene.instances[ib].placed.template)
                            .eq_ignore_ascii_case(&p_tpl);
                    let oa = scene.instances[ia].placed.object == Some(id);
                    let ob = scene.instances[ib].placed.object == Some(id);
                    tb.cmp(&ta)
                        .then_with(|| ob.cmp(&oa))
                        .then_with(|| pa.distance(at).total_cmp(&pb.distance(at)))
                })
                .map(|(k, _)| k);
            if let Some(k) = k {
                self.placeables.insert(id.0, free_placeables.remove(k).0);
            } else {
                unmatched_placeables.push((id, at, model, p_tpl));
            }
        }
        for (id, _at, model, p_tpl) in unmatched_placeables {
            let k = free_placeables.iter().position(|&(ia, _)| {
                let inst = &scene.instances[ia];
                if inst.placed.object != Some(id) || !Self::placeable_model_matches(model.as_deref(), inst) {
                    return false;
                }
                let inst_tpl = Self::strip_vanilla_guard(&inst.placed.template);
                let same_tpl = !p_tpl.is_empty() && inst_tpl.eq_ignore_ascii_case(&p_tpl);
                let both_custom_pr = p_tpl.starts_with("pr_")
                    && (inst_tpl.starts_with("pr_") || inst_tpl.starts_with("PR_"));
                same_tpl || both_custom_pr
            });
            if let Some(k) = k {
                self.placeables.insert(id.0, free_placeables.remove(k).0);
            }
        }
        // A party member the simulation placed where the scene put none: travel_to places the arriving party by the formation the
        // simulation handed over (`Play::party_formation`, as PositionParty places it), so this is a party the viewer placed by
        // another formation (a load, a module the simulation entered without the viewer's arrival). The scene's copy of the member
        // is the one made from it (its template is the member's tag), wherever it stands: the mirror moves it where the
        // simulation has the member from the next frame. A member with no such copy is said, not guessed from a creature near.
        for &id in &members {
            if is_pc(id) || self.instances.contains_key(&id) {
                continue;
            }
            let Some(c) = area.creature(ObjectId(id)) else { continue };
            let at = Vec3::from(c.data.object.position());
            let tag = String::from_utf8_lossy(&c.data.object.tag).into_owned();
            match free.iter().position(|&(i, _)| own(i, &c.data.object.tag)) {
                Some(k) => {
                    let (i, p) = free.remove(k);
                    println!("ui: party member {id:#x} ({tag}) stands {:.2} m from where the scene put its copy (the party's formation differs): scene instance {i}, the copy made from it, is its", p.distance(at));
                    self.instances.insert(id, i);
                }
                None => println!("ui: party member {id:#x} ({tag}) has no copy in the scene made from it, and none stands within half a metre of where the simulation put it: nothing shows it"),
            }
        }
        // Any base-module door or creature left unmatched was destroyed (or relocated and
        // re-spawned by PlaySim) on an earlier visit before re-entering — hide the stale `.git`
        // ghost so destroyed NPCs (e.g. Lt. Grenn's apartment guards or killed Rodian thug #1)
        // never duplicate or linger alongside newly spawned creatures!
        for (inst_idx, _) in free_doors {
            self.stale_scene_instances.push(inst_idx);
        }
        // Any unmatched base-module placeable (`placed.object.is_some()` — synthetic `object: None`
        // `[[room_replacements]]` props like Telos Atrium Trees / Ebon Hawk / Cantina barware never
        // enter `free_placeables`) was destroyed or purged from `server.area` (e.g. `202tel`
        // `forcecageblk001..003` or legacy `pr_holonet_term`), so hide it with zero ghost geometry!
        for (inst_idx, _) in free_placeables {
            self.stale_scene_instances.push(inst_idx);
        }
        for (inst_idx, _) in free {
            self.stale_scene_instances.push(inst_idx);
        }
    }

    /// The simulation moved to `module` (a transition went): its state from the save if it
    /// holds one, else its templates, the party along (`Server::enter_module`; a game never
    /// saved carries it in memory, `Server::enter_module_without_save`), the load's events run,
    /// the new scene matched.
    ///
    /// `tag` is the start waypoint's (empty: the module's entry point): the party stands where
    /// MovePlayerToArea and PositionParty put it, which is where the viewer's own arrival
    /// (main.rs `travel_to`) has put the scene's.
    pub fn enter_at(&mut self, module: &str, tag: &[u8], scene: &Scene, pc_instance: Option<usize>) -> Result<(), String> {
        let start = (!tag.is_empty()).then_some(tag);
        // The render client: the scene its instances were in is gone (the viewer loaded `module`'s before the
        // simulation leaves its own), so its objects let go of them before the unload's 3/8 deletes the objects.
        self.client_leaves_scene();
        match self.save.clone() {
            // A loaded game: the module's state from the save when the game kept none since, the party carried as above.
            // If reading the save directory fails (e.g. moved/deleted/locked mid-session), fall back to live in-memory
            // state (`enter_module_without_save`) instead of stranding the simulation in the old module.
            Some(save) => match self.runner.server.enter_module_at_logged(&save, module, start) {
                Ok(lines) => {
                    for line in lines {
                        println!("scripts: {line}");
                    }
                }
                Err(e) => {
                    eprintln!("scripts: enter_module_at_logged({module}) from {} failed ({e}); falling back to live in-memory module state", save.display());
                    for line in self.runner.server.enter_module_without_save(module, start)? {
                        println!("scripts: {line}");
                    }
                }
            },
            // A game never saved (a new game, a module from its templates): the party comes along as
            // the game's module change carries it, TEMP:pifo and GAMEINPROGRESS (tsl-sim's
            // `enter_module_without_save`).
            None => {
                for line in self.runner.server.enter_module_without_save(module, start)? {
                    println!("scripts: {line}");
                }
            }
        }
        self.runner.clear_module_transient();
        // The mirror's memories by creature id are the module's: ids repeat in every module (UnloadModule renews the
        // object array) and the party's items are made again with new ids, so the hands seen in the module left behind
        // read as a weapon switch where nothing was
        // equipped, and an IsInjured answer could be another creature's. Both paths.
        if !self.hands.is_empty() || !self.injured.is_empty() {
            println!("ui: module change: the mirror forgets {} creatures' hands and {} IsInjured answers of the module left behind", self.hands.len(), self.injured.len());
        }
        self.hands.clear();
        self.injured.clear();
        self.door_timed.clear();
        self.spawn_failed.clear();
        if self.client.is_none() {
            self.pc = self.runner.server.party.controlled_creature();
        }
        // MovePlayerToArea's where the player arrives (the subareas it stands in entered, with their events)
        // is LoadCharacterStart's, after the module's own load events: `run_load` below makes it (tsl-sim's
        // `load::player_joins` -> `party_jumps_in`) once the player has joined, so a trigger the player arrives in runs
        // its OnEnter with GetFirstPC answering the new player (load.rs: the recordings' tr_talia_intro run 5377).
        // Entering the subareas here, before the join, queued that OnEnter with GetFirstPC still naming the creature that
        // left, and two scenes broke on it: 101PER's wake-up, where k_awaken (the trigger
        // "Awaken") has inv_talker start 101Awake with the prologue's player and the screen stayed black, and 104PER's
        // a_setsion, which starts harbcs on the return from 154HAR with the player who left 154HAR (the kept module makes
        // its new player with the next id, 0x7ffffffe) and the start failed (AIActionDialogObject answered 3).
        if self.client.is_some() {
            // No pairing by position: the next updates' 'A' records bring the module's objects; the maps follow the
            // RenderClient's table, the driven creature its 5/2.
            self.pc_instance = pc_instance;
            self.instances.clear();
            self.doors.clear();
            self.placeables.clear();
            self.placeable_driver.clear();
            self.shown.clear();
            self.requested.clear();
            self.stealth_shown.clear();
            self.stealth_hidden.clear();
        } else {
            self.rematch(scene, pc_instance);
            // The scene's player body is the traveller's (main.rs `travel_to`), made at the start of the session: the game's
            // client dresses the player from the appearance record the server sends at every area load (
            // client_appearance.rs), so the next frame draws it from the simulation's creature.
            self.player_redraw = true;
        }
        // Re-register the new module's encounters into `server.ai` BEFORE `run_load` so area OnEnter
        // scripts calling `SetEncounterActive` (e.g. Telos 204tel/209tel, Onderon 504ond/506ond) and
        // active encounters (Harbinger, Dxun, Nar Shaddaa) all receive `encounter_ai_update` ticks.
        if self.runner.encounters {
            self.runner.enable_encounters();
        }
        if std::mem::take(&mut self.suppress_module_load_scripts) {
            for s in &mut self.runner.server.module.scripts {
                s.clear();
            }
            for s in &mut self.runner.server.area_header.scripts {
                s.clear();
            }
            if let Some(area) = self.runner.server.area.as_mut() {
                for s in &mut area.header.scripts {
                    s.clear();
                }
                for thing in area.objects.values_mut() {
                    match thing {
                        tsl_sim::area::Thing::Trigger(t) => {
                            for s in &mut t.scripts {
                                s.clear();
                            }
                            t.linked_to_module.clear();
                            t.linked_to.clear();
                        }
                        tsl_sim::area::Thing::Placeable(p) => {
                            for s in &mut p.scripts {
                                s.clear();
                            }
                        }
                        tsl_sim::area::Thing::Door(d) => {
                            for s in &mut d.scripts {
                                s.clear();
                            }
                        }
                        tsl_sim::area::Thing::Creature(c) => {
                            for s in &mut c.data.scripts {
                                s.clear();
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        tsl_sim::load::run_load(&mut self.runner, 0, &mut self.lenient);
        self.phase_a_lights_module = None;
        self.telos.reset_for_module_leave(None);
        self.ithorian_alert_blend = 0.0;
        self.ithorian_alert_active_applied = false;
        self.t3m4_holocall_pc_inst = None;
        self.ensure_peragus_disturbance(scene);
        self.ensure_phase_a();
        self.sync_room_replacement_colliders(scene);
        if self.client.is_none() {
            self.pc = self.runner.server.party.controlled_creature();
            self.retire_promoted_pc_instance(false);
        }
        if let Some(side) = self.client.as_mut() {
            // The party line is the load hold's, from the RenderClient's table, once the client has the area.
            side.hold = true;
            return Ok(());
        }
        // The members the simulation placed stand where the scene's do (within half a metre).
        let members = &self.runner.server.party.creatures[1.min(self.runner.server.party.creatures.len())..];
        let matched = members.iter().filter(|id| self.instances.contains_key(id)).count();
        println!("ui: party members matched to the scene in {module}: {matched} of {}", members.len());
        Ok(())
    }

    // --- the render client (`--client messages`) ------------------------------------------------------------------

    /// The frames waiting in the client's ring (`Link::pump_client`: CNetLayer::ProcessReceivedFrames(1)).
    fn pump_ring(&mut self) -> Vec<Vec<u8>> {
        let Some(state) = self.runner.client_state_mut() else { return Vec::new() };
        let mut got = Pumped(Vec::new());
        state.link.pump_client(&mut got);
        got.0
    }

    pub fn client_frame(&mut self, scene: &mut Scene, mut play: Option<&mut Play>, dt: f32, paused: bool) -> u64 {
        if self.client.is_none() {
            return 0;
        }
        let frames = self.pump_ring();
        let mut controls: Vec<Control> = Vec::new();
        let mut made = 0;
        {
            let PlaySim { runner, client, .. } = self;
            let side = client.as_mut().expect("checked");
            // The client's pause flags as the 'P' handler asks them.
            side.rc.paused = paused;
            // The client's CSWParty (GetSWParty: the creature 'U' handler's IsPartyMember and member count), as the
            // server's party table has it.
            side.rc.updates.party = runner.server.party.creatures.clone();
            let peek = RunnerPeek::new(runner);
            for f in &frames {
                side.frames += 1;
                side.bytes += f.len() as u64;
                let mut control = |c: &Control| controls.push(*c);
                let mut io = ClientIo { scene: &mut *scene, peek: &peek, control: &mut control };
                let verdicts = side.rc.apply_frame(f, &mut io);
                made += verdicts.iter().filter(|(k, v)| *k == b'A' && v.is_ok()).count() as u64;
                if f.len() >= 3 && f[1] == 3 && f[2] == 8 {
                    // CClientExoAppInternal::UnloadModule deleted the client's module: until wave 4 makes it by message
                    // (3/1, 4/1) the viewer's area is the next one's.
                    side.rc.set_area(AreaInfo { module: runner.server.module.name.to_ascii_lowercase() });
                }
            }
        }
        for line in self.client_lines() {
            println!("{line}");
        }
        for c in &controls {
            for line in self.take_client_control(c, scene, play.as_deref_mut()) {
                println!("{line}");
            }
        }
        if !paused {
            let PlaySim { runner, client, .. } = self;
            let side = client.as_mut().expect("checked");
            let frame_us = (f64::from(dt) * 1e6).round() as u64;
            side.clock_us += frame_us;
            let peek = RunnerPeek::new(runner);
            let mut control = |_: &Control| {};
            let mut io = ClientIo { scene: &mut *scene, peek: &peek, control: &mut control };
            side.rc.frame(side.clock_us / 1000, frame_us, &mut io);
        } else if dt > 0.0 || self.runner.server.party.controlled_creature() != self.pc {
            // The game is paused: the game's server MainLoop still runs after the client's pump, its world
            // timer stopped and its client updates timed on the high-resolution timer (tsl-sim's `frame_paused`), so a
            // leader changed during the pause is handed over (5/2) and a module's first updates go on. The viewer's own
            // running frame (`frame`, the mirror) waits for the unpause, as before.
            let control_changed = self.runner.server.party.controlled_creature() != self.pc;
            let step_us = ((f64::from(dt) * 1e6).round() as u64).max(u64::from(control_changed));
            let PlaySim { runner, lenient, .. } = self;
            runner.frame_paused(step_us, lenient);
            // If the player just switched party leaders while paused, immediately pump the newly-emitted
            // 5/2 ObjControl record on this same frame so camera, sim.pc, HUD actions, and queue switch cleanly.
            if control_changed {
                let extra = self.pump_ring();
                let mut extra_controls = Vec::new();
                if !extra.is_empty() {
                    let PlaySim { runner, client, .. } = self;
                    if let Some(side) = client.as_mut() {
                        let peek = RunnerPeek::new(runner);
                        for f in &extra {
                            side.frames += 1;
                            side.bytes += f.len() as u64;
                            let mut control = |c: &Control| extra_controls.push(*c);
                            let mut io = ClientIo { scene: &mut *scene, peek: &peek, control: &mut control };
                            let _ = side.rc.apply_frame(f, &mut io);
                        }
                    }
                }
                for c in &extra_controls {
                    for line in self.take_client_control(c, scene, play.as_deref_mut()) {
                        println!("{line}");
                    }
                }
            }
        }
        // The bodies the client built again (a 'P' record's rebuild, client_appearance.rs): the driven creature and the
        // camera follow the new body.
        let rebuilt = self.client.as_mut().map(|s| s.rc.take_rebuilt()).unwrap_or_default();
        let had_rebuilt = !rebuilt.is_empty();
        for r in rebuilt {
            for line in self.client_rebuilt(&r, scene, play.as_deref_mut()) {
                println!("{line}");
            }
        }
        if paused && (made > 0 || had_rebuilt) {
            // Pose newly-created or rebuilt bodies even while paused so they never stall in bind/T-pose.
            let t = scene.time;
            scene.update(t);
        }
        self.sync_from_client(scene);
        self.sync_creature_force_sight(scene);
        self.sync_custom_placeable_overrides(scene);
        self.sync_peragus_prison_door_shield(scene);
        self.sync_peragus_t3m4_holocall(scene);
        self.sync_trap_animations(scene);
        for line in self.client_lines() {
            println!("{line}");
        }
        if let Some(side) = self.client.as_mut() {
            for line in side.rc.tally_due(side.clock_us / 1000) {
                println!("{line}");
            }
        }
        made
    }

    /// A body the client built again (client_appearance.rs `Rebuilt`): a creature --play drives moves to its new instance
    /// (its walker and camera kept: the same creature), the mirror's map follows it at `sync_from_client`. A first body
    /// of the creature the player controls (its 'P' rebuild came after the 5/2: ReAttachCamera's SetCameraFollow, the
    /// game's ) is taken over as a 5/2's.
    fn client_rebuilt(&mut self, r: &tsl_render::client_appearance::Rebuilt, scene: &mut Scene, play: Option<&mut Play>) -> Vec<String> {
        let mut lines = Vec::new();
        match r.old {
            Some(old) => {
                if self.pc_instance == Some(old) {
                    self.pc_instance = Some(r.new);
                }
                if let Some(p) = play
                    && p.instance == Some(old)
                {
                    p.instance = Some(r.new);
                    if p.motion.moved.remove(&old) {
                        p.motion.moved.insert(r.new);
                    }
                    if let Some(at) = p.motion.sim_at.remove(&old) {
                        p.motion.sim_at.insert(r.new, at);
                    }
                    scene.set_transform(r.new, p.player.pos, p.player.facing - std::f32::consts::FRAC_PI_2);
                    if scene.shadow_focus == Some(old) || scene.shadow_focus.is_none() {
                        scene.shadow_focus = Some(r.new);
                    }
                    lines.push(format!("ui: control: --play drives {:#x}'s new body, instance {} (was {old}: the client rebuilt it)", r.id, r.new));
                }
            }
            None => {
                let controlled = self.client.as_ref().and_then(|s| s.rc.player_creature()) == Some(r.id);
                let driven = play.as_ref().is_some_and(|p| p.instance == Some(r.new));
                if controlled && !driven {
                    let c = Control { id: r.id, instance: Some(r.new), camera_follow: true, applied: true };
                    lines.push(format!("ui: control: the player's creature {:#x} has its first body (instance {}): the camera follows it (ReAttachCamera)", r.id, r.new));
                    lines.extend(self.take_client_control(&c, scene, play));
                }
            }
        }
        lines
    }

    /// The RenderClient's lines and the server's client-update lines (tsl-sim's `client_update::take_log`: its 'A'
    /// and 'D' decisions, the frame check's `client: frame check:` line every 10 s) since the last call.
    fn client_lines(&mut self) -> Vec<String> {
        let mut lines = tsl_sim::client_update::take_log(&mut self.runner);
        if let Some(side) = self.client.as_mut() {
            lines.extend(side.rc.take_log());
        }
        lines
    }

    /// The maps the mirror, the lookups (`instance_of`, `instance_of_object`, `object_of_instance`, `followed_ids`)
    /// and the census read, made the RenderClient's table: every client object with an instance, the creature the
    /// viewer drives apart (--play moves it). A door seen with a new instance starts from the server's open state
    /// (as `rematch` starts one); a creature with a new instance starts its animation requests again.
    fn sync_from_client(&mut self, scene: &Scene) {
        let Some(side) = self.client.as_ref() else { return };
        let area = self.runner.server.area.as_ref();
        let mut instances = HashMap::new();
        let mut doors = HashMap::new();
        let mut placeables = HashMap::new();
        for o in side.rc.objects() {
            let Some(i) = o.instance else { continue };
            if scene.instances.get(i).is_none() {
                continue;
            }
            match o.kind {
                Kind::Creature if o.id != self.pc && o.block.fade_desired != 0 => {
                    instances.insert(o.id, i);
                }
                Kind::Creature => {}
                Kind::Door => {
                    let state = match self.doors.get(&o.id) {
                        Some(&(was, state)) if was == i => state,
                        _ => match area.and_then(|a| a.get(ObjectId(o.id))) {
                            Some(Thing::Door(d)) => d.current_open_state,
                            _ => 0,
                        },
                    };
                    doors.insert(o.id, (i, state));
                }
                Kind::Placeable => {
                    placeables.insert(o.id, i);
                }
                // The scene draws no trigger, and an item the game's makes has no model to draw (client_item.rs).
                Kind::Item | Kind::Trigger => {}
            }
        }
        for (id, i) in &instances {
            if self.instances.get(id) != Some(i) {
                self.shown.remove(id);
                self.requested.remove(id);
                self.hands.remove(id);
            }
        }
        // The driven creature's instance is the client's (a 3/8 or its 'D' takes it away).
        if self.pc_instance.is_some() && side.rc.instance_of(self.pc) != self.pc_instance {
            self.pc_instance = None;
        }
        // The conversations' client readiness ( of the speaker, listener and PC speaker
        // status 10 until the client has it) is this client's own object table; a creature is only ready once its 'P'
        // record has built a scene instance so cutscene animations (e.g. Kreia standing up) aren't played into empty air.
        self.runner.server.dialogue.client_objects = Some(
            side.rc
                .objects()
                .filter(|o| o.kind != Kind::Creature || o.instance.is_some())
                .map(|o| o.id)
                .collect(),
        );
        self.instances = instances;
        self.doors = doors;
        self.placeables = placeables;
    }

    /// The scene the client's objects were drawn in is gone (a module change: the viewer loaded the next module's
    /// before the simulation leaves its own): the frames still in the ring were written for the module left behind
    /// and are not applied (their scene is gone, and the unload's 3/8 that follows deletes every object they could
    /// reach), and the objects let go of their instances.
    fn client_leaves_scene(&mut self) {
        if self.client.is_none() {
            return;
        }
        let left = self.pump_ring();
        let Some(side) = self.client.as_mut() else { return };
        let bytes: usize = left.iter().map(Vec::len).sum();
        let kinds: Vec<String> = left.iter().filter(|f| f.len() >= 3).map(|f| format!("{}/{}", f[1], f[2])).collect();
        let mut detached = 0;
        for o in side.rc.objects.values_mut() {
            if o.instance.take().is_some() {
                detached += 1;
            }
            o.hid.clear();
        }
        println!(
            "ui: client: the module left behind: {} frames ({bytes} bytes) still in the ring not applied ({}), {detached} objects let go of their instances (their scene is gone; the unload's 3/8 deletes them)",
            left.len(),
            if kinds.is_empty() { "none".to_string() } else { kinds.join(" ") }
        );
    }

    /// A load waits for its hold (a load, a module change) under `--client messages`.
    pub fn hold_due(&self) -> bool {
        self.client.as_ref().is_some_and(|s| s.hold)
    }

    /// The load hold: the
    /// simulation's frames of 1/30 s, each followed by the client's pump (UpdateScreen order:
    /// CServerExoApp::MainLoop, then the client's layer), until a 'W' of stage 0xe has been applied (the first full
    /// update: a 5/1 that got through every stage) and the controlled creature's visible list has had its first full
    /// update (its perception's `last_update`), or `HOLD_FRAMES` (5 s of game time). Then the party line
    /// tools/slice.sh and tools/playthrough.py read, from the RenderClient's table. Nothing is drawn while it runs.
    pub fn load_hold(&mut self, scene: &mut Scene, mut play: Option<&mut Play>) {
        if let Some(p) = play.as_deref_mut() {
            let _ = self.apply_pending_pc_snap(scene, p);
        }
        self.sync_creature_force_sight(scene);
        if !self.hold_due() {
            return;
        }
        if let Some(side) = self.client.as_mut() {
            side.hold = false;
        }
        let module = self.runner.server.module.name.to_ascii_lowercase();
        // Parallel-prefetch all creature, door, and placeable models + textures + upgraded
        // environment textures into `scene.vfx.res` before pumping `'A'`/`'P'` records!
        if let Some(area) = self.runner.server.area.as_ref() {
            scene.prefetch_sim_area(area, &module);
        }
        // The gap log's look at the simulation (made and destroyed objects, a change of the controlled creature) goes on
        // through the hold, from where the load left the simulation: a script that switches the character at the
        // module's start (001EBO's a_bet3m4) does it inside the hold.
        crate::gap_log::frame(self);
        // The frames the load's own run wrote, first.
        let pumped_before = self.client.as_ref().map_or(0, |s| s.frames);
        // The hold's time on the wall clock (the log's: in a window nothing is drawn while it runs).
        let started = std::time::Instant::now();
        let mut records = self.client_frame(scene, play.as_deref_mut(), 0.0, true);
        let mut frames = 0u32;
        let done = |sim: &PlaySim| -> (bool, bool) {
            let trailer = sim.client.as_ref().is_some_and(|s| s.rc.last_trailer.is_some_and(|(stage, _)| stage == LAST_STAGE));
            let viewer = sim.runner.server.party.controlled_creature();
            let perceived = sim.runner.server.state(viewer).is_some_and(|s| s.perception.last_update != (0, 0));
            (trailer, perceived)
        };
        let mut state = done(self);
        while !(state.0 && state.1) && frames < HOLD_FRAMES {
            self.frame(HOLD_DT, scene);
            records += self.client_frame(scene, play.as_deref_mut(), HOLD_DT, false);
            crate::gap_log::frame(self);
            frames += 1;
            state = done(self);
        }
        // The load is over: a 'P' record
        // queues its creature's rebuild instead of rebuilding at once.
        if let Some(side) = self.client.as_mut() {
            side.rc.area_not_ready = false;
        }
        // The instances the hold made posed where they stand (Scene::update at the scene's own time, none passing): the
        // viewer's frames pose the scene only while the game runs, and a game paused at once after the load (105PER's
        // enemy sighted) would draw them in their bind pose, where the scene's own load had posed its objects.
        let t = scene.time;
        scene.update(t);
        let ms = (f64::from(frames) * f64::from(HOLD_DT) * 1000.0).round() as u64;
        let real_ms = started.elapsed().as_millis();
        let viewer = self.runner.server.party.controlled_creature();
        let tag = tsl_sim::dialogue::tag_of(&self.runner, viewer).map(|t| String::from_utf8_lossy(&t).into_owned()).unwrap_or_default();
        let (pumped, held, drawn) = self.client.as_ref().map_or((0, 0, 0), |s| (s.frames - pumped_before, s.rc.objects.len(), s.rc.objects().filter(|o| o.drawn()).count()));
        match state {
            (true, true) => println!("ui: client: load held {ms} ms ({frames} frames, {records} A records; {real_ms} ms of real time) until stage 0xe, the visible list of {viewer:#x} \"{tag}\" brought up to date; {pumped} frames from the server, the client holds {held} objects ({drawn} drawn)"),
            (trailer, perceived) => {
                let mut why = Vec::new();
                if !trailer {
                    let last = self.client.as_ref().and_then(|s| s.rc.last_trailer);
                    why.push(format!("no 'W' of stage 0xe applied (the last: {last:?})"));
                }
                if !perceived {
                    why.push(format!("the visible list of {viewer:#x} \"{tag}\" never brought up to date"));
                }
                println!("ui: client: load held {ms} ms ({frames} frames, {records} A records; {real_ms} ms of real time) stopped at the cap of {} ms: {}; {pumped} frames from the server, the client holds {held} objects ({drawn} drawn)", HOLD_MS, why.join("; "));
            }
        }
        // The members the client draws: the party's other creatures with an instance of the RenderClient's.
        let Some(side) = self.client.as_ref() else { return };
        let members = &self.runner.server.party.creatures[1.min(self.runner.server.party.creatures.len())..];
        let matched = members.iter().filter(|&&id| side.rc.objects.get(&id).is_some_and(|o| o.drawn())).count();
        println!("ui: party members matched to the scene in {module}: {matched} of {} (the render client's instances)", members.len());
    }

    /// The object is leaving the client: its 'D' asked for its fade-out (CSWCObject, the desired fade state
    /// 0), so the scene draws it only until the fade ends. Never under `match`.
    pub fn client_leaving(&self, id: u32) -> bool {
        self.client.as_ref().and_then(|s| s.rc.objects.get(&id)).is_some_and(|o| o.block.fade_desired == 0)
    }

    /// The object is a corpse the client's area keeps in its ring of four: the
    /// game's client draws it after the server destroyed it, until the ring retires it. Never under `match`.
    pub fn client_corpse(&self, id: u32) -> bool {
        self.client.as_ref().is_some_and(|s| s.rc.corpse_kept(id))
    }

    /// The world time in milliseconds the client update reads (`client_update::timer_now`), for the log's waits.
    pub fn world_ms(&self) -> u64 {
        tsl_sim::client_update::timer_now(&self.runner.server) / 1000
    }

    /// What a container's opening asks of the client, answered
    /// for the frame: each placeable the scene draws is a client placeable, its GetAnimationLength(0x138) the length of
    /// its model's animation the placeable anim base names 0x138 (GetAnimationName : animations.2da's row 0x138
    /// "close2open"), times 1000, 0 when the model has none; and with sound on
    /// Play3DOneShotSound plays the sample and answers its length.
    pub(crate) fn use_client(&mut self, scene: &Scene) {
        let area_id = self.runner.server.area_id();
        let area_objects = self.runner.server.area.as_ref().map_or(0, |a| a.objects.len());
        let sound_on = crate::ui_audio::active() || tsl_render::sound_calls::enabled();
        let key = (area_id, area_objects, self.placeables.len(), self.instances.len(), scene.instances.len(), self.pc, self.pc_instance, sound_on);
        if self.use_client_key == Some(key) {
            return;
        }
        self.use_client_key = Some(key);
        use tsl_render::animbase_objects::{placeable_animation_name, placeable_server_to_client};
        let open = tsl_actions::use_object::OPEN_ANIMATION_CLIENT as u16;
        let row = placeable_server_to_client(open);
        let name = placeable_animation_name(scene.animations.as_ref().and_then(|t| t.get(row as usize, "name")).unwrap_or(""), open);
        // Populate open_lengths for EVERY Thing::Placeable in the area (not only those in
        // self.placeables) so dynamically spawned body bags / corpses / broken droids without a
        // close2open animation still receive 0.0 and play their placeableobjsnds.2da Opened sound
        // instead of taking the silent None => HALF_SECOND fallback (R2-38).
        let mut lengths: HashMap<u32, f64> = HashMap::new();
        let mut creature_anims: HashMap<u32, (tsl_render::client_anim::AnimSet, Vec<std::rc::Rc<tsl_formats::mdl::Model>>)> = HashMap::new();
        if let Some(area) = self.runner.server.area.as_ref() {
            for (&oid, thing) in &area.objects {
                match thing {
                    Thing::Placeable(_) => {
                        let length = self
                            .placeables
                            .get(&oid.0)
                            .and_then(|&i| scene.instances.get(i))
                            .and_then(|inst| tsl_render::anim::find_animation(&inst.chain, &name))
                            .map_or(0.0, |a| if a.length <= 0.0 { 0.0 } else { f64::from(a.length) * 1000.0 });
                        lengths.insert(oid.0, length);
                    }
                    Thing::Creature(_) => {
                        if let Some(inst_i) = self.instance_of(oid.0)
                            && let Some(inst) = scene.instances.get(inst_i)
                            && let Some(client) = inst.client.as_ref()
                        {
                            creature_anims.insert(oid.0, (client.anim.set, inst.chain.clone()));
                        }
                    }
                    _ => {}
                }
            }
        }
        let anim_info: Option<tsl_sim::use_client::AnimInfo> = scene.animations.clone().map(|two_da| {
            let anim_table = scene.anim_table.clone();
            std::rc::Rc::new(move |creature_id: u32, animation: u16| -> Option<(f32, i32)> {
                let (set, chain) = creature_anims.get(&creature_id)?;
                let anim_name = tsl_render::client_anim::animation_name(&two_da, animation, set)?;
                let length_ms = tsl_render::anim::find_animation(chain, &anim_name)
                    .map_or(0.0, |a| if a.length <= 0.0 { 0.0 } else { a.length * 1000.0 });
                let fire_and_forget = i32::from(anim_table.fire_and_forget(animation, set));
                Some((length_ms, fire_and_forget))
            }) as tsl_sim::use_client::AnimInfo
        });
        let play_sound: Option<tsl_sim::use_client::PlaySound> = sound_on.then(|| {
            std::rc::Rc::new(|sound: &[u8], at: [f32; 3]| {
                let resref = String::from_utf8_lossy(sound).into_owned();
                let ms = crate::ui_audio::with(|a| a.one_shot_3d(&resref, at, 0x16)).unwrap_or(0);
                if ms == 0 && tsl_render::sound_calls::enabled() && !resref.is_empty() {
                    tsl_render::sound_calls::push(tsl_render::sound_calls::Call::Bolt { sound: resref, at, group: 0x16 });
                }
                ms
            }) as tsl_sim::use_client::PlaySound
        });
        let play_sound_2d: Option<tsl_sim::use_client::PlaySound2d> = sound_on.then(|| {
            std::rc::Rc::new(|sound: &[u8]| {
                let resref = String::from_utf8_lossy(sound).into_owned();
                if !resref.is_empty() {
                    let ms = crate::ui_audio::with(|a| a.one_shot_2d(&resref, 0x16)).unwrap_or(0);
                    if ms == 0 && tsl_render::sound_calls::enabled() {
                        tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot2d { sound: resref, group: 0x16, volume: 0 });
                    }
                }
            }) as tsl_sim::use_client::PlaySound2d
        });
        let voice_chat: Option<tsl_sim::use_client::VoiceChat> = sound_on.then(|| {
            std::rc::Rc::new(|object: u32, chat: u8| {
                tsl_render::sound_calls::push(tsl_render::sound_calls::Call::SoundSet { object, entry: u16::from(chat), server: None });
            }) as tsl_sim::use_client::VoiceChat
        });
        self.runner.server.use_client = tsl_sim::use_client::UseClient { open_lengths: Some(lengths), play_sound, play_sound_2d, voice_chat, anim_info };
    }

    /// door_client.rs's sound tables from the install the simulation reads.
    fn load_door_sounds(&self) -> Option<tsl_render::door_client::DoorSounds> {
        let table = |name: &str| {
            let bytes = self.runner.server.resman.read(name, tsl_formats::ResType(2017)).ok().flatten()?;
            tsl_formats::twoda::TwoDA::parse(&bytes).ok()
        };
        Some(tsl_render::door_client::DoorSounds { doortypes: table("doortypes")?, genericdoors: table("genericdoors")?, sounds: table("placeableobjsnds")? })
    }

    /// Accumulates fractional microseconds across high-FPS frames so sim time never drifts.
    fn accumulate_sim_dt_us(&mut self, dt: f32) -> u64 {
        let total = f64::from(dt.max(0.0)) * 1e6 + self.sim_dt_us_rem;
        let whole = total.floor() as u64;
        self.sim_dt_us_rem = total - (whole as f64);
        whole
    }

    /// Accumulates fractional milliseconds across high-FPS frames (`> 1000 FPS` where `dt < 1 ms`)
    /// so `placeable_driver` open/close animations & timers stay 100% real-time with zero truncation.
    fn accumulate_placeable_dt_ms(&mut self, dt: f32) -> u32 {
        let total = f64::from(dt.max(0.0)) * 1000.0 + self.placeable_dt_ms_rem;
        let whole = total.floor() as u32;
        self.placeable_dt_ms_rem = total - f64::from(whole);
        whole
    }

    /// Whether Redeemed Action Combat currently owns live creature-vs-creature combat in this area
    /// (excluding turret/swoop minigames and active dialogue/cutscene sequences).
    fn redeemed_owns_live_combat(&self) -> bool {
        if !self.redeemed_live_active || self.runner.server.area_header.has_mini_game != 0 {
            return false;
        }
        let in_dialog = self.runner.server.dialogue.gui_state != 0
            || (self.runner.server.dialogue.gui_owner != 0 && self.runner.server.dialogue.gui_owner != INVALID)
            || self.runner.server.cutscene.camera_mode != 0;
        !in_dialog
    }

    /// Suppresses colliding classic `tsl-sim` turn-based creature-vs-creature combat rounds and
    /// `in_combat` flags while Redeemed Action Combat is live (e.g. when a Peragus terminal
    /// activates an allied/patrolling mining or repair droid alongside hostile droids), while
    /// strictly preserving door/placeable Bash actions!
    fn suppress_classic_combat_for_redeemed(&mut self) {
        use tsl_nwscript::commands::actions::kind;
        if !self.redeemed_owns_live_combat() {
            return;
        }
        let Some(area) = self.runner.server.area.as_ref() else {
            return;
        };
        let is_door_or_placeable = |tid: u32| -> bool {
            tid != INVALID
                && matches!(
                    area.objects.get(&ObjectId(tid)),
                    Some(Thing::Door(_) | Thing::Placeable(_))
                )
        };
        let creature_ids: Vec<u32> = area
            .list
            .iter()
            .filter_map(|oid| match area.objects.get(oid) {
                Some(Thing::Creature(_)) => Some(oid.0),
                _ => None,
            })
            .collect();

        // First collect per-creature combat action status while `area` is borrowed immutably.
        let mut to_clear: Vec<(u32, bool)> = Vec::new();
        for id in creature_ids {
            let has_bash_round = area
                .creature(ObjectId(id))
                .is_some_and(|c| c.data.combat_round.actions.iter().any(|a| is_door_or_placeable(a.target)));
            let has_bash_queue = self.runner.server.state(id).is_some_and(|s| {
                s.actions.nodes.iter().any(|n| {
                    matches!(n.kind, kind::ATTACK | kind::COMBAT) && is_door_or_placeable(n.object(0))
                })
            });
            let bashing_object = has_bash_round || has_bash_queue;
            let has_classic_creature_round = area
                .creature(ObjectId(id))
                .is_some_and(|c| c.data.combat_round.actions.iter().any(|a| !is_door_or_placeable(a.target)));
            let has_classic_queue = self.runner.server.state(id).is_some_and(|s| {
                s.actions.nodes.iter().any(|n| {
                    matches!(n.kind, kind::WAIT_FOR_END_OF_ROUND)
                        || (matches!(n.kind, kind::ATTACK | kind::COMBAT) && !is_door_or_placeable(n.object(0)))
                })
            });
            let in_classic_combat = tsl_sim::combat::in_combat(&self.runner, id);
            if has_classic_creature_round || has_classic_queue || (in_classic_combat && !bashing_object) {
                to_clear.push((id, bashing_object));
            }
        }

        for (id, bashing_object) in to_clear {
            let door_or_plc_targets: HashSet<u32> = self
                .runner
                .server
                .area
                .as_ref()
                .and_then(|a| a.creature(ObjectId(id)))
                .map(|c| {
                    c.data
                        .combat_round
                        .actions
                        .iter()
                        .map(|act| act.target)
                        .filter(|&tid| {
                            tid != INVALID
                                && matches!(
                                    self.runner.server.area.as_ref().and_then(|a| a.objects.get(&ObjectId(tid))),
                                    Some(Thing::Door(_) | Thing::Placeable(_))
                                )
                        })
                        .collect()
                })
                .unwrap_or_default();

            if let Some(st) = self.runner.server.state(id)
                && !st.actions.nodes.is_empty()
            {
                let keep_targets: HashSet<u32> = st
                    .actions
                    .nodes
                    .iter()
                    .filter(|n| matches!(n.kind, kind::ATTACK | kind::COMBAT))
                    .map(|n| n.object(0))
                    .filter(|&tid| {
                        tid != INVALID
                            && matches!(
                                self.runner.server.area.as_ref().and_then(|a| a.objects.get(&ObjectId(tid))),
                                Some(Thing::Door(_) | Thing::Placeable(_))
                            )
                    })
                    .collect();
                self.runner.server.state_mut(id).actions.nodes.retain(|n| {
                    if n.kind == kind::WAIT_FOR_END_OF_ROUND {
                        return false;
                    }
                    if matches!(n.kind, kind::ATTACK | kind::COMBAT) {
                        return keep_targets.contains(&n.object(0));
                    }
                    true
                });
            }

            if let Some(area) = self.runner.server.area.as_mut()
                && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(id))
            {
                c.data.combat_round.actions.retain(|a| door_or_plc_targets.contains(&a.target));
                if !bashing_object {
                    c.data.combat_round.taken = None;
                    c.data.combat_round.set(0xa84, 4, 0);
                    c.data.combat_round.set(0xaa8, 4, 0);
                    let clear_field = |fields: &mut Vec<(u16, u32)>, off: u16, val: u32| {
                        if let Some(f) = fields.iter_mut().find(|f| f.0 == off) {
                            f.1 = val;
                        } else if val != 0 {
                            fields.push((off, val));
                        }
                    };
                    clear_field(&mut c.data.combat_round.creature_fields, tsl_combat::creature_field::IN_COMBAT.0, 0);
                    clear_field(&mut c.data.combat_round.creature_fields, tsl_combat::creature_field::LAST_ATTACK_TARGET.0, INVALID);
                    clear_field(&mut c.data.combat_round.creature_fields, tsl_combat::creature_field::SECOND_TARGET.0, INVALID);
                }
            }
        }
    }

    /// One frame of the simulation, the scene following it.
    pub fn frame(&mut self, dt: f32, scene: &mut Scene) {
        static WALK_PROF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let prof = *WALK_PROF.get_or_init(|| std::env::var("PR_PROFILE_WALK").is_ok_and(|v| !v.is_empty() && v != "0"));
        let ts0 = prof.then(std::time::Instant::now);
        self.use_client(scene);
        tsl_sim::phase_d::drain_arcade_outcomes(&mut self.runner);
        if self.pack_mounted {
            self.poll_space_quests();
        }
        // Co-op's guest runs the host's game passively: paused frames (no AI, scripts or combat),
        // the host's creatures, doors and fights copied in (coop.rs).
        let dt_us = self.accumulate_sim_dt_us(dt);
        let ts1 = prof.then(std::time::Instant::now);
        if crate::coop::is_guest() {
            self.runner.frame_paused(dt_us, &mut self.lenient);
        } else {
            self.suppress_classic_combat_for_redeemed();
            self.runner.frame(dt_us, &mut self.lenient);
            self.suppress_classic_combat_for_redeemed();
        }
        let ts2 = prof.then(std::time::Instant::now);
        crate::coop::after_runner_frame(self, dt);
        self.apply_external_companion_poses();
        self.sync_door_swing_timings(scene);
        // The module change's decisions (a script's StartNewModule, a transition, MainLoop's
        // StartNewModule: tsl-sim's module_change.rs), one line each.
        for line in tsl_sim::module_change::take_log(&mut self.runner) {
            println!("scripts: {line}");
        }
        // The visual effects the server sent (tsl-sim's vfx.rs), on the scene (src/vfx.rs).
        let requests = self.runner.server.vfx.take();
        if !requests.is_empty() {
            let area = self.runner.server.area.as_ref();
            let appearance_of = |id: u32| area.and_then(|a| a.creature(ObjectId(id))).map(|c| c.data.stats.appearance_type as u32);
            let instance_of = |id: u32| self.instance_of_object(id);
            for r in &requests {
                scene.apply_sim_vfx(r, &instance_of, &appearance_of);
            }
        }
        if self.door_sounds.is_none() && tsl_render::sound_calls::enabled() {
            self.door_sounds = self.load_door_sounds();
        }
        self.sync_phase_a_lights(scene);
        self.sync_204tel_ithorian_emergency_lights(scene, dt);
        if self.pack_mounted {
            tsl_sim::phase_a::tick_bazaar_patrol(&mut self.runner, scene.time);
        }
        let ts3 = prof.then(std::time::Instant::now);
        self.mirror_doors_placeables(scene, dt);
        let ts4 = prof.then(std::time::Instant::now);
        self.sync_custom_placeable_overrides(scene);
        self.sync_peragus_prison_door_shield(scene);
        self.sync_peragus_t3m4_holocall(scene);
        self.sync_trap_animations(scene);
        let ts5 = prof.then(std::time::Instant::now);
        self.mirror_creatures(scene, dt);
        self.damage_numbers.update(dt);
        {
            let pc_id = self.pc;
            let redeemed_live = self.redeemed_live_active;
            let instances = &self.instances;
            let pc_instance = self.pc_instance;
            let client_ref = self.client.as_ref();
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
            self.telos.frame(
                dt,
                &mut self.runner,
                pc_id,
                redeemed_live,
                scene,
                &instance_of,
            );
        }
        if self.telos.take_placeables_dirty() {
            self.sync_area_placeables(scene);
        }
        if let (Some(t0), Some(t1), Some(t2), Some(t3), Some(t4), Some(t5)) = (ts0, ts1, ts2, ts3, ts4, ts5) {
            let t6 = std::time::Instant::now();
            let tot = (t6 - t0).as_secs_f64() * 1000.0;
            let fnum = self.runner.server.dialogue.frames;
            if tot > 3.5 || matches!(fnum, 20 | 50 | 100 | 150 | 200 | 300) {
                eprintln!(
                    "    [playsim-sub f={fnum:03}] tot={tot:.2}ms | pre={:.2} runner={:.2} vfx={:.2} mir_dp={:.2} cust={:.2} mir_cr={:.2}",
                    (t1 - t0).as_secs_f64() * 1000.0,
                    (t2 - t1).as_secs_f64() * 1000.0,
                    (t3 - t2).as_secs_f64() * 1000.0,
                    (t4 - t3).as_secs_f64() * 1000.0,
                    (t5 - t4).as_secs_f64() * 1000.0,
                    (t6 - t5).as_secs_f64() * 1000.0,
                );
            }
        }
    }

    fn strip_vanilla_guard(s: &str) -> &str {
        let t = s.trim();
        t.strip_prefix("__vanilla_guard_").unwrap_or(t)
    }

    fn placeable_model_matches(expected_model: Option<&str>, inst: &tsl_render::scene::Instance) -> bool {
        let Some(expected) = expected_model.map(str::trim).filter(|s| !s.is_empty()) else {
            return true;
        };
        let m_name = Self::strip_vanilla_guard(&inst.model.name);
        if !m_name.is_empty() {
            return m_name.eq_ignore_ascii_case(expected);
        }
        let p_model = Self::strip_vanilla_guard(&inst.placed.model);
        if !p_model.is_empty() {
            return p_model.eq_ignore_ascii_case(expected);
        }
        true
    }

    /// Ensures custom Phase A-D placeables (e.g. `pr_tel_ring_room`, `pr_ring_screen`,
    /// `pr_holonet_kiosk`) always carry their authoritative server `template` resref on their
    /// scene instance (including under `--client messages`, where `RenderClient` populates
    /// `placed.template` from object `tag`) and keeps the Separate Telos Cantina Dueling Ring
    /// Chamber & Patron Viewscreens exempt from `.vis`/walkmesh occlusion culling.
    ///
    /// Also drives the `204tel` Bachaani Plant (`plant_tel002` / `Tag == "smug_plant"`) Ithorian
    /// Security Containment Shield (`pr_tel_bachaani.glb` `pr_lid` `open_scale`) directly from
    /// retail `k_plant_heart.ncs` / `a_clear_plant.ncs`'s `local_boolean(36)`:
    /// `false` -> `"close"` (shield active), `true` -> `"open"` (shield retracted & hidden).
    fn sync_custom_placeable_overrides(&self, scene: &mut Scene) {
        let Some(area) = self.runner.server.area.as_ref() else { return };
        let is_swoop_paddock = tsl_sim::phase_d::is_swoop_track_module(&self.runner.server.module.name);
        let vanilla_only = tsl_render::planetary_lighting::vanilla_lighting_override_disabled();
        let mut bachaani_anims: Vec<(usize, &'static str)> = Vec::new();
        let mut moved_placeables: Vec<(usize, Vec3, f32)> = Vec::new();
        let mut template_changed = false;
        for (&id, &instance) in &self.placeables {
            let Some(Thing::Placeable(p)) = area.get(ObjectId(id)) else { continue };
            let Some(inst) = scene.instances.get_mut(instance) else { continue };
            let expected_model = tsl_world::rules::Rules::string(
                &self.runner.server.rules,
                tsl_world::rules::Table::Placeables,
                p.appearance as i32,
                "ModelName",
            )
            .filter(|(_, found)| *found)
            .map(|(b, _)| String::from_utf8_lossy(&b).trim().to_ascii_lowercase());
            if !Self::placeable_model_matches(expected_model.as_deref(), inst) {
                continue;
            }
            let end = p.template.iter().position(|&b| b == 0).unwrap_or(p.template.len());
            if let Ok(tpl) = std::str::from_utf8(&p.template[..end])
                && !tpl.is_empty()
                && !inst.placed.template.starts_with("__vanilla_guard_")
                && !inst.placed.template.eq_ignore_ascii_case(tpl)
            {
                inst.placed.template = tpl.to_string();
                template_changed = true;
            }
            if p.object.tag.eq_ignore_ascii_case(b"smug_plant")
                || inst.placed.template.eq_ignore_ascii_case("plant_tel002")
            {
                let shield_lowered = self.runner.server.state(id).is_some_and(|s| {
                    tsl_nwscript::commands::locals::value(
                        &s.locals,
                        36,
                        tsl_nwscript::commands::globals::Kind::Boolean,
                    ) != 0
                });
                bachaani_anims.push((instance, if shield_lowered { "open" } else { "close" }));
            }
            let is_always_visible_prop = is_swoop_paddock
                || inst.placed.template.eq_ignore_ascii_case("pr_dist_rift")
                || inst.placed.template.eq_ignore_ascii_case("pr_261_snow")
                || inst.placed.template.eq_ignore_ascii_case("pr_tel_ring_room")
                || inst.placed.template.eq_ignore_ascii_case("pr_ring_door")
                || inst.placed.template.eq_ignore_ascii_case("pr_ring_screen")
                || inst.placed.template.eq_ignore_ascii_case("pr_swoop_paddock")
                || inst.placed.template.eq_ignore_ascii_case("pr_exc_cargo_bay")
                || inst.placed.template.eq_ignore_ascii_case("pr_tsf_wing_glb")
                || inst.placed.template.eq_ignore_ascii_case("pr_tsf_arch_glb")
                || inst.placed.template.eq_ignore_ascii_case("pr_cit_yard")
                || inst.placed.template.eq_ignore_ascii_case("pr_cit_ts40")
                || inst.placed.template.eq_ignore_ascii_case("pr_cit_cx9")
                || inst.placed.template.eq_ignore_ascii_case("pr_cit_aegis4")
                || inst.placed.template.eq_ignore_ascii_case("pr_cit_viperk")
                || inst.placed.template.eq_ignore_ascii_case("pr_cit_verdant7")
                || tsl_sim::citadel_offgrid_rooms::is_vis_exempt_template(&inst.placed.template)
                || p.object.tag.starts_with(b"pr_rift_")
                || p.object.tag.starts_with(b"pr_tsf_")
                || p.object.tag.starts_with(b"pr_m074_")
                || p.object.tag.starts_with(b"pr_cit_")
                || p.object.tag.starts_with(b"pr_yard_")
                || p.object.tag.starts_with(b"pr_orb_")
                || p.object.tag.eq_ignore_ascii_case(b"pr_261_rift")
                || p.object.tag.eq_ignore_ascii_case(b"pr_261_snow")
                || p.object.tag.eq_ignore_ascii_case(b"pr_tel_ring_rm")
                || p.object.tag.eq_ignore_ascii_case(b"pr_tel_ring_en")
                || p.object.tag.eq_ignore_ascii_case(b"pr_tel_ring_ex")
                || p.object.tag.eq_ignore_ascii_case(b"pr_ring_scr_1")
                || p.object.tag.eq_ignore_ascii_case(b"pr_ring_scr_2")
                || p.object.tag.eq_ignore_ascii_case(b"pr_swp_paddock")
                || p.object.tag.eq_ignore_ascii_case(b"pr_swp_exit")
                || p.object.tag.eq_ignore_ascii_case(b"pr_exc_cargo_rm")
                || p.object.tag.eq_ignore_ascii_case(b"pr_exc_airlock")
                || p.object.tag.eq_ignore_ascii_case(b"pr_exc_manif")
                || p.object.tag.starts_with(b"pr_ta_cr");
            if is_always_visible_prop {
                inst.force_visible = true;
                inst.sight.visible = true;
            }
            let server_pos = Vec3::from(p.object.position());
            let server_facing = f32::from_bits(p.bearing);
            let mdl_for_bench = if !inst.model.name.is_empty() {
                inst.model.name.as_str()
            } else {
                inst.placed.model.as_str()
            };
            let corrected_bench = (!vanilla_only)
                .then(|| {
                    tsl_render::env_overhaul::corrected_telos_fountain_bench_facing(
                        &self.runner.server.module.name,
                        mdl_for_bench,
                        server_pos.to_array(),
                        server_facing,
                    )
                })
                .flatten();
            let effective_facing = corrected_bench.unwrap_or(server_facing);
            let pos_diff_sq = (Vec3::from(inst.placed.position) - server_pos).length_squared();
            let yaw_diff = ((inst.placed.facing - effective_facing + std::f32::consts::PI)
                .rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI)
                .abs();
            if pos_diff_sq > 1e-4
                || ((is_always_visible_prop || corrected_bench.is_some()) && yaw_diff > 1e-3)
            {
                moved_placeables.push((instance, server_pos, effective_facing));
            }
        }
        // Keep the flush `207tel` Dueling Ring `DOR_TEL14` blast door (`pr_tel_ring_dr`) exempt
        // from room-wall `.vis` culling so it never disappears into a void at `TEL_RING_DOOR_POS`.
        for (&id, &(instance, _)) in &self.doors {
            let Some(Thing::Door(d)) = area.get(ObjectId(id)) else { continue };
            if d.object.tag.eq_ignore_ascii_case(b"pr_tel_ring_dr")
                && let Some(inst) = scene.instances.get_mut(instance)
            {
                inst.force_visible = true;
                inst.sight.visible = true;
            }
        }
        if template_changed {
            scene.redeemed_override_gen = scene.redeemed_override_gen.wrapping_add(1);
        }
        for (instance, server_pos, server_facing) in moved_placeables {
            scene.set_transform(instance, server_pos, server_facing);
        }
        for (instance, anim) in bachaani_anims {
            if !scene.set_animation(instance, &[anim])
                && let Some(inst) = scene.instances.get_mut(instance)
                && inst.animations.first().is_some_and(|n| {
                    n.eq_ignore_ascii_case("open")
                        || n.eq_ignore_ascii_case("close")
                        || n.eq_ignore_ascii_case("close2open")
                        || n.eq_ignore_ascii_case("open2close")
                        || n.eq_ignore_ascii_case("on")
                        || n.eq_ignore_ascii_case("off")
                        || n.eq_ignore_ascii_case("off2on")
                        || n.eq_ignore_ascii_case("on2off")
                })
            {
                // Clear any conflicting container clip on the vanilla carrier `.mdl` so
                // `redeemed_glb::resolve_placeable_lid_target` reads `scene.requested_anim`.
                inst.animations.clear();
            }
        }
    }

    /// Syncs every trap trigger's server animation (`0x27a0` `TRAP_SEEN` -> `"detect"` bubble
    /// `0x279f` `TRAP_HIDDEN` -> `"default"`) onto its scene trap model in both `--client messages`
    /// and `--client match` modes.
    fn sync_trap_animations(&self, scene: &mut Scene) {
        let Some(area) = self.runner.server.area.as_ref() else { return };
        for (&oid, thing) in &area.objects {
            let Thing::Trigger(tr) = thing else { continue };
            if tr.is_trap == 0 {
                continue;
            }
            scene.trap_model_sync_animation(oid.0, tr.object.animation as u16);
        }
    }

    /// Aligns newly-swinging doors' walkmesh commit deadlines (`runner.swinging`) with their actual
    /// scene opening animation motion duration so closed doors stay solid until their panels visibly
    /// part while never leaving an invisible wall across an already-open doorway (for example,
    /// Harbinger's `dor_har02` has a 5.0 s `opening1` clip whose leaves finish moving well before
    /// the tail hold, and Peragus `dor_per01`..`dor_per06` omit explicit `"door"` events).
    fn sync_door_swing_timings(&mut self, scene: &Scene) {
        self.door_timed.retain(|id| self.runner.swinging.iter().any(|(d, _)| d == id));
        let Some(area) = self.runner.server.area.as_ref() else { return };
        let clock = self.runner.server.clock;
        for (door_id, due) in &mut self.runner.swinging {
            if !self.door_timed.insert(*door_id) {
                continue;
            }
            let Some(Thing::Door(d)) = area.get(ObjectId(*door_id)) else { continue };
            let state = d.current_open_state;
            if state == tsl_sim::door::CLOSED {
                continue;
            }
            let Some(&(instance, _)) = self.doors.get(door_id) else { continue };
            let Some(inst) = scene.instances.get(instance) else { continue };
            let name = if state == tsl_sim::door::OPEN_BACK { "opening2" } else { "opening1" };
            let Some(anim) = tsl_render::anim::find_animation(&inst.chain, name).or_else(|| tsl_render::anim::find_animation(&inst.chain, "opening1")) else {
                continue;
            };
            if anim.length > 0.0 {
                let motion_end = Self::door_opening_motion_end_s(anim);
                let event = anim.events.iter().find(|e| e.name.eq_ignore_ascii_case("door")).map(|e| e.time);
                let wait_s = match event {
                    Some(ev) if ev > 0.0 => ev.min(motion_end.max(ev)).clamp(0.25, 1.25),
                    // Sliding / bulkhead doors without an explicit `"door"` event (Peragus
                    // `dor_per01..06`, Harbinger `dor_har01..02`, Telos `dor_tel14`) visually part
                    // wide enough to walk through by ~55% of actual leaf motion (capped at 0.80 s).
                    _ => (motion_end * 0.55).clamp(0.25, 0.80),
                };
                let ms = (wait_s * 1000.0).ceil() as u32;
                if let Some(later) = clock.later(ms) {
                    *due = later;
                }
            }
        }
    }

    /// Returns the last timestamp (in seconds) where any animated door leaf moves in `POSITION` or
    /// `ORIENTATION`, ignoring static tail-hold frames (such as Harbinger's `dor_har02`, whose 5.0 s
    /// `opening1` clip holds the already-open leaves stationary for the last several seconds).
    pub(crate) fn door_opening_motion_end_s(anim: &tsl_formats::mdl::Animation) -> f32 {
        use tsl_formats::mdl::Controller;
        let mut motion_end = 0.0f32;
        for node in &anim.nodes {
            for ctrl in &node.controllers {
                if ctrl.kind != Controller::POSITION && ctrl.kind != Controller::ORIENTATION {
                    continue;
                }
                let n = ctrl.keys();
                if n < 2 {
                    continue;
                }
                let last = ctrl.key(n - 1);
                if last.is_empty() {
                    continue;
                }
                let cmp_len = if ctrl.kind == Controller::ORIENTATION { 4 } else { 3 }.min(last.len());
                let mut end_idx = None;
                for i in (0..n - 1).rev() {
                    let k = ctrl.key(i);
                    if k.len() < cmp_len {
                        continue;
                    }
                    let diff = if ctrl.kind == Controller::ORIENTATION && cmp_len == 4 {
                        let dot: f32 = (0..4).map(|j| k[j] * last[j]).sum();
                        1.0 - dot.abs()
                    } else {
                        (0..cmp_len).map(|j| (k[j] - last[j]).abs()).fold(0.0f32, f32::max)
                    };
                    if diff > 1e-3 {
                        end_idx = Some((i + 1).min(n - 1));
                        break;
                    }
                }
                if let Some(idx) = end_idx {
                    let t = ctrl.times[idx];
                    if t.is_finite() && t > motion_end {
                        motion_end = t;
                    }
                }
            }
        }
        if motion_end > 0.05 { motion_end.min(anim.length.max(motion_end)) } else { anim.length }
    }

    /// The per-frame mirror of the doors and placeables: the server's open states shown by their animations and
    /// sounds, read directly from the server ( section 3: not the game's, which takes them from
    /// the door's and placeable's 'U'; wave 3 replaces it). Over the maps: under `--client messages` the RenderClient's
    /// table (`sync_from_client`).
    fn mirror_doors_placeables(&mut self, scene: &mut Scene, dt: f32) {
        // Under `--client messages` the doors' and placeables' open states come by the 'A' and 'U' records' animations and
        // the client objects' own AIUpdate (client_doors.rs `Things`): nothing is copied from the server, and the animation
        // names this function chooses by hand are not used.
        if self.client.is_some() {
            return;
        }
        let dt_ms = self.accumulate_placeable_dt_ms(dt);
        let Some(area) = self.runner.server.area.as_ref() else { return };
        for inst_idx in self.stale_scene_instances.drain(..) {
            let _ = scene.hide_object(inst_idx);
        }
        let snap_doors = std::mem::take(&mut self.doors_need_snap);
        for (&id, (instance, shown_state)) in self.doors.iter_mut() {
            let Some(Thing::Door(d)) = area.get(ObjectId(id)) else { continue };
            if d.current_open_state != *shown_state {
                let was = std::mem::replace(shown_state, d.current_open_state);
                if snap_doors {
                    scene.snap_door_animation(*instance, d.current_open_state);
                    continue;
                }
                // CSWCDoor::AnimationUpdate's opening or closing sound (door_client.rs).
                if let (Some(sounds), Some(inst)) = (&self.door_sounds, scene.instances.get(*instance))
                    && let Some(tsl_render::door_client::Effect::OneShot { resref, position, height, .. }) = sounds.for_change(d.appearance, d.generic_type, was, d.current_open_state, inst.placed.position)
                {
                    tsl_render::sound_calls::push(tsl_render::sound_calls::Call::Bolt { sound: resref, at: [position[0], position[1], position[2] + height], group: 0x16 });
                }
                let (once, then): (&[&str], &[&str]) = match (was, d.current_open_state) {
                    (_, tsl_sim::door::OPEN_FRONT) => (&["opening1"], &["opened1"]),
                    (_, tsl_sim::door::OPEN_BACK) => (&["opening2", "opening1"], &["opened2", "opened1"]),
                    (tsl_sim::door::OPEN_BACK, _) => (&["closing2", "closing1"], &["closed"]),
                    _ => (&["closing1"], &["closed"]),
                };
                scene.play_once(*instance, once, then, &["door"]);
            }
        }
        // The placeables as the client shows them (placeable_client.rs, object_base.rs): the
        // simulated open state, the transition animations and their sounds.
        {
            let resman = &self.runner.server.resman;
            let read = |name: &str| tsl_formats::twoda::TwoDA::parse(&resman.read(name, tsl_formats::ResType(2017)).ok().flatten()?).ok();
            self.placeable_driver.load(scene, read);
            // Under Match mode, dynamically spawn newly created simulation placeables (such as
            // dead Kinrath lootable body bags) and hide destroyed/emptied ones!
            let new_placeables: Vec<(u32, tsl_world::Placeable)> = area
                .list
                .iter()
                .filter(|oid| !self.placeables.contains_key(&oid.0))
                .filter_map(|&oid| match area.get(oid) {
                    Some(Thing::Placeable(p)) => Some((oid.0, p.as_ref().clone())),
                    _ => None,
                })
                .collect();
            for (pid, pdata) in new_placeables {
                if let Ok(inst_idx) = scene.add_sim_placeable(&pdata) {
                    self.placeables.insert(pid, inst_idx);
                }
            }
            let gone_placeables: Vec<(u32, usize)> = self
                .placeables
                .iter()
                .filter(|&(&pid, _)| area.get(ObjectId(pid)).is_none())
                .map(|(&pid, &inst)| (pid, inst))
                .collect();
            for (pid, inst) in gone_placeables {
                self.placeables.remove(&pid);
                let _ = scene.hide_object(inst);
            }
            for (&id, &instance) in self.placeables.iter() {
                let Some(Thing::Placeable(p)) = area.get(ObjectId(id)) else { continue };
                let position = p.object.position();
                for effect in self.placeable_driver.frame(scene, id, instance, tsl_render::object_base::Seen { open: p.open, animation: p.object.animation as u16, appearance: p.appearance, position }, dt_ms) {
                    let tsl_render::placeable_client::Effect::OneShot { resref, position, height, group } = effect;
                    tsl_render::sound_calls::push(tsl_render::sound_calls::Call::Bolt { sound: resref, at: [position[0], position[1], position[2] + height], group: group as u8 });
                }
            }
        }
        // Mirror trap triggers (planted mines, etc.) in `Match` mode so mines appear on doors/floors
        // and detonate with models + Explosion emitters (R2-50).
        let mut live_traps = HashSet::new();
        for (&oid, thing) in &area.objects {
            let Thing::Trigger(tr) = thing else { continue };
            if tr.is_trap == 0 {
                continue;
            }
            live_traps.insert(oid.0);
            if self.traps.insert(oid.0) {
                let corners: Vec<[f32; 3]> = if tr.points.is_empty() {
                    vec![tr.object.position()]
                } else {
                    tr.points.iter().map(|v| v.map(f32::from_bits)).collect()
                };
                scene.trap_model_add(oid.0, tr.trap_type, corners);
            }
        }
        // Drain authoritative server trap trigger deletions (`mode == 1` exploded, `mode == 2`
        // disarmed, else instant delete) so mine blasts on doors/floors play `activate` + sound
        // and clean up cleanly in `Match` mode just like `Messages` mode.
        for deleted in tsl_sim::presentation::take_trap_triggers_deleted(&mut self.runner) {
            self.traps.remove(&deleted.trigger);
            match deleted.mode {
                1 => scene.trap_explodes(deleted.trigger, deleted.trap_type, deleted.position),
                2 => scene.trap_disarmed(deleted.trigger),
                _ => {
                    scene.trap_model_delete(deleted.trigger);
                }
            }
        }
        let gone_traps: Vec<u32> = self.traps.iter().copied().filter(|id| !live_traps.contains(id)).collect();
        for gone in gone_traps {
            self.traps.remove(&gone);
            if !scene.trap_is_finishing(gone) {
                scene.trap_disarmed(gone);
            }
        }
    }

    /// Synchronizes dynamically spawned or deleted simulation placeables (such as `261tel`'s
    /// post-HK-50 Force Disturbance Rift `pr_261_rift` and Polar Vision Snowscape `pr_261_snow`)
    /// into `Scene` in BOTH `Match` and `Messages` modes. Returns `true` when any placeable was
    /// spawned or removed.
    pub fn sync_area_placeables(&mut self, scene: &mut Scene) -> bool {
        if self.client.is_some() {
            self.runner.frame_paused(1, &mut self.lenient);
            let frames = self.pump_ring();
            let mut applied = 0usize;
            if !frames.is_empty() {
                let PlaySim { runner, client, .. } = self;
                if let Some(side) = client.as_mut() {
                    let peek = RunnerPeek::new(runner);
                    let mut ignored = |_: &Control| {};
                    for f in &frames {
                        side.frames += 1;
                        side.bytes += f.len() as u64;
                        let mut io = ClientIo { scene: &mut *scene, peek: &peek, control: &mut ignored };
                        applied += side.rc.apply_frame(f, &mut io).len();
                    }
                }
            }
            self.sync_from_client(scene);
            self.sync_custom_placeable_overrides(scene);
            return applied > 0;
        }
        let Some(area) = self.runner.server.area.as_ref() else { return false };
        let mut changed = false;
        // Reconcile any newly spawned simulation doors (e.g. `207tel`'s flush bidirectional
        // `pr_tel_ring_dr` spawned by `ensure_phase_a()` after a classic-init `rematch`) with
        // their matching `Scene` `ObjectKind::Door` instance before hiding stale instances.
        let unbound_doors: Vec<(u32, Vec3, u8)> = area
            .list
            .iter()
            .filter(|oid| !self.doors.contains_key(&oid.0))
            .filter_map(|&oid| match area.get(oid) {
                Some(Thing::Door(d)) => Some((oid.0, Vec3::from(d.object.position()), d.current_open_state)),
                _ => None,
            })
            .collect();
        for (did, at, cur_state) in unbound_doors {
            let taken: HashSet<usize> = self.doors.values().map(|&(i, _)| i).collect();
            if let Some((inst_idx, _)) = scene
                .instances
                .iter()
                .enumerate()
                .filter(|(i, inst)| {
                    inst.attach.is_none()
                        && inst.placed.kind == ObjectKind::Door
                        && !taken.contains(i)
                        && Vec3::from(inst.placed.position).distance(at) < 0.05
                })
                .min_by(|(_, a), (_, b)| {
                    Vec3::from(a.placed.position)
                        .distance(at)
                        .total_cmp(&Vec3::from(b.placed.position).distance(at))
                })
            {
                self.stale_scene_instances.retain(|&idx| idx != inst_idx);
                if scene.instances[inst_idx].hidden {
                    scene.instances[inst_idx].hidden = false;
                    changed = true;
                }
                self.doors.insert(did, (inst_idx, cur_state));
                self.doors_need_snap = true;
            }
        }
        for inst_idx in self.stale_scene_instances.drain(..) {
            if scene.hide_object(inst_idx) > 0 {
                changed = true;
            }
        }
        let new_placeables: Vec<(u32, tsl_world::Placeable)> = area
            .list
            .iter()
            .filter(|oid| !self.placeables.contains_key(&oid.0))
            .filter_map(|&oid| match area.get(oid) {
                Some(Thing::Placeable(p)) => Some((oid.0, p.as_ref().clone())),
                _ => None,
            })
            .collect();
        for (pid, pdata) in new_placeables {
            if let Ok(inst_idx) = scene.add_sim_placeable(&pdata) {
                self.placeables.insert(pid, inst_idx);
                changed = true;
            }
        }
        let gone_placeables: Vec<(u32, usize)> = self
            .placeables
            .iter()
            .filter(|&(&pid, _)| area.get(ObjectId(pid)).is_none())
            .map(|(&pid, &inst)| (pid, inst))
            .collect();
        for (pid, inst) in gone_placeables {
            self.placeables.remove(&pid);
            if scene.hide_object(inst) > 0 {
                changed = true;
            }
        }
        self.sync_custom_placeable_overrides(scene);
        self.sync_peragus_prison_door_shield(scene);
        changed
    }

    /// Drives the shimmering translucent blue energy forcefield film across Atton's holding cell
    /// door (`101per` `PrisonRoomDr` / `sw_door_per013`) strictly from live server state: active
    /// while `locked != 0`, door is closed, and `k_door_heart`'s `LocalBoolean(30) == 0`, toggling
    /// cleanly OFF the instant the Administration Level console disables the holding cell shield.
    pub(crate) fn sync_peragus_prison_door_shield(&self, scene: &mut Scene) {
        if !self.runner.server.module.name.eq_ignore_ascii_case("101per") {
            return;
        }
        let Some(area) = self.runner.server.area.as_ref() else { return };
        for (&id, &(instance, _)) in &self.doors {
            let Some(Thing::Door(d)) = area.get(ObjectId(id)) else { continue };
            let is_prison_door = d.object.tag.eq_ignore_ascii_case(b"PrisonRoomDr")
                || scene
                    .instances
                    .get(instance)
                    .is_some_and(|i| i.placed.template.eq_ignore_ascii_case("sw_door_per013"));
            if !is_prison_door {
                continue;
            }
            let released = self.runner.server.state(id).is_some_and(|s| {
                tsl_nwscript::commands::locals::value(
                    &s.locals,
                    30,
                    tsl_nwscript::commands::globals::Kind::Boolean,
                ) != 0
            });
            let shield_active =
                d.locked != 0 && d.current_open_state == tsl_sim::door::CLOSED && !released;
            scene.sync_door_energy_shield(instance, shield_active);
        }
    }

    /// Renders the Exile as a cyan hologram via the native hologram renderer during the `101per`
    /// Administration Console -> T3-M4 contact holocall (`101t3m4.dlg`), cleanly restoring normal
    /// solid rendering as soon as the comm conversation ends or the module changes.
    pub(crate) fn sync_peragus_t3m4_holocall(&mut self, scene: &mut Scene) {
        let active_holocall = self.runner.server.module.name.eq_ignore_ascii_case("101per")
            && tsl_sim::dialogue::running(&self.runner).is_some_and(|owner| {
                self.runner
                    .server
                    .dialogue
                    .owned(owner)
                    .is_some_and(|d| d.resref.eq_ignore_ascii_case("101t3m4"))
            });
        if active_holocall
            && let Some(pc_inst) = self.pc_instance
        {
            if let Some(prev) = self.t3m4_holocall_pc_inst
                && prev != pc_inst
            {
                scene.set_creature_hologram(prev, false);
            }
            scene.set_creature_hologram(pc_inst, true);
            self.t3m4_holocall_pc_inst = Some(pc_inst);
        } else if let Some(prev) = self.t3m4_holocall_pc_inst.take() {
            scene.set_creature_hologram(prev, false);
        }
    }

    /// Synchronizes `Scene` creature instances against the live simulation area in `Match` mode:
    /// hides stale/dismissed/mismatched creature instances and spawns newly added creatures (such
    /// as companions added in Party Selection) with immediate transforms. Returns `true` when any
    /// instance was hidden or spawned.
    pub fn sync_area_creatures(&mut self, scene: &mut Scene) -> bool {
        if self.client.is_some() {
            return false;
        }
        let Some(area) = self.runner.server.area.as_ref() else { return false };
        let mut changed = false;
        for inst_idx in self.stale_scene_instances.drain(..) {
            if scene.hide_object(inst_idx) > 0 {
                changed = true;
            }
        }
        let gone_creatures: Vec<(u32, usize)> = self
            .instances
            .iter()
            .filter(|&(&id, _)| area.creature(ObjectId(id)).is_none())
            .map(|(&id, &inst)| (id, inst))
            .collect();
        for (id, inst) in gone_creatures {
            self.instances.remove(&id);
            self.shown.remove(&id);
            self.requested.remove(&id);
            self.hands.remove(&id);
            self.injured.remove(&id);
            self.body_looks.remove(&id);
            self.looks_seen.remove(&id);
            self.stealth_shown.remove(&id);
            self.stealth_hidden.remove(&id);
            self.external_combat_companions.remove(&id);
            self.spawn_failed.remove(&id);
            scene.set_external_control(inst, false);
            if scene.hide_object(inst) > 0 {
                changed = true;
            }
        }
        // Guard against any party member bound to a mismatched scene template (e.g. stale companion
        // copy from an earlier party composition): hide the wrong model so the real one spawns below.
        let mismatched_party: Vec<(u32, usize)> = self
            .runner
            .server
            .party
            .creatures
            .iter()
            .skip(1)
            .copied()
            .filter_map(|pid| {
                let &inst = self.instances.get(&pid)?;
                let c = area.creature(ObjectId(pid))?;
                let tag = c.data.object.tag.as_slice();
                if tag.is_empty() {
                    return None;
                }
                let tpl = scene.instances.get(inst)?.placed.template.as_bytes();
                (!tpl.is_empty() && !tpl.eq_ignore_ascii_case(tag)).then_some((pid, inst))
            })
            .collect();
        for (id, inst) in mismatched_party {
            self.instances.remove(&id);
            self.shown.remove(&id);
            self.requested.remove(&id);
            self.hands.remove(&id);
            self.body_looks.remove(&id);
            self.external_combat_companions.remove(&id);
            scene.set_external_control(inst, false);
            if scene.hide_object(inst) > 0 {
                changed = true;
            }
        }
        self.spawn_failed.retain(|&id| area.creature(ObjectId(id)).is_some());
        let missing_creatures: Vec<(u32, tsl_world::Creature)> = area
            .list
            .iter()
            .map(|oid| oid.0)
            .filter(|&cid| {
                cid != self.pc
                    && !self.instances.contains_key(&cid)
                    && !self.spawn_failed.contains(&cid)
            })
            .filter_map(|cid| area.creature(ObjectId(cid)).map(|c| (cid, c.data.clone())))
            .collect();
        for (cid, data) in missing_creatures {
            match scene.add_sim_creature(&data) {
                Ok(inst_idx) => {
                    let pos = Vec3::from(data.object.position());
                    let o = data.object.orientation();
                    let yaw = if o[0] == 0.0 && o[1] == 0.0 { 0.0 } else { o[1].atan2(o[0]) };
                    scene.set_transform(inst_idx, pos, yaw - std::f32::consts::FRAC_PI_2);
                    self.instances.insert(cid, inst_idx);
                    if let Some(sig) = self.creature_look_sig(cid) {
                        self.body_looks.insert(cid, sig);
                    }
                    changed = true;
                }
                Err(_) => {
                    self.spawn_failed.insert(cid);
                }
            }
        }
        changed
    }

    /// True in `Match` mode when stale instances, dismissed creatures, mismatched party models, or
    /// newly added party members are waiting to be synchronized into `Scene` (even while paused).
    pub fn has_pending_creature_sync(&self, scene: &Scene) -> bool {
        if self.client.is_some() {
            return false;
        }
        if !self.stale_scene_instances.is_empty() {
            return true;
        }
        let Some(area) = self.runner.server.area.as_ref() else { return false };
        if self.instances.keys().any(|&id| area.creature(ObjectId(id)).is_none()) {
            return true;
        }
        self.runner.server.party.creatures.iter().skip(1).any(|&pid| {
            let Some(c) = area.creature(ObjectId(pid)) else { return false };
            match self.instances.get(&pid) {
                None => !self.spawn_failed.contains(&pid),
                Some(&inst) => {
                    let tag = c.data.object.tag.as_slice();
                    !tag.is_empty()
                        && scene.instances.get(inst).is_some_and(|i| {
                            !i.placed.template.is_empty() && !i.placed.template.as_bytes().eq_ignore_ascii_case(tag)
                        })
                }
            }
        })
    }

    /// Immediately synchronizes party/area creature changes into `Scene` in BOTH `Match` and
    /// `Messages` modes — including while the game is paused right after closing Party Selection.
    pub fn sync_party_now(&mut self, scene: &mut Scene, mut play: Option<&mut Play>) {
        if self.client.is_none() {
            if self.sync_area_creatures(scene) {
                let t = scene.time;
                scene.update(t);
            }
            self.sync_creature_force_sight(scene);
            return;
        }
        // Under `--client messages`, run one paused server update tick and pump the resulting
        // 'D' (dismissed) and 'A'/'P' (newly added) records immediately so the 3D scene updates
        // without waiting for unpause.
        self.runner.frame_paused(1, &mut self.lenient);
        let frames = self.pump_ring();
        let mut controls = Vec::new();
        let mut applied = 0usize;
        if !frames.is_empty() {
            let PlaySim { runner, client, .. } = self;
            if let Some(side) = client.as_mut() {
                let peek = RunnerPeek::new(runner);
                for f in &frames {
                    side.frames += 1;
                    side.bytes += f.len() as u64;
                    let mut control = |c: &Control| controls.push(*c);
                    let mut io = ClientIo { scene: &mut *scene, peek: &peek, control: &mut control };
                    let done = side.rc.apply_frame(f, &mut io);
                    applied += done.len();
                }
            }
        }
        for c in &controls {
            for line in self.take_client_control(c, scene, play.as_deref_mut()) {
                println!("{line}");
            }
        }
        let rebuilt = self.client.as_mut().map(|s| s.rc.take_rebuilt()).unwrap_or_default();
        let had_rebuilt = !rebuilt.is_empty();
        for r in rebuilt {
            for line in self.client_rebuilt(&r, scene, play.as_deref_mut()) {
                println!("{line}");
            }
        }
        if applied > 0 || had_rebuilt {
            let t = scene.time;
            scene.update(t);
        }
        self.sync_from_client(scene);
        self.sync_creature_force_sight(scene);
        self.sync_custom_placeable_overrides(scene);
    }

    /// Synchronizes live `GobSight` Force Sight colours for every simulated creature in the area
    /// (Exile, Visas, companions, and NPCs whose alignment shifted) across their body, attached
    /// head (`headhook`), and attached headgear (`gogglehook`) sharing `top_instance(i) == body`.
    pub(crate) fn sync_creature_force_sight(&self, scene: &mut Scene) {
        let Some(area) = self.runner.server.area.as_ref() else {
            return;
        };
        let inst_len = scene.instances.len();
        if inst_len == 0 {
            return;
        }
        if scene.gob_flags.sight.len() < inst_len {
            scene.gob_flags.sight.resize(inst_len, None);
        }

        let mut by_body: Vec<(usize, tsl_render::part_draw::GobSight)> =
            Vec::with_capacity(self.instances.len() + 1);
        let push_creature = |by_body: &mut Vec<(usize, tsl_render::part_draw::GobSight)>,
                             id: u32,
                             body: usize| {
            if body >= inst_len || id == INVALID {
                return;
            }
            let Some(cr) = area.creature(ObjectId(id)) else {
                return;
            };
            let override_col =
                tsl_sim::undivided::force_sight_override_colour(&self.runner.server, id);
            let sight = tsl_render::part_draw::GobSight::creature_with_colour(
                cr.data.stats.good_evil,
                cr.data.stats.race,
                override_col,
            );
            if let Some((_, existing)) = by_body.iter_mut().find(|(b, _)| *b == body) {
                *existing = sight;
            } else {
                by_body.push((body, sight));
            }
        };

        for (&id, &body) in &self.instances {
            push_creature(&mut by_body, id, body);
        }
        if let Some(body) = self.pc_instance
            && self.pc != INVALID
        {
            push_creature(&mut by_body, self.pc, body);
        }
        if by_body.is_empty() {
            return;
        }

        for i in 0..inst_len {
            let kind = scene.instances[i].placed.kind;
            if !matches!(kind, ObjectKind::Creature | ObjectKind::Item) {
                continue;
            }
            let mut top = i;
            for _ in 0..64 {
                match scene.instances.get(top).and_then(|inst| inst.attach) {
                    Some((parent, _)) => top = parent,
                    None => break,
                }
            }
            let Some(&(_, sight)) = by_body.iter().find(|&&(b, _)| b == top) else {
                continue;
            };
            let is_creature_part = kind == ObjectKind::Creature;
            let is_headgear = kind == ObjectKind::Item
                && scene.instances[i].attach.is_some_and(|(parent, _)| {
                    parent != top
                        && scene
                            .instances
                            .get(parent)
                            .is_some_and(|p| p.placed.kind == ObjectKind::Creature)
                });
            if is_creature_part || is_headgear {
                scene.gob_flags.sight[i] = Some(sight);
            }
        }
    }

    /// The per-frame mirror of the creatures: the attacks, bolts and swings the server resolved, and each creature
    /// the server moves driven where it has it with its animation (read directly from the server: not the game's
    /// which takes them from the creature's 'U', wave 3 replaces it). Over the maps: under
    /// `--client messages` the RenderClient's table (`sync_from_client`).
    pub(crate) fn mirror_creatures(&mut self, scene: &mut Scene, dt: f32) {
        if self.runner.server.area.is_none() {
            return;
        }
        // The creatures as the client shows those the server moves (Scene::drive_creature):
        // the server's animation (the walk's, a script's PlayAnimation in
        // `motion.animation`, the combat round's in the object's) when it changes, the walk's
        // run flag, the client's turns.
        // The attacks the server resolved, on the attackers' client creatures: an attack
        // animation with its round (src/combat_fx.rs: the swing, the target's reaction, the
        // "hit" event), else the swing alone; and the bolts (message 0x22/2).
        let picks = std::mem::take(&mut self.runner.server.client_attacks);
        let combat = std::mem::take(&mut self.runner.server.client_combat);
        let mut with_round = Vec::new();
        scene.combat_fx.player = self.pc;
        // `--client messages`: the rounds come with the attackers' 'U' records (the 0x4 bit's attack list
        // dispatch table : client_update.rs); the server's pick of each attack's row (asked of the attacker's client creature)
        // is kept for them, and neither the rounds nor a swing alone are played from the server's side here.
        let client_rounds = self.client.is_some();
        let suppress_classic_fx = self.redeemed_owns_live_combat();
        for round in &combat.rounds {
            for a in &round.attacks {
                self.record_classic_attack(round.attacker, a, suppress_classic_fx);
            }
        }
        let target_is_object = |tid: u32| -> bool {
            matches!(
                self.runner.server.area.as_ref().and_then(|a| a.objects.get(&ObjectId(tid))),
                Some(Thing::Door(_) | Thing::Placeable(_))
            )
        };
        if let Some(side) = self.client.as_mut() {
            for &(attacker, row, ms) in &picks {
                if row > 0 {
                    side.rc.updates.attack_rows.insert(attacker, (row as u16, ms));
                }
            }
        }
        for round in combat.rounds.iter().filter(|_| !client_rounds) {
            if suppress_classic_fx && !round.attacks.iter().any(|a| target_is_object(a.target.server().raw())) {
                continue;
            }
            let Some(instance) = self.instance_of(round.attacker) else { continue };
            let Some(&(_, row, _)) = picks.iter().rev().find(|p| p.0 == round.attacker && p.1 > 0) else { continue };
            with_round.push(round.attacker);
            let attacks: Vec<tsl_render::combat_fx::AttackData> = round
                .attacks
                .iter()
                .map(|a| tsl_render::combat_fx::AttackData::from_update(round.attacker, a.target.server().raw(), a.w12, a.w14, a.w08, a.b5c, a.w64, a.damage, a.b40, a.b48, a.b3a))
                .collect();
            let appearance_of = |id: u32| self.appearance_of(id);
            let instance_of = |id: u32| self.instance_of_object(id);
            scene.client_attack_round(instance, round.animation, row as u16, &attacks, &appearance_of, &instance_of);
        }
        for (attacker, row, ms) in picks.into_iter().filter(|_| !client_rounds && !suppress_classic_fx) {
            if let Some(instance) = self.instance_of(attacker)
                && row > 0
                && !with_round.contains(&attacker)
            {
                scene.client_attack(instance, row as u16, ms);
            }
        }
        let pc_at = self.position(self.pc);
        for s in &combat.shots {
            if suppress_classic_fx && !target_is_object(s.target) {
                continue;
            }
            // : only players within 250 m of where the bolt starts or lands.
            let far = |p: [f32; 3]| pc_at.is_some_and(|c| c.distance_squared(Vec3::from(p)) > 62500.0);
            if far(s.origin) && far(s.point) {
                continue;
            }
            let Some(attacker) = self.instance_of(s.attacker) else { continue };
            let target = self.instance_of_object(s.target);
            // The Force shield's row (GetForceShield over the server creature's effects) and the
            // appearance, for a target the client has as a creature.
            let shield = self.instance_of(s.target).and_then(|_| {
                let c = self.runner.server.area.as_ref()?.creature(ObjectId(s.target))?;
                Some((tsl_render::combat_fx::force_shield(&c.data.effects), c.data.stats.appearance_type as u32))
            });
            scene.launch_bolt(attacker, target, s.target, s.origin, s.point, s.travel, s.result, s.hand, s.ammunition, s.sniper, s.onward, shield);
        }
        // What the swings' "hit" events read of their targets: the hit points the
        // client was last sent and IsDebilitated(1).
        let targets: Vec<u32> = scene.combat_fx.swings.iter().map(|s| s.data.target).collect();
        scene.combat_fx.states.clear();
        scene.combat_fx.shielded.clear();
        for id in targets {
            let Some(c) = self.runner.server.area.as_ref().and_then(|a| a.creature(ObjectId(id))) else { continue };
            // `--client messages`: the client creature's stats as the 'U' 0x400 bit last brought it (sent for the
            // player's own creature and friendly ones only); a creature never sent one keeps the server's value here
            // (counted: the stats block an 'A' makes is not held).
            let sent = self.client.as_ref().and_then(|s| s.rc.creature_block(id)).and_then(|b| b.hit_points());
            if self.client.is_some() && sent.is_none() {
                self.hit_points_read += 1;
            }
            let hit_points = sent.unwrap_or(c.data.object.current_hp as i16);
            let debilitated = tsl_sim::creature_stats::debilitated(&self.runner, id, true).unwrap_or(false);
            scene.combat_fx.states.insert(id, tsl_render::combat_fx::CreatureState { hit_points, debilitated });
            if tsl_render::combat_fx::force_shield(&c.data.effects) != 0 {
                scene.combat_fx.shielded.insert(id);
            }
        }
        // Under Match mode, auto-spawn scene instances for ALL newly created live creatures in the
        // area (recruited companions like Kreia/Atton/T3-M4, encounter-spawned Peragus Mining Droids,
        // script-spawned Sith Assassins/HK-50s/NPCs), hide any stale/mismatched/dismissed instances,
        // and clean up removed companions cleanly.
        self.sync_area_creatures(scene);
        // What each client creature asks of its server creature (SetAnimation's dead gate,
        // GetPauseReadyAnimation's injured pause) and its appearance row (the death's effect).
        let mut shown: Vec<(u32, usize)> = self
            .instances
            .iter()
            .filter(|&(&id, &i)| id != self.pc && Some(i) != self.pc_instance)
            .map(|(&id, &i)| (id, i))
            .collect();
        if let Some(pc) = self.pc_instance.filter(|_| self.pc != INVALID) {
            shown.push((self.pc, pc));
        }
        for (id, instance) in shown {
            // A weapon switch (an item in a hand that is not the one before): attach the weapon meshes, update the
            // anim base weapon class and audio, and play the draw on swaps. `--client messages`: the 'P' record's
            // equipment entries handle all of this in client_appearance.rs.
            if self.client.is_none()
                && self.runner.creature_of(id).is_some()
            {
                // Rebuild companion/NPC body when worn armor/clothing, headgear, or appearance changes.
                if id != self.pc
                    && let Some(sig) = self.creature_look_sig(id)
                {
                    let prev_body = self.body_looks.insert(id, sig);
                    if prev_body.is_some_and(|p| p != sig)
                        && let Some(data) = self.runner.creature_of(id).map(|cr| cr.data.clone())
                        && let Ok(built) = scene.add_sim_creature(&data)
                    {
                        let old = instance;
                        if old != built {
                            let _ = scene.hide_object(old);
                        }
                        self.instances.insert(id, built);
                        self.shown.remove(&id);
                        self.requested.remove(&id);
                        self.hands.remove(&id);
                        continue;
                    }
                }
                let Some(c) = self.runner.creature_of(id) else { continue };
                let slot_item = |mask: u32| c.data.equipment.iter().find(|(m, _)| *m == mask).map(|(_, item)| item);
                let now = (slot_item(0x10).map_or(0, |i| i.object.id.0), slot_item(0x20).map_or(0, |i| i.object.id.0));
                let prev = self.hands.insert(id, now);
                if prev != Some(now) {
                    let body_base = slot_item(0x02).map(|i| i.base_item as u32);
                    let right_var = slot_item(0x10).map(|i| (i.base_item as u32, i.model_variation));
                    let left_var = slot_item(0x20).map(|i| (i.base_item as u32, i.model_variation));
                    let gender = c.data.stats.gender;
                    let row = c.data.stats.appearance_type as usize;
                    let unarmed_style = c.data.stats.rules.feats.contains(&207);
                    scene.equip_hands(instance, id, row, gender, unarmed_style, right_var, left_var, body_base);
                    // Re-sync stealth alpha on newly spawned weapon instances if creature is cloaked.
                    self.stealth_shown.remove(&id);
                    if prev.is_some() {
                        scene.client_draw(instance);
                        // In Redeemed combat mode, rebuilding the PC instance on an active weapon
                        // equip/unequip/swap gives `RedeemedPlaytest::ensure_player_instance_bound`
                        // a clean `rhand` attachment (e.g. Plasma Torch / Vibroblade / Mining Laser /
                        // Unarmed) so a previously hidden weapon/saber instance can never resurface.
                        if id == self.pc && self.redeemed_live_active {
                            self.player_redraw = true;
                        }
                    }
                }
            }
            if let Some(h) = self.runner.creature_health(id) {
                // IsInjured costs a rules view: asked when the hit points change.
                let injured = match self.injured.get(&id) {
                    Some(&(hp, injured)) if hp == h.hit_points => injured,
                    _ => {
                        let injured = self.runner.creature_injured(id, &mut self.lenient);
                        self.injured.insert(id, (h.hit_points, injured));
                        injured
                    }
                };
                let actions_pending = self.runner.server.state(id).is_some_and(|s| !s.actions.nodes.is_empty());
                let debilitated = tsl_sim::creature_stats::debilitated(&self.runner, id, false).unwrap_or(false);
                let view = tsl_render::client_anim::ServerView { dead: h.dead, party_member: h.party_member, hit_points: h.hit_points, injured, camera_leader: false, actions_pending, debilitated };
                scene.client_server(instance, Some(view));
            }
            if let Some(row) = self.appearance_of(id) {
                scene.client_appearance(instance, row);
            }
        }
        if self.runner.server.dialogue.frames % 60 == 30 {
            let _ = tsl_sim::undivided::poll_undivided_reactions(&mut self.runner);
        }
        let in_minigame = self.runner.server.area_header.has_mini_game != 0;
        let Some(area) = self.runner.server.area.as_ref() else { return };
        for (&id, &instance) in &self.instances {
            if id == self.pc || Some(instance) == self.pc_instance {
                continue;
            }
            if in_minigame {
                scene.set_external_control(instance, false);
            }
            if !in_minigame
                && (self.external_combat_companions.contains_key(&id)
                    || self.telos.is_creature_mounted(id)
                    || self.telos.is_bound_tank_boss(id))
            {
                continue;
            }
            let Some(c) = area.creature(ObjectId(id)) else { continue };
            let p = Vec3::from(c.data.object.position());
            let o = c.data.object.orientation();
            let wanted = if o[0] == 0.0 && o[1] == 0.0 { 0.0 } else { o[1].atan2(o[0]) };
            let dead = self.runner.get_dead(id);
            let state = self.runner.server.state(id);
            let motion = state.map_or(c.data.object.animation, |s| s.motion.animation);
            let serial = state.map_or(0, |s| s.motion.anim_serial);
            let both = (motion, c.data.object.animation, serial);
            let before = self.shown.insert(id, both);
            let combat_or_death = matches!(both.1, 0x2719 | 0x277d | 0x2716 | 0x2718 | 0x27ac);
            let serial_bumped = before.is_some_and(|(_, _, s)| s != serial);
            let changed = if dead {
                // Once dead, never overwrite the death fall/loop with a subsequent PAUSE/WALK/RUN
                // motion update from `ClearAllActions`! Deliver the creature's death animation
                // cleanly if the client has not yet entered a death state.
                let death_anim = if matches!(both.1, 0x2716 | 0x2718 | 0x27ac) {
                    both.1
                } else if matches!(motion, 0x2716 | 0x2718 | 0x27ac) {
                    motion
                } else {
                    0x2716
                };
                if !scene.client_last_server(instance).is_some_and(|a| matches!(a, 0x2716 | 0x2718 | 0x27ac)) {
                    Some(death_anim)
                } else {
                    self.requested.insert(id, death_anim);
                    None
                }
            } else {
                match before {
                    Some((_, o, _)) if o != both.1 && combat_or_death => Some(both.1),
                    Some((m, _, s)) if m != motion || s != serial => Some(motion),
                    Some((_, o, _)) if o != both.1 => Some(both.1),
                    Some(_) => None,
                    None => Some(if combat_or_death { both.1 } else { motion }),
                }
            };
            // A change is a new request; without one the last request holds (passing only the
            // change let the client's own pick take over a frame later: one-frame flickers of a
            // PlayAnimation in TSL_ANIM_DEBUG's log).
            // `--client messages`: a death (0x2716, 0x2718, 0x27ac) reaches the client creature by its 'U' record's SetAnimation
            // only; ClientServerSyncHandler_Animation, the game's per-frame hand-over
            // this drive stands for, passes over the deaths and the attack animations, so they are not requested here.
            let is_death = dead || changed.is_some_and(|a| matches!(a, 0x2716 | 0x2718 | 0x27ac));
            if is_death && changed.is_some() {
                // Never leave a prior horror/stun animation pinned in `self.requested` when the
                // creature dies; if the client update hasn't delivered the death (e.g. off-room
                // security-camera cutscene or `107per` turret kill), let it reach `drive_creature`.
                self.requested.remove(&id);
            }
            let client_has_death = is_death
                && scene.client_last_server(instance).is_some_and(|a| matches!(a, 0x2716 | 0x2718 | 0x27ac));
            let by_update = self.client.is_some()
                && changed.is_some_and(|a| (matches!(a, 0x2716 | 0x2718 | 0x27ac) && client_has_death) || tsl_render::client_update::brings_attacks(a as u16));
            if let Some(a) = changed.filter(|_| !by_update) {
                self.requested.insert(id, a);
                // Re-applying the same server animation ID (`SetDirtyFlag(0)`) after a client
                // dialog reset must bypass `drive_creature`'s `c.server != Some(id)` guard.
                if serial_bumped && !is_death {
                    scene.client_sync(instance, a as u16, 1.0);
                }
            }
            // Prevent living walking/running creatures (such as `107per` turret minigame Sith
            // Troopers whose `requested` got stuck on PAUSE/READY after spawn or non-lethal hit)
            // from skating frozen in pause while `tsl-sim` explicitly drives them in WALK/RUN!
            if !dead
                && matches!(motion, 0x2712 | 0x2713 | 0x2714)
                && state.is_some_and(|s| s.motion.movement_state == 0)
                && matches!(self.requested.get(&id).copied(), None | Some(0 | 0x2710 | 0x2711 | 0x27a4 | 0x27a5))
            {
                self.requested.insert(id, motion);
            }
            // A party member's walk, run and pause are the client's own to show (
            // FollowAnimationUpdate): hurt, the injured ones.
            let party = self.runner.server.party.creatures.contains(&id);
            let server = self
                .requested
                .get(&id)
                .map(|&a| if party { scene.client_injured_variant(instance, a as u16) as u32 } else { a })
                .or_else(|| by_update.then(|| scene.client_last_server(instance).map(u32::from)).flatten());
            let running = state.map(|s| s.motion.running);
            if self.client.is_none() {
                scene.client_combat(instance, !suppress_classic_fx && tsl_sim::combat::in_combat(&self.runner, id));
            }
            scene.client_facing_view(instance, self.facing_view(id));
            // A party member in the follow mode (the follow action, movement state 3) at place 1
            // or 2 of the client party: FollowAnimationUpdate's walk, run or pause, fed by the
            // server's moves (tsl-sim runs no quick walk for followers); any other creature the
            // server moves: drive_creature.
            let place = self.runner.server.party.client_slots.iter().position(|&s| s == id).map_or(-1, |p| p as i32);
            let head = state.and_then(|s| s.actions.nodes.front()).map(|n| n.kind);
            let following = head == Some(0x3d);
            let sent = self.client.as_ref().and_then(|s| s.rc.ai_state(id));
            let ai_state = sent.unwrap_or_else(|| tsl_sim::combat::field(&self.runner, id, tsl_sim::heartbeat::AI_STATE) as u8);
            // While a conversation or cutscene is active, party followers must follow server/dialogue
            // facing (`drive_creature`) instead of `follow_creature`, which ignores server orientation
            // while stationary and leaves followers facing their pre-dialogue arrival direction.
            let in_dialog = self.runner.server.dialogue.gui_state != 0
                || (self.runner.server.dialogue.gui_owner != 0 && self.runner.server.dialogue.gui_owner != INVALID)
                || self.runner.server.cutscene.camera_mode != 0;
            let follows = party && following && !in_dialog;
            scene.client_ai_state(instance, ai_state, !follows);
            scene.client_movement_state(instance, state.map(|s| s.motion.movement_state));
            let gait = tsl_render::motion::Gait::from_tables(scene.combat_fx.appearance.as_deref(), c.data.stats.appearance_type as usize, None, 0);
            let prev_pos = self.last_creature_pos.insert(id, p);
            if follows {
                scene.follow_creature(instance, &gait, p, place, gait.run_dist.max(1.7) * 1000.0, dt);
                continue;
            }
            let walk_spd = gait.walk_dist.max(0.5);
            let run_spd = gait.run_dist.max(walk_spd);
            let dist_xy = prev_pos.map_or(0.0, |prev| (p - prev).truncate().length());
            let raw_vel = if dt > 1e-4 { dist_xy / dt } else { 0.0 };
            let teleport_dist = (run_spd * dt.max(0.05) * 2.5).max(1.5);
            let translating = !dead && dist_xy <= teleport_dist && raw_vel > 0.15;
            let move_active = state.is_some_and(|s| s.motion.movement_state == 0);
            let server_is_stationary_idle = matches!(
                server,
                None | Some(0 | 0x2710 | 0x2711 | 0x272c..=0x273c | 0x276c | 0x27a4 | 0x27a5 | 0x27aa | 0x27ab)
            );
            let server_is_locomotion = matches!(server, Some(0x2712 | 0x2713 | 0x2714 | 0x276d | 0x276e));
            let server_is_out_of_place_stunt = server
                .is_some_and(|a| tsl_render::client_anim::play_out_of_place(a as u16));
            let in_dialog_moving_override = in_dialog && !is_death && !server_is_out_of_place_stunt;
            let (effective_server, effective_running) = if translating
                && (server_is_stationary_idle || in_dialog_moving_override)
            {
                // Whenever a living creature translates across the floor during a cutscene/dialogue
                // (or while `requested` still holds a stationary pause/talk clip), drive authentic
                // `walk` (< 2.4 m/s) or `run` (>= 2.4 m/s or sim run flag) so it never skates!
                let is_run = if move_active {
                    running == Some(true) || raw_vel >= 2.4
                } else {
                    raw_vel >= 2.4
                };
                let base_anim = if is_run { 0x2714u16 } else { 0x2712u16 };
                let move_anim = if party { scene.client_injured_variant(instance, base_anim) } else { base_anim };
                (Some(move_anim), Some(is_run))
            } else if !translating && in_dialog && server_is_locomotion && !move_active {
                // Once cutscene/dialogue translation stops, cleanly settle any residual walk/run
                // request back to idle pause so the creature never jogs in place.
                let pause_anim = if party { scene.client_injured_variant(instance, 0x2710) } else { 0x2710 };
                self.requested.insert(id, 0x2710);
                (Some(pause_anim), Some(false))
            } else {
                (server.map(|a| a as u16), running)
            };
            scene.drive_creature(instance, &gait, p, wanted, effective_server, effective_running, (walk_spd, run_spd), dt);
        }
        // Mirror custom per-room particle emitter tint (e.g., Visas Ravager `851nih46` Undivided
        // purple-smoke meditation).
        scene.room_emitter_tint = self.runner.server.cutscene.room_emitter_tint.clone();
        // Sync live Force Sight GobSight colours across every creature's body + head + headgear.
        self.sync_creature_force_sight(scene);
        // Subtle royal-amethyst Force-harmony aura light following Undivided (Purple) PC in 3D space,
        // and live HUD Undivided tier publication for amethyst Force bar + purple alignment banners.
        if self.pc != INVALID {
            let tier = tsl_sim::undivided::undivided_tier(&self.runner.server, self.pc);
            crate::feedback_play::set_hud_undivided_tier(tier);
            if tier >= 1
                && let Some(inst) = self.instance_of(self.pc)
                && let Some(i) = scene.instances.get(inst)
            {
                let pos = i.base.w_axis.truncate() + Vec3::new(0.0, 0.0, 1.25);
                let col = if tier >= 2 { Vec3::new(0.66, 0.26, 0.96) } else { Vec3::new(0.52, 0.22, 0.84) };
                let rad = if tier >= 2 { 3.4 } else { 2.5 };
                if let Some(existing) = scene.lights.iter_mut().find(|l| l.owner == inst && l.node.is_none() && l.priority == 7) {
                    existing.position = pos;
                    existing.colour = col;
                    existing.plain = col;
                    existing.radius = rad;
                    existing.base = (col, rad, 1.0);
                } else {
                    scene.lights.push(tsl_render::scene::Light {
                        position: pos,
                        colour: col,
                        plain: col,
                        radius: rad,
                        ambient_only: false,
                        lights_objects: true,
                        affect_dynamic: true,
                        dynamic_type: true,
                        shadow: false,
                        dyn_type: 1,
                        priority: 7,
                        fading: false,
                        shadow_radius: 0.0,
                        vertical: 0.0,
                        owner: inst,
                        node: None,
                        base: (col, rad, 1.0),
                        ..Default::default()
                    });
                }
            }
        }
        // Mirror stealth shimmer/alpha (`stealth_mode`, `EffectVisualEffect(8000)` / `VFX_DUR_DISTORTION`,
        // `EffectInvisibility`) and hide unrendered (`WillNotRender` / `EnableRendering(FALSE)`) or
        // undetected stealthed enemies (e.g. Harbinger Sith Assassins).
        let dialog_active = self.runner.server.dialogue.gui_state != 0
            || (self.runner.server.dialogue.gui_owner != 0 && self.runner.server.dialogue.gui_owner != INVALID);
            let stealth_entries: Vec<(u32, usize, bool, bool, bool, bool, bool, Option<i32>, [f32; 3])> = {
            let dlg = &self.runner.server.dialogue;
            let party_ids = &self.runner.server.party.creatures;
            let hidden_set = &self.runner.server.presentation.hidden;
            let seen_by_party = |target: u32| {
                party_ids.iter().any(|&pm| {
                    self.runner.server.state(pm).is_some_and(|st| {
                        st.perception.visible.iter().any(|e| e.id == target && (e.flags & tsl_sim::perception::SEEN) != 0)
                    })
                })
            };
            let has_vfx_cloak = |c: &tsl_sim::area::Creature| {
                c.data.effects.iter().any(|e| {
                    (e.kind == 0x1e && e.ints.as_ref().and_then(|v| v.first()).copied() == Some(8000)) || e.kind == 0x2f
                })
            };
            let mut entries = Vec::with_capacity(self.instances.len() + 1);
            for (&id, &instance) in &self.instances {
                let Some(c) = area.creature(ObjectId(id)) else { continue };
                let stealth_mode = self.runner.server.state(id).is_some_and(|s| s.perception.stealth_mode != 0);
                let stealth_run = c.data.stats.rules.feats.contains(&0xc5);
                let cloaked = stealth_mode || has_vfx_cloak(c);
                let party = party_ids.contains(&id);
                let dead = self.runner.get_dead(id);
                let in_dialog = dlg.gui_owner == id || dlg.dialogs.values().any(|d| d.speakers.iter().any(|(o, _)| *o == id));
                let unrendered = c.data.will_not_render != 0 || hidden_set.contains(&id);
                let hide = unrendered || (!party && !dead && stealth_mode && !in_dialog && !seen_by_party(id));
                let size = scene.vfx_size_category(c.data.stats.appearance_type as u32);
                entries.push((id, instance, stealth_mode, stealth_run, cloaked, hide, party || in_dialog, size, c.data.object.position()));
            }
            if let Some(instance) = self.pc_instance
                && self.pc != INVALID
                && let Some(c) = area.creature(ObjectId(self.pc))
            {
                let stealth_mode = self.runner.server.state(self.pc).is_some_and(|s| s.perception.stealth_mode != 0);
                let stealth_run = c.data.stats.rules.feats.contains(&0xc5);
                let cloaked = stealth_mode || has_vfx_cloak(c);
                let unrendered = c.data.will_not_render != 0 || hidden_set.contains(&self.pc) || self.freelook_active;
                let size = scene.vfx_size_category(c.data.stats.appearance_type as u32);
                entries.push((self.pc, instance, stealth_mode, stealth_run, cloaked, unrendered, true, size, c.data.object.position()));
            }
            entries
        };
        let is_201tel = self.runner.server.module.name.eq_ignore_ascii_case("201tel");
        let is_202tel = self.runner.server.module.name.eq_ignore_ascii_case("202tel");
        let is_207tel = self.runner.server.module.name.eq_ignore_ascii_case("207tel");
        let is_261tel = self.runner.server.module.name.eq_ignore_ascii_case("261tel");
        let is_003ebo = self.runner.server.module.name.eq_ignore_ascii_case("003ebo");
        let is_swoop_paddock = tsl_sim::phase_d::is_swoop_track_module(&self.runner.server.module.name);
        let shadow_tag_ids: HashSet<u32> = self
            .runner
            .server
            .area
            .as_ref()
            .map(|area| {
                self.instances
                    .keys()
                    .copied()
                    .filter(|&id| {
                        area.creature(ObjectId(id))
                            .is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(b"pr_261_shadow"))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let korr_tag_ids: HashSet<u32> = self
            .runner
            .server
            .area
            .as_ref()
            .map(|area| {
                self.instances
                    .keys()
                    .copied()
                    .filter(|&id| {
                        area.creature(ObjectId(id)).is_some_and(|c| {
                            c.data.object.tag.eq_ignore_ascii_case(b"pr_tsf_korr")
                                || c.data.object.tag.eq_ignore_ascii_case(b"pr_tsf_holo")
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        // Gate Brianna (`handmaiden`/`p_handmaiden`) and Mikal (`disciple`/`p_disciple`) custom
        // full-body PBR overrides strictly to their default appearance rows (`454` for Brianna
        // unarmored or in her signature BodyVariation-2 Handmaiden Robe, and `451` unarmored for
        // Mikal) so player-equipped armor, Jedi robes, dark-side robes (`669`), and Brianna's
        // sparring outfit (`453`) are never overwritten (Entry #52).
        let companion_pbr_targets: HashMap<u32, &'static str> = self
            .runner
            .server
            .area
            .as_ref()
            .map(|area| {
                self.instances
                    .keys()
                    .copied()
                    .filter_map(|id| {
                        let c = area.creature(ObjectId(id))?;
                        let chest_body_variation = c
                            .data
                            .equipment
                            .iter()
                            .find(|(slot, _)| *slot == 2)
                            .map(|(_, item)| item.body_variation);
                        let target = companion_pbr_template_for_creature(
                            &c.data.object.tag,
                            c.data.stats.appearance_type,
                            chest_body_variation,
                        )?;
                        Some((id, target))
                    })
                    .collect()
            })
            .unwrap_or_default();
        for (id, instance, stealth_mode, stealth_run, cloaked, hide, keep_visible_in_dialog, size, pos) in stealth_entries {
            scene.client_stealth(instance, stealth_mode, stealth_run);
            let in_custom_room = (is_207tel && is_207tel_custom_ring_vis_exempt(pos))
                || (is_202tel && pos[0] < -70.0 && pos[1] > 40.0)
                || ((is_201tel || is_202tel) && pos[0] > 160.0 && pos[1] < -80.0)
                || ((is_201tel || is_202tel) && tsl_sim::citadel_offgrid_rooms::is_pos_in_offgrid_room(pos))
                || (is_261tel && pos[2] > 90.0)
                || (is_003ebo && pos[0] < -80.0)
                || is_swoop_paddock;
            let mut template_changed = false;
            if let Some(inst) = scene.instances.get_mut(instance) {
                if shadow_tag_ids.contains(&id)
                    && !inst.placed.template.eq_ignore_ascii_case("pr_261_shadow")
                {
                    inst.placed.template = "pr_261_shadow".to_string();
                    template_changed = true;
                } else if korr_tag_ids.contains(&id)
                    && !inst.placed.template.eq_ignore_ascii_case("pr_npc_meilin_korr")
                {
                    inst.placed.template = "pr_npc_meilin_korr".to_string();
                    template_changed = true;
                } else if let Some(&target_tpl) = companion_pbr_targets.get(&id)
                    && !inst.placed.template.eq_ignore_ascii_case(target_tpl)
                {
                    inst.placed.template = target_tpl.to_string();
                    template_changed = true;
                }
                inst.force_visible = ((dialog_active && keep_visible_in_dialog) || in_custom_room) && !hide;
                if inst.force_visible {
                    inst.sight.visible = true;
                }
            }
            if template_changed {
                scene.redeemed_override_gen = scene.redeemed_override_gen.wrapping_add(1);
            }
            if hide {
                if !self.stealth_hidden.contains_key(&id) {
                    let hidden = scene.hide_instances(instance);
                    self.stealth_hidden.insert(id, hidden);
                }
            } else if let Some(hidden) = self.stealth_hidden.remove(&id) {
                scene.show_instances(&hidden);
            }
            let visible_cloak = cloaked && !hide;
            let prev = self.stealth_shown.insert(id, (instance, visible_cloak));
            if prev != Some((instance, visible_cloak)) {
                let state_changed = prev.is_some_and(|(_, was)| was != visible_cloak);
                if self.client.is_none() {
                    if visible_cloak || state_changed {
                        scene.set_stealth_visual(instance, visible_cloak, !cloaked && state_changed, size);
                    }
                    if state_changed && id == self.pc {
                        tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot {
                            sound: "sdr_invisible".into(),
                            at: pos,
                            group: 13,
                            pitch: 0.0,
                        });
                    }
                } else if visible_cloak {
                    // Under `--client messages`, `client_update::scene_step` owns `stealth_mode` 0 <-> 1
                    // transitions (including `8001` bursts & sound); ensure the cloak shell + alpha is
                    // applied for `EffectVisualEffect(8000)` / `EffectInvisibility` and newly revealed instances.
                    scene.set_stealth_visual(instance, true, false, size);
                } else if state_changed {
                    // Restore full opacity & clear `8002`/`8000` when a VFX cloak (`8000`) ends or a
                    // stealthed creature becomes hidden (without duplicating `8001`).
                    scene.set_stealth_visual(instance, false, false, size);
                }
            }
        }
        // The player's creature: --play moves it; its combat mode is the simulation's (`--client messages`: its 'U' 0x40
        // bit's).
        if let Some(instance) = self.pc_instance
            && self.pc != INVALID
        {
            if self.client.is_none() {
                let pc_bashing_object = self.runner.server.area.as_ref().is_some_and(|area| {
                    let is_obj = |tid: u32| {
                        tid != INVALID
                            && matches!(
                                area.objects.get(&ObjectId(tid)),
                                Some(Thing::Door(_) | Thing::Placeable(_))
                            )
                    };
                    area.creature(ObjectId(self.pc))
                        .is_some_and(|c| c.data.combat_round.actions.iter().any(|a| is_obj(a.target)))
                        || self.runner.server.state(self.pc).is_some_and(|s| {
                            s.actions.nodes.iter().any(|n| {
                                matches!(
                                    n.kind,
                                    tsl_nwscript::commands::actions::kind::ATTACK
                                        | tsl_nwscript::commands::actions::kind::COMBAT
                                ) && is_obj(n.object(0))
                            })
                        })
                });
                scene.client_combat(
                    instance,
                    (!self.redeemed_owns_live_combat() || pc_bashing_object)
                        && tsl_sim::combat::in_combat(&self.runner, self.pc),
                );
            }
            scene.client_movement_state(instance, self.runner.server.state(self.pc).map(|s| s.motion.movement_state));
            self.player_animation(scene, instance);
        }
        self.follower_looks(scene);
    }

    /// tsl-sim keeps in two fields (the state's `motion.animation`: the walk's and the scripts'; the object's
    /// `animation`: the combat round's and the death's), so a change of either is the request, as the other creatures'
    /// loop takes it (`frame`): the state's first.
    fn player_animation(&mut self, scene: &mut Scene, instance: usize) {
        let (now, _) = tsl_sim::client_update::create::creature_animation(&self.runner, self.pc);
        let state = self.runner.server.state(self.pc);
        let motion = state.map_or(0, |s| s.motion.animation);
        let serial = state.map_or(0, |s| s.motion.anim_serial);
        let object = self.runner.thing(self.pc).map_or(0, |t| t.object().animation);
        match self.pc_animation.replace((self.pc, instance, (motion, object, serial))) {
            Some((pc, i, (m, o, s))) if pc == self.pc && i == instance => {
                // Prioritize combat rounds, death, and debilitated states (paralyze, droid-stun,
                // horror, stun, choke, knockdown, sleep/stasis) over same-tick motion transitions
                // (`RUN -> PAUSE` from ClearAllActions when the debilitation hits).
                let combat_or_death = matches!(
                    object,
                    0x2719
                        | 0x277d
                        | 0x2716
                        | 0x2718
                        | 0x27ac
                        | 0x274a
                        | 0x2785
                        | 0x2786
                        | 0x278c
                        | 0x2799
                        | 0x279a
                        | 0x279b
                        | 0x27a6
                        | 0x28a0
                        | 0x28a1
                        | 0x28a2
                        | 0x28b0
                        | 0x28b2
                );
                let changed = if o != object && combat_or_death {
                    Some(object)
                } else if m != motion || s != serial {
                    Some(motion)
                } else if o != object {
                    Some(object)
                } else {
                    None
                };
                let by_update = self.client.is_some()
                    && changed.is_some_and(|a| matches!(a, 0x2716 | 0x2718 | 0x27ac) || tsl_render::client_update::brings_attacks(a as u16));
                if let Some(a) = changed.filter(|&a| !by_update && a != 0x275b) {
                    scene.client_sync(instance, a as u16, 1.0);
                }
            }
            _ => scene.client_server_seen(instance, now as u16),
        }
    }

    fn facing_view(&self, id: u32) -> tsl_render::client_anim::FacingView {
        let target = |field: tsl_combat::CreatureField| {
            let t = tsl_sim::combat::field(&self.runner, id, field);
            let t = if t == 0 { INVALID } else { t };
            (t, t != INVALID && self.runner.reputation(id, t).is_some_and(|r| r <= 10))
        };
        let orientation = self.runner.creature_of(id).map_or([0.0, 1.0, 0.0], |c| c.data.object.orientation());
        tsl_render::client_anim::FacingView {
            debilitated: tsl_sim::creature_stats::debilitated(&self.runner, id, false).unwrap_or(false),
            in_combat: tsl_sim::combat::in_combat(&self.runner, id),
            move_action: self.runner.server.state(id).is_some_and(|s| s.actions.has(1)),
            attack_target: target(tsl_combat::creature_field::LAST_ATTACK_TARGET),
            spell_target: target(tsl_combat::CreatureField(0x568, 4)),
            orientation,
        }
    }

    /// The followers' head turns (src/head_turn.rs): the server's quick walk has a
    /// party member that follows the leader and stood still this frame look at the leader within
    /// 8 m (CSWCCreature::LookAt(the leader, 8.0)), and one that moved look at nothing
    /// (LookAt(OBJECT_INVALID, 8.0)); combat clears it. tsl-sim's walk
    /// (walk/follow.rs) records each LookAt (`ClientFollow::looks`); a follower it has not walked (the
    /// follow movement off, or no slot yet) looks at the leader while it follows, as before.
    fn follower_looks(&self, scene: &mut Scene) {
        let party = &self.runner.server.party;
        let Some(leader) = party.client_slots.first().and_then(|&id| self.instance_of(id)) else { return };
        for &id in party.creatures.iter().filter(|&&id| Some(&id) != party.client_slots.first()) {
            let Some(instance) = self.instance_of(id) else { continue };
            let following = self.runner.server.state(id).is_some_and(|s| s.motion.movement_state == 3);
            let looks_at_leader = match party.client_follow.looks.get(&id) {
                Some(&target) => target != INVALID,
                None => following,
            };
            let target = (looks_at_leader && !tsl_sim::combat::in_combat(&self.runner, id)).then_some(leader);
            scene.look_at(instance, target, tsl_render::head_turn::FOLLOW_DISTANCE);
        }
    }

    /// The fight's log lines since the last frame, once a fight was started (tools/slice.sh
    /// greps them): each attack tsl-combat resolved (`ui: fight: A attacks B`), each creature's
    /// hit points going down (`ui: fight: damage to B: 40 -> 12`), a death (`ui: fight: B
    /// died`) and a creature out of combat again (`ui: fight: B left combat`, SetCombatState(0)
    /// 8 s after its last attack).
    pub fn fight_lines(&mut self) -> Vec<String> {
        let Some(mut seen) = self.fight.take() else { return Vec::new() };
        let mut lines = Vec::new();
        let name = |r: &Runner, id: u32| -> String {
            if id == r.server.party.creatures.first().copied().unwrap_or(INVALID) {
                return "the player".into();
            }
            r.creature_of(id).map_or_else(|| format!("{id:#x}"), |c| String::from_utf8_lossy(&c.data.object.tag).into_owned())
        };
        for a in self.runner.attack_log.as_mut().map(std::mem::take).unwrap_or_default() {
            lines.push(format!("ui: fight: {} attacks {}", name(&self.runner, a.attacker), name(&self.runner, a.target)));
        }
        let ids: Vec<u32> = self.runner.server.area.as_ref().map(|a| a.list.iter().map(|id| id.0).collect()).unwrap_or_default();
        for id in ids {
            let Some(c) = self.runner.creature_of(id) else { continue };
            let hp = c.data.object.current_hit_points() as i32;
            let fighting = tsl_sim::combat::in_combat(&self.runner, id);
            let (was_hp, was_fighting) = *seen.entry(id).or_insert((hp, fighting));
            if hp < was_hp {
                lines.push(format!("ui: fight: damage to {}: {was_hp} -> {hp}", name(&self.runner, id)));
                if hp <= 0 && was_hp > 0 {
                    lines.push(format!("ui: fight: {} died", name(&self.runner, id)));
                }
            }
            if was_fighting && !fighting && hp > 0 {
                lines.push(format!("ui: fight: {} left combat", name(&self.runner, id)));
            }
            seen.insert(id, (hp, fighting));
        }
        self.fight = Some(seen);
        lines
    }

    /// --play's player is here: the simulation's player creature too. A move is the client's
    /// movement of the player as the server takes it ( from
    /// CServerExoApp::UpdateSubareasOnMoveTo: crossing, then
    /// CSWSCreature::UpdateSubareasOnMoveTo with transitions off), so the subareas it walks into
    /// and out of get their events through the simulation's queue: a transition trigger's or
    /// door's handler (tsl-events' lift) then decides the module move (`take_transition`).
    pub fn sync_player(&mut self, pos: Vec3, facing: f32) {
        if self.pc == INVALID {
            return;
        }
        let Some(t) = self.runner.server.area.as_ref().and_then(|a| a.objects.get(&ObjectId(self.pc))) else { return };
        let from = t.object().position();
        let from_v = Vec3::from(from);
        if let Some((snap_pos, _)) = self.pending_pc_snap
            && pos.distance(snap_pos) > 0.25
        {
            // Defense-in-depth: a save-load migration snap is still pending — never overwrite
            // the server's migrated PC back onto stale pre-migration coordinates!
            return;
        }
        let mod_name = self.runner.server.module.name.as_str();
        if let Some((ref prev_mod, prev_pc, prev_pos)) = self.last_synced_pc
            && prev_mod == mod_name
            && prev_pc == self.pc
            && from_v.distance(prev_pos) > 1.5
            && from_v.distance(pos) > 1.5
            && pos.distance(prev_pos) <= 1.5
        {
            // Server teleported `self.pc` out-of-band (e.g. dialogue script `S_UFC_RING_RET` /
            // `S_UFC_ENTER` / Polar Vision): preserve the server's new coordinates so `follow_server`
            // + `Play::step` snap `play.player.pos` to the destination instead of yanking PC back!
            return;
        }
        self.last_synced_pc = Some((mod_name.to_string(), self.pc, pos));
        let to = pos.to_array();
        // `--client messages`: the client creature too.
        if let Some(side) = self.client.as_mut() {
            side.rc.driven_to(self.pc, to, facing);
        }
        // CServerExoApp::UpDatePlayerPosition is CSWSObject::SetPosition(point, 1,...): the area's list is
        // put back in x order around the creature, which the followers' creature tests
        // (NoCreaturesOnLine's search by x) read.
        self.runner.set_position(self.pc, to);
        if let Some(t) = self.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(self.pc))) {
            t.object_mut().set_orientation([facing.cos(), facing.sin(), 0.0].map(f32::to_bits));
        }
        if from != to {
            let prev_subareas = self
                .runner
                .server
                .state(self.pc)
                .map(|s| s.subareas.clone())
                .unwrap_or_default();
            self.runner.update_subareas_on_move(self.pc, from, to, tsl_sim::subarea::Crossing::Walked, false);
            // Script-driven transition triggers with no static `linked_to_module` (such as the Ebon Hawk
            // exit ramp in `003ebo`, whose `OnClick` script calls `ShowPartySelectionGUI`) fire their
            // transition via `CLICKED` (`0x1e`), NOT `ENTERED` (`0xc`). Fire `CLICKED` cleanly on entry!
            let click_triggers: Vec<u32> = self
                .runner
                .server
                .state(self.pc)
                .map(|s| s.subareas.clone())
                .unwrap_or_default()
                .into_iter()
                .filter(|id| !prev_subareas.contains(id))
                .filter(|id| {
                    self.runner.server.area.as_ref().is_some_and(|area| {
                        matches!(
                            area.objects.get(id),
                            Some(Thing::Trigger(tr))
                                if tr.is_transition != 0
                                    && tr.linked_to_module.is_empty()
                                    && !tr.scripts[6].is_empty()
                                    && !tr.scripts[6].eq_ignore_ascii_case(b"default")
                        )
                    })
                })
                .map(|id| id.0)
                .collect();
            for tid in click_triggers {
                self.runner.post_script_event(
                    self.pc,
                    tid,
                    tsl_sim::events::script_event::CLICKED,
                    vec![self.pc],
                );
            }
        }
    }

    /// The player put down at `pos` at once (--travel's step, `travel=TAG`): a jump, as the
    /// server updates a creature's subareas for one.
    pub fn jump_player(&mut self, pos: Vec3) {
        if self.pc == INVALID {
            return;
        }
        if !self.runner.server.area.as_ref().is_some_and(|a| a.objects.contains_key(&ObjectId(self.pc))) {
            return;
        }
        self.runner.set_position(self.pc, pos.to_array());
        self.last_synced_pc = Some((self.runner.server.module.name.clone(), self.pc, pos));
        self.runner.update_subareas_on_jump(self.pc, pos.to_array(), true);
    }

    /// The player's subareas where it stands, with or without events.
    fn player_subareas(&mut self, events: bool) {
        if let Some(at) = self.position(self.pc) {
            self.runner.update_subareas_on_jump(self.pc, at.to_array(), events);
        }
    }

    /// The module move MainLoop's module change handed over (`Runner::transitions`: tsl-sim's
    /// module_change.rs, whoever set : a script's StartNewModule, a transition trigger's
    /// or linked door's second event, an area's AREA_TRANSITION), taken: the three conversion
    /// numbers are already cleared and StartNewModule has run (its movies requested); the module
    /// is loaded and entered from here (main.rs `travel_to`, `enter_at`), from /
    /// as the last move wrote them.
    pub fn take_transition(&mut self) -> Option<tsl_sim::transition::Destination> {
        let destination = self.runner.transitions.drain(..).next_back()?;
        // Co-op: only the host changes areas; a host's guests are told to rejoin there.
        if crate::coop::is_guest() {
            println!("transition: to {} refused: a co-op guest doesn't change areas", destination.module);
            crate::coop::guest_transition_refused(&destination.module);
            return None;
        }
        if crate::coop::is_host() {
            crate::coop::host_travelling(self, &destination.module);
        }
        println!("transition: to {} at {:?} (the simulation's module move)", destination.module, String::from_utf8_lossy(&destination.tag));
        Some(destination)
    }

    /// A client message the player's input made, for the server: the simulation's handler, or under
    /// co-op's guest the host's (the guest's own simulation acts for no one).
    pub fn send_input(&mut self, player: u32, pc: u32, frame: &[u8]) -> tsl_sim::inputs::Outcome {
        if crate::coop::guest_input(frame) {
            return tsl_sim::inputs::Outcome { handled: Err(tsl_net::toserver::Decline::Left("sent to the co-op host")), sent: Vec::new(), unmodelled: Vec::new() };
        }
        self.runner.handle_client_frame(player, pc, frame)
    }

    /// A simulated creature's appearance.2da row (combat_fx reads its ABORTONPARRY and
    /// MODELTYPE).
    fn appearance_of(&self, id: u32) -> Option<usize> {
        // `--client messages`: the row the client holds from the creature's 'P' record (its block's
        // client_appearance.rs), as the game's client reads it.
        if let Some(row) = self.client.as_ref().and_then(|s| s.rc.appearance_row(id)) {
            return Some(usize::from(row));
        }
        let c = self.runner.server.area.as_ref()?.creature(ObjectId(id))?;
        Some(c.data.stats.appearance_type as usize)
    }

    /// The conversation's node animations' objects (ingame_dialog_scene.rs `SceneObjects`) over the scene's client
    /// creatures and the area's client placeables (object_base.rs `PlaceableDriver`; the render client's under
    /// `--client messages`), the server placeable's the
    /// simulation's object animation; `party` the client party's three characters.
    pub fn with_dialog_objects<R>(&mut self, scene: &mut Scene, party: [Option<u32>; 3], f: impl FnOnce(&mut tsl_render::ingame_dialog_scene::SceneObjects) -> R) -> R {
        let PlaySim { instances, pc, pc_instance, placeables, placeable_driver, runner, client, .. } = self;
        let (pc, pc_instance) = (*pc, *pc_instance);
        let instance_of = |id: u32| if id == INVALID { None } else if id == pc { pc_instance } else { instances.get(&id).copied() };
        let placeable_of = |id: u32| placeables.get(&id).copied();
        let server_animation = |id: u32| match runner.server.area.as_ref()?.get(ObjectId(id))? {
            Thing::Placeable(p) => Some(p.object.animation as u16),
            _ => None,
        };
        // `--client messages`: the client placeables are the render client's (the 'A' and 'U' records made and run them,
        // `placeable_driver` is not fed); otherwise the viewer's own.
        let driver: &mut dyn tsl_render::object_base::DialogPlaceables = match client.as_mut() {
            Some(side) => &mut side.rc.things,
            None => placeable_driver,
        };
        let placeables = tsl_render::ingame_dialog_scene::Placeables { driver, instance_of: &placeable_of, server_animation: &server_animation };
        let mut objects = tsl_render::ingame_dialog_scene::SceneObjects { scene, instance_of: &instance_of, party, placeables: Some(placeables) };
        f(&mut objects)
    }

    /// The scene instance of a simulated creature (the player's is --play's).
    pub fn instance_of(&self, id: u32) -> Option<usize> {
        if id == self.pc { self.pc_instance } else { self.instances.get(&id).copied() }
    }

    /// The simulation's object a scene instance shows: a creature, a door or a placeable the
    /// matching found, or the player's creature for --play's instance.
    pub fn object_of_instance(&self, instance: usize) -> Option<u32> {
        if Some(instance) == self.pc_instance && self.pc != INVALID {
            return Some(self.pc);
        }
        let creature = self.instances.iter().find(|(_, i)| **i == instance).map(|(id, _)| *id);
        let door = || self.doors.iter().find(|(_, (i, _))| *i == instance).map(|(id, _)| *id);
        let placeable = || self.placeables.iter().find(|(_, i)| **i == instance).map(|(id, _)| *id);
        creature.or_else(door).or_else(placeable)
    }

    /// The scene instance of a simulated door or placeable (a creature's: `instance_of`).
    pub fn instance_of_object(&self, id: u32) -> Option<usize> {
        self.instance_of(id).or_else(|| self.doors.get(&id).map(|d| d.0)).or_else(|| self.placeables.get(&id).copied())
    }

    /// The simulation objects the scene's creatures, doors and placeables follow (gap_log.rs: those
    /// of them the simulation no longer has are still shown).
    pub fn followed_ids(&self) -> Vec<u32> {
        self.instances.keys().chain(self.doors.keys()).chain(self.placeables.keys()).copied().collect()
    }

    /// An object's position in the simulation (for triggers with geometry vertices, the polygon center).
    pub fn position(&self, id: u32) -> Option<Vec3> {
        let thing = self.runner.server.area.as_ref()?.get(ObjectId(id))?;
        if let Thing::Trigger(t) = thing
            && !t.points.is_empty()
        {
            let mut min = Vec3::splat(f32::INFINITY);
            let mut max = Vec3::splat(f32::NEG_INFINITY);
            for pt in &t.points {
                let v = Vec3::new(f32::from_bits(pt[0]), f32::from_bits(pt[1]), f32::from_bits(pt[2]));
                min = min.min(v);
                max = max.max(v);
            }
            return Some((min + max) * 0.5);
        }
        Some(Vec3::from(thing.object().position()))
    }

    /// The area's creatures other than the player: (id, position, alive).
    pub fn creatures(&self) -> Vec<(u32, Vec3, bool)> {
        let Some(area) = self.runner.server.area.as_ref() else { return Vec::new() };
        area.list
            .iter()
            .filter(|id| id.0 != self.pc)
            .filter_map(|&id| {
                let c = area.creature(id)?;
                Some((id.0, Vec3::from(c.data.object.position()), c.data.object.current_hit_points() as i32 > 0))
            })
            .collect()
    }

    /// Extracts an authoritative [`SimPartySnapshot`] for Redeemed real-time combat sync,
    /// reading the active controlled party leader (`party.controlled.unwrap_or(self.pc)`),
    /// all classes, combined `feats + bonus_feats`, known Force powers, equipped weapons,
    /// active companions (with exact scene instance indices), and ALL living area hostiles.
    pub fn redeemed_sim_snapshot(&self, scene: &Scene) -> Option<SimPartySnapshot> {
        let fallback_pc = (self.pc != INVALID).then_some(self.pc);
        let mut snap = SimPartySnapshot::from_server_with(
            &self.runner.server,
            scene,
            self.pc_instance,
            fallback_pc,
            |id| self.instance_of(id),
        )?;
        // Never bind minigame NPCs (e.g. `107per` Peragus turret Sith Troopers) into Redeemed
        // combat: `RedeemedPlaytest` sets `external_control = true`, freezing `Scene::client_frame`
        // so running troopers skate in idle stance and fail to play their death fall animation!
        if self.runner.server.area_header.has_mini_game != 0 {
            snap.hostiles.clear();
            snap.companions.clear();
            snap.pc_in_sim_combat = false;
        }
        Some(snap)
    }
}

impl Drop for PlaySim {
    /// The render client's tallies at exit (and at an in-game load, which makes a new simulation): its counts
    /// (`ui: client: A n, D n, declined n`, tools/playthrough.py's), the server's client-update tallies, the link's
    /// counts and the frames the pump handed on.
    fn drop(&mut self) {
        if self.client.is_none() {
            return;
        }
        for line in self.client_lines() {
            println!("{line}");
        }
        let Some(side) = self.client.as_ref() else { return };
        for line in side.rc.tally_lines() {
            println!("{line} (at exit)");
        }
        println!("ui: client: pumped {} frames ({} bytes) at exit", side.frames, side.bytes);
        println!(
            "ui: client: the swings' targets read from the server for their hit points: {} (their client creature never had a 'U' 0x400 bit, sent to the player's own creature and friendly ones only) (at exit)",
            self.hit_points_read
        );
        if let Some(state) = self.runner.client_state() {
            println!("{} (at exit)", state.tally.line());
            for line in state.visit.tally.lines() {
                println!("{line} (at exit)");
            }
            let l = &state.link;
            println!(
                "client: link: sent {} frames ({} bytes), {} refused, {} handed to the client, {} ring overflows (at exit)",
                l.stats.sent, l.stats.sent_bytes, l.stats.refused, l.stats.to_client, l.overflowed
            );
        }
    }
}

/// Resolves the scene template override for Wave 5 hero companions (Brianna / Mikal),
/// strictly gating full-body PBR GLBs to each companion's canonical default appearance so
/// player-equipped armor, Jedi robes, dark-side robes (`669`), and Brianna's sparring outfit
/// (`453`) always yield cleanly back to retail dressing (`RedeemedPbrGpu` ignores `"handmaiden"`
/// and `"disciple"` on `ObjectKind::Creature` while honoring `"pr_npc_*"`).
/// True when a `207tel` world coordinate lies inside the adjoining north Octagon Dueling Ring
/// chamber (`TEL_RING_CENTER = [28.80, -12.40, 10.20]` + vestibule north of `Y = -20.5`) or
/// legacy off-grid east ring (`X > 52.0`), exempting fighters and party from `207tel_1` wall-ray
/// `.vis` occlusion.
#[inline]
pub(crate) fn is_207tel_custom_ring_vis_exempt(pos: [f32; 3]) -> bool {
    pos[0] > 52.0 || (pos[0] >= 18.0 && pos[1] > -20.5)
}

pub(crate) fn companion_pbr_template_for_creature(
    tag: &[u8],
    appearance_type: u16,
    chest_body_variation: Option<u8>,
) -> Option<&'static str> {
    let trimmed = tag.split(|&b| b == 0).next().unwrap_or(tag);
    if trimmed.eq_ignore_ascii_case(b"handmaiden")
        || trimmed.eq_ignore_ascii_case(b"p_handmaiden")
    {
        if appearance_type == 454 && matches!(chest_body_variation, None | Some(2)) {
            Some("pr_npc_brianna")
        } else {
            Some("handmaiden")
        }
    } else if trimmed.eq_ignore_ascii_case(b"disciple")
        || trimmed.eq_ignore_ascii_case(b"p_disciple")
    {
        if appearance_type == 451 && chest_body_variation.is_none() {
            Some("pr_npc_mikal")
        } else {
            Some("disciple")
        }
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    //! `--client messages` over the 101PER test save (copied to a temporary folder first; the install and the save are
    //! read, never written; skipped without them): the viewer started as main.rs starts --save 101PER --play --scripts
    //! --client messages, then frames as PlayUi::frame runs them (the client's frame first, then the simulation's).
    //! What each test states is the game's: the client is sent what the server's update visits (the player's creature's
    //! visible list, every door and placeable in the viewer's range) and draws what its handlers make of it; the 5/2
    //! hands the player its creature; a DestroyObject's 'D' fades the creature out and the client deletes
    //! it when FadeObject answers 1; a module change's 3/8 empties the client.

    use super::*;
    use tsl_nwscript::vm::Value;
    use tsl_render::area::Area;
    use tsl_render::resources::Resources;

    const DT: f32 = 1.0 / 30.0;

    fn install() -> Option<PathBuf> {
        tsl_render::steam_install().filter(|g| g.join("chitin.key").is_file())
    }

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

    /// A copy of <test-saves> in the temporary folder, this test's own.
    fn save_copy(name: &str, test: &str) -> Option<PathBuf> {
        let from = Path::new(match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join(name);
        if !from.is_dir() {
            eprintln!("no {name} test save: skipped");
            return None;
        }
        let to = std::env::temp_dir().join(format!("rc-wiring-{test}-{}", std::process::id())).join(name);
        let _ = std::fs::remove_dir_all(&to);
        copy_dir(&from, &to).ok()?;
        Some(to)
    }

    /// The viewer as main.rs's `run` starts `--save SAVE --play --scripts --client messages`: the save's area loaded,
    /// what a 5/1 carries left out of the scene's objects, the scene, --play's state, the simulation with its client.
    struct Viewer {
        scene: Scene,
        play: Play,
        sim: PlaySim,
        left_out: tsl_render::area::LeftOut,
        /// The scene's instances before the client made any.
        loaded: usize,
        save: PathBuf,
        /// The player and the party members the save held, which a transition takes to its destination (main.rs `travel_to`).
        traveller: crate::Spawn,
    }

    fn start(name: &str, test: &str) -> Option<Viewer> {
        start_with(name, test, true)
    }

    /// `start` with the client chosen: `false` is `--client match` (the scene's own bodies, the polling follow).
    fn start_with(name: &str, test: &str, client: bool) -> Option<Viewer> {
        let game = install()?;
        let save_dir = save_copy(name, test)?;
        let save = tsl_formats::save::Save::open(&save_dir).ok()?;
        let module = save.info.as_ref()?.last_module.to_ascii_lowercase();
        let mut res = Resources::new(&game, Some(&module), tsl_render::resources::DEFAULT_TEXTURE_PACK).ok()?;
        res.mount_save(&save);
        let mut area = Area::load(&mut res, &module, false).ok()?;
        let mut spawn = crate::load_save_objects(&mut res, &mut area, &save).ok()??;
        // `messages`: the client draws the objects of 5/1, the scene's own load leaves them out; `match`: the scene's own
        // bodies (the player's too) stay.
        let left_out = if client { area.leave_out_sent() } else { Default::default() };
        if client {
            spawn.object = None;
        }
        let traveller = spawn.clone();
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game)).ok()?;
        let loaded = scene.instances.len();
        let sim = PlaySim::new_with_client(&game, Some(&save_dir), &module, &scene, play.instance, client).ok()?;
        Some(Viewer { scene, play, sim, left_out, loaded, save: save_dir, traveller })
    }

    impl Viewer {
        /// `seconds` of PlayUi::frame's order: the client's frame, then the simulation's.
        fn run(&mut self, seconds: f32) {
            for _ in 0..(seconds / DT).round() as u32 {
                self.sim.client_frame(&mut self.scene, Some(&mut self.play), DT, false);
                self.sim.frame(DT, &mut self.scene);
            }
        }

        fn server_ids(&self, kind: fn(&Thing) -> bool) -> Vec<u32> {
            let a = self.sim.runner.server.area.as_ref().unwrap();
            a.list.iter().filter(|id| a.get(**id).is_some_and(kind)).map(|id| id.0).collect()
        }
    }

    impl Drop for Viewer {
        fn drop(&mut self) {
            if let Some(dir) = self.save.parent() {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
    }

    /// The hold ends with the first full update even in a module whose first update takes more than the 2 s step 1b
    /// stopped at (851NIH: 213 'A' records over about 3 s of 2000-byte 5/1 frames): the last 'W' is of stage 0xe, it is
    /// under the cap, and every object the server sent (its last-update objects) is drawn when the first frame is.
    #[test]
    fn the_load_hold_waits_for_the_first_full_update_of_a_big_module() {
        let Some(mut v) = start("851NIH", "bighold") else { return };
        v.sim.load_hold(&mut v.scene, Some(&mut v.play));
        let side = v.sim.client.as_ref().unwrap();
        assert_eq!(side.rc.last_trailer.map(|t| t.0), Some(LAST_STAGE), "the hold ended before the first full update");
        // The creatures, placeables and doors the server sent: the items, triggers and areas of effect it sends
        // too since rc-sim-other-bodies are declined until rc-client-objects-update draws them.
        let sent: Vec<u32> = v.sim.runner.client_state().unwrap().player.luos.iter().filter(|l| matches!(l.luo.object_type, 5 | 9 | 10)).map(|l| l.luo.id).collect();
        assert!(sent.len() > 150, "{} sent: more than step 1b's 2 s held", sent.len());
        let undrawn: Vec<String> = sent.iter().filter(|id| !side.rc.objects.get(id).is_some_and(|o| o.drawn())).map(|id| format!("{id:#x}")).collect();
        assert!(undrawn.is_empty(), "sent and not drawn after the hold: {undrawn:?}");
    }

    /// A jump of the player (`--travel`, `--drive jumpto=`) is CSWSObject::SetPosition(point, 1,...): the area's list
    /// is put back in x order around the creature, as the server's own jumps do. The GetNearest* walks
    /// run over that list and stop on the first neighbour past their reach, so a creature left out of order missed its
    /// own caller (the 001EBO lift sign's GetNearestObjectByTag answered OBJECT_INVALID after a jump).
    #[test]
    fn a_jump_of_the_player_keeps_the_areas_list_in_x_order() {
        let Some(mut v) = start("101PER", "jumpx") else { return };
        let pc = v.sim.pc;
        let at = v.sim.position(pc).expect("the player's place");
        for dx in [60.0f32, -120.0, 40.0] {
            let to = Vec3::new(at.x + dx, at.y, at.z);
            v.sim.jump_player(to);
            let a = v.sim.runner.server.area.as_ref().unwrap();
            let x = |id: tsl_world::ObjectId| a.get(id).map(|t| t.object().position()[0]);
            let i = a.list.iter().position(|id| id.0 == pc).expect("the player is in the list");
            assert_eq!(x(a.list[i]), Some(to.x), "the jump put the creature at {to}");
            if i > 0 {
                assert!(x(a.list[i - 1]).is_none_or(|before| before <= to.x), "the object before the player is past it after a jump by {dx}");
            }
            if i + 1 < a.list.len() {
                assert!(x(a.list[i + 1]).is_none_or(|after| to.x <= after), "the object after the player is before it after a jump by {dx}");
            }
        }
    }

    /// A module move: the trigger the player arrives in runs its OnEnter once the player has joined, so GetFirstPC in it
    /// answers the new player (LoadCharacterStart makes the new creature before MovePlayerToArea's posts
    /// the subareas' events: docs in tsl-sim's load.rs, the recordings' tr_talia_intro run 5377 answering 0x7fffffff).
    /// 101PER's wake-up after the prologue is that: the player arrives inside "Awaken", whose k_awaken fades to black
    /// (SetFadeUntilScript) and, a second later, has the invisible placeable inv_talker start 101Awake with GetFirstPC.
    /// When the viewer posted the arrival's events before the join, GetFirstPC answered the player who had left 001EBO
    /// the dialogue event went to that id and the screen stayed black. And the conversation's entries reach the GUI in
    /// the new module (the GUI's feed outlives the module, as the client's GUI does).
    #[test]
    fn the_trigger_the_player_arrives_in_answers_getfirstpc_with_the_new_player() {
        let Some(mut v) = start("001EBO", "arrive") else { return };
        // As the prologue leaves it (a_bet3m4's switch to T3-M4, a_end_001's back): the player who leaves 001EBO is a
        // creature the switch made (0xd9 in the user's run), not 0x7fffffff, the id 101PER's new player takes from its
        // templates. The save's player is 0x7fffffff, so the party's first entry (the one the server's player list still
        // names until the join, `Server::player_override`) is made another of the party's creatures here; the new player
        // comes from the save's own record either way.
        v.sim.runner.server.party.creatures.rotate_left(1);
        let left = v.sim.runner.server.party.creatures[0];
        assert_ne!(left, 0x7fff_ffff, "the player who leaves is not the id the new one takes");
        let game = install().unwrap();
        let mut res = Resources::new(&game, Some("101per"), tsl_render::resources::DEFAULT_TEXTURE_PACK).unwrap();
        let mut area = Area::load(&mut res, "101per", true).unwrap();
        area.leave_out_sent();
        let scene = Scene::build(&mut res, &area, 0.0);
        // As PlayUi::new does for the session: the conversation GUI's feed on.
        v.sim.runner.server.dialogue.gui_feed = Some(Default::default());
        v.sim.enter_at("101per", b"", &scene, None).expect("the simulation enters 101PER");
        let pc = v.sim.pc;
        assert_eq!(v.sim.runner.server.player_override, None, "the player has joined");
        let talker = v.sim.runner.server.area.as_ref().unwrap().list.iter().map(|id| id.0).find(|&id| {
            tsl_sim::dialogue::tag_of(&v.sim.runner, id).is_some_and(|t| t.eq_ignore_ascii_case(b"inv_talker"))
        });
        let talker = talker.expect("101PER's inv_talker");
        for _ in 0..90 {
            v.sim.runner.frame(33_333, &mut v.sim.lenient);
            if tsl_sim::dialogue::running(&v.sim.runner).is_some() {
                break;
            }
        }
        assert_eq!(v.sim.runner.server.dialogue.stats.last_event, (talker, pc), "the dialogue event from inv_talker to the new player");
        assert_eq!(tsl_sim::dialogue::running(&v.sim.runner), Some(talker), "101Awake runs, owned by inv_talker");
        assert_eq!(v.sim.runner.server.dialogue.owned(talker).map(|d| d.resref.to_ascii_lowercase()).as_deref(), Some("101awake"));
        // The GUI the viewer records the server's calls for (PlayUi turns the feed on at its start) is the client's and
        // outlives the module: 101Awake's first entry reaches it.
        let arrivals = v.sim.runner.server.dialogue.take_gui_arrivals();
        assert!(
            arrivals.iter().any(|a| matches!(a, tsl_sim::dialogue::GuiArrival::Entry { owner, entry: 0, .. } if *owner == talker)),
            "101Awake's entry 0 reached the GUI after the module change: {:?}",
            arrivals.iter().map(crate::play_ui::describe_arrival).collect::<Vec<_>>()
        );
    }

    /// A module move: the trigger the player arrives in gets its OnEnter after the player has joined (LoadCharacterStart's
    /// MovePlayerToArea, after the module's own load events: tsl-sim's load.rs, the recordings' tr_talia_intro), so
    /// GetFirstPC answers the new player there. 104PER's WP_PC_JMP stands in SionArrives, whose a_setsion starts 104Atton
    /// (its first entry) with GetFirstPC. Back in 104PER from 154HAR (the module kept from the first visit), the player is
    /// made with the kept module's next id, not the one that left 154HAR: with the arrival's
    /// subareas entered before the load's events ran, the start named the one that left and failed (AIActionDialogObject
    /// answered 3), as harbcs did on 104atton's return from 154HAR.
    #[test]
    fn the_trigger_the_player_arrives_in_runs_its_on_enter_with_the_new_player() {
        let Some(mut v) = start("101PER", "arrive104") else { return };
        v.sim.load_hold(&mut v.scene, Some(&mut v.play));
        let game = install().unwrap();
        let scene_of = |module: &str| {
            let mut res = Resources::new(&game, Some(module), tsl_render::resources::DEFAULT_TEXTURE_PACK).unwrap();
            let mut area = Area::load(&mut res, module, true).unwrap();
            area.leave_out_sent();
            Scene::build(&mut res, &area, 0.0)
        };
        let mut scene = scene_of("104per");
        // The first visit, at the entry point (the airlock: outside SionArrives), then 154HAR.
        v.sim.enter_at("104per", b"", &scene, None).expect("the simulation enters 104PER");
        for _ in 0..(1.0 / DT) as u32 {
            v.sim.frame(DT, &mut scene);
        }
        let mut scene = scene_of("154har");
        v.sim.enter_at("154har", b"", &scene, None).expect("the simulation enters 154HAR");
        for _ in 0..(1.0 / DT) as u32 {
            v.sim.frame(DT, &mut scene);
        }
        let left = v.sim.runner.server.party.creatures.first().copied().expect("the player in 154HAR");
        v.sim.runner.server.dialogue.notes.clear();
        let mut scene = scene_of("104per");
        v.sim.enter_at("104per", b"wp_pc_jmp", &scene, None).expect("the simulation enters 104PER again");
        let pc = v.sim.runner.server.party.creatures.first().copied().expect("the player");
        for _ in 0..(3.0 / DT) as u32 {
            v.sim.frame(DT, &mut scene);
        }
        let notes = &v.sim.runner.server.dialogue.notes;
        println!("the player left 154HAR as {left:#x} and is {pc:#x} in 104PER; the dialogue's notes: {notes:?}");
        assert_ne!(left, pc, "the kept module's next id");
        let failed: Vec<&String> = notes.iter().filter_map(|n| match n {
            tsl_sim::dialogue::Note::Problem(p) if p.contains("104atton") => Some(p),
            _ => None,
        }).collect();
        assert!(failed.is_empty(), "a_setsion's start failed: {failed:?}");
        let started = v.sim.runner.server.area.as_ref().unwrap().list.iter().filter_map(|id| v.sim.runner.server.dialogue.owned(id.0)).find(|d| d.resref.eq_ignore_ascii_case("104atton"));
        let started = started.expect("104Atton started by the trigger the player arrived in");
        let objects: Vec<u32> = started.players.iter().map(|p| p.object).collect();
        assert!(objects.contains(&pc), "104Atton's players {objects:x?}, not the new player {pc:#x}");
    }

    /// A module left and come back to keeps its placeable cameras: SaveGIT writes the GUI's CameraList
    /// into the module's state and LoadGIT's LoadPlaceableCameras hands it
    /// to the GUI again. Without it 104PER's harbcs (the Harbinger's arrival, on the return from 154HAR) found no
    /// camera for its placed shots.
    #[test]
    fn a_module_come_back_to_keeps_its_placeable_cameras() {
        let Some(mut v) = start("101PER", "cameras") else { return };
        v.sim.load_hold(&mut v.scene, Some(&mut v.play));
        let game = install().unwrap();
        let scene_of = |module: &str| {
            let mut res = Resources::new(&game, Some(module), tsl_render::resources::DEFAULT_TEXTURE_PACK).unwrap();
            let mut area = Area::load(&mut res, module, true).unwrap();
            area.leave_out_sent();
            Scene::build(&mut res, &area, 0.0)
        };
        let scene = scene_of("104per");
        v.sim.enter_at("104per", b"", &scene, None).expect("the simulation enters 104PER");
        let first: Vec<i32> = v.sim.runner.server.cutscene.cameras.iter().map(|c| c.id).collect();
        assert_eq!(first.len(), 12, "104PER's GIT has 12 placeable cameras: {first:?}");
        let scene = scene_of("154har");
        v.sim.enter_at("154har", b"", &scene, None).expect("the simulation enters 154HAR");
        let scene = scene_of("104per");
        v.sim.enter_at("104per", b"wp_pc_jmp", &scene, None).expect("the simulation enters 104PER again");
        let back: Vec<i32> = v.sim.runner.server.cutscene.cameras.iter().map(|c| c.id).collect();
        assert_eq!(back, first, "the CameraList on the way back");
    }

    #[test]
    fn the_conversation_feed_outlives_a_module_change() {
        let Some(mut v) = start("101PER", "feed") else { return };
        v.sim.load_hold(&mut v.scene, Some(&mut v.play));
        v.sim.runner.server.dialogue.gui_feed = Some(Default::default());
        let game = install().unwrap();
        let mut res = Resources::new(&game, Some("154har"), tsl_render::resources::DEFAULT_TEXTURE_PACK).unwrap();
        let mut area = Area::load(&mut res, "154har", true).unwrap();
        area.leave_out_sent();
        let scene = Scene::build(&mut res, &area, 0.0);
        v.sim.enter_at("154har", b"", &scene, None).expect("the simulation enters 154HAR");
        assert!(v.sim.runner.server.dialogue.gui_feed.is_some(), "the feed was left behind with 101PER's server");
    }

    #[test]
    fn the_client_switch_reads_match_and_messages() {
        assert_eq!(ClientMode::parse("match"), Some(ClientMode::Match));
        assert_eq!(ClientMode::parse(" Messages "), Some(ClientMode::Messages));
        assert_eq!(ClientMode::parse("both"), None);
        assert_eq!(ClientMode::Messages.name(), "messages");
    }

    /// The scene's own load leaves out every creature, door and placeable the server's update can carry (a placeable
    /// that is not static: gives a static one no category), the saved player and its party included
    /// the load hold then gives the client the area: every object the server sent (its last-update objects) is drawn
    /// the doors and placeables where the server has them, and the 5/2 hands --play the player's creature at its place.
    #[test]
    fn the_load_hold_draws_what_the_server_sent_and_the_5_2_hands_over_the_player() {
        let Some(mut v) = start("101PER", "hold") else { return };
        let doors = v.server_ids(|t| matches!(t, Thing::Door(_)));
        let placeables = v.server_ids(|t| matches!(t, Thing::Placeable(_)));
        let creatures = v.server_ids(|t| matches!(t, Thing::Creature(_)));
        assert_eq!(v.left_out.doors, doors.len(), "every door left out");
        assert_eq!(v.left_out.placeables + v.left_out.static_kept + v.left_out.unknown_kept, placeables.len(), "every placeable left out or kept");
        assert_eq!(v.left_out.unknown_kept, 0);
        assert_eq!(v.left_out.creatures, creatures.len(), "every creature left out (the saved player and its party with the GIT's)");
        assert!(v.scene.instances[..v.loaded].iter().all(|i| !matches!(i.placed.kind, ObjectKind::Creature | ObjectKind::Door)), "the scene's load drew no creature and no door");
        assert_eq!(v.play.instance, None, "no player instance before the client's 5/2");
        assert!(v.sim.hold_due());

        v.sim.load_hold(&mut v.scene, Some(&mut v.play));
        assert!(!v.sim.hold_due());
        let side = v.sim.client.as_ref().unwrap();
        assert_eq!(side.rc.last_trailer.map(|t| t.0), Some(LAST_STAGE), "the hold ends with the frame that got through every stage");
        // The creatures, placeables and doors the server sent: the items, triggers and areas of effect it sends
        // too since rc-sim-other-bodies are declined until rc-client-objects-update draws them.
        let sent: Vec<u32> = v.sim.runner.client_state().unwrap().player.luos.iter().filter(|l| matches!(l.luo.object_type, 5 | 9 | 10)).map(|l| l.luo.id).collect();
        assert!(sent.len() >= doors.len() + placeables.len(), "{} sent", sent.len());
        for id in &sent {
            let o = side.rc.objects.get(id).unwrap_or_else(|| panic!("{id:#x} sent and not held"));
            assert!(o.drawn(), "{id:#x} drawn");
        }
        // The player's creature: its 'A' made its instance, the 5/2 handed it to --play where the server has it.
        let pc = v.sim.runner.server.party.controlled_creature();
        assert_eq!(side.rc.player_creature(), Some(pc));
        let pc_instance = side.rc.instance_of(pc);
        assert!(pc_instance.is_some());
        assert_eq!((v.sim.pc, v.sim.pc_instance, v.play.instance), (pc, pc_instance, pc_instance));
        let at = Vec3::from(v.sim.runner.creature_of(pc).unwrap().data.object.position());
        assert!(v.play.player.pos.distance(at) < 0.01, "--play at {}, the server's creature at {at}", v.play.player.pos);
        // The lookups are the client's table: every door and placeable by its instance, both ways, where the server's is.
        for &id in doors.iter().chain(placeables.iter()) {
            let i = v.sim.instance_of_object(id).unwrap_or_else(|| panic!("{id:#x} has an instance"));
            assert_eq!(Some(i), side.rc.instance_of(id));
            assert_eq!(v.sim.object_of_instance(i), Some(id));
            let server = Vec3::from(v.sim.runner.server.area.as_ref().unwrap().get(ObjectId(id)).unwrap().object().position());
            let drawn = v.scene.instances[i].base.w_axis.truncate();
            assert!(drawn.distance(server) < 0.01, "{id:#x} drawn at {drawn}, the server's at {server}");
        }
        let mut followed = v.sim.followed_ids();
        followed.sort_unstable();
        let mut held: Vec<u32> = side.rc.objects().filter(|o| o.instance.is_some() && o.id != pc).map(|o| o.id).collect();
        held.sort_unstable();
        assert_eq!(followed, held, "the mirror follows the client's table, the driven creature apart");
        // The party line's count: the other members each drawn.
        let members = &v.sim.runner.server.party.creatures[1..];
        assert!(!members.is_empty() && members.iter().all(|m| side.rc.objects.get(m).is_some_and(|o| o.drawn())));
    }

    /// A creature CreateObject makes is drawn by its 'A' once the player's creature perceives it; DestroyObject's 'D'
    /// fades it out (the census counts it gone while it fades), and the client deletes it when FadeObject answers 1:
    /// its instances leave the scene and the lookups no longer find it.
    #[test]
    fn a_made_creature_is_drawn_and_a_destroyed_one_fades_and_leaves() {
        let Some(mut v) = start("101PER", "made") else { return };
        v.sim.load_hold(&mut v.scene, Some(&mut v.play));
        let pc = v.sim.pc;
        let c = v.sim.runner.creature_of(pc).unwrap();
        let (p, o) = (c.data.object.position(), c.data.object.orientation());
        let position = [p[0] + 3.0 * o[0], p[1] + 3.0 * o[1], p[2]];
        let location = Value::Engine(tsl_sim::script::ENGINE_LOCATION, v.sim.runner.new_engine(tsl_sim::script::Engine::Location { position, orientation: [-o[0], -o[1], 0.0] }));
        v.sim.runner.engine_call("CreateObject", &[Value::Int(1), Value::String("n_commf002".into()), location], pc);
        let made = v.sim.runner.server.area.as_ref().unwrap().list.iter().map(|id| id.0).find(|&id| tsl_sim::dialogue::tag_of(&v.sim.runner, id).is_some_and(|t| t.eq_ignore_ascii_case(b"admoff"))).expect("CreateObject made it");
        assert_eq!(v.sim.instance_of_object(made), None, "not drawn before its 'A'");
        v.run(1.0);
        let i = v.sim.instance_of_object(made).expect("drawn after its 'A'");
        assert!(!v.scene.instances[i].hidden);
        assert_eq!(v.sim.object_of_instance(i), Some(made));
        assert!(!v.sim.client_leaving(made));

        v.sim.runner.engine_call("DestroyObject", &[Value::Object(made), Value::Float(0.0), Value::Int(0), Value::Float(0.0)], pc);
        v.run(0.5);
        assert!(v.sim.client_leaving(made), "its 'D' asked for the fade-out");
        assert!(v.sim.client.as_ref().unwrap().rc.objects.contains_key(&made), "still held while it fades");
        v.run(4.0);
        assert!(!v.sim.client.as_ref().unwrap().rc.objects.contains_key(&made), "deleted once its fade ran its time");
        assert_eq!(v.sim.instance_of_object(made), None);
        assert!(v.scene.instances[i].hidden, "its instance left the scene");
    }

    /// A module change: the scene the client drew in is gone (the viewer loads the next module's first), so the frames
    /// left in the ring are not applied and the objects let go of their instances; the unload's 3/8 empties the client,
    /// the next module's updates fill it again (the ids repeat: the object array is renewed), the hold draws them.
    #[test]
    fn a_module_change_empties_the_client_and_the_next_module_fills_it() {
        let Some(mut v) = start("101PER", "module") else { return };
        v.sim.load_hold(&mut v.scene, Some(&mut v.play));
        v.run(0.5);
        let before = v.sim.client.as_ref().unwrap().rc.objects.len();
        assert!(before > 100, "{before} held");
        // A frame written and not pumped, for the module left behind.
        v.sim.runner.frame(200_000, &mut v.sim.lenient);
        let game = install().unwrap();
        let mut res = Resources::new(&game, Some("103per"), tsl_render::resources::DEFAULT_TEXTURE_PACK).unwrap();
        let mut area = Area::load(&mut res, "103per", true).unwrap();
        area.leave_out_sent();
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let first = scene.instances.len();
        let pc = v.sim.pc;
        let hands_before = v.sim.hands.get(&pc).copied();
        v.sim.enter_at("103per", b"", &scene, None).expect("the simulation enters 103PER");
        assert!(v.sim.client.as_ref().unwrap().rc.objects.values().all(|o| o.instance.is_none()), "the old scene's instances let go");
        // The mirror's per-creature memories are the module's (ids repeat in every module, and the party's items are
        // made again with new ids): none is carried over, so no weapon switch is seen where nothing was equipped.
        assert!(v.sim.hands.is_empty() && v.sim.injured.is_empty(), "the old module's hands and IsInjured answers carried over");
        let hands_after = v.sim.runner.creature_of(pc).map(|c| {
            let slot = |mask: u32| c.data.equipment.iter().find(|(m, _)| *m == mask).map_or(0, |(_, item)| item.object.id.0);
            (slot(0x10), slot(0x20))
        });
        println!("the player's hands in 101PER {hands_before:x?}, in 103PER {hands_after:x?}");
        assert!(v.sim.hold_due());
        v.sim.load_hold(&mut scene, None);
        let side = v.sim.client.as_ref().unwrap();
        assert_eq!(side.rc.area.module, "103per");
        assert!(scene.instances[..first].iter().all(|i| !i.hidden), "nothing of the new scene's own load hidden by the old objects' removal");
        // The creatures, placeables and doors the server sent: the items, triggers and areas of effect it sends
        // too since rc-sim-other-bodies are declined until rc-client-objects-update draws them.
        let sent: Vec<u32> = v.sim.runner.client_state().unwrap().player.luos.iter().filter(|l| matches!(l.luo.object_type, 5 | 9 | 10)).map(|l| l.luo.id).collect();
        assert!(!sent.is_empty());
        for id in &sent {
            let o = side.rc.objects.get(id).unwrap_or_else(|| panic!("{id:#x} sent and not held"));
            assert!(o.instance.is_some_and(|i| i >= first), "{id:#x} drawn in the new scene");
        }
        assert!(side.rc.tally.applied.get(&8).is_some_and(|&n| n == 1), "one 3/8 applied");
    }

    /// A 5/2 for a creature that has moved since its 'A' (the creature 'U' that would move the client's copy is wave
    /// 3's; the mirror drives the instance from the server): the viewer takes it over where the server has it, not where
    /// its 'A' put it, as `follow_control` does under `match`. Tab-ing back to a character that walked would otherwise
    /// put it at its place of the load, and --play writes the walker's position into the server's creature.
    #[test]
    fn a_5_2_for_a_creature_that_moved_takes_it_over_where_the_server_has_it() {
        let Some(mut v) = start("101PER", "moved") else { return };
        v.sim.load_hold(&mut v.scene, Some(&mut v.play));
        let member = v.sim.runner.server.party.creatures[1];
        let held = v.sim.client.as_ref().unwrap().rc.objects.get(&member).map(|o| o.block.position).expect("the client holds the party member");
        let moved = [held[0] + 2.5, held[1] - 1.5, held[2]];
        v.sim.runner.server.area.as_mut().unwrap().set_position(ObjectId(member), moved.map(f32::to_bits), false);
        let instance = v.sim.client.as_ref().unwrap().rc.instance_of(member);
        let control = Control { id: member, instance, camera_follow: true, applied: true };
        v.sim.take_client_control(&control, &mut v.scene, Some(&mut v.play));
        assert_eq!(v.sim.pc, member);
        let at = v.play.player.pos;
        assert!(at.distance(Vec3::from(moved)) < 0.01, "--play drives {at}, the server's creature stands at {moved:?} (its 'A' put it at {held:?})");
    }

    #[test]
    fn the_viewer_keeps_the_control_record_across_a_module_change() {
        let Some(mut v) = start("101PER", "ctrlrec") else { return };
        v.sim.load_hold(&mut v.scene, Some(&mut v.play));
        v.run(0.5);
        let member = v.sim.runner.server.party.creatures[1];
        let member_tag = String::from_utf8_lossy(&tsl_sim::dialogue::tag_of(&v.sim.runner, member).expect("the 101PER party member has a tag")).into_owned();
        let instance = v.sim.client.as_ref().unwrap().rc.instance_of(member);
        v.sim.take_client_control(&Control { id: member, instance, camera_follow: true, applied: true }, &mut v.scene, Some(&mut v.play));
        assert_eq!(v.sim.pc, member, "--play drives the party member now");
        assert_eq!(v.sim.pc_tag.as_deref(), Some(member_tag.as_str()), "the tag the 5/2's hand-over recorded");
        // The module change (as `a_module_change_empties_the_client_and_the_next_module_fills_it`).
        let game = install().unwrap();
        let mut res = Resources::new(&game, Some("103per"), tsl_render::resources::DEFAULT_TEXTURE_PACK).unwrap();
        let mut area = Area::load(&mut res, "103per", true).unwrap();
        area.leave_out_sent();
        let mut scene = Scene::build(&mut res, &area, 0.0);
        v.sim.enter_at("103per", b"", &scene, None).expect("the simulation enters 103PER");
        assert_eq!(v.sim.pc, member, "enter_at overwrote the driven creature with the new module's party line");
        assert_eq!(v.sim.pc_tag.as_deref(), Some(member_tag.as_str()));
        // The frames the change wrote, pumped one at a time instead of by `load_hold`, watching the record across
        // the 5/2s: until the new player's arrives, the driven creature is still the 101PER party member.
        let new_pc = v.sim.runner.server.party.creatures.first().copied().unwrap();
        assert_ne!(new_pc, member, "the new module's player is another creature");
        let mut got_new = false;
        for _ in 0..150 {
            v.sim.client_frame(&mut scene, None, 0.0, true);
            if v.sim.client.as_ref().unwrap().rc.player_creature() == Some(new_pc) {
                got_new = true;
                break;
            }
            assert_eq!(v.sim.pc, member, "a frame of the module change moved the control record");
            v.sim.frame(1.0 / 30.0, &mut scene);
        }
        assert!(got_new, "103PER's 5/2 for the new player did not arrive within 5 s");
        assert_eq!(v.sim.pc, new_pc, "the new player's 5/2 moved the record");
    }

    /// `start` with `--client match` (the walking world's creatures are matched to the simulation's by the scene's instances).
    fn start_match(name: &str, test: &str) -> Option<Viewer> {
        let game = install()?;
        let save_dir = save_copy(name, test)?;
        let save = tsl_formats::save::Save::open(&save_dir).ok()?;
        let module = save.info.as_ref()?.last_module.to_ascii_lowercase();
        let mut res = Resources::new(&game, Some(&module), tsl_render::resources::DEFAULT_TEXTURE_PACK).ok()?;
        res.mount_save(&save);
        let mut area = Area::load(&mut res, &module, false).ok()?;
        let mut spawn = crate::load_save_objects(&mut res, &mut area, &save).ok()??;
        let left_out = tsl_render::area::LeftOut::default();
        spawn.object = None;
        let traveller = spawn.clone();
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game)).ok()?;
        let loaded = scene.instances.len();
        let sim = PlaySim::new_with_client(&game, Some(&save_dir), &module, &scene, play.instance, false).ok()?;
        Some(Viewer { scene, play, sim, left_out, loaded, save: save_dir, traveller })
    }

    /// The creature the engine's creature test (NoCreaturesOnLine as TestDirectLine asks it, the player's walker walking in the
    /// walking world) names for a walk from `start` to `end`, its id; None for none. The walls are not
    /// asked: the tests put creatures where the simulation walked them, which may be anywhere on the floor.
    fn line_creature(v: &Viewer, start: Vec3, end: Vec3) -> Option<u32> {
        let tsl_render::player::World::Sim(sim) = &v.play.world else { return None };
        let mut hit = tsl_walkmesh::WalkHitInfo::new();
        let found = tsl_walkmesh::no_creatures_on_line_report(sim.as_ref(), start.to_array(), end.to_array(), &v.play.walker, tsl_walkmesh::CreatureTest::DIRECT_LINE, Some(&mut hit)).ok()?;
        found.blocker.map(|id| {
            assert_eq!(hit.object, id, "the hit report names the creature");
            id
        })
    }

    /// The player's walking world is its own copy of the area: its creatures stood where the area loaded them while the
    /// simulation walked the party away (the followers' walk), so the player's step met a creature that was no longer there
    /// (and none where Kreia had gone). `walk_creatures::mirror` puts each copy where the simulation has its creature, hit
    /// points and the flag the creature test passes over with it, the area's list kept in x order; the creature test
    /// (NoCreaturesOnLine, TestDirectLine's) then meets it at its new place and not at its old one.
    #[test]
    fn the_walking_worlds_creatures_follow_the_simulations() {
        use tsl_render::player::World;
        let Some(mut v) = start_match("101PER", "walkmirror") else { return };
        let pc = v.sim.pc;
        // A creature of the simulation the scene shows, other than the player.
        let (id, instance) = v.sim.instances.iter().map(|(&id, &i)| (id, i)).find(|&(id, _)| id != pc && v.sim.runner.creature_of(id).is_some()).expect("a creature the scene shows");
        let mine = v.scene.instances[instance].placed.object.expect("the scene's instance names the walking world's creature");
        // (A party member the scene shows but the area's load did not place in the walking world gets its copy first.)
        crate::walk_creatures::mirror(&v.sim, &v.scene, &mut v.play);
        let World::Sim(walk) = &v.play.world else { panic!("the walking world has the simulation's area") };
        let before = walk.creature(mine).expect("the walking world has the creature").data.object.position();
        // The simulation walks it 6 m (what the follow walk does to a party member).
        let to = [before[0] + 6.0, before[1], before[2]];
        v.sim.runner.set_position(id, to);
        let moved = crate::walk_creatures::mirror(&v.sim, &v.scene, &mut v.play);
        assert!(moved >= 1, "the mirror moved a copy");
        let World::Sim(walk) = &v.play.world else { unreachable!() };
        assert_eq!(walk.creature(mine).unwrap().data.object.position(), to, "the copy is where the simulation put the creature");
        // The area's list is in x order round it (the creature test searches by x).
        let xs: Vec<f32> = walk.list.iter().filter_map(|id| walk.get(*id)).map(|t| t.object().position()[0]).collect();
        assert!(xs.windows(2).all(|w| w[0] <= w[1]), "the walking world's list is in x order after the mirror");
        // A walk across the creature's new place meets it (TestDirectLine's -3, the hit naming it); across its old place does not.
        let across = |at: [f32; 3]| line_creature(&v, Vec3::new(at[0] - 1.0, at[1], at[2]), Vec3::new(at[0] + 1.0, at[1], at[2]));
        assert_eq!(across(to), Some(mine.0), "the creature is in the way where the simulation has it");
        assert_eq!(across(before), None, "and no longer where it stood");
        // Killed in the simulation: its copy is passed over, so the player's step walks through the body.
        if let Some(tsl_sim::Thing::Creature(c)) = v.sim.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
            c.data.object.current_hp = 0;
        }
        crate::walk_creatures::mirror(&v.sim, &v.scene, &mut v.play);
        // (Not `None`: the test picks the creature by a hash map's order, and in 101PER the assassin droids stand close together,
        // so another one may be on the line. Found at the integration of round 4: it failed about one run in ten.)
        assert_ne!(line_creature(&v, Vec3::new(to[0] - 1.0, to[1], to[2]), Vec3::new(to[0] + 1.0, to[1], to[2])), Some(mine.0), "a creature at 0 hit points is passed over");
    }

    /// The save's party members are in the scene and the simulation but were never placed in the walking world (main.rs's
    /// `load_save_objects` adds them to the scene alone), so the leader's step walked through its companions. `mirror` gives
    /// the walking world a copy of each (under the id the scene names it by), and the creature test then meets it: the
    /// game's TestDirectLine answers -3 for a party member as for any creature, and BumpFriends moves the member aside.
    #[test]
    fn a_party_member_the_scene_shows_is_in_the_walking_world_and_in_the_players_way() {
        use tsl_render::player::World;
        let Some(mut v) = start_match("201TEL", "walkparty") else { return };
        let pc = v.sim.pc;
        let members: Vec<u32> = v.sim.runner.server.party.creatures.iter().copied().filter(|&id| id != pc).collect();
        assert!(!members.is_empty(), "the test save has party members");
        let World::Sim(walk) = &v.play.world else { panic!() };
        let copies = |v: &Viewer, walk: &tsl_render::area::SimArea| members.iter().filter(|&&m| v.sim.instance_of(m).and_then(|i| v.scene.instances[i].placed.object).is_some_and(|o| walk.creature(o).is_some())).count();
        assert_eq!(copies(&v, walk), 0, "the walking world has no copy of a party member before");
        crate::walk_creatures::mirror(&v.sim, &v.scene, &mut v.play);
        let World::Sim(walk) = &v.play.world else { panic!() };
        assert_eq!(copies(&v, walk), members.len(), "a copy of each after");
        // The step toward the first member's place meets it.
        let first = members[0];
        let at = v.sim.position(first).unwrap();
        let mine = v.sim.instance_of(first).and_then(|i| v.scene.instances[i].placed.object).unwrap();
        let step = line_creature(&v, Vec3::new(at.x - 1.0, at.y, at.z), Vec3::new(at.x + 1.0, at.y, at.z));
        assert_eq!(step, Some(mine.0), "the leader's step meets the party member");
        // The area's list stays in x order round the new creatures.
        let World::Sim(walk) = &v.play.world else { panic!() };
        let xs: Vec<f32> = walk.list.iter().filter_map(|id| walk.get(*id)).map(|t| t.object().position()[0]).collect();
        assert!(xs.windows(2).all(|w| w[0] <= w[1]), "the walking world's list is in x order");
    }

    /// The viewer places the arriving party by the default formation, the simulation by the party's (`Party::formation`, which a
    /// walk's TestAndResetPath mirrors and a module change keeps): a member standing more than half a metre from where the
    /// scene put its copy has no match by position, so it was never followed (the slice's "party members matched to the scene in
    /// 202tel: 2 of 2" read 0 of 2 once the followers walked). Such a member takes the scene copy made from it (the instance's
    /// template is its tag), wherever that copy stands; the mirror then moves it where the simulation has the member.
    #[test]
    fn a_party_member_in_a_mirrored_formation_still_has_its_scene_instance() {
        let Some(mut v) = start_match("201TEL", "mirrored") else { return };
        let pc = v.sim.pc;
        let members: Vec<u32> = v.sim.runner.server.party.creatures.iter().copied().filter(|&id| id != pc).collect();
        assert!(members.len() >= 2 && members.iter().all(|m| v.sim.instance_of(*m).is_some()), "matched at the load");
        for &m in &members {
            let at = v.sim.position(m).unwrap();
            v.sim.runner.set_position(m, [at.x + 1.5, at.y - 1.5, at.z]);
        }
        v.sim.rematch(&v.scene, v.play.instance);
        for &m in &members {
            assert!(v.sim.instance_of(m).is_some(), "member {m:#x} has no scene instance after its formation spot moved 2 m");
        }
        let mut instances: Vec<usize> = members.iter().filter_map(|m| v.sim.instance_of(*m)).collect();
        instances.sort_unstable();
        instances.dedup();
        assert_eq!(instances.len(), members.len(), "each member has its own instance");
    }

    /// A mirrored formation puts each member on the other side, where the scene put another member's copy: the copy a
    /// member gets must be its own (the scene instance's template is the creature's tag), not the one nearest it, or the
    /// party walks in each other's bodies (the slice's 202TEL drew Mira with Atton's model under her name). Both the swap
    /// onto the other copy's spot (the 0.5 m match) and a swap 1.5 m off it (the party fallback) are tried.
    #[test]
    fn a_party_member_in_a_mirrored_formation_gets_its_own_scene_copy() {
        for off in [0.0f32, 1.5] {
            let Some(mut v) = start_match("201TEL", "mirrorswap") else { return };
            let pc = v.sim.pc;
            let members: Vec<u32> = v.sim.runner.server.party.creatures.iter().copied().filter(|&id| id != pc).collect();
            assert!(members.len() >= 2, "the test save has two party members");
            let spots: Vec<Vec3> = members.iter().map(|m| v.sim.position(*m).unwrap()).collect();
            for (k, &m) in members.iter().enumerate() {
                let to = spots[(k + 1) % spots.len()] + Vec3::new(off, 0.0, 0.0);
                v.sim.runner.set_position(m, to.to_array());
            }
            v.sim.rematch(&v.scene, v.play.instance);
            for &m in &members {
                let tag = v.sim.runner.creature_of(m).unwrap().data.object.tag.clone();
                let i = v.sim.instance_of(m).unwrap_or_else(|| panic!("member {m:#x} has a scene instance (offset {off})"));
                let template = &v.scene.instances[i].placed.template;
                assert!(template.as_bytes().eq_ignore_ascii_case(&tag), "member {m:#x} ({}) is drawn with the copy of {template} (offset {off})", String::from_utf8_lossy(&tag));
            }
        }
    }

    /// The followers doubled back on a walk and the party's formation is mirrored (CSWParty::InvertFormation negates each
    /// follower's offset's x; a module change keeps it). The next module's arrival places the scene's party members by that
    /// formation (`travel_to` reads `Play::party_formation`, which the simulation's frame hands over), as PositionParty places
    /// the simulation's: each member is matched to its copy by where it stands, with no fallback and no jump on the first frame.
    #[test]
    fn the_arrival_places_the_party_by_the_simulations_formation() {
        let Some(mut v) = start_match("201TEL", "arrivalformation") else { return };
        let game = install().unwrap();
        {
            let f = &mut v.sim.runner.server.party.formation;
            for o in f.offsets.iter_mut() {
                o[0] = -o[0];
            }
            f.inverted = true;
        }
        crate::walk_creatures::mirror(&v.sim, &v.scene, &mut v.play);
        assert_eq!(v.play.party_formation, Some(v.sim.runner.server.party.formation.offsets), "the simulation hands its formation over");
        let destination = tsl_sim::transition::Destination { module: "202tel".into(), tag: b"from_201tel".to_vec() };
        let arrival = crate::travel_to(&game, tsl_render::resources::DEFAULT_TEXTURE_PACK, &destination, &v.play, &v.traveller).expect("the arrival in 202TEL");
        v.sim.enter_at("202tel", b"from_201tel", &arrival.scene, arrival.play.instance).expect("the simulation enters 202TEL");
        let pc = v.sim.pc;
        let members: Vec<u32> = v.sim.runner.server.party.creatures.iter().copied().filter(|&id| id != pc).collect();
        assert!(members.len() >= 2, "the test save has two party members");
        for &m in &members {
            let i = v.sim.instance_of(m).unwrap_or_else(|| panic!("member {m:#x} has no scene instance in 202TEL"));
            let (theirs, ours) = (Vec3::from(arrival.scene.instances[i].placed.position), v.sim.position(m).unwrap());
            assert!(theirs.distance(ours) < 0.5, "member {m:#x}: the scene's copy stands {:.2} m from the simulation's member", theirs.distance(ours));
        }
    }

    #[test]
    fn a_party_member_with_the_follow_action_at_its_head_is_not_server_moved() {
        let Some(mut v) = start("201TEL", "followhead") else { return };
        let pc = v.sim.pc;
        let members: Vec<u32> = v.sim.runner.server.party.creatures.iter().copied().filter(|&id| id != pc).collect();
        assert!(!members.is_empty(), "the test save has party members");
        let member = members[0];
        // ActionFollowLeader on the member: the follow action (0x3d) at the head of its queue.
        assert!(matches!(v.sim.runner.action_call(member, "ActionFollowLeader", &[], None), tsl_sim::actions::Called::Done), "the follow action is planned");
        v.run(DT);
        let head = v.sim.runner.server.state(member).and_then(|s| s.actions.nodes.front()).map(|n| n.kind);
        assert_eq!(head, Some(0x3d), "the follow action is at the head of the member's queue");
        let instance = v.sim.instance_of(member).expect("the member has a scene instance");
        let client = v.scene.instances[instance].client.as_ref().expect("the member's client creature");
        assert!(!client.anim.server_moved, "the follow branch ran: server-moved turn did not");
    }

    /// A creature the simulation destroys (a script's DestroyObject: HK-50, a mine) is gone from the server's one area, so its
    /// copy goes from the player's walking world too: the player's step no longer meets it.
    #[test]
    fn a_creature_the_simulation_destroys_leaves_the_walking_world() {
        use tsl_render::player::World;
        let Some(mut v) = start_match("101PER", "walkdestroy") else { return };
        let pc = v.sim.pc;
        let (id, instance) = v.sim.instances.iter().map(|(&id, &i)| (id, i)).find(|&(id, _)| id != pc && v.sim.runner.creature_of(id).is_some()).expect("a creature the scene shows");
        let mine = v.scene.instances[instance].placed.object.expect("the walking world's id");
        crate::walk_creatures::mirror(&v.sim, &v.scene, &mut v.play);
        let World::Sim(walk) = &v.play.world else { panic!() };
        assert!(walk.creature(mine).is_some(), "the walking world has the creature");
        // DestroyObject: out of the area's list and objects.
        let area = v.sim.runner.server.area.as_mut().unwrap();
        area.list.retain(|o| o.0 != id);
        area.objects.remove(&ObjectId(id));
        crate::walk_creatures::mirror(&v.sim, &v.scene, &mut v.play);
        let World::Sim(walk) = &v.play.world else { panic!() };
        assert!(walk.creature(mine).is_none() && !walk.list.contains(&mine), "its copy is out of the walking world");
    }

    /// The model the scene shows for an instance, lower case.
    fn model_of(v: &Viewer, instance: Option<usize>) -> String {
        instance.and_then(|i| v.scene.instances.get(i)).map(|i| i.placed.model.to_ascii_lowercase()).unwrap_or_default()
    }

    /// The model the appearance row `row` gives a creature (`dress`, as the area's load builds one).
    fn model_for(row: u16, like: &tsl_world::Creature) -> String {
        let game = install().unwrap();
        let mut res = Resources::new(&game, None, tsl_render::resources::DEFAULT_TEXTURE_PACK).unwrap();
        let mut c = like.clone();
        c.stats.appearance_type = row;
        tsl_render::dress::dress(&mut res, &c).unwrap().model.to_ascii_lowercase()
    }

    /// `--client match`: the body the scene shows for the creature the viewer drives follows the creature's appearance
    /// as the game's client draws every creature from the appearance the server sent. a_104per_enter's
    /// EffectDisguise(279) through ApplyEffectToObject (the airlock's space suit) is CSWSCreature::SetDisguise:
    /// the stats' appearance becomes the effect's; the scene's body for the player is drawn again at the next frame
    /// (a new instance of that appearance's model, the old one out of the scene), and the log says so.
    #[test]
    fn a_disguise_on_the_driven_creature_is_drawn_at_the_next_frame_under_match() {
        let Some(mut v) = start_with("201TEL", "disguise-match", false) else { return };
        let pc = v.sim.pc;
        let own = v.sim.runner.creature_of(pc).unwrap().data.clone();
        let before = v.sim.pc_instance;
        assert!(before.is_some(), "the scene shows the driven creature");
        let was = model_of(&v, before);
        let suit = 279u16;
        let want = model_for(suit, &own);
        assert_ne!(was, want, "the suit is not the creature's own look");
        // Nothing changed: nothing is drawn again.
        assert!(v.sim.follow_control(&mut v.scene, Some(&mut v.play)).is_empty());
        let effect = match v.sim.runner.engine_call("EffectDisguise", &[Value::Int(suit as i32)], 0x7f00_0000) {
            tsl_sim::script::Answer::Push(mut e) => e.remove(0),
            other => panic!("EffectDisguise: {other:?}"),
        };
        let applied = v.sim.runner.engine_call("ApplyEffectToObject", &[Value::Int(2), effect, Value::Object(pc), Value::Float(0.0)], 0x7f00_0000);
        assert!(matches!(applied, tsl_sim::script::Answer::Push(_)), "{applied:?}");
        let c = &v.sim.runner.creature_of(pc).unwrap().data;
        assert_eq!((c.stats.appearance_type, c.is_disguised), (suit, 1), "SetDisguise: the stats' appearance is the effect's");
        let lines = v.sim.follow_control(&mut v.scene, Some(&mut v.play));
        assert!(lines.iter().any(|l| l.contains("appearance changed from")), "{lines:?}");
        let now = v.sim.pc_instance;
        assert_ne!(now, before, "a new body");
        assert_eq!(model_of(&v, now), want, "the suit's model");
        assert!(v.scene.instances[before.unwrap()].hidden, "the old body is out of the scene");
        assert_eq!(v.play.instance, now, "--play drives the new body");
        assert_eq!(v.scene.instances[now.unwrap()].placed.object, Some(ObjectId(pc)));
        // Once: the next frame draws nothing again.
        assert!(v.sim.follow_control(&mut v.scene, Some(&mut v.play)).is_empty());
        // A party member's disguise (a_toggle_suit, 105PER) is not drawn under match: said once, the body stays.
        let member = v.sim.runner.server.party.creatures[1];
        {
            let body = *v.sim.instances.get(&member).expect("the scene's creature matched to the party member");
            let kept = model_of(&v, Some(body));
            let effect = match v.sim.runner.engine_call("EffectDisguise", &[Value::Int(suit as i32)], 0x7f00_0000) {
                tsl_sim::script::Answer::Push(mut e) => e.remove(0),
                other => panic!("EffectDisguise: {other:?}"),
            };
            let applied = v.sim.runner.engine_call("ApplyEffectToObject", &[Value::Int(2), effect, Value::Object(member), Value::Float(0.0)], 0x7f00_0000);
            assert!(matches!(applied, tsl_sim::script::Answer::Push(_)), "{applied:?}");
            let lines = v.sim.follow_control(&mut v.scene, Some(&mut v.play));
            assert!(lines.iter().any(|l| l.contains("not modelled under match") && l.contains("--client messages")), "{lines:?}");
            assert_eq!(model_of(&v, Some(body)), kept, "the member's body is the one the scene built");
            assert!(v.sim.follow_control(&mut v.scene, Some(&mut v.play)).is_empty(), "said once");
        }
    }

    /// `--client match`: after a module change the scene's own body for the player is the traveller's (the character the
    /// session started with); the game's client draws the player from the creature the server holds at every area load
    /// so the next frame draws it from the simulation's creature: the player who plays T3-M4 is the droid in the next
    /// module, not the new game's human.
    #[test]
    fn after_a_module_change_the_player_is_drawn_from_the_simulations_creature_under_match() {
        let Some(mut v) = start_with("201TEL", "module-match", false) else { return };
        let pc = v.sim.pc;
        let own = v.sim.runner.creature_of(pc).unwrap().data.clone();
        // The player plays another creature's look (T3-M4's appearance 2), as SwitchPlayerCharacter and the module's
        // creature carry it: the simulation's creature is the droid, the scene built for the traveller is the human.
        let droid = 2u16;
        if let Some(Thing::Creature(c)) = v.sim.runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc)) {
            c.data.stats.appearance_type = droid;
        }
        let game = install().unwrap();
        let mut res = Resources::new(&game, Some("202tel"), tsl_render::resources::DEFAULT_TEXTURE_PACK).unwrap();
        let mut area = Area::load(&mut res, "202tel", true).unwrap();
        // main.rs `travel_to`: the traveller's creature is added to the arriving area and the scene built from it.
        area.add_creature(&mut res, &own);
        let scene = Scene::build(&mut res, &area, 0.0);
        let own_model = model_for(own.stats.appearance_type, &own);
        let player_instance = scene.instances.iter().position(|i| i.placed.model.eq_ignore_ascii_case(&own_model));
        assert!(player_instance.is_some(), "the traveller's body is in the new scene");
        v.scene = scene;
        // A game that was never saved: the module change carries the player from TEMP:pifo, the creature as it is.
        v.sim.save = None;
        v.sim.enter_at("202tel", b"from_201tel", &v.scene, player_instance).expect("the simulation enters 202TEL");
        let lines = v.sim.follow_control(&mut v.scene, Some(&mut v.play));
        assert!(lines.iter().any(|l| l.contains("the module change") && l.contains("drawn from the simulation's creature")), "{lines:?}");
        let pc = v.sim.pc;
        let creature = v.sim.runner.creature_of(pc).unwrap().data.clone();
        assert_eq!(creature.stats.appearance_type, droid, "the simulation's player is still the droid after the move");
        assert_eq!(model_of(&v, v.sim.pc_instance), model_for(droid, &creature), "the droid's model, not the traveller's");
        assert_ne!(v.sim.pc_instance, player_instance);
    }

    #[test]
    fn the_seed_starts_the_servers_dice() {
        let Some(game) = install() else { return };
        let Ok(mut res) = Resources::new(&game, Some("101per"), tsl_render::resources::DEFAULT_TEXTURE_PACK) else { return };
        let area = Area::load(&mut res, "101per", true).unwrap();
        let scene = Scene::build(&mut res, &area, 0.0);
        // The seed the simulation starts the first frame with, and the draw rand makes from it.
        let first = |seed: Option<u32>| {
            let sim = PlaySim::new_seeded(&game, None, "101per", &scene, None, false, seed).unwrap();
            let seed = sim.runner.server.rand_seed;
            (seed, tsl_nwscript::commands::random::rand_step(seed).1)
        };
        let (one, two, one_again, none_a, none_b) = (first(Some(1)), first(Some(2)), first(Some(1)), first(None), first(None));
        assert_ne!(one.0, two.0, "seeds 1 and 2 start different seeds");
        assert_ne!(one.1, two.1, "seeds 1 and 2 give different first draws");
        assert_eq!(one, one_again, "the same explicit seed gives the same deterministic start");
        assert_ne!(none_a.0, 0, "unseeded live runs must seed from entropy, never frozen 0 (Entry #105)");
        assert_ne!(none_b.0, 0, "unseeded live runs must seed from entropy, never frozen 0 (Entry #105)");
        assert_ne!(none_a.0, none_b.0, "consecutive unseeded runs must draw distinct entropy seeds");
    }

    /// Verifies `bootstrap_redeemed_party` and `redeemed_sim_snapshot` invariants on a live KOTOR II module:
    /// Jedi Guardian class `3`, authentic Lv20 Guardian feats & Force powers, `party.controlled == Some(pc)`,
    /// `solo_mode == false`, Exile in `client_slots[0]`, AI level 4 on all 3 party members, Lv20 companion HP
    /// scaling (Atton >= 220 HP, Handmaiden >= 280 HP), and `ActionFollowLeader` (`0x3d`) queued on companions.
    #[test]
    fn bootstrap_redeemed_party_sets_guardian_party_follow_and_snapshot() {
        let Some(game) = install() else { return };
        let Ok(mut res) = Resources::new(&game, Some("604dan"), tsl_render::resources::DEFAULT_TEXTURE_PACK) else { return };
        let area = Area::load(&mut res, "604dan", true).unwrap();
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut sim = PlaySim::new(&game, None, "604dan", &scene, None).unwrap();
        let spot = Vec3::from(sim.runner.server.module.entry_position);
        sim.bootstrap_redeemed_party(&mut scene, spot, 0.0);

        let pc_id = sim.pc;
        assert_ne!(pc_id, INVALID, "bootstrapped Exile has a valid sim ObjectId");
        assert_eq!(sim.runner.server.party.controlled, Some(pc_id), "party.controlled points to Exile");
        assert_eq!(
            sim.runner.server.party.table.as_ref().map(|t| t.solo_mode),
            Some(false),
            "solo_mode must be off so companions follow"
        );
        assert!(
            sim.runner.server.party.table.as_ref().is_some_and(|t| t.xp_pool >= 200_000),
            "party XP pool seeded"
        );
        assert_eq!(sim.runner.server.party.client_slots.first().copied(), Some(pc_id), "Exile holds client_slots[0]");
        assert_eq!(sim.runner.server.ai.levels.get(&pc_id).copied(), Some(4), "Exile registered in server.ai at level 4");

        let pc = &sim.runner.creature_of(pc_id).expect("Exile creature exists").data;
        assert_eq!(pc.stats.rules.classes[0].class, 3, "Exile class must be Jedi Guardian (3), not Consular (4)");
        assert_eq!(pc.stats.rules.classes[0].level, 20);
        assert!(pc.stats.rules.level_stats.iter().all(|ls| ls.class == 3), "all level_stats entries use Guardian class 3");
        for feat in [0x03u16, 0x08, 0x0b, 0x1c, 0x24, 0x32, 0x37, 0x65, 0x66, 0x67, 0x102, 0x103, 0x104, 0x105, 0x106, 0x108, 0x109] {
            assert!(pc.stats.rules.feats.contains(&feat), "Guardian missing feat {feat:#x}");
        }
        for power in [0x1ai32, 0x19, 0x25, 0x24, 0x1c, 0x2c, 0x1f, 0x20] {
            assert!(pc.stats.rules.classes[0].known[0].contains(&power), "Guardian missing Force power {power:#x}");
        }

        let companions: Vec<u32> = sim.runner.server.party.creatures.iter().copied().filter(|&id| id != pc_id).collect();
        assert_eq!(companions.len(), 2, "Atton and Handmaiden spawned into party");
        for &cid in &companions {
            let c = &sim.runner.creature_of(cid).expect("companion exists").data;
            let tag = String::from_utf8_lossy(&c.object.tag).to_ascii_lowercase();
            assert_eq!(c.party_member, 1, "{tag} must have party_member = 1");
            assert_eq!(c.commandable, 1, "{tag} must have commandable = 1");
            assert_eq!(c.stats.faction, 0, "{tag} must be in Player faction 0");
            assert_eq!(sim.runner.server.ai.levels.get(&cid).copied(), Some(4), "{tag} registered in server.ai at level 4");
            let head = sim.runner.server.state(cid).and_then(|s| s.actions.nodes.front()).map(|n| n.kind);
            assert_eq!(head, Some(0x3d), "{tag} must have ActionFollowLeader (0x3d) at head of action queue");
            let hp = c.object.current_hit_points() as i32;
            if tag.contains("atton") {
                assert!(hp >= 220, "Atton HP scaled to Lv20 ({hp})");
            } else if tag.contains("handmaiden") {
                assert!(hp >= 280, "Handmaiden HP scaled to Lv20 ({hp})");
            }
        }

        let snap = sim.redeemed_sim_snapshot(&scene).expect("redeemed_sim_snapshot populated");
        assert_eq!(snap.pc_id, pc_id);
        assert_eq!(snap.level, 20);
        assert_eq!(snap.classes, vec![(3, 20)]);
        assert!(snap.main_weapon.is_lightsaber, "bootstrapped Exile wields a lightsaber");
        assert_eq!(snap.companions.len(), 2);
        assert!(snap.companions.iter().all(|c| c.scene_inst.is_some()), "companions resolved to scene instances");
        assert!(snap.feats.contains(&0x108) && snap.known_powers.contains(&0x1a));
        assert!(!snap.hostiles.is_empty(), "604dan snapshot includes live area hostiles");

        // Verify live P2 party following: walk Exile forward along a walkable direction and confirm
        // companions actively follow Exile across simulation ticks.
        let initial_spots: Vec<(u32, Vec3)> = companions
            .iter()
            .map(|&cid| (cid, sim.position(cid).expect("companion initial position")))
            .collect();
        let entry_dir = sim.runner.server.module.entry_direction;
        let dir = Vec3::new(entry_dir[0], entry_dir[1], 0.0).normalize_or_zero();
        let dir = if dir.length_squared() > 0.01 { dir } else { Vec3::Y };
        let facing = dir.y.atan2(dir.x);
        let mut pc_pos = spot;
        for _ in 0..45 {
            pc_pos += dir * (4.0 * DT);
            sim.sync_player(pc_pos, facing);
            sim.frame(DT, &mut scene);
        }
        let moved_any = initial_spots.iter().all(|&(cid, start)| {
            let now = sim.position(cid).expect("companion updated position");
            now.distance(start) > 0.5
        });
        assert!(
            moved_any,
            "all companions should follow Exile after walking ~6m: {:?}",
            initial_spots
                .iter()
                .map(|&(cid, start)| {
                    let now = sim.position(cid).unwrap();
                    (cid, start.distance(now), now.distance(pc_pos))
                })
                .collect::<Vec<_>>()
        );

        // Verify single-owner external combat companion handoff: when RedeemedPlaytest drives
        // Atton & Handmaiden in combat, `PlaySim::mirror_creatures` must NEVER fight or snap their
        // scene transforms back to follow points while still keeping `tsl-sim` coordinates in sync!
        let combat_targets: Vec<(u32, usize, Vec3, f32)> = companions
            .iter()
            .enumerate()
            .map(|(k, &cid)| {
                let inst = sim.instance_of(cid).expect("companion scene instance");
                let target_pos = pc_pos + Vec3::new(3.5 + k as f32 * 1.5, -2.5, 0.0);
                let target_yaw = 0.75 + k as f32 * 0.4;
                scene.set_transform(inst, target_pos, target_yaw - std::f32::consts::FRAC_PI_2);
                (cid, inst, target_pos, target_yaw)
            })
            .collect();
        let overrides: Vec<(u32, Vec3, f32)> = combat_targets.iter().map(|&(cid, _, p, y)| (cid, p, y)).collect();
        sim.set_external_companions(&overrides);
        for _ in 0..10 {
            sim.frame(DT, &mut scene);
        }
        for &(cid, inst, target_pos, _) in &combat_targets {
            let scene_pos = scene.instances[inst].base.w_axis.truncate();
            assert!(
                scene_pos.distance(target_pos) < 1e-3,
                "mirror_creatures must not clobber externally owned companion {cid:#x}: scene={scene_pos:?}, expected={target_pos:?}"
            );
            let sim_pos = sim.position(cid).expect("sim companion pos");
            assert!(
                sim_pos.truncate().distance(target_pos.truncate()) < 1.0,
                "set_external_companions must keep tsl-sim synced for {cid:#x}: sim={sim_pos:?}, expected={target_pos:?}"
            );
        }
        // Releasing external control clears overrides cleanly so vanilla follow resumes.
        sim.set_external_companions(&[]);
        assert!(sim.external_combat_companions.is_empty());
    }

    /// Verifies `bootstrap_campaign_exile` on Peragus Medical Bay (`101per`):
    /// authentic solo Level 1 Quick CharGen Jedi Guardian Exile (`party.len() == 1`, ZERO Atton/Handmaiden),
    /// unarmed (`!is_lightsaber && !is_melee && !is_blaster`), `HP = 38`, `FP = 0`,
    /// abilities `[14, 14, 14, 12, 14, 10]`, exact Quick CharGen feats, 0 Level-1 Force powers,
    /// `faction = 0`, `is_pc = 1`, `player_created = 1`, Dantooine Ebon Hawk return globals untouched,
    /// clean vanilla Kreia/Atton recruitment with zero duplicates, and equipped weapon sync.
    #[test]
    fn bootstrap_campaign_exile_creates_level1_solo_peragus_exile_and_syncs_campaign() {
        let Some(game) = install() else { return };
        let Ok(mut res) = Resources::new(&game, Some("101per"), tsl_render::resources::DEFAULT_TEXTURE_PACK) else { return };
        let area = Area::load(&mut res, "101per", true).unwrap();
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut sim = PlaySim::new(&game, None, "101per", &scene, None).unwrap();
        let spot = Vec3::from(sim.runner.server.module.entry_position);
        sim.bootstrap_campaign_exile(&mut scene, spot, 0.0);

        let pc_id = sim.pc;
        assert_ne!(pc_id, INVALID, "bootstrapped campaign Exile has a valid sim ObjectId");
        assert_eq!(sim.runner.server.party.creatures.len(), 1, "Peragus Exile MUST start solo (zero Atton/Handmaiden spawned)");
        assert_eq!(sim.runner.server.party.creatures[0], pc_id);
        assert_eq!(sim.runner.server.party.controlled, Some(pc_id));
        assert_eq!(sim.runner.server.party.client_slots.first().copied(), Some(pc_id));
        assert_eq!(sim.runner.server.ai.levels.get(&pc_id).copied(), Some(4));
        assert_eq!(
            sim.runner.server.globals.get(b"003EBO_RETURN_DEST", tsl_nwscript::commands::globals::Kind::Number),
            0,
            "campaign bootstrap must NOT force Dantooine 003EBO_RETURN_DEST"
        );
        assert_eq!(
            sim.runner.server.globals.get(b"G_PC_LEVEL", tsl_nwscript::commands::globals::Kind::Number),
            1,
            "G_PC_LEVEL must be 1 for campaign Exile"
        );

        let tables = tsl_world::chargen::Tables::load(|name| res.read(name, "2da").ok().flatten()).expect("chargen tables");
        let mut quick = tsl_world::chargen::Character::new(&tables);
        quick.stats.gender = 0;
        quick.stats.set_class(0, 3);
        quick.quick(&tables);

        let pc = &sim.runner.creature_of(pc_id).expect("Exile creature exists").data;
        assert_eq!(pc.stats.is_pc, 1);
        assert_eq!(pc.player_created, 1);
        assert_eq!(pc.stats.faction, 0);
        assert_eq!(pc.stats.abilities, [14, 14, 14, 12, 14, 10]);
        assert_eq!(pc.stats.rules.classes[0].class, 3, "Level 1 Jedi Guardian");
        assert_eq!(pc.stats.rules.classes[0].level, 1);
        assert_eq!(pc.stats.rules.feats, quick.stats.feats, "campaign fallback feats match Quick CharGen Jedi Guardian 1:1");
        assert!(pc.equipment.is_empty(), "campaign Exile wakes up unarmed with no lightsaber/robes");
        assert!(sim.runner.server.party.items.is_empty(), "campaign Exile starts with no endgame sandbox items");

        let snap = sim.redeemed_sim_snapshot(&scene).expect("redeemed_sim_snapshot populated");
        assert_eq!(snap.pc_id, pc_id);
        assert_eq!(snap.level, 1);
        assert_eq!(snap.classes, vec![(3, 1)]);
        assert_eq!(snap.abilities, [14, 14, 14, 12, 14, 10]);
        assert_eq!(snap.feats, quick.stats.feats);
        assert!(snap.known_powers.is_empty(), "Level 1 CharGen Exile starts with 0 Force powers (unlocked at Level 2+)");
        assert_eq!(snap.max_hp, 38, "authentic Level 1 Quick CharGen Guardian HP (10 HitDie + 2 CON + 1 Toughness + 25 PC feat)");
        assert_eq!(snap.current_hp, 38);
        assert_eq!(snap.max_fp, 0, "authentic Level 1 CharGen Guardian FP (0 until Peragus Force awakening / Level 2+)");
        assert_eq!(snap.current_fp, 0);
        assert!(!snap.pc_in_sim_combat, "peaceful Peragus Medical Bay starts out of combat");
        assert_eq!(snap.main_weapon.base_item, u32::MAX, "unarmed main weapon");
        assert!(!snap.main_weapon.is_lightsaber);
        assert!(!snap.main_weapon.is_melee);
        assert!(!snap.main_weapon.is_blaster);
        assert!(snap.off_weapon.is_none());
        assert!(snap.companions.is_empty(), "zero companions at Peragus wake-up");

        // Equip a non-lightsaber melee weapon (Plasma Torch / Vibroblade) -> `snap.main_weapon` updates cleanly!
        let mut melee_tpl_found = None;
        for tpl in ["w_melee_01", "w_melee_02", "g_w_vbrshort01", "g_w_vbrblade01"] {
            let mut buf = [0u8; 16];
            let b = tpl.as_bytes();
            buf[..b.len().min(16)].copy_from_slice(&b[..b.len().min(16)]);
            let item_id = sim.runner.server.ids.allocate(false);
            let mut item = tsl_world::Item::new(item_id);
            let (loaded, _) = tsl_world::git::load_item_template(
                &mut item,
                &buf,
                &mut sim.runner.server.ids,
                &sim.runner.server.resman,
                &tsl_world::NoTalk,
                &sim.runner.server.rules,
            );
            if loaded {
                if let Some(Thing::Creature(c)) = sim
                    .runner
                    .server
                    .area
                    .as_mut()
                    .and_then(|a| a.objects.get_mut(&ObjectId(pc_id)))
                {
                    c.data.equipment.push((0x10, item));
                }
                melee_tpl_found = Some(tpl);
                break;
            }
        }
        assert!(melee_tpl_found.is_some(), "loaded a real Peragus melee weapon template");
        let snap_melee = sim.redeemed_sim_snapshot(&scene).expect("snapshot after equipping melee");
        assert!(snap_melee.main_weapon.is_melee, "equipped Peragus weapon ({melee_tpl_found:?}) must report is_melee=true");
        assert!(!snap_melee.main_weapon.is_lightsaber, "Peragus melee weapon must NOT report is_lightsaber");
        assert!(!snap_melee.main_weapon.is_blaster);

        // Vanilla companion recruitment (Kreia in Morgue + Atton in Force Cage): must appear cleanly
        // in `snap.companions` with resolved scene instances and zero duplicates!
        for (npc, tpl, off) in [(5i32, "p_kreia", Vec3::new(1.5, 0.0, 0.0)), (0i32, "p_atton", Vec3::new(-1.5, 0.0, 0.0))] {
            let _ = sim.runner.engine_call(
                "AddAvailableNPCByTemplate",
                &[Value::Int(npc), Value::String(tpl.into())],
                pc_id,
            );
            let cid = sim.runner.spawn_available_npc(npc, (spot + off).to_array(), [1.0, 0.0, 0.0]);
            assert_ne!(cid, INVALID, "spawn_available_npc({tpl}) succeeded");
            let _ = sim.runner.add_party_member(npc, cid);
        }
        sim.frame(DT, &mut scene);
        let snap_party = sim.redeemed_sim_snapshot(&scene).expect("snapshot after recruiting Kreia & Atton");
        assert_eq!(snap_party.companions.len(), 2, "Kreia and Atton recruited with zero duplicates");
        let comp_ids: HashSet<u32> = snap_party.companions.iter().map(|c| c.sim_id).collect();
        assert_eq!(comp_ids.len(), 2, "companion sim_ids are unique");
        assert!(
            snap_party.companions.iter().all(|c| c.scene_inst.is_some()),
            "dynamically recruited companions resolved to live scene instances: {:?}",
            snap_party.companions
        );
    }

    #[test]
    fn playsim_space_quest_hooks_discover_umbilical_drain_resolutions_and_register_ending_dlgs() {
        let mut server = Server::blank_for_test();
        server.module.name = "202tel".to_string();
        server.module.entry_area = "202tel".to_string();
        let area_id = server.ids.allocate(false);
        let mut area = tsl_sim::server::SimArea::new(
            tsl_world::Area::new(area_id),
            tsl_walkmesh::test_mesh::two_rooms(),
        );
        let pc_id = server.ids.allocate(false);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.object.tag = b"exile_pc".to_vec();
        pc.object.max_hp = 100;
        pc.object.current_hp = 100;
        pc.current_hit_points_read = 100;
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.commandable = 1;
        pc.gold = 1200;
        area.objects.insert(
            pc_id,
            Thing::Creature(Box::new(tsl_sim::area::Creature {
                data: pc,
                pathfind: tsl_walkmesh::Walker::new(pc_id.0, 0.4, 0.5, 1.8),
            })),
        );
        area.add_to_list(pc_id);
        let varek_id = server.ids.allocate(false);
        let mut varek = tsl_world::Creature::new(varek_id);
        varek.object.tag = b"pr_pir_varek".to_vec();
        varek.object.max_hp = 100;
        varek.object.current_hp = 100;
        varek.current_hit_points_read = 100;
        varek.commandable = 1;
        area.objects.insert(
            varek_id,
            Thing::Creature(Box::new(tsl_sim::area::Creature {
                data: varek,
                pathfind: tsl_walkmesh::Walker::new(varek_id.0, 0.4, 0.5, 1.8),
            })),
        );
        area.add_to_list(varek_id);
        server.area = Some(area);
        server.party.creatures.push(pc_id.0);
        server.party.controlled = Some(pc_id.0);
        server.party.client_slots.push(pc_id.0);
        let runner = Runner::new(server, tsl_nwscript::nss::Definitions::parse("").unwrap());
        let lenient = Lenient::new(&runner.scripts.defs);
        let mut sim = PlaySim {
            runner,
            lenient,
            save: None,
            instances: HashMap::new(),
            doors: HashMap::new(),
            placeables: HashMap::new(),
            door_sounds: None,
            placeable_driver: Default::default(),
            shown: HashMap::new(),
            requested: HashMap::new(),
            hands: HashMap::new(),
            injured: HashMap::new(),
            hit_points_read: 0,
            fight: None,
            pc: pc_id.0,
            pc_instance: None,
            pc_tag: None,
            client: None,
            pc_animation: None,
            player_redraw: false,
            last_synced_pc: None,
            pending_pc_snap: None,
            pc_look: None,
            looks_seen: HashMap::new(),
            body_looks: HashMap::new(),
            door_timed: HashSet::new(),
            doors_need_snap: false,
            stale_scene_instances: Vec::new(),
            traps: HashSet::new(),
            use_client_key: None,
            stealth_shown: HashMap::new(),
            stealth_hidden: HashMap::new(),
            external_combat_companions: HashMap::new(),
            last_creature_pos: HashMap::new(),
            spawn_failed: HashSet::new(),
            suppress_module_load_scripts: false,
            redeemed_live_active: true,
            freelook_active: false,
            redeemed_good_buffs: 0,
            redeemed_good_buffs_by_id: HashMap::new(),
            pack_mounted: true,
            phase_a_lights_module: None,
            ithorian_alert_blend: 0.0,
            ithorian_alert_active_applied: false,
            last_space_quest_dialog_owner: INVALID,
            last_arcade_rpg_ctx: None,
            sim_dt_us_rem: 0.0,
            placeable_dt_ms_rem: 0.0,
            telos: crate::telos_runtime::TelosOverhaulRuntime::new(),
            t3m4_holocall_pc_inst: None,
            damage_numbers: tsl_render::damage_numbers::DamageNumberPool::new(),
            bash_hit_seq: 0,
        };

        // 1. Varek NPC hook in 202tel discovers TelosExchangeAmbush AND grants Flexible Boarding Umbilical
        //    once the player has accepted Varek's TSF Ambush (`PR_TSF_AMBUSH = 1`, matching `space_quests::tests`)!
        assert!(!tsl_render::space_quests::has_umbilical_installed(&sim.runner));
        tsl_sim::phase_d::set_global(&mut sim.runner, tsl_sim::telos_ambush::GLOBAL_TSF_AMBUSH, 1);
        let newly = sim.trigger_npc_space_quest_hook("202tel", "pr_pir_varek");
        assert_eq!(newly, vec![tsl_sim::phase_d::StarfighterMission::TelosExchangeAmbush]);
        assert!(tsl_render::space_quests::has_umbilical_installed(&sim.runner));
        assert_eq!(tsl_render::space_quests::arcade_rpg_context().0, true);

        // 1b. Post-Peragus expansion save defaults HK-47 assembled -> BOTH dorsal & ventral turrets active!
        sim.ensure_space_quests();
        assert!(tsl_sim::phase_d::is_hk47_assembled(&sim.runner));
        assert!(tsl_sim::phase_d::current_space_loadout(&sim.runner).hk47_assembled);

        // 1c. Vanilla KOTOR II Party Selection (`partyselect_p.gui`) queues cleanly for boarding launches!
        assert!(sim.open_vanilla_boarding_party_select(
            tsl_sim::phase_d::StarfighterMission::TelosExchangeAmbush,
        ));
        let party_opens = tsl_sim::galaxy::take_party_selection_opens(&mut sim.runner);
        assert_eq!(party_opens.len(), 1);
        assert_eq!(party_opens[0].exit_script, "pr_spc_brd:telos");
        assert!(party_opens[0].can_cancel);

        // 2. Native multi-beat KOTOR II ending `.dlg` registers AND launches conversation cleanly!
        let sortie = tsl_render::space_quests::sample_sortie_summary(
            tsl_sim::phase_d::StarfighterMission::TelosExchangeAmbush,
        );
        assert!(sim.start_space_quest_ending_conversation(
            tsl_sim::phase_d::StarfighterMission::TelosExchangeAmbush,
            &sortie,
            None,
        ));
        assert!(sim.runner.server.dialogue.custom_dlgs.contains_key("pr_sq_end_1"));
        let dlg_ref = &sim.runner.server.dialogue.custom_dlgs["pr_sq_end_1"];
        assert!(dlg_ref.entries.len() >= 8, "multi-beat native .dlg has opening + probe + reaction/closing beats");

        // 3. Queued arcade boarding + ending outcome drains cleanly through `poll_space_quests()`!
        let mut dlg = tsl_render::space_quests::ending_dialogue_for(
            tsl_sim::phase_d::StarfighterMission::TelosExchangeAmbush,
            &sortie,
            None,
        );
        assert!(dlg.select_choice(1)); // Undivided Lawgiver record
        let outcome = dlg.chosen_outcome().unwrap().clone();
        tsl_render::space_quests::push_pending_rpg_resolution(
            tsl_sim::phase_d::StarfighterMission::TelosExchangeAmbush,
            None,
            Some(outcome),
        );
        sim.poll_space_quests();
        assert_eq!(
            tsl_render::space_quests::mission_ending_code(
                &sim.runner,
                tsl_sim::phase_d::StarfighterMission::TelosExchangeAmbush,
            ),
            4
        );
    }

    /// Live playtest regression test (Bug #2c): after swapping Bao-Dur & G0-T0 out for T3-M4 & Kreia
    /// in `000101 - Game100` (`Match` mode), BOTH paused same-area sync AND post-transition `rematch`
    /// (where `Scene` carries stale Bao-Dur & G0-T0 copies at formation slots 1 & 2) MUST hide
    /// Bao-Dur & G0-T0 and display real T3-M4 & Kreia 3D instances — NEVER binding T3-M4 to Bao-Dur
    /// or Kreia to G0-T0!
    #[test]
    fn rematch_and_sync_never_bind_t3_and_kreia_to_stale_baodur_and_g0t0() {
        let Some(game) = install() else { return };
        let game100 = game.join("saves").join("000101 - Game100");
        if !game100.is_dir() {
            return;
        }
        let save = tsl_formats::save::Save::open(&game100).expect("open Game100");
        let module = save.info.as_ref().expect("savenfo").last_module.to_ascii_lowercase();
        let mut res = Resources::new(&game, Some(&module), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res");
        res.mount_save(&save);
        let mut area = Area::load(&mut res, &module, false).expect("area");
        let spawn = crate::load_save_objects(&mut res, &mut area, &save).expect("load_save_objects").expect("spawn");
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game)).expect("play");
        let mut sim = PlaySim::new_with_client(&game, Some(&game100), &module, &scene, play.instance, false).expect("sim");

        let bao_id = sim.runner.server.party.creature_of_npc(1).expect("Bao-Dur in Game100");
        let goto_id = sim.runner.server.party.creature_of_npc(3).expect("G0-T0 in Game100");
        let bao_inst = *sim.instances.get(&bao_id).expect("Bao-Dur bound in initial scene");
        let goto_inst = *sim.instances.get(&goto_id).expect("G0-T0 bound in initial scene");
        assert!(!scene.instances[bao_inst].hidden && !scene.instances[goto_inst].hidden);

        // 1. Same-area party swap while PAUSED: remove Bao-Dur (1) & G0-T0 (3), spawn T3-M4 (8) & Kreia (6).
        let bao_pos = sim.runner.creature_of(bao_id).unwrap().data.object.position();
        let goto_pos = sim.runner.creature_of(goto_id).unwrap().data.object.position();
        assert!(sim.runner.remove_party_member(1, true));
        assert!(sim.runner.remove_party_member(3, true));
        let t3_id = sim.runner.spawn_available_npc(8, bao_pos, [1.0, 0.0, 0.0]);
        let kreia_id = sim.runner.spawn_available_npc(6, goto_pos, [1.0, 0.0, 0.0]);
        assert!(sim.runner.add_party_member(8, t3_id));
        assert!(sim.runner.add_party_member(6, kreia_id));

        assert!(sim.has_pending_creature_sync(&scene));
        sim.sync_party_now(&mut scene, Some(&mut play));

        assert!(scene.instances[bao_inst].hidden, "dismissed Bao-Dur 3D model must be hidden immediately while paused");
        assert!(scene.instances[goto_inst].hidden, "dismissed G0-T0 3D model must be hidden immediately while paused");
        let t3_inst = *sim.instances.get(&t3_id).expect("T3-M4 must spawn in Scene immediately");
        let kreia_inst = *sim.instances.get(&kreia_id).expect("Kreia must spawn in Scene immediately");
        assert!(!scene.instances[t3_inst].hidden);
        assert!(!scene.instances[kreia_inst].hidden);
        assert!(scene.instances[t3_inst].placed.template.eq_ignore_ascii_case("t3m4"), "got {}", scene.instances[t3_inst].placed.template);
        assert!(scene.instances[kreia_inst].placed.template.eq_ignore_ascii_case("kreia"), "got {}", scene.instances[kreia_inst].placed.template);

        // 2. Simulate post-transition `rematch` where `travel_to` spawned stale `traveller.party`
        //    (Bao-Dur at slot 1 = bao_pos, G0-T0 at slot 2 = goto_pos) right on top of T3-M4 & Kreia!
        let mut scene2 = Scene::build(&mut res, &area, 0.0);
        let stale_bao = scene2.instances.iter().position(|i| i.attach.is_none() && i.placed.template.eq_ignore_ascii_case("baodur")).expect("stale Bao-Dur in scene2");
        let stale_goto = scene2.instances.iter().position(|i| i.attach.is_none() && i.placed.template.eq_ignore_ascii_case("g0t0")).expect("stale G0-T0 in scene2");
        scene2.instances[stale_bao].placed.position = bao_pos;
        scene2.instances[stale_goto].placed.position = goto_pos;
        sim.rematch(&scene2, play.instance);
        // rematch MUST NOT bind T3-M4 -> stale Bao-Dur or Kreia -> stale G0-T0!
        assert_ne!(sim.instances.get(&t3_id).copied(), Some(stale_bao), "rematch MUST NOT bind T3-M4 to Bao-Dur's 3D body!");
        assert_ne!(sim.instances.get(&kreia_id).copied(), Some(stale_goto), "rematch MUST NOT bind Kreia to G0-T0's 3D body!");
        sim.sync_party_now(&mut scene2, Some(&mut play));
        assert!(scene2.instances[stale_bao].hidden, "stale Bao-Dur must be hidden after rematch+sync");
        assert!(scene2.instances[stale_goto].hidden, "stale G0-T0 must be hidden after rematch+sync");
        let t3_inst2 = *sim.instances.get(&t3_id).expect("T3-M4 spawned after rematch+sync");
        let kreia_inst2 = *sim.instances.get(&kreia_id).expect("Kreia spawned after rematch+sync");
        assert!(scene2.instances[t3_inst2].placed.template.eq_ignore_ascii_case("t3m4"));
        assert!(scene2.instances[kreia_inst2].placed.template.eq_ignore_ascii_case("kreia"));
        assert!(!scene2.instances[t3_inst2].hidden && !scene2.instances[kreia_inst2].hidden);
    }

    /// Regression test for #61/#62: in `--client messages` (`--play --scripts`) mode on `301NAR`
    /// (`000101 - Game100`), `render_client.rs` MUST populate `Placed::template` from
    /// `ServerPeek::template_resref(id)` at `'A'` creation time so `pr_rift_nar` resolves
    /// `Placed::template == "pr_dist_rift"` (and `pr_holonet_term` -> `"pr_holonet_kiosk"`),
    /// allowing `Gpu::sync_dynamic_redeemed_models` to mount `pr_dist_rift.glb` instead of falling
    /// back to carrier `plc_comppnl`.
    #[test]
    fn messages_mode_resolves_server_template_resref_for_pr_dist_rift_and_phase_placeables() {
        let Some(game) = install() else { return };
        let game100 = game.join("saves").join("000101 - Game100");
        if !game100.is_dir() {
            return;
        }
        let save = tsl_formats::save::Save::open(&game100).expect("open Game100");
        let module = save.info.as_ref().expect("savenfo").last_module.to_ascii_lowercase();
        let mut res = Resources::new(&game, Some(&module), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res");
        res.mount_save(&save);
        let mut area = Area::load(&mut res, &module, false).expect("area");
        let mut spawn = crate::load_save_objects(&mut res, &mut area, &save).expect("load_save_objects").expect("spawn");
        area.leave_out_sent();
        spawn.object = None;
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game)).expect("play");
        // Enable expansion pack spawns on the simulation (matching `--redeemed-pack` live play).
        let mut sim = PlaySim::new_with_client(&game, Some(&game100), &module, &scene, play.instance, true).expect("sim");
        sim.pack_mounted = true;
        sim.runner.server.classic_vanilla_only = false;
        sim.ensure_phase_a();

        // Confirm `pr_rift_nar` exists in server area with `template = "pr_dist_rift"` and `RunnerPeek` returns it!
        let rift_id = sim
            .runner
            .server
            .area
            .as_ref()
            .and_then(|a| {
                a.list.iter().find_map(|&oid| match a.get(oid) {
                    Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(b"pr_rift_nar") => Some(oid.0),
                    _ => None,
                })
            })
            .expect("pr_rift_nar must spawn in 301nar via ensure_phase_a");
        let peek = RunnerPeek::new(&sim.runner);
        assert_eq!(
            tsl_render::server_peek::ServerPeek::template_resref(&peek, rift_id).as_deref(),
            Some("pr_dist_rift"),
            "RunnerPeek::template_resref must return 'pr_dist_rift' for pr_rift_nar"
        );

        // Move PC near the SE Plaza Rift ([14.0, -25.0]) and pump `Messages` load_hold + frames so `'A'` arrives!
        sim.load_hold(&mut scene, Some(&mut play));
        let pc = sim.runner.server.party.controlled_creature();
        sim.runner.set_position(pc, [14.0, -22.0, 9.665]);
        for _ in 0..10 {
            sim.client_frame(&mut scene, Some(&mut play), DT, false);
            sim.frame(DT, &mut scene);
            if sim.placeables.contains_key(&rift_id) {
                break;
            }
        }
        let inst_idx = *sim
            .placeables
            .get(&rift_id)
            .expect("pr_rift_nar must arrive via Messages 'A' record and bind a Scene instance");
        let inst = &scene.instances[inst_idx];
        assert!(
            inst.placed.template.eq_ignore_ascii_case("pr_dist_rift"),
            "Messages mode MUST set Placed::template='pr_dist_rift' (got {:?}, model {:?})",
            inst.placed.template,
            inst.placed.model
        );
        assert!(inst.force_visible, "Force Rift should stay exempt from .vis culling");
    }

    /// Round 5 regression test: Peragus (`101per` / `dor_per01..04`) and Harbinger (`151har` /
    /// `dor_har01..02`) door opening animations must commit walkmeshes promptly (`<= 0.80 s`, never
    /// 3.25 s on `dor_har02`'s 5.0 s hold-tail clip!), and once committed open, their doorways must
    /// be cleanly passable by player/companion radius (`0.6`) without false invisible walls!
    #[test]
    fn peragus_and_harbinger_doors_commit_promptly_and_never_block_when_open() {
        let Some(game) = install() else { return };
        let mut res = Resources::new(&game, Some("151har"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res");
        for door_mdl in ["dor_har01", "dor_har02", "dor_per01", "dor_per02", "dor_per03", "dor_per04"] {
            let Some(model) = res.model(door_mdl) else { continue };
            let Some(anim) = model.animations.iter().find(|a| a.name.eq_ignore_ascii_case("opening1")) else { continue };
            let motion_end = PlaySim::door_opening_motion_end_s(anim);
            let event = anim.events.iter().find(|e| e.name.eq_ignore_ascii_case("door")).map(|e| e.time);
            let wait_s = match event {
                Some(ev) if ev > 0.0 => ev.min(motion_end.max(ev)).clamp(0.25, 1.25),
                _ => (motion_end * 0.55).clamp(0.25, 0.80),
            };
            assert!(
                wait_s <= 0.80,
                "{door_mdl} opening1 (len={:.2}s, motion_end={motion_end:.2}s) must commit within 0.80s (got {wait_s:.2}s)",
                anim.length
            );
        }

        // Verify real Peragus (`101per`) and Harbinger (`151har`) doors become passable across their
        // doorways when opened & committed, with zero false invisible walls on open vertical leaves!
        for module in ["101per", "151har"] {
            let Ok(mut server) = tsl_sim::server::Server::load_module(&game, module) else { continue };
            let Some(area) = server.area.as_mut() else { continue };
            let door_ids: Vec<(ObjectId, [f32; 3], [f32; 3])> = area
                .list
                .iter()
                .filter_map(|&oid| {
                    let Thing::Door(d) = area.get(oid)? else { return None };
                    if d.open_state != tsl_sim::door::CLOSED {
                        return None;
                    }
                    Some((oid, d.object.position(), d.object.orientation()))
                })
                .take(8)
                .collect();
            assert!(!door_ids.is_empty(), "{module} should contain closed doors");
            let mut tested = 0usize;
            for (oid, pos, ori) in door_ids {
                let len = (ori[0] * ori[0] + ori[1] * ori[1]).sqrt();
                if len < 1e-4 {
                    continue;
                }
                let fwd = [ori[0] / len, ori[1] / len, 0.0];
                let a = [pos[0] - fwd[0] * 1.6, pos[1] - fwd[1] * 1.6, pos[2]];
                let b = [pos[0] + fwd[0] * 1.6, pos[1] + fwd[1] * 1.6, pos[2]];
                // Closed door MUST block the walk through its center.
                let closed_clear = tsl_walkmesh::Statics::walkmesh_clear(&*area, oid.0, a, b, pos[2] - 0.1, pos[2] + 2.0, 0.6, None).unwrap();
                if closed_clear {
                    continue;
                }
                // Open & commit the door -> straight passage MUST be clear!
                area.open_door(oid, Some(a));
                assert!(area.commit_door(oid), "{module} door {:#x} must commit open", oid.0);
                let mut hit = tsl_walkmesh::WalkHitInfo::new();
                let open_clear = tsl_walkmesh::Statics::walkmesh_clear(&*area, oid.0, a, b, pos[2] - 0.1, pos[2] + 2.0, 0.6, Some(&mut hit)).unwrap();
                assert!(
                    open_clear,
                    "{module} opened door {:#x} at {pos:?} must be clear for radius 0.6 (hit={hit:?})",
                    oid.0
                );
                tested += 1;
            }
            assert!(tested >= 1, "{module}: expected at least 1 closed->open door collision test");
        }
    }

    /// Round 5 regression test (#116): in `107per` (turret minigame, `has_mini_game != 0`),
    /// `redeemed_sim_snapshot` must NOT expose Sith Troopers to `RedeemedPlaytest` (so it never
    /// sets `external_control = true`), `mirror_creatures` must clear stale `external_control`,
    /// keep running troopers in `RUN` (`0x2714`) rather than skating in `PAUSE`, and cleanly
    /// transition shot/killed troopers into `0x2716`/`0x2718` death animation without subsequent
    /// `PAUSE` frames overwriting it!
    #[test]
    fn minigame_107per_troopers_excluded_from_redeemed_and_die_cleanly() {
        let Some(game) = install() else { return };
        let mut res = Resources::new(&game, Some("107per"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res");
        let area = Area::load(&mut res, "107per", true).expect("107per area");
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut sim = PlaySim::new_with_client(&game, None, "107per", &scene, None, false).expect("107per sim");
        assert_ne!(sim.runner.server.area_header.has_mini_game, 0, "107per must have has_mini_game != 0");

        // Advance load/initial frames so hangar Sith Troopers spawn and bind instances.
        for _ in 0..10 {
            sim.frame(DT, &mut scene);
            scene.client_frame(DT);
        }
        // 1. `redeemed_sim_snapshot` must NEVER leak minigame hostiles/companions to RedeemedPlaytest!
        if let Some(snap) = sim.redeemed_sim_snapshot(&scene) {
            assert!(snap.hostiles.is_empty(), "107per minigame must not expose hostiles to RedeemedPlaytest");
            assert!(!snap.pc_in_sim_combat);
        }

        // 2. Pick a bound living Sith Trooper instance in `107per`:
        let Some((&trooper_id, &inst)) = sim.instances.iter().find(|&(&id, _)| {
            id != sim.pc && !sim.runner.get_dead(id) && sim.runner.creature_of(id).is_some()
        }) else {
            return;
        };
        // Simulate stale `external_control = true` + stuck `PAUSE` request while server drives RUN (`0x2714`):
        scene.set_external_control(inst, true);
        sim.requested.insert(trooper_id, 0x2710);
        {
            let st = sim.runner.server.state_mut(trooper_id);
            st.motion.animation = 0x2714;
            st.motion.movement_state = 0;
        }
        sim.mirror_creatures(&mut scene, DT);
        assert!(!scene.instances[inst].external_control, "minigame mirror_creatures must clear external_control");
        assert_eq!(
            sim.requested.get(&trooper_id).copied(),
            Some(0x2714),
            "running trooper must resume RUN (0x2714) instead of skating in PAUSE (0x2710)"
        );

        // 3. Kill the trooper (simulating turret bolt `k_sith_damage` lethal hit + ClearAllActions PAUSE):
        if let Some(Thing::Creature(c)) = sim.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(trooper_id))) {
            c.data.object.current_hp = 0;
            c.data.object.bonus_hp = 0;
            c.data.object.animation = 0x2718;
        }
        sim.mirror_creatures(&mut scene, DT);
        scene.client_frame(DT);
        let after_kill = scene.client_last_server(inst);
        assert!(
            matches!(after_kill, Some(0x2716 | 0x2718 | 0x27ac)),
            "killed 107per trooper must enter death animation cleanly (got {after_kill:?})"
        );

        // Next frame: server `ClearAllActions` sets `motion.animation = 0x2710` (PAUSE) -> MUST NOT overwrite death!
        sim.runner.server.state_mut(trooper_id).motion.animation = 0x2710;
        sim.mirror_creatures(&mut scene, DT);
        scene.client_frame(DT);
        assert!(
            matches!(scene.client_last_server(inst), Some(0x2716 | 0x2718 | 0x27ac)),
            "subsequent PAUSE motion frame must NEVER overwrite dead trooper's death animation!"
        );
    }

    /// Round-7 `#277` regression test:
    /// Whenever a party member or NPC translates during a cutscene/dialogue (even if `requested`
    /// held stationary `PAUSE` `0x2710` or `TALK_NORMAL` `0x2736`), `mirror_creatures` MUST drive
    /// `WALK` (`0x2712`) at walking speed and `RUN` (`0x2714`) at running speed (never skating in
    /// `PAUSE`), and cleanly settle back to `PAUSE` (`0x2710`) once movement stops!
    #[test]
    fn cutscene_moving_companion_animates_walk_or_run_by_speed_and_settles_on_stop() {
        let Some(game) = install() else { return };
        let Ok(mut res) = Resources::new(&game, Some("604dan"), tsl_render::resources::DEFAULT_TEXTURE_PACK) else { return };
        let Ok(area) = Area::load(&mut res, "604dan", true) else { return };
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut sim = PlaySim::new(&game, None, "604dan", &scene, None).expect("load 604dan sim");
        sim.bootstrap_redeemed_party(&mut scene, Vec3::ZERO, 0.0);
        const DT: f32 = 1.0 / 30.0;
        for _ in 0..4 {
            sim.frame(DT, &mut scene);
            scene.client_frame(DT);
        }
        let Some(&comp_id) = sim.runner.server.party.creatures.iter().find(|&&id| id != sim.pc && sim.instances.contains_key(&id)) else {
            return;
        };
        let inst = sim.instances[&comp_id];
        let start_pos = sim.position(comp_id).expect("companion pos");

        // Enter active dialogue/cutscene and seed stale `PAUSE` (0x2710) in `requested`:
        sim.runner.server.dialogue.gui_state = 1;
        sim.runner.server.dialogue.gui_owner = sim.pc;
        sim.requested.insert(comp_id, 0x2710);
        sim.runner.server.state_mut(comp_id).motion.movement_state = 1;
        sim.mirror_creatures(&mut scene, DT);
        scene.client_frame(DT);

        // 1. Walk-speed translation (1.5 m/s -> 0.05 m per 1/30 s frame) MUST play WALK (0x2712), NOT skate in PAUSE!
        let walk_pos = start_pos + Vec3::new(1.5 * DT, 0.0, 0.0);
        sim.runner.set_position(comp_id, walk_pos.to_array());
        sim.mirror_creatures(&mut scene, DT);
        scene.client_frame(DT);
        assert_eq!(
            scene.client_last_server(inst),
            Some(0x2712),
            "cutscene walk-speed movement (1.5 m/s) must drive WALK (0x2712), not skate in PAUSE"
        );

        // 2. Run-speed translation (4.5 m/s -> 0.15 m per 1/30 s frame) MUST switch to RUN (0x2714)!
        let run_pos = walk_pos + Vec3::new(4.5 * DT, 0.0, 0.0);
        sim.runner.set_position(comp_id, run_pos.to_array());
        sim.mirror_creatures(&mut scene, DT);
        scene.client_frame(DT);
        assert_eq!(
            scene.client_last_server(inst),
            Some(0x2714),
            "cutscene run-speed movement (4.5 m/s) must drive RUN (0x2714)"
        );

        // 3. Stopping (0.0 m/s) MUST cleanly settle back to PAUSE (0x2710)!
        sim.requested.insert(comp_id, 0x2714);
        sim.mirror_creatures(&mut scene, DT);
        scene.client_frame(DT);
        assert_eq!(
            scene.client_last_server(inst),
            Some(0x2710),
            "stopping after cutscene movement must cleanly settle back to PAUSE (0x2710)"
        );
    }

    /// Round-7 `#278` regression test (leaving Czerka `209tel` -> `202tel`):
    /// If an NPC stands within `0.5 m` of the player's arrival waypoint, `PlaySim::rematch` MUST
    /// NEVER bind `self.pc` to that NPC's scene instance (which previously glued that NPC's 3D
    /// model onto the player's body every frame in `mirror_creatures`!).
    #[test]
    fn rematch_never_glues_nearby_npc_onto_player_model() {
        let Some(game) = install() else { return };
        let Ok(mut res) = Resources::new(&game, Some("202tel"), tsl_render::resources::DEFAULT_TEXTURE_PACK) else { return };
        let Ok(area) = Area::load(&mut res, "202tel", true) else { return };
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut sim = PlaySim::new(&game, None, "202tel", &scene, None).expect("load 202tel sim");
        sim.bootstrap_redeemed_party(&mut scene, Vec3::ZERO, 0.0);

        let pc_pos = sim.position(sim.pc).expect("PC pos in 202tel");
        let (&npc_id, &npc_inst) = sim
            .instances
            .iter()
            .find(|&(&id, &inst)| {
                id != sim.pc
                    && !sim.runner.server.party.creatures.contains(&id)
                    && scene.instances.get(inst).is_some_and(|i| !i.hidden && i.attach.is_none())
            })
            .expect("202tel has a non-party NPC");

        // Place that NPC just 0.15 m from the PC's arrival point (matching leaving Czerka `209tel`
        // -> `202tel` right beside an NPC!) and run `rematch` with `pc_instance = sim.pc_instance`.
        let stacked_npc_pos = pc_pos + Vec3::new(0.15, 0.0, 0.0);
        sim.runner.set_position(npc_id, stacked_npc_pos.to_array());
        scene.instances[npc_inst].placed.position = stacked_npc_pos.to_array();
        scene.set_transform(npc_inst, stacked_npc_pos, 0.0);

        sim.rematch(&scene, sim.pc_instance);

        assert!(
            !sim.instances.contains_key(&sim.pc),
            "rematch MUST NEVER bind self.pc ({:#x}) to a nearby NPC's scene instance (got {:?})",
            sim.pc,
            sim.instances.get(&sim.pc)
        );
        assert_eq!(
            sim.instances.get(&npc_id).copied(),
            Some(npc_inst),
            "nearby NPC must retain its own scene instance after rematch"
        );

        // Now move the PC 5 m away and tick `mirror_creatures`: the NPC MUST stay at its own spot,
        // NOT teleport onto the player's model!
        let moved_pc = pc_pos + Vec3::new(5.0, 0.0, 0.0);
        sim.sync_player(moved_pc, 0.0);
        sim.mirror_creatures(&mut scene, 1.0 / 30.0);
        scene.client_frame(1.0 / 30.0);
        let npc_render_pos = scene.instances[npc_inst].base.w_axis.truncate();
        assert!(
            (npc_render_pos - stacked_npc_pos).truncate().length() < 0.25,
            "NPC must remain at its own position {stacked_npc_pos:?}, NOT glued onto PC at {moved_pc:?} (got {npc_render_pos:?})"
        );
    }

    /// Round-8.1 `#320`/`#321` regression test on live retail `203tel`:
    /// Every apartment complex entrance AND every ±60° / ±120° / ±30° / ±150° angled apartment
    /// door in Complexes A, B, and C (`d_apartmentc1`, `adoor_intro`, `apartment_c2`,
    /// `apartment_falt`, `door_a1`, `apartment_b1`, `door_meeting`) MUST be cleanly approachable
    /// to `<= 0.62 m` (never blocked ~1.43 m away by rotated world AABBs!), MUST still block
    /// walking through closed doors, and opened complex doors MUST allow unobstructed entry.
    #[test]
    fn round8_1_203tel_all_apartment_doors_approachable_and_passable() {
        let Some(game) = install() else { return };
        let Ok(mut res) = Resources::new(&game, Some("203tel"), tsl_render::resources::DEFAULT_TEXTURE_PACK) else { return };
        let Ok(mut area) = Area::load(&mut res, "203tel", true) else { return };
        let scene = Scene::build(&mut res, &area, 0.0);
        let sim = PlaySim::new(&game, None, "203tel", &scene, None).expect("load 203tel sim");
        let s_area = sim.runner.server.area.as_ref().expect("server area");

        let closed_door_obbs = tsl_render::window::extract_closed_door_obbs(s_area);
        let solid_plc = tsl_render::window::extract_solid_placeable_obstacles(s_area);
        assert!(!closed_door_obbs.is_empty(), "203tel must extract closed door OBBs");

        let walk_sim = area.sim.take().expect("walk sim");
        let walker = tsl_walkmesh::Walker::new(tsl_render::player::PLAYER_ID, 0.4, 0.4, 1.6);
        let world = tsl_render::player::World::Sim(Box::new(walk_sim));
        let walk = world.walking(&walker);

        let probes: &[(&str, Vec3, Vec3)] = &[
            ("ComplexC", Vec3::new(55.93, -15.0, 0.0), Vec3::new(55.93, -20.20, 0.0)),
            ("d_apartmentc1 (+60 deg)", Vec3::new(56.0, -30.0, 0.0), Vec3::new(62.34, -35.58, 0.0)),
            ("apartment_c2 (0 deg)", Vec3::new(56.0, -30.0, 0.0), Vec3::new(56.01, -39.27, 0.0)),
            ("adoor_intro (-60 deg)", Vec3::new(56.0, -30.0, 0.0), Vec3::new(49.60, -35.57, 0.0)),
            ("ComplexA", Vec3::new(55.93, -6.0, 0.0), Vec3::new(55.93, -0.71, 0.0)),
            ("apartment_falt (+120 deg)", Vec3::new(56.0, 8.0, 0.0), Vec3::new(62.25, 14.68, 0.0)),
            ("door_a1 (-120 deg)", Vec3::new(56.0, 8.0, 0.0), Vec3::new(49.58, 14.58, 0.0)),
            ("ComplexB", Vec3::new(74.0, -10.62, 0.0), Vec3::new(79.99, -10.62, 0.0)),
            ("apartment_b1 (+150 deg)", Vec3::new(90.0, -10.6, 0.0), Vec3::new(95.31, -4.26, 0.0)),
            ("door_meeting (+30 deg)", Vec3::new(90.0, -10.6, 0.0), Vec3::new(95.42, -16.93, 0.0)),
        ];

        for &(label, start, goal) in probes {
            // 1. Vanilla StepScene approach stops flush at <= 0.65 m and never clips through!
            let mut p = tsl_render::player::PlayerController::new(start, 0.0);
            p.radius = 0.4;
            let dir = (goal - start).truncate().normalize();
            for _ in 0..80 {
                let rem = (goal - p.pos).truncate();
                if rem.length() < 0.15 {
                    break;
                }
                let step = rem.clamp_length_max(0.15);
                let target = Vec3::new(p.pos.x + step.x, p.pos.y + step.y, p.pos.z);
                if tsl_render::step_scene::StepScene::new(&mut p, &walk, tsl_render::player::PLAYER_ID, [dir.x, dir.y, 0.0])
                    .step(target.to_array())
                    == tsl_render::step_scene::Stepped::Refused
                {
                    break;
                }
            }
            let step_dist = (goal - p.pos).truncate().length();
            assert!(
                step_dist >= 0.45 && step_dist <= 0.68,
                "StepScene approach to {label} must stop flush in 0.45..0.68 m (got {step_dist:.2} m)"
            );

            // 2. Redeemed oriented door + solid placeable clamp MUST also allow flush approach
            //    (<= 0.62 m, NEVER 1.43 m!) while blocking crossing past the door leaf (>= 0.45 m)!
            let mut cur = start;
            for _ in 0..80 {
                let rem = (goal - cur).truncate();
                if rem.length() < 0.15 {
                    break;
                }
                let step = rem.clamp_length_max(0.15);
                let cand = Vec3::new(cur.x + step.x, cur.y + step.y, cur.z);
                let next = crate::redeemed_playtest::clamp_xy_against_world_obstacles(
                    cur,
                    cand,
                    0.4,
                    &closed_door_obbs,
                    &solid_plc,
                );
                if (next - cur).truncate().length() < 1e-4 {
                    break;
                }
                cur = next;
            }
            let obb_dist = (goal - cur).truncate().length();
            assert!(
                obb_dist >= 0.45 && obb_dist <= 0.62,
                "Redeemed ClosedDoorObb approach to {label} must stop flush in 0.45..0.62 m (got {obb_dist:.2} m)"
            );
        }

        // 3. Opening Complex A / B / C doors (`open_state = 1` & `2`) allows walking straight through!
        let tsl_render::player::World::Sim(mut walk_sim2) = world else { unreachable!() };
        for open_st in [1u8, 2u8] {
            for thing in walk_sim2.objects.values_mut() {
                if let Thing::Door(d) = thing
                    && (d.object.tag.eq_ignore_ascii_case(b"complexc")
                        || d.object.tag.eq_ignore_ascii_case(b"complexa")
                        || d.object.tag.eq_ignore_ascii_case(b"complexb"))
                {
                    d.open_state = open_st;
                    d.current_open_state = open_st;
                }
            }
            let w2 = tsl_render::player::World::Sim(walk_sim2);
            let wk2 = w2.walking(&walker);
            for (lbl, st, gl) in [
                ("Through open ComplexC", Vec3::new(55.93, -17.0, 0.0), Vec3::new(55.93, -25.0, 0.0)),
                ("Through open ComplexA", Vec3::new(55.93, -4.0, 0.0), Vec3::new(55.93, 4.0, 0.0)),
                ("Through open ComplexB", Vec3::new(76.0, -10.62, 0.0), Vec3::new(84.0, -10.62, 0.0)),
            ] {
                let mut p = tsl_render::player::PlayerController::new(st, 0.0);
                p.radius = 0.4;
                let dir = (gl - st).truncate().normalize();
                for _ in 0..80 {
                    let rem = (gl - p.pos).truncate();
                    if rem.length() < 0.15 {
                        break;
                    }
                    let target = p.pos + Vec3::new(rem.clamp_length_max(0.15).x, rem.clamp_length_max(0.15).y, 0.0);
                    if tsl_render::step_scene::StepScene::new(&mut p, &wk2, tsl_render::player::PLAYER_ID, [dir.x, dir.y, 0.0])
                        .step(target.to_array())
                        == tsl_render::step_scene::Stepped::Refused
                    {
                        break;
                    }
                }
                let rem = (gl - p.pos).truncate().length();
                assert!(rem < 0.25, "{lbl} (open_state={open_st}) must pass unimpeded (rem={rem:.2} m)");
            }
            walk_sim2 = match w2 {
                tsl_render::player::World::Sim(b) => b,
                _ => unreachable!(),
            };
        }
    }

    #[test]
    fn round9_204tel_bachaani_plant_shield_tracks_local_boolean_36() {
        let Some(game) = install() else { return };
        let Ok(mut res) = Resources::new(&game, Some("204tel"), tsl_render::resources::DEFAULT_TEXTURE_PACK) else { return };
        let Ok(area) = Area::load(&mut res, "204tel", true) else { return };
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut sim = PlaySim::new(&game, None, "204tel", &scene, None).expect("load 204tel sim");

        let (&plant_id, &plant_inst) = sim
            .placeables
            .iter()
            .find(|&(&id, _)| {
                matches!(
                    sim.runner.server.area.as_ref().and_then(|a| a.get(ObjectId(id))),
                    Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(b"smug_plant")
                )
            })
            .expect("204tel must have matched smug_plant (plant_tel002)");

        // 1. Fresh load: local_boolean(36) == false -> shield UP ("close").
        sim.sync_custom_placeable_overrides(&mut scene);
        assert_eq!(
            scene.requested_anim(plant_inst),
            Some("close"),
            "fresh 204tel smug_plant must keep its containment shield UP (\"close\")"
        );

        // 2. Run retail `a_clear_plant.ncs` (triggered by EITHER persuading `ith_plant` OR
        //    slicing `plant_comp`): sets local_boolean(36) = true -> shield DOWN ("open").
        let pc = sim.pc;
        let mut obs = tsl_sim::script::Lenient::new(&sim.runner.scripts.defs);
        assert_eq!(sim.runner.run_script(b"a_clear_plant", pc, &mut obs), Some(Ok(())));
        let b36 = sim.runner.server.state(plant_id).is_some_and(|s| {
            tsl_nwscript::commands::locals::value(
                &s.locals,
                36,
                tsl_nwscript::commands::globals::Kind::Boolean,
            ) != 0
        });
        assert!(b36, "retail a_clear_plant.ncs must set smug_plant local_boolean(36) = true");

        sim.sync_custom_placeable_overrides(&mut scene);
        assert_eq!(
            scene.requested_anim(plant_inst),
            Some("open"),
            "lowering Bachaani shield via a_clear_plant must drive requested_anim = \"open\""
        );

        // 3. Resetting local_boolean(36) = false restores shield UP ("close") cleanly.
        tsl_nwscript::commands::locals::set(
            &mut sim.runner.server.state_mut(plant_id).locals,
            36,
            0,
            tsl_nwscript::commands::globals::Kind::Boolean,
        );
        sim.sync_custom_placeable_overrides(&mut scene);
        assert_eq!(
            scene.requested_anim(plant_inst),
            Some("close"),
            "clearing local_boolean(36) must restore shield UP (\"close\")"
        );
    }

    #[test]
    fn ithorian_compound_recessed_lights_turn_red_during_attack_and_restore_when_habat_saved() {
        let Some(game) = install() else { return };
        let Ok(mut res) = Resources::new(&game, Some("204tel"), tsl_render::resources::DEFAULT_TEXTURE_PACK) else { return };
        let Ok(area) = Area::load(&mut res, "204tel", true) else { return };
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut sim = PlaySim::new(&game, None, "204tel", &scene, None).expect("load 204tel sim");

        let find_strip = |sc: &Scene, room: &str, mesh: &str| -> Vec3 {
            sc.items
                .iter()
                .find(|it| {
                    it.name.eq_ignore_ascii_case(mesh)
                        && sc
                            .instances
                            .get(it.instance)
                            .is_some_and(|ins| ins.model.name.eq_ignore_ascii_case(room))
                })
                .expect("expected 204tel recessed light strip mesh")
                .material
                .self_illum
        };
        let find_room_light = |sc: &Scene, room: &str| -> (Vec3, Vec3) {
            let l = sc
                .lights
                .iter()
                .find(|l| {
                    sc.instances
                        .get(l.owner)
                        .is_some_and(|ins| ins.model.name.eq_ignore_ascii_case(room))
                })
                .expect("expected 204tel room light");
            (l.plain, l.base.0)
        };

        // 1. Calm normal state (no attack): lights stay normal cyan-white.
        sim.sync_204tel_ithorian_emergency_lights(&mut scene, 0.05);
        let (rec_plain0, rec_base0) = find_room_light(&scene, "204telf");
        assert_eq!(rec_plain0, rec_base0);

        // 2. Mercenary attack active (`203TEL_Czerka_Attack = 1`, `204TEL_Mercs_Dead = 0`):
        //    recessed strips (`204telf mesh52`, `204tele mesh41`) & compound lights turn pulsing RED,
        //    while Residential 082 West (`204telb`) stays normal!
        let _ = tsl_nwscript::commands::globals::add(
            &mut sim.runner.server.globals,
            tsl_sim::ithorian_attack::GLOBAL_CZERKA_ATTACK.as_bytes(),
            tsl_nwscript::commands::globals::KIND_NUMBER,
        );
        tsl_nwscript::commands::globals::set_value_number(
            &mut sim.runner.server.globals,
            tsl_sim::ithorian_attack::GLOBAL_CZERKA_ATTACK.as_bytes(),
            1,
        );
        let _ = tsl_nwscript::commands::globals::add(
            &mut sim.runner.server.globals,
            tsl_sim::ithorian_attack::GLOBAL_MERCS_DEAD.as_bytes(),
            tsl_nwscript::commands::globals::KIND_NUMBER,
        );
        tsl_nwscript::commands::globals::set_value_number(
            &mut sim.runner.server.globals,
            tsl_sim::ithorian_attack::GLOBAL_MERCS_DEAD.as_bytes(),
            0,
        );
        scene.time = 0.10;
        sim.sync_204tel_ithorian_emergency_lights(&mut scene, 0.05);
        let rec_strip = find_strip(&scene, "204telf", "mesh52");
        let court_strip = find_strip(&scene, "204tele", "mesh41");
        assert!(rec_strip.x > 0.90 && rec_strip.y < 0.15 && rec_strip.z < 0.15, "204telf strip must glow red: {rec_strip:?}");
        assert!(court_strip.x > 0.90 && court_strip.y < 0.15 && court_strip.z < 0.15, "204tele strip must glow red: {court_strip:?}");
        let (rec_red, _) = find_room_light(&scene, "204telf");
        assert!(rec_red.x > rec_red.y * 4.0 && rec_red.x > rec_red.z * 4.0, "204telf room light must turn red: {rec_red:?}");
        let (res_plain, res_base) = find_room_light(&scene, "204telb");
        assert_eq!(res_plain, res_base, "Residential 204telb lights must remain untouched during Ithorian attack");

        // 3. Chodo Habat saved (`204TEL_Mercs_Dead = 3`): lights smoothly restore back to normal!
        tsl_nwscript::commands::globals::set_value_number(
            &mut sim.runner.server.globals,
            tsl_sim::ithorian_attack::GLOBAL_MERCS_DEAD.as_bytes(),
            3,
        );
        for _ in 0..30 {
            scene.time += 0.10;
            sim.sync_204tel_ithorian_emergency_lights(&mut scene, 0.10);
        }
        assert_eq!(find_strip(&scene, "204telf", "mesh52"), Vec3::ONE);
        assert_eq!(find_strip(&scene, "204tele", "mesh41"), Vec3::ONE);
        let (rec_restored, rec_base_after) = find_room_light(&scene, "204telf");
        assert_eq!(rec_restored, rec_base_after, "204telf room light must restore cleanly once Habat is saved");
    }

    #[test]
    fn round9_207tel_onderon_courier_spawns_renders_and_migrates_cleanly() {
        let Some(game) = install() else { return };
        let Ok(mut res) = Resources::new(&game, Some("207tel"), tsl_render::resources::DEFAULT_TEXTURE_PACK) else { return };
        let Ok(area) = Area::load(&mut res, "207tel", true) else { return };
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut sim = PlaySim::new(&game, None, "207tel", &scene, None).expect("load 207tel sim");
        sim.pack_mounted = true;
        sim.runner.server.classic_vanilla_only = false;
        sim.ensure_phase_a();
        sim.sync_area_creatures(&mut scene);

        let cid = sim
            .runner
            .server
            .area
            .as_ref()
            .and_then(|a| {
                a.list.iter().find_map(|&oid| match a.get(oid) {
                    Some(Thing::Creature(c))
                        if c.data.object.tag.eq_ignore_ascii_case(tsl_sim::onderon_diplomat::TAG_OND_COURIER) =>
                    {
                        Some(oid.0)
                    }
                    _ => None,
                })
            })
            .expect("pr_ond_courier must spawn into 207tel server area");

        assert!(!sim.spawn_failed.contains(&cid), "pr_ond_courier must NEVER fail scene dressing");
        let &inst = sim
            .instances
            .get(&cid)
            .expect("pr_ond_courier must be spawned into Scene via sync_area_creatures");
        assert!(
            !scene.instances[inst].hidden,
            "pr_ond_courier scene instance must be visible"
        );
        assert!(
            scene.instances[inst].placed.model.eq_ignore_ascii_case("n_ondcomm1"),
            "expected N_OndComM1 model, got {}",
            scene.instances[inst].placed.model
        );
        assert_eq!(
            tsl_sim::dialogue::display_name(&mut sim.runner, cid),
            tsl_sim::onderon_diplomat::COURIER_DISPLAY_NAME,
            "pr_ond_courier nameplate must clearly identify him as Vaklu Courier"
        );
        assert!(
            crate::play_input::PlayInput::is_non_hostile_interactable(&sim, cid),
            "pr_ond_courier must be non-hostile targetable & talkable"
        );

        // Legacy saved-area migration: old corner (14.50, -16.50) + old name "Daro Krell" -> new bay & nameplate!
        if let Some(Thing::Creature(c)) = sim
            .runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(cid)))
        {
            c.data.stats.first_name = tsl_world::loc::Loc {
                strref: u32::MAX,
                strings: vec![(0, b"Daro Krell".to_vec())],
                fetched: false,
            };
            c.data.object.set_position([14.50f32, -16.50, 10.2005].map(f32::to_bits), false);
        }
        assert_eq!(tsl_sim::onderon_diplomat::ensure_module_hooks(&mut sim.runner), 0);
        assert_eq!(
            tsl_sim::dialogue::display_name(&mut sim.runner, cid),
            tsl_sim::onderon_diplomat::COURIER_DISPLAY_NAME
        );
        let pos = sim.runner.creature_of(cid).unwrap().data.object.position();
        let want = tsl_sim::onderon_diplomat::CANTINA_COURIER_POS;
        assert!(
            (pos[0] - want[0]).hypot(pos[1] - want[1]) < 0.05,
            "legacy courier must migrate cleanly from old corner to {want:?}, got {pos:?}"
        );
    }

    #[test]
    fn high_fps_sub_millisecond_dt_accumulates_without_truncation() {
        let server = Server::blank_for_test();
        let runner = Runner::new(server, tsl_nwscript::nss::Definitions::parse("").unwrap());
        let mut sim = PlaySim::for_test_runner(runner, INVALID, false);

        // 2,000 frames at 2000 FPS (dt = 0.0005 s = 0.5 ms each) must total exactly 1,000 ms
        // and 1,000,000 us with zero lost ticks (previously `(dt * 1000.0) as u32` truncated to 0!).
        let mut total_ms = 0u32;
        let mut total_us = 0u64;
        for _ in 0..2000 {
            total_ms += sim.accumulate_placeable_dt_ms(0.0005);
            total_us += sim.accumulate_sim_dt_us(0.0005);
        }
        assert_eq!(total_ms, 1000, "2000 frames @ 0.5 ms must accumulate exact 1000 ms");
        assert_eq!(total_us, 1_000_000, "2000 frames @ 500 us must accumulate exact 1,000,000 us");

        // 400 frames at 400 FPS (dt = 0.0025 s = 2.5 ms each) must total exact 1,000 ms (no 20% loss!).
        let mut total_400 = 0u32;
        for _ in 0..400 {
            total_400 += sim.accumulate_placeable_dt_ms(0.0025);
        }
        assert_eq!(total_400, 1000, "400 frames @ 2.5 ms must accumulate exact 1000 ms");
    }

    #[test]
    fn round10_261tel_hk50_kills_materialize_polar_rift_snowscape_and_shadow_in_scene() {
        let Some(game) = tsl_render::steam_install() else { return };
        let Ok(mut res) = Resources::new(&game, Some("261tel"), tsl_render::resources::DEFAULT_TEXTURE_PACK) else { return };
        let Ok(area) = Area::load(&mut res, "261tel", true) else { return };
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut sim = PlaySim::new(&game, None, "261tel", &scene, None).expect("load 261tel sim");
        sim.pack_mounted = true;
        sim.runner.server.classic_vanilla_only = false;
        sim.bootstrap_campaign_exile(&mut scene, Vec3::new(40.0, 22.0, 17.63), 0.0);
        sim.ensure_phase_a();
        sim.sync_area_placeables(&mut scene);

        // 1. Collect all 3 HK-50s on 261tel — rift & snowscape MUST NOT spawn yet!
        let hk50_ids: Vec<u32> = sim
            .runner
            .server
            .area
            .as_ref()
            .unwrap()
            .list
            .iter()
            .filter_map(|&oid| match sim.runner.server.area.as_ref()?.get(oid) {
                Some(Thing::Creature(c)) if tsl_sim::polar_vision::is_hk50_creature(&c.data) => Some(oid.0),
                _ => None,
            })
            .collect();
        assert_eq!(hk50_ids.len(), 3, "261tel must have all 3 HK-50 assassins alive initially");
        let find_plc = |s: &PlaySim, tag: &[u8]| -> Option<u32> {
            s.runner.server.area.as_ref()?.list.iter().find_map(|&oid| match s.runner.server.area.as_ref()?.get(oid) {
                Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
                _ => None,
            })
        };
        assert!(find_plc(&sim, tsl_sim::polar_vision::TAG_POLAR_RIFT).is_none(), "Rift must NOT spawn before HK-50s die");

        // 2. Kill HK-50 #1 and #2 -> still NO rift!
        for &hk in &hk50_ids[..2] {
            if let Some(Thing::Creature(c)) = sim
                .runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(hk)))
            {
                c.data.object.current_hp = 0;
                c.data.current_hit_points_read = 0;
            }
            tsl_sim::polar_vision::on_creature_defeated(&mut sim.runner, hk);
        }
        assert!(find_plc(&sim, tsl_sim::polar_vision::TAG_POLAR_RIFT).is_none(), "Rift must NOT spawn while 3rd HK-50 lives");

        // 3. Kill 3rd HK-50 -> rift & snowscape immediately spawn AND materialize in Scene via sync_area_placeables!
        let last_hk = hk50_ids[2];
        if let Some(Thing::Creature(c)) = sim
            .runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(last_hk)))
        {
            c.data.object.current_hp = 0;
            c.data.current_hit_points_read = 0;
        }
        tsl_sim::polar_vision::on_creature_defeated(&mut sim.runner, last_hk);
        assert!(sim.sync_area_placeables(&mut scene), "sync_area_placeables must materialize pr_261_rift & pr_261_snow");

        let rift_id = find_plc(&sim, tsl_sim::polar_vision::TAG_POLAR_RIFT).expect("pr_261_rift must spawn");
        let snow_id = find_plc(&sim, tsl_sim::polar_vision::TAG_POLAR_SNOW).expect("pr_261_snow must spawn");
        let rift_inst = *sim.placeables.get(&rift_id).expect("pr_261_rift must be in Scene");
        let snow_inst = *sim.placeables.get(&snow_id).expect("pr_261_snow must be in Scene");
        assert!(scene.instances[rift_inst].placed.template.eq_ignore_ascii_case("pr_dist_rift"));
        assert!(scene.instances[rift_inst].force_visible, "pr_261_rift must be exempt from .vis culling");
        assert!(scene.instances[snow_inst].placed.template.eq_ignore_ascii_case("pr_261_snow"));
        assert!(scene.instances[snow_inst].force_visible, "pr_261_snow must be exempt from .vis culling");

        // 4. Meditate -> enter Polar Vision -> pr_261_shadow materializes in Scene with exact shadow_apparition template & force_visible!
        let shadow_id = tsl_sim::polar_vision::enter_polar_vision(&mut sim.runner).expect("enter_polar_vision must spawn pr_261_shadow");
        assert!(sim.sync_area_creatures(&mut scene));
        sim.mirror_creatures(&mut scene, 0.016);
        let shadow_inst = *sim.instances.get(&shadow_id).expect("pr_261_shadow must materialize in Scene");
        assert!(
            scene.instances[shadow_inst].placed.template.eq_ignore_ascii_case("pr_261_shadow"),
            "pr_261_shadow must carry exact template `pr_261_shadow` for pitch-black shader"
        );
        assert!(
            scene.instances[shadow_inst].force_visible,
            "pr_261_shadow at [400, 407, 120] must be exempt from .vis culling!"
        );
    }

    #[test]
    fn round10_207tel_bith_band_holds_instruments_and_plays_continuously() {
        let Some(game) = install() else { return };
        let Ok(mut res) = Resources::new(&game, Some("207tel"), tsl_render::resources::DEFAULT_TEXTURE_PACK) else { return };
        let Ok(area) = Area::load(&mut res, "207tel", true) else { return };
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut sim = PlaySim::new(&game, None, "207tel", &scene, None).expect("load 207tel sim");

        let expected: [(&str, &str); 3] = [
            ("207tel_bith4", "w_blstrpstl_007"), // bithguitar
            ("207tel_bith3", "w_blstrpstl_008"), // bithclarinet
            ("207tel_bith1", "w_blstrpstl_009"), // bithtrombone
        ];
        let mut bith_ids: Vec<(String, u32, usize, &str)> = Vec::new();
        {
            let a = sim.runner.server.area.as_ref().expect("207tel area");
            for &(tag, instr) in &expected {
                let id = a
                    .list
                    .iter()
                    .find_map(|&oid| {
                        let c = a.creature(oid)?;
                        c.data.object.tag.eq_ignore_ascii_case(tag.as_bytes()).then_some(oid.0)
                    })
                    .unwrap_or_else(|| panic!("missing Bith musician {tag}"));
                let &inst = sim.instances.get(&id).unwrap_or_else(|| panic!("missing scene instance for {tag}"));
                bith_ids.push((tag.to_string(), id, inst, instr));
            }
        }

        // Step 15 full seconds at 60 FPS (900 frames, spanning 4+ ActionPlayAnimation(16, 1.0, 3.0) cycles).
        let dt = 1.0f32 / 60.0;
        let mut hand_min: [Vec3; 3] = [Vec3::splat(f32::MAX); 3];
        let mut hand_max: [Vec3; 3] = [Vec3::splat(f32::MIN); 3];
        let mut max_clock: [f32; 3] = [0.0; 3];
        for step in 1..=900 {
            sim.frame(dt, &mut scene);
            scene.update(step as f32 * dt);
            if step < 90 {
                continue;
            }
            for (bi, (tag, id, inst, expected_instr)) in bith_ids.iter().enumerate() {
                let st = sim.runner.server.state(*id).expect("bith state");
                assert_eq!(
                    st.motion.animation, 0x278a,
                    "{tag} must remain in 0x278a (dance) at frame {step} (t={:.2}s)",
                    step as f32 * dt
                );
                let body = &scene.instances[*inst];
                assert!(!body.hidden, "{tag} body must stay visible");
                assert!(
                    body.animations.first().is_some_and(|a| a.eq_ignore_ascii_case("dance")),
                    "{tag} scene animation must stay `dance` at frame {step}, got {:?}",
                    body.animations
                );
                let cli = body.client.as_ref().expect("bith client animator");
                assert_eq!(cli.anim.current, 0x278a, "{tag} client current anim must stay 0x278a at frame {step}");
                assert_eq!(cli.anim.looping, 0x278a, "{tag} client looping anim must stay 0x278a at frame {step}");
                assert!(!cli.anim.items_hidden, "{tag} must NEVER hide equipped instrument during dance");
                max_clock[bi] = max_clock[bi].max(body.clock);

                // Verify the visible instrument child (`w_blstrpstl_007..009`) is attached to `lhand`,
                // has rendered mesh geometry, and stays posed cleanly in the musician's hand!
                let lhand_node = body.model.find("lhand").expect("N_Bith lhand bone");
                let instr_inst = scene
                    .instances
                    .iter()
                    .enumerate()
                    .find(|(_, ch)| {
                        !ch.hidden
                            && ch.attach == Some((*inst, lhand_node))
                            && ch.placed.model.eq_ignore_ascii_case(expected_instr)
                    })
                    .map(|(ci, _)| ci)
                    .unwrap_or_else(|| panic!("{tag} missing visible `{expected_instr}` on lhand at frame {step}"));
                let mesh_count = scene.items.iter().filter(|it| it.instance == instr_inst).count();
                assert!(mesh_count >= 1, "{tag} instrument `{expected_instr}` must have >= 1 renderable mesh");
                let body_pos = body.base.w_axis.truncate();
                let hand_world = (body.base * body.model_space[lhand_node]).w_axis.truncate();
                let dist = (hand_world - body_pos).length();
                assert!(
                    dist > 0.4 && dist < 1.8 && hand_world.z > body_pos.z + 0.5,
                    "{tag} instrument lhand pose out of sane range: body={body_pos:?}, hand={hand_world:?}, dist={dist:.2}"
                );
                hand_min[bi] = hand_min[bi].min(hand_world);
                hand_max[bi] = hand_max[bi].max(hand_world);
            }
        }
        for (bi, (tag, _, _, _)) in bith_ids.iter().enumerate() {
            let span = (hand_max[bi] - hand_min[bi]).length();
            assert!(
                max_clock[bi] > 2.0 && span > 0.03,
                "{tag} dance animation must actively advance & animate lhand (max_clock={:.2}s, hand_span={:.4}m)",
                max_clock[bi],
                span
            );
        }

        // Also test save-load recovery in live PlaySim + Scene: simulate the broken `000001 - AUTOSAVE`
        // state (orphaned `[PLAY_ANIMATION]` with NO `DO_COMMAND`, `animation_started=(0,0)`,
        // `motion=10000`), reload via `queue_load_events`, and prove all 3 Bith musicians immediately
        // recover and stay playing `"dance"` with visible instruments across 10 more seconds!
        for (_, id, _, _) in &bith_ids {
            let st = sim.runner.server.state_mut(*id);
            st.actions
                .nodes
                .retain(|n| n.kind != tsl_nwscript::commands::actions::kind::DO_COMMAND);
            st.actions.animation_started = (0, 0);
            st.motion.animation = 10000;
        }
        sim.runner.server.load = tsl_sim::server::LoadKind::Save;
        tsl_sim::load::queue_load_events(&mut sim.runner);
        for step in 1..=600 {
            sim.frame(dt, &mut scene);
            scene.update(15.0 + step as f32 * dt);
            for (tag, id, inst, expected_instr) in &bith_ids {
                assert_eq!(
                    sim.runner.server.state(*id).unwrap().motion.animation,
                    0x278a,
                    "post-recovery {tag} must stay in 0x278a at frame {step}"
                );
                let body = &scene.instances[*inst];
                assert!(
                    body.animations.first().is_some_and(|a| a.eq_ignore_ascii_case("dance")),
                    "post-recovery {tag} must play `dance` immediately at frame {step}, got {:?}",
                    body.animations
                );
                let lhand_node = body.model.find("lhand").unwrap();
                assert!(
                    scene.instances.iter().any(|ch| {
                        !ch.hidden
                            && ch.attach == Some((*inst, lhand_node))
                            && ch.placed.model.eq_ignore_ascii_case(expected_instr)
                    }),
                    "post-recovery {tag} must keep visible `{expected_instr}` at frame {step}"
                );
            }
        }
    }

    /// Round 10 `#491` Defect 3c adversarial regression test (updated for the flush bidirectional
    /// `DOR_TEL14` door `pr_tel_ring_dr` & relocated Octagon `TEL_RING_CENTER`):
    /// When a legacy `207tel` save has `pr_tel_ring_rm` at `[28.5, -10.2, 10.20]` (or `[28.5, -2.5, 10.20]`)
    /// and legacy `pr_tel_ring_en` / `pr_tel_ring_ex` static doors in `Scene`, running `ensure_phase_a()` +
    /// `rematch()` + `sync_area_placeables()` (in EITHER order!) MUST:
    /// 1. Relocate `pr_tel_ring_room` cleanly to `TEL_RING_CENTER` with **EXACTLY 1** visible room
    ///    and **0** ghost duplicates at legacy coords.
    /// 2. Purge/hide ALL legacy `pr_ring_door` / `pr_holonet_term` ghost placeables (0 visible!).
    /// 3. Preserve **EXACTLY 1** real `DOR_TEL14` door (`pr_tel_ring_dr`) at `TEL_RING_DOOR_POS`.
    /// 4. Pass cleanly on the actual real user save `000020 - Game19` (read-only) if present!
    #[test]
    fn round10_legacy_207tel_ring_save_migration_moves_placeables_with_zero_ghost_duplicates() {
        let Some(game) = install() else { return };
        let Ok(mut res) = Resources::new(&game, Some("207tel"), tsl_render::resources::DEFAULT_TEXTURE_PACK) else { return };
        let Ok(area) = Area::load(&mut res, "207tel", true) else { return };
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut sim = PlaySim::new(&game, None, "207tel", &scene, None).expect("load 207tel sim");
        sim.pack_mounted = true;
        sim.runner.server.classic_vanilla_only = false;
        sim.ensure_phase_a();
        sim.sync_area_placeables(&mut scene);

        let rm_id = sim
            .runner
            .server
            .area
            .as_ref()
            .unwrap()
            .list
            .iter()
            .find_map(|&oid| match sim.runner.server.area.as_ref()?.get(oid) {
                Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(b"pr_tel_ring_rm") => Some(oid.0),
                _ => None,
            })
            .expect("expected 207tel pr_tel_ring_rm placeable");
        let rm_inst = *sim.placeables.get(&rm_id).expect("rm in scene");

        // Inject purged legacy ghost placeables (`pr_holonet_term` + legacy `pr_ring_door`, absent from `area.objects`) into `Scene`!
        let mut ghost_plc = match sim.runner.server.area.as_ref().unwrap().get(ObjectId(rm_id)) {
            Some(Thing::Placeable(p)) => p.as_ref().clone(),
            _ => unreachable!(),
        };
        ghost_plc.object.id = ObjectId(0x00ff_9999);
        ghost_plc.object.tag = b"pr_holonet_term".to_vec();
        ghost_plc.template = {
            let mut t = [0u8; 16];
            t[..15].copy_from_slice(b"pr_holonet_kios");
            t
        };
        ghost_plc.object.set_position([25.0f32, -21.0, 10.20].map(f32::to_bits), true);
        let ghost_inst = scene.add_sim_placeable(&ghost_plc).expect("add legacy ghost placeable");
        scene.instances[ghost_inst].placed.template = "pr_holonet_kiosk".to_string();

        let mut ghost_door_plc = ghost_plc.clone();
        ghost_door_plc.object.id = ObjectId(0x00ff_9998);
        ghost_door_plc.object.tag = b"pr_tel_ring_ex".to_vec();
        ghost_door_plc.object.set_position([28.5f32, -15.8, 10.20].map(f32::to_bits), true);
        let ghost_door_inst = scene.add_sim_placeable(&ghost_door_plc).expect("add legacy pr_ring_door ghost");
        scene.instances[ghost_door_inst].placed.template = "pr_ring_door".to_string();

        let old_rm = [28.5f32, -2.5, 10.20];
        let new_rm = Vec3::from(tsl_sim::phase_a::TEL_RING_CENTER);
        let new_door = Vec3::from(tsl_sim::phase_a::TEL_RING_DOOR_POS);

        let verify_zero_ghosts = |sc: &Scene, label: &str| {
            let visible_rooms: Vec<Vec3> = sc
                .instances
                .iter()
                .filter(|i| !i.hidden && i.attach.is_none() && i.placed.template.eq_ignore_ascii_case("pr_tel_ring_room"))
                .map(|i| Vec3::from(i.placed.position))
                .collect();
            assert_eq!(
                visible_rooms.len(),
                1,
                "{label}: MUST have EXACTLY 1 visible pr_tel_ring_room (zero ghost duplicates!), got {visible_rooms:?}"
            );
            assert!(
                visible_rooms[0].distance(new_rm) < 0.05,
                "{label}: pr_tel_ring_room must be at {new_rm:?}, got {:?}",
                visible_rooms[0]
            );
            assert!(
                !visible_rooms.iter().any(|p| p.distance(Vec3::from(old_rm)) < 1.0),
                "{label}: ZERO ghost pr_tel_ring_room allowed at legacy {old_rm:?}"
            );

            // ZERO legacy static `pr_ring_door` placeables anywhere!
            let visible_legacy_doors: Vec<Vec3> = sc
                .instances
                .iter()
                .filter(|i| !i.hidden && i.attach.is_none() && i.placed.template.eq_ignore_ascii_case("pr_ring_door"))
                .map(|i| Vec3::from(i.placed.position))
                .collect();
            assert!(
                visible_legacy_doors.is_empty(),
                "{label}: ZERO legacy pr_ring_door placeables allowed, got {visible_legacy_doors:?}"
            );

            // EXACTLY 1 real `DOR_TEL14` door (`pr_tel_ring_dr`) at `TEL_RING_DOOR_POS`!
            let visible_real_doors: Vec<Vec3> = sc
                .instances
                .iter()
                .filter(|i| {
                    !i.hidden
                        && i.attach.is_none()
                        && i.placed.kind == tsl_render::area::ObjectKind::Door
                        && i.placed.template.eq_ignore_ascii_case("pr_tel_ring_dr")
                })
                .map(|i| Vec3::from(i.placed.position))
                .collect();
            assert_eq!(
                visible_real_doors.len(),
                1,
                "{label}: MUST have EXACTLY 1 real DOR_TEL14 door pr_tel_ring_dr, got {visible_real_doors:?}"
            );
            assert!(
                visible_real_doors[0].distance(new_door) < 0.05,
                "{label}: pr_tel_ring_dr must be at {new_door:?}, got {:?}",
                visible_real_doors[0]
            );
        };

        // Path A: Server migrates BEFORE `rematch` (`ensure_phase_a` -> `rematch` -> `sync_area_placeables`).
        sim.runner.set_position(rm_id, old_rm);
        scene.set_transform(rm_inst, Vec3::from(old_rm), 0.0);
        sim.ensure_phase_a();
        sim.rematch(&scene, sim.pc_instance);
        sim.sync_area_placeables(&mut scene);
        verify_zero_ghosts(&scene, "Path A (ensure_phase_a -> rematch -> sync)");
        assert!(
            scene.instances[ghost_inst].hidden,
            "Path A: purged unmatched ghost placeable pr_holonet_term MUST be hidden!"
        );
        assert!(
            scene.instances[ghost_door_inst].hidden,
            "Path A: purged legacy pr_ring_door ghost MUST be hidden!"
        );

        // Path B: `rematch` runs BEFORE `ensure_phase_a` (`PlaySim::new` order -> `sync_area_placeables`).
        sim.runner.set_position(rm_id, old_rm);
        scene.set_transform(rm_inst, Vec3::from(old_rm), 0.0);
        sim.rematch(&scene, sim.pc_instance);
        sim.ensure_phase_a();
        sim.sync_area_placeables(&mut scene);
        verify_zero_ghosts(&scene, "Path B (rematch -> ensure_phase_a -> sync)");

        // Path C: Real user save `000020 - Game19` (read-only) if present on disk!
        let game19 = crate::default_user_saves_dir().join("000020 - Game19");
        if game19.is_dir() {
            let save = tsl_formats::save::Save::open(&game19).expect("open Game19");
            let module = save.info.as_ref().expect("savenfo").last_module.to_ascii_lowercase();
            if module == "207tel" {
                let mut res19 = Resources::new(&game, Some(&module), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res19");
                res19.mount_save(&save);
                let mut area19 = Area::load(&mut res19, &module, false).expect("area19");
                let spawn19 = crate::load_save_objects(&mut res19, &mut area19, &save).expect("load_save_objects").expect("spawn19");
                let mut scene19 = Scene::build(&mut res19, &area19, 0.0);
                let play19 = crate::play(&mut res19, &mut area19, &mut scene19, spawn19, crate::ini_camera(&game)).expect("play19");
                let mut sim19 = PlaySim::new_with_client(&game, Some(&game19), &module, &scene19, play19.instance, false).expect("sim19");
                sim19.pack_mounted = true;
                sim19.runner.server.classic_vanilla_only = false;
                sim19.ensure_phase_a();
                sim19.rematch(&scene19, play19.instance);
                sim19.sync_area_placeables(&mut scene19);
                sim19.frame(1.0 / 30.0, &mut scene19);
                verify_zero_ghosts(&scene19, "Path C (Real user save 000020 - Game19)");
            }
        }
    }

    #[test]
    fn placeable_model_guard_and_strip_vanilla_guard_work_offline() {
        assert_eq!(PlaySim::strip_vanilla_guard("plc_infoterm"), "plc_infoterm");
        assert_eq!(PlaySim::strip_vanilla_guard("__vanilla_guard_plc_comppnl"), "plc_comppnl");
        assert_eq!(PlaySim::strip_vanilla_guard("  __vanilla_guard_PLC_Bench  "), "PLC_Bench");

        let mk_inst = |mdl_name: &str, placed_mdl: &str| {
            let mut sc = Scene::blank();
            let ascii = format!(
                "newmodel {mdl_name}\nbeginmodelgeom {mdl_name}\nnode dummy {mdl_name}\nparent NULL\nendnode\nendmodelgeom {mdl_name}\ndonemodel {mdl_name}\n"
            );
            let model = std::rc::Rc::new(tsl_formats::mdl::Model::parse_ascii(ascii.as_bytes()).expect("mdl"));
            let placed = tsl_render::area::Placed {
                kind: ObjectKind::Placeable,
                object: Some(ObjectId(1)),
                model: placed_mdl.to_string(),
                position: [0.0; 3],
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                weapons: Vec::new(),
                client: None,
                template: placed_mdl.to_string(),
            };
            let idx = sc.add_instance_for_test(model, placed, None, false);
            sc.instances.remove(idx)
        };

        let bed = mk_inst("PLC_Bed1", "PLC_Bed1");
        let locker = mk_inst("PLC_LockerLg", "PLC_LockerLg");
        let guarded_comp = mk_inst("__vanilla_guard_plc_comppnl", "__vanilla_guard_plc_comppnl");
        let bench = mk_inst("PLC_Bench", "PLC_Bench");
        let fountain = mk_inst("PLC_FntnMrbl", "PLC_FntnMrbl");

        assert!(PlaySim::placeable_model_matches(Some("plc_bed1"), &bed));
        assert!(!PlaySim::placeable_model_matches(Some("plc_infoterm"), &bed));
        assert!(!PlaySim::placeable_model_matches(Some("plc_invis"), &locker));
        assert!(!PlaySim::placeable_model_matches(Some("plc_comppnl"), &fountain));
        assert!(!PlaySim::placeable_model_matches(Some("plc_armoire"), &bench));
        assert!(PlaySim::placeable_model_matches(Some("plc_comppnl"), &guarded_comp));
        assert!(!PlaySim::placeable_model_matches(Some("plc_bed1"), &guarded_comp));
        assert!(PlaySim::placeable_model_matches(None, &bed));
    }

    /// Regression test for live Telos placeable scrambling (`207tel -> 202tel -> 204tel` in
    /// `ClientMode::Match` with `RedeemedCombat=0`), the `202tel` random walkway locker bug
    /// (`PLC_LockerLg` colliding with `PLC_Invis` walkway triggers when `ObjectId`s shift across
    /// `Area::load` vs `SAVEGAME.sav`), synthetic `object: None` `[[room_replacements]]` retention
    /// (Telos Atrium Trees), and the `204tel` marble-fountain inward-facing bench contract.
    #[test]
    fn telos_multi_module_match_transition_never_scrambles_placeables_or_hides_room_replacements() {
        let Some(game) = install() else { return };

        let assert_zero_placeable_scrambling = |sim: &PlaySim, scene: &Scene, label: &str| {
            let area = sim.runner.server.area.as_ref().expect("sim area");
            assert!(!sim.placeables.is_empty(), "{label}: expected bound placeables");
            for (&pid, &inst_idx) in &sim.placeables {
                let Some(Thing::Placeable(p)) = area.get(ObjectId(pid)) else {
                    continue;
                };
                let inst = &scene.instances[inst_idx];
                let expected_model = tsl_world::rules::Rules::string(
                    &sim.runner.server.rules,
                    tsl_world::rules::Table::Placeables,
                    p.appearance as i32,
                    "ModelName",
                )
                .filter(|(_, found)| *found)
                .map(|(b, _)| String::from_utf8_lossy(&b).trim().to_ascii_lowercase());
                assert!(
                    PlaySim::placeable_model_matches(expected_model.as_deref(), inst),
                    "{label}: placeable {pid:#x} (tag='{}', expected model={expected_model:?}) bound to mismatched scene model '{}' (placed.model='{}')",
                    String::from_utf8_lossy(&p.object.tag),
                    inst.model.name,
                    inst.placed.model,
                );
                let dist = Vec3::from(inst.placed.position).distance(Vec3::from(p.object.position()));
                assert!(
                    dist < 0.05,
                    "{label}: placeable {pid:#x} (tag='{}', model={expected_model:?}) displaced by {dist:.2}m (scene={:?}, server={:?})",
                    String::from_utf8_lossy(&p.object.tag),
                    inst.placed.position,
                    p.object.position(),
                );
            }
        };

        // 1. Live multi-module transition: 207tel -> 202tel -> 204tel in Match mode (RedeemedCombat=0).
        let mut res207 = Resources::new(&game, Some("207tel"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res207");
        let area207 = Area::load(&mut res207, "207tel", true).expect("area207");
        let scene207 = Scene::build(&mut res207, &area207, 0.0);
        let mut sim = PlaySim::new_with_client(&game, None, "207tel", &scene207, None, false).expect("sim 207tel");
        sim.runner.server.classic_vanilla_only = true; // matches RedeemedCombat=0

        // Transition 207tel -> 202tel
        let mut res202 = Resources::new(&game, Some("202tel"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res202");
        let area202 = Area::load(&mut res202, "202tel", true).expect("area202");
        let mut scene202 = Scene::build(&mut res202, &area202, 0.0);
        sim.enter_at("202tel", b"", &scene202, None).expect("enter 202tel");
        sim.frame(1.0 / 30.0, &mut scene202);
        assert_zero_placeable_scrambling(&sim, &scene202, "207tel->202tel");

        // Adversarial shifted-ObjectId + destroyed forcecageblk001..003 test on 202tel (exact 000001 - AUTOSAVE failure mode):
        // Remove the 3 destroyed TSF force-cage blocks from server.area and shift every scene placeable's
        // `placed.object` ID by +3 so PLC_LockerLg numerically collides with PLC_Invis walkway triggers
        // (`(4.34, -39.09)`) and PLC_FcCage2 numerically collides with `info_term` (`(8.54, -36.41)`).
        let destroyed_ids: Vec<ObjectId> = sim
            .runner
            .server
            .area
            .as_ref()
            .unwrap()
            .list
            .iter()
            .copied()
            .filter(|&oid| match sim.runner.server.area.as_ref().unwrap().get(oid) {
                Some(Thing::Placeable(p)) => {
                    let end = p.template.iter().position(|&b| b == 0).unwrap_or(p.template.len());
                    std::str::from_utf8(&p.template[..end])
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .starts_with("forcecageblk")
                }
                _ => false,
            })
            .collect();
        assert_eq!(destroyed_ids.len(), 3, "202tel must contain the 3 retail forcecageblk placeables");
        let destroyed_scene_idxs: Vec<usize> = destroyed_ids
            .iter()
            .filter_map(|oid| sim.placeables.get(&oid.0).copied())
            .collect();
        if let Some(area) = sim.runner.server.area.as_mut() {
            for oid in &destroyed_ids {
                area.list.retain(|&id| id != *oid);
                area.objects.remove(oid);
            }
        }
        // Deliberately poison every scene placeable's `placed.object` to collide with unrelated server IDs!
        let server_plc_ids: Vec<ObjectId> = sim
            .runner
            .server
            .area
            .as_ref()
            .unwrap()
            .list
            .iter()
            .copied()
            .filter(|&oid| matches!(sim.runner.server.area.as_ref().unwrap().get(oid), Some(Thing::Placeable(_))))
            .collect();
        let mut poison_cursor = 0usize;
        for inst in &mut scene202.instances {
            if inst.attach.is_none() && inst.placed.kind == ObjectKind::Placeable && inst.placed.object.is_some() {
                let shifted = server_plc_ids[(poison_cursor + 7) % server_plc_ids.len()];
                inst.placed.object = Some(shifted);
                poison_cursor += 1;
            }
        }
        sim.rematch(&scene202, None);
        sim.sync_area_placeables(&mut scene202);
        sim.frame(1.0 / 30.0, &mut scene202);
        assert_zero_placeable_scrambling(&sim, &scene202, "202tel poisoned shifted-ObjectId rematch");
        // All 3 destroyed forcecageblk001..003 scene instances must be hidden cleanly!
        for idx in destroyed_scene_idxs {
            assert!(
                scene202.instances[idx].hidden,
                "destroyed 202tel forcecageblk scene instance {idx} must be hidden"
            );
        }
        // Zero visible lockers in the Entertainment Module walkway (X > -15.0)!
        for inst in &scene202.instances {
            if !inst.hidden
                && inst.attach.is_none()
                && inst.placed.kind == ObjectKind::Placeable
                && PlaySim::strip_vanilla_guard(&inst.model.name).eq_ignore_ascii_case("plc_lockerlg")
            {
                assert!(
                    inst.placed.position[0] < -15.0,
                    "202tel PLC_LockerLg leaked into walkway at {:?}",
                    inst.placed.position
                );
            }
        }

        // Transition 202tel -> 204tel with a synthetic `object: None` room-replacement atrium tree!
        let mut res204 = Resources::new(&game, Some("204tel"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res204");
        let area204 = Area::load(&mut res204, "204tel", true).expect("area204");
        let mut scene204 = Scene::build(&mut res204, &area204, 0.0);
        let tree_placed = tsl_render::area::Placed {
            kind: ObjectKind::Placeable,
            object: None,
            model: "pr_tel_atrium_tree_a".to_string(),
            position: [51.97, -1.14, 0.0],
            facing: 0.5,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            weapons: Vec::new(),
            client: None,
            template: "pr_tel_atrium_tree_a".to_string(),
        };
        let tree_ascii = "newmodel pr_tel_atrium_tree_a\nbeginmodelgeom pr_tel_atrium_tree_a\nnode dummy pr_tel_atrium_tree_a\nparent NULL\nendnode\nendmodelgeom pr_tel_atrium_tree_a\ndonemodel pr_tel_atrium_tree_a\n";
        let tree_mdl = std::rc::Rc::new(tsl_formats::mdl::Model::parse_ascii(tree_ascii.as_bytes()).expect("tree mdl"));
        let tree_inst = scene204.add_instance_for_test(tree_mdl, tree_placed, None, false);
        sim.enter_at("204tel", b"", &scene204, None).expect("enter 204tel");
        sim.frame(1.0 / 30.0, &mut scene204);
        assert_zero_placeable_scrambling(&sim, &scene204, "202tel->204tel");
        assert!(
            !scene204.instances[tree_inst].hidden,
            "synthetic object:None [[room_replacements]] pr_tel_atrium_tree_a MUST stay visible in Match mode!"
        );

        // Verify all 8 benches around the 204tel marble fountain (-43.61, -51.03) face INWARD!
        let mut fountain_benches = 0usize;
        let mut wall_benches = 0usize;
        for inst in &scene204.instances {
            if inst.hidden
                || inst.attach.is_some()
                || inst.placed.kind != ObjectKind::Placeable
                || !PlaySim::strip_vanilla_guard(&inst.model.name).eq_ignore_ascii_case("plc_bench")
            {
                continue;
            }
            let dx = -43.61 - inst.placed.position[0];
            let dy = -51.03 - inst.placed.position[1];
            let dist = (dx * dx + dy * dy).sqrt();
            if (2.0..=5.0).contains(&dist) {
                fountain_benches += 1;
                let fx = -inst.placed.facing.cos();
                let fy = -inst.placed.facing.sin();
                let dot = (fx * dx + fy * dy) / dist;
                assert!(
                    dot > 0.90,
                    "204tel marble fountain bench at {:?} must face inward (dot={dot:.3}, facing={:.2})",
                    inst.placed.position,
                    inst.placed.facing
                );
            } else {
                wall_benches += 1;
            }
        }
        assert_eq!(fountain_benches, 8, "204tel must have 8 inward-facing marble fountain benches");
        assert!(wall_benches >= 10, "204tel must preserve its wall-mounted benches (got {wall_benches})");

        // 2. Real read-only user save `000001 - AUTOSAVE` live transitions (`203tel -> 202tel -> 204tel`)
        //    if present under `%LOCALAPPDATA%\ProjectRedemption\saves` (strictly read-only: never writes).
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let autosave = std::path::PathBuf::from(local)
                .join("ProjectRedemption")
                .join("saves")
                .join("000001 - AUTOSAVE");
            if autosave.is_dir()
                && let Ok(save) = tsl_formats::save::Save::open(&autosave)
                && let Some(info) = save.info.as_ref()
            {
                let start_mod = info.last_module.to_ascii_lowercase();
                if start_mod.ends_with("tel") {
                    let mut res_s = Resources::new(&game, Some(&start_mod), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("res_s");
                    res_s.mount_save(&save);
                    let mut area_s = Area::load(&mut res_s, &start_mod, false).expect("area_s");
                    let spawn_s = crate::load_save_objects(&mut res_s, &mut area_s, &save).expect("load_save_objects").expect("spawn_s");
                    let mut scene_s = Scene::build(&mut res_s, &area_s, 0.0);
                    let play_s = crate::play(&mut res_s, &mut area_s, &mut scene_s, spawn_s, crate::ini_camera(&game)).expect("play_s");
                    let mut sim_s = PlaySim::new_with_client(&game, Some(&autosave), &start_mod, &scene_s, play_s.instance, false).expect("sim_s");
                    sim_s.runner.server.classic_vanilla_only = true; // matches RedeemedCombat=0

                    // Live transition from saved module -> 202tel (loads saved 202tel.sav against retail 202tel.git Scene!)
                    let mut r202 = Resources::new(&game, Some("202tel"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("r202");
                    let a202 = Area::load(&mut r202, "202tel", true).expect("a202");
                    let mut sc202 = Scene::build(&mut r202, &a202, 0.0);
                    sim_s.enter_at("202tel", b"", &sc202, None).expect("autosave enter 202tel");
                    sim_s.frame(1.0 / 30.0, &mut sc202);
                    assert_zero_placeable_scrambling(&sim_s, &sc202, "AUTOSAVE->202tel");
                    for inst in &sc202.instances {
                        if !inst.hidden
                            && inst.attach.is_none()
                            && inst.placed.kind == ObjectKind::Placeable
                            && PlaySim::strip_vanilla_guard(&inst.model.name).eq_ignore_ascii_case("plc_lockerlg")
                        {
                            assert!(
                                inst.placed.position[0] < -15.0,
                                "AUTOSAVE->202tel: PLC_LockerLg leaked into walkway at {:?}",
                                inst.placed.position
                            );
                        }
                    }

                    // Live transition -> 204tel (loads saved 204tel.sav against retail 204tel.git Scene!)
                    let mut r204 = Resources::new(&game, Some("204tel"), tsl_render::resources::DEFAULT_TEXTURE_PACK).expect("r204");
                    let a204 = Area::load(&mut r204, "204tel", true).expect("a204");
                    let mut sc204 = Scene::build(&mut r204, &a204, 0.0);
                    sim_s.enter_at("204tel", b"", &sc204, None).expect("autosave enter 204tel");
                    sim_s.frame(1.0 / 30.0, &mut sc204);
                    assert_zero_placeable_scrambling(&sim_s, &sc204, "AUTOSAVE->204tel");
                }
            }
        }
    }

    /// Live per-frame `gob_flags.sight` sync test across body + attached head + attached headgear,
    /// party leader swap (Kreia viewing the Exile in Force Sight), alignment progression, and
    /// vanilla Light Side / Dark Side preservation.
    #[test]
    fn force_sight_live_sync_body_head_headgear_and_party_swap() {
        let mut server = Server::blank_for_test();
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let wm = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = tsl_sim::area::Area::new(tsl_world::Area::new(ObjectId(1)), wm);
        let mut add_sim_cr = |id: u32, tag: &[u8], ge: u16, race: u16, player_created: u32| {
            let oid = ObjectId(id);
            let mut c = tsl_world::Creature::new(oid);
            c.object.tag = tag.to_vec();
            c.stats.good_evil = ge;
            c.stats.race = race;
            c.player_created = player_created;
            c.stats.is_pc = player_created;
            c.party_member = 1;
            area.list.push(oid);
            area.objects.insert(
                oid,
                Thing::Creature(Box::new(tsl_sim::area::Creature {
                    data: c,
                    pathfind: tsl_walkmesh::Walker::new(id, 0.4, 0.4, 1.8),
                })),
            );
            id
        };
        let exile_id = add_sim_cr(0x8000_0010, b"exile", 50, 6, 1);
        let kreia_id = add_sim_cr(0x8000_0011, b"kreia", 50, 6, 0);
        let visas_id = add_sim_cr(0x8000_0012, b"visasmarr", 50, 6, 0);
        server.area = Some(area);
        server.party.creatures = vec![exile_id, kreia_id, visas_id];
        server.party.npcs = vec![-1, 6, 9];

        let runner = Runner::new(server, tsl_nwscript::nss::Definitions::parse("").unwrap());
        let mut sim = PlaySim::for_test_runner(runner, exile_id, true);

        let dummy_mdl = std::rc::Rc::new(
            tsl_formats::mdl::Model::parse_ascii(
                b"newmodel m\nbeginmodelgeom m\nnode dummy m\nparent NULL\nendnode\nendmodelgeom m\ndonemodel m\n",
            )
            .unwrap(),
        );
        let placed = |kind: ObjectKind, name: &str| tsl_render::area::Placed {
            kind,
            object: None,
            model: name.into(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            weapons: Vec::new(),
            client: None,
            template: name.into(),
        };

        let mut scene = Scene::blank();
        let exile_body = scene.add_instance_for_test(dummy_mdl.clone(), placed(ObjectKind::Creature, "exile_body"), None, false);
        let exile_head = scene.add_instance_for_test(dummy_mdl.clone(), placed(ObjectKind::Creature, "exile_head"), Some((exile_body, 0)), false);
        let exile_gear = scene.add_instance_for_test(dummy_mdl.clone(), placed(ObjectKind::Item, "exile_visor"), Some((exile_head, 0)), false);
        let exile_saber = scene.add_instance_for_test(dummy_mdl.clone(), placed(ObjectKind::Item, "exile_saber"), Some((exile_body, 0)), false);
        let kreia_body = scene.add_instance_for_test(dummy_mdl.clone(), placed(ObjectKind::Creature, "kreia_body"), None, false);
        let kreia_head = scene.add_instance_for_test(dummy_mdl.clone(), placed(ObjectKind::Creature, "kreia_head"), Some((kreia_body, 0)), false);
        let visas_body = scene.add_instance_for_test(dummy_mdl.clone(), placed(ObjectKind::Creature, "visas_body"), None, false);
        let visas_head = scene.add_instance_for_test(dummy_mdl.clone(), placed(ObjectKind::Creature, "visas_head"), Some((visas_body, 0)), false);

        sim.pc_instance = Some(exile_body);
        sim.instances.insert(kreia_id, kreia_body);
        sim.instances.insert(visas_id, visas_body);

        // 1. Fresh 0-pt Balance Zone: Exile body + head + headgear AND balanced Force-bonded Visas all sync to subtle lavender purple!
        sim.sync_creature_force_sight(&mut scene);
        let expected_0 = tsl_render::part_draw::GobSight::creature_with_colour(
            50,
            6,
            Some(tsl_sim::undivided::balance_zone_purple_colour(0)),
        );
        let expected_vanilla_50 = tsl_render::part_draw::GobSight::creature(50, 6);
        assert_eq!(scene.gob_flags.sight(exile_body), Some(expected_0));
        assert_eq!(scene.gob_flags.sight(exile_head), Some(expected_0));
        assert_eq!(scene.gob_flags.sight(exile_gear), Some(expected_0), "headgear on head's gogglehook must match body+head");
        assert_eq!(scene.gob_flags.sight(exile_saber), None, "handheld weapon must stay untouched");
        assert_eq!(scene.gob_flags.sight(visas_body), Some(expected_0));
        assert_eq!(scene.gob_flags.sight(visas_head), Some(expected_0));
        assert_eq!(scene.gob_flags.sight(kreia_body), Some(expected_vanilla_50));
        assert_eq!(scene.gob_flags.sight(kreia_head), Some(expected_vanilla_50));

        // 2. Swap party control to Kreia + accumulate 100 total alignment points -> live sync upgrades Exile (now follower) & Visas!
        sim.runner.server.party.controlled = Some(kreia_id);
        sim.pc = kreia_id;
        sim.pc_instance = Some(kreia_body);
        sim.instances.remove(&kreia_id);
        sim.instances.insert(exile_id, exile_body);
        tsl_sim::undivided::set_global(&mut sim.runner.server, "G_PC_Light_Total", 50);
        tsl_sim::undivided::set_global(&mut sim.runner.server, "G_PC_Dark_Total", 50);
        sim.sync_creature_force_sight(&mut scene);
        let expected_100 = tsl_render::part_draw::GobSight::creature_with_colour(
            50,
            6,
            Some(tsl_sim::undivided::balance_zone_purple_colour(100)),
        );
        assert_eq!(scene.gob_flags.sight(exile_body), Some(expected_100));
        assert_eq!(scene.gob_flags.sight(exile_head), Some(expected_100));
        assert_eq!(scene.gob_flags.sight(exile_gear), Some(expected_100));
        assert_eq!(scene.gob_flags.sight(visas_body), Some(expected_100));
        assert_eq!(scene.gob_flags.sight(kreia_body), Some(expected_vanilla_50));

        // 3. Pure Light Side (95) & Pure Dark Side (5) immediately switch Exile body+head+headgear to vanilla blue / red.
        if let Some(Thing::Creature(c)) = sim.runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile_id)) {
            c.data.stats.good_evil = 95;
        }
        sim.sync_creature_force_sight(&mut scene);
        let expected_ls = tsl_render::part_draw::GobSight::creature(95, 6);
        assert_eq!(scene.gob_flags.sight(exile_body), Some(expected_ls));
        assert_eq!(scene.gob_flags.sight(exile_head), Some(expected_ls));
        assert_eq!(scene.gob_flags.sight(exile_gear), Some(expected_ls));

        if let Some(Thing::Creature(c)) = sim.runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile_id)) {
            c.data.stats.good_evil = 5;
        }
        sim.sync_creature_force_sight(&mut scene);
        let expected_ds = tsl_render::part_draw::GobSight::creature(5, 6);
        assert_eq!(scene.gob_flags.sight(exile_body), Some(expected_ds));
        assert_eq!(scene.gob_flags.sight(exile_head), Some(expected_ds));
        assert_eq!(scene.gob_flags.sight(exile_gear), Some(expected_ds));
    }

    /// Headless GPU Force Sight render test on a real KOTOR II Exile (body + attached head):
    /// renders 5 states (`0-pt balanced`, `50-pt balanced`, `100-pt balanced`, `pure LS 100`,
    /// `pure DS 0`), verifies purple progression, LS blue, DS red, and attached head-matches-body
    /// parity on actual GPU pixels, and optionally exports a 5-panel comparison PNG when
    /// `PR_FORCE_SIGHT_COMPARE_PNG` is set.
    #[test]
    fn force_sight_purple_progression_gpu_render_and_head_body_parity() {
        use tsl_render::camera::Camera;
        use tsl_render::gpu::{FogMode, Gpu, Options};

        let Some(game) = install() else { return };
        let Ok(mut res) = Resources::new(&game, Some("202tel"), tsl_render::resources::DEFAULT_TEXTURE_PACK) else {
            return;
        };
        let Ok(area) = Area::load(&mut res, "202tel", true) else { return };
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut sim = PlaySim::new(&game, None, "202tel", &scene, None).expect("load 202tel sim");
        sim.bootstrap_redeemed_party(&mut scene, Vec3::ZERO, 0.0);

        let exile_id = tsl_sim::undivided::exile_id(&sim.runner.server).expect("exile_id");
        let exile_body = if let Some(inst) = sim.instance_of(exile_id) {
            inst
        } else {
            let exile_data = sim
                .runner
                .creature_of(exile_id)
                .expect("Exile creature in server")
                .data
                .clone();
            let built = scene.add_sim_creature(&exile_data).expect("spawn Exile 3D body+head");
            sim.pc_instance = Some(built);
            built
        };
        let exile_head = scene
            .object_instances(exile_body)
            .into_iter()
            .find(|&i| i != exile_body && scene.instances[i].placed.kind == ObjectKind::Creature)
            .expect("Exile must have an attached head instance");

        // Isolate the Exile cleanly against a neutral dark Force Sight backdrop so measurements
        // strictly measure the Exile's rendered body & attached head pixels with zero room clutter.
        let exile_parts = scene.object_instances(exile_body);
        for (i, inst) in scene.instances.iter_mut().enumerate() {
            if exile_parts.contains(&i) {
                inst.hidden = false;
                inst.force_visible = true;
            } else {
                inst.hidden = true;
            }
        }
        let pos = Vec3::new(0.0, 0.0, 0.0);
        // Face -Y (toward camera at y = -2.35): in KOTOR II models face +Y at rot_z = 0, so PI faces -Y.
        scene.set_transform(exile_body, pos, std::f32::consts::PI);
        scene.time = 0.512; // peak Force Sight pulse (~1.0)
        scene.update(scene.time);

        let wgpu_inst = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let Ok(mut gpu) = pollster::block_on(Gpu::new(&wgpu_inst, None, 1)) else {
            return;
        };
        gpu.load_scene(&scene);
        gpu.frame_effects_mut().force_sight = true;

        let panel_w = 220u32;
        let panel_h = 340u32;
        let opts = Options {
            width: panel_w,
            height: panel_h,
            samples: 1,
            fog: FogMode::Off,
            gamma: 1.0,
            clear: [0.03, 0.03, 0.04],
            glow: false,
            soft_shadows: false,
        };
        let cam = Camera::looking_at(Vec3::new(0.0, -2.35, 0.98), Vec3::new(0.0, 0.0, 0.96));

        // Sample average RGB of non-background pixels inside a vertical slice `[y0..y1)`.
        let sample_lit_band = |rgba: &[u8], y0: u32, y1: u32| -> ([f32; 3], usize) {
            let (mut r, mut g, mut b, mut n) = (0.0f32, 0.0f32, 0.0f32, 0usize);
            for y in y0..y1 {
                for x in 40..(panel_w - 40) {
                    let i = ((y * panel_w + x) * 4) as usize;
                    let pr = rgba[i] as f32 / 255.0;
                    let pg = rgba[i + 1] as f32 / 255.0;
                    let pb = rgba[i + 2] as f32 / 255.0;
                    if pr.max(pg).max(pb) > 0.09 {
                        r += pr;
                        g += pg;
                        b += pb;
                        n += 1;
                    }
                }
            }
            assert!(n >= 50, "expected >= 50 lit Exile pixels in band y={y0}..{y1}, got {n}");
            ([r / n as f32, g / n as f32, b / n as f32], n)
        };

        let cases: [(&str, u16, u8, u8); 5] = [
            ("balanced_0", 50, 0, 0),
            ("balanced_50", 50, 25, 25),
            ("balanced_100", 50, 50, 50),
            ("pure_ls_100", 100, 100, 0),
            ("pure_ds_0", 0, 0, 100),
        ];

        let mut panels: Vec<Vec<u8>> = Vec::with_capacity(cases.len());
        let mut head_means: Vec<[f32; 3]> = Vec::with_capacity(cases.len());
        let mut body_means: Vec<[f32; 3]> = Vec::with_capacity(cases.len());

        for &(_label, ge, ls, ds) in &cases {
            if let Some(Thing::Creature(c)) = sim.runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile_id)) {
                c.data.stats.good_evil = ge;
            }
            tsl_sim::undivided::set_global(&mut sim.runner.server, "G_PC_Light_Total", ls);
            tsl_sim::undivided::set_global(&mut sim.runner.server, "G_PC_Dark_Total", ds);
            tsl_sim::undivided::set_global(&mut sim.runner.server, tsl_sim::phase_a::GLOBAL_UNDIVIDED_PTS, 0);
            sim.sync_creature_force_sight(&mut scene);
            assert_eq!(
                scene.gob_flags.sight(exile_head),
                scene.gob_flags.sight(exile_body),
                "attached head GobSight must match body GobSight"
            );

            let rgba = gpu.render_rgba(&scene, &cam, &opts, &mut |_, _, _, _| {}).expect("render_rgba");
            let (h_rgb, _) = sample_lit_band(&rgba, 30, 88);
            let (b_rgb, _) = sample_lit_band(&rgba, 110, 240);
            head_means.push(h_rgb);
            body_means.push(b_rgb);
            panels.push(rgba);
        }

        // Verify progressive purple: 0 pts (subtle) -> 50 pts (mid) -> 100 pts (bright deep violet).
        let (b0, b50, b100, bls, bds) = (body_means[0], body_means[1], body_means[2], body_means[3], body_means[4]);
        let (h0, h50, h100, hls, hds) = (head_means[0], head_means[1], head_means[2], head_means[3], head_means[4]);

        // 0-pts balanced = subtle purple (B > R > G, not blown-out neon)
        assert!(b0[2] > b0[0] && b0[0] > b0[1], "0-pt body must be purple (B>R>G), got {b0:?}");
        assert!(h0[2] > h0[0] && h0[0] > h0[1], "0-pt head must be purple (B>R>G), got {h0:?}");
        assert!(b0[2] < 0.72, "0-pt body must be subtle glow (not neon), got {b0:?}");

        // 0 -> 50 -> 100 strictly increases purple intensity & saturation on BOTH body and head!
        assert!(b50[2] > b0[2] + 0.12 && b100[2] > b50[2] + 0.04, "body purple blue must grow: 0={b0:?} 50={b50:?} 100={b100:?}");
        assert!(b100[0] > b0[0] + 0.20 && (b100[2] - b100[1]) > (b0[2] - b0[1]) + 0.35, "100-pt body must be brighter & deeper purple: 0={b0:?} 100={b100:?}");
        assert!(h50[2] > h0[2] + 0.10 && h100[2] > h50[2] + 0.02, "attached head purple must grow with body: 0={h0:?} 50={h50:?} 100={h100:?}");
        assert!(h100[0] > h0[0] + 0.18 && h100[2] > h100[0] && h100[0] > h100[1], "100-pt head must match deep purple: {h100:?}");

        // Pure LS (100) = blue, Pure DS (0) = red on BOTH body and head!
        assert!(bls[2] > 0.75 && bls[0] < 0.18 && hls[2] > 0.75 && hls[0] < 0.20, "pure LS must stay blue: body={bls:?} head={hls:?}");
        assert!(bds[0] > 0.75 && bds[2] < 0.18 && hds[0] > 0.75 && hds[2] < 0.20, "pure DS must stay red: body={bds:?} head={hds:?}");

        // Optional visual comparison strip PNG (5 panels: 0-pt | 50-pt | 100-pt | Pure LS | Pure DS).
        if let Some(out_path) = std::env::var_os("PR_FORCE_SIGHT_COMPARE_PNG").filter(|v| !v.is_empty()) {
            let gap = 4u32;
            let total_w = panel_w * panels.len() as u32 + gap * (panels.len() as u32 - 1);
            let mut strip = vec![24u8; (total_w * panel_h * 4) as usize];
            for px in strip.chunks_exact_mut(4) {
                px[3] = 255;
            }
            for (idx, p) in panels.iter().enumerate() {
                let x_off = idx as u32 * (panel_w + gap);
                for y in 0..panel_h {
                    let src_row = (y * panel_w * 4) as usize;
                    let dst_row = ((y * total_w + x_off) * 4) as usize;
                    strip[dst_row..dst_row + (panel_w * 4) as usize]
                        .copy_from_slice(&p[src_row..src_row + (panel_w * 4) as usize]);
                }
            }
            let path = std::path::PathBuf::from(out_path);
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            tsl_render::gpu::write_png(&path, total_w, panel_h, &strip).expect("write comparison PNG");
            println!(
                "force_sight_compare: saved {} ({total_w}x{panel_h}) | 0pt body={b0:?} head={h0:?} | 50pt body={b50:?} head={h50:?} | 100pt body={b100:?} head={h100:?} | LS body={bls:?} | DS body={bds:?}",
                path.display()
            );
        }
    }

    #[test]
    fn companion_pbr_template_for_creature_guards_armor_and_sparring() {
        // Brianna: default Echani appearance (454) unarmored or in her signature BodyVariation-2
        // Handmaiden's Robe uses pr_npc_brianna; sparring (453), dark-side robe (669), armored
        // (638), or any non-Handmaiden armor yields back to vanilla "handmaiden".
        assert_eq!(
            companion_pbr_template_for_creature(b"handmaiden", 454, None),
            Some("pr_npc_brianna")
        );
        assert_eq!(
            companion_pbr_template_for_creature(b"P_Handmaiden\0", 454, Some(2)),
            Some("pr_npc_brianna")
        );
        assert_eq!(
            companion_pbr_template_for_creature(b"handmaiden", 453, None),
            Some("handmaiden")
        );
        assert_eq!(
            companion_pbr_template_for_creature(b"handmaiden", 638, Some(4)),
            Some("handmaiden")
        );
        assert_eq!(
            companion_pbr_template_for_creature(b"handmaiden", 669, Some(2)),
            Some("handmaiden")
        );
        assert_eq!(
            companion_pbr_template_for_creature(b"handmaiden", 454, Some(9)),
            Some("handmaiden")
        );

        // Mikal: default unarmored Republic tunic (451, no chest armor) uses pr_npc_mikal;
        // any equipped chest armor or altered appearance yields back to vanilla "disciple".
        assert_eq!(
            companion_pbr_template_for_creature(b"disciple", 451, None),
            Some("pr_npc_mikal")
        );
        assert_eq!(
            companion_pbr_template_for_creature(b"P_Disciple", 451, None),
            Some("pr_npc_mikal")
        );
        assert_eq!(
            companion_pbr_template_for_creature(b"disciple", 451, Some(3)),
            Some("disciple")
        );
        assert_eq!(
            companion_pbr_template_for_creature(b"disciple", 451, Some(9)),
            Some("disciple")
        );
        assert_eq!(
            companion_pbr_template_for_creature(b"disciple", 450, None),
            Some("disciple")
        );

        // Unrelated creatures and Handmaiden Sisters are untouched.
        assert_eq!(companion_pbr_template_for_creature(b"atton", 452, None), None);
        assert_eq!(
            companion_pbr_template_for_creature(b"handmaiden01", 454, None),
            None
        );
    }

    #[test]
    fn telos_207tel_vis_exemption_covers_octagon_ring_and_fighters_not_cantina_lounge() {
        assert!(is_207tel_custom_ring_vis_exempt(tsl_sim::phase_a::TEL_RING_CENTER));
        assert!(is_207tel_custom_ring_vis_exempt(tsl_sim::phase_a::TEL_RING_PC));
        assert!(is_207tel_custom_ring_vis_exempt(tsl_sim::phase_a::TEL_RING_OPP));
        assert!(is_207tel_custom_ring_vis_exempt(tsl_sim::phase_a::TEL_RING_ANN));
        assert!(is_207tel_custom_ring_vis_exempt(tsl_sim::phase_a::TEL_RING_DOOR_POS));
        assert!(is_207tel_custom_ring_vis_exempt(tsl_sim::phase_a::TEL_RING_ENTRY_LAND));
        // Legacy off-grid east coordinates stay exempt too.
        assert!(is_207tel_custom_ring_vis_exempt([62.0, -24.0, 10.20]));
        // Regular Swoop Lounge / Cantina floor south of doorway stays governed by vanilla .vis!
        assert!(!is_207tel_custom_ring_vis_exempt(tsl_sim::phase_a::TEL_CANTINA_RETURN));
        assert!(!is_207tel_custom_ring_vis_exempt([10.0, -12.40, 10.20]));
    }

    #[test]
    fn sync_custom_placeable_overrides_bumps_redeemed_override_gen_only_on_change_and_marks_ring_door_visible() {
        let Some(game) = install() else { return };
        let Ok(mut res) = Resources::new(&game, Some("207tel"), tsl_render::resources::DEFAULT_TEXTURE_PACK) else { return };
        let Ok(area) = Area::load(&mut res, "207tel", true) else { return };
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let mut sim = PlaySim::new(&game, None, "207tel", &scene, None).expect("load 207tel sim");
        sim.pack_mounted = true;
        sim.runner.server.classic_vanilla_only = false;
        sim.ensure_phase_a();
        sim.sync_area_placeables(&mut scene);

        let rm_id = sim
            .runner
            .server
            .area
            .as_ref()
            .unwrap()
            .list
            .iter()
            .find_map(|&oid| match sim.runner.server.area.as_ref()?.get(oid) {
                Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(b"pr_tel_ring_rm") => Some(oid.0),
                _ => None,
            })
            .expect("expected 207tel pr_tel_ring_rm placeable");
        let rm_inst = *sim.placeables.get(&rm_id).expect("rm scene inst");

        // Simulate stale carrier template before sync: template repair MUST bump redeemed_override_gen!
        scene.instances[rm_inst].placed.template = "pr_tel_ring_rm".to_string();
        let gen_before = scene.redeemed_override_gen;
        sim.sync_custom_placeable_overrides(&mut scene);
        assert_eq!(
            scene.instances[rm_inst].placed.template, "pr_tel_ring_room",
            "sync_custom_placeable_overrides must sync authoritative pr_tel_ring_room template"
        );
        assert_eq!(
            scene.redeemed_override_gen,
            gen_before.wrapping_add(1),
            "changing inst.placed.template must bump scene.redeemed_override_gen so GPU mounts GLB"
        );

        // Calling again with no template changes must NOT spam-bump redeemed_override_gen!
        let gen_stable = scene.redeemed_override_gen;
        sim.sync_custom_placeable_overrides(&mut scene);
        assert_eq!(
            scene.redeemed_override_gen, gen_stable,
            "unchanged templates must not spam-bump scene.redeemed_override_gen"
        );

        // Verify real `pr_tel_ring_dr` DOR_TEL14 door is marked force_visible + sight.visible!
        let door_inst = sim
            .doors
            .iter()
            .find_map(|(&did, &(inst, _))| {
                match sim.runner.server.area.as_ref()?.get(ObjectId(did)) {
                    Some(Thing::Door(d)) if d.object.tag.eq_ignore_ascii_case(b"pr_tel_ring_dr") => Some(inst),
                    _ => None,
                }
            })
            .expect("expected pr_tel_ring_dr in sim.doors");
        assert!(
            scene.instances[door_inst].force_visible,
            "pr_tel_ring_dr must have force_visible = true"
        );
        assert!(
            scene.instances[door_inst].sight.visible,
            "pr_tel_ring_dr must have sight.visible = true"
        );
    }

    /// Regression for Entry #87 #1: when a Peragus console activates a patrolling/allied droid
    /// while Redeemed Action Combat is live, classic `tsl-sim` creature-vs-creature combat rounds
    /// and `in_combat` must be suppressed so they never collide with Redeemed combat, while
    /// door/placeable Bash actions remain untouched!
    #[test]
    fn activated_droid_classic_combat_is_suppressed_while_redeemed_live_is_active() {
        use tsl_nwscript::commands::actions::kind;
        use tsl_sim::actions::Param;
        let Some(game) = install() else { return };
        let Ok(mut res) = Resources::new(&game, Some("101per"), tsl_render::resources::DEFAULT_TEXTURE_PACK) else { return };
        let area = Area::load(&mut res, "101per", true).unwrap();
        let scene = Scene::build(&mut res, &area, 0.0);
        let mut sim = PlaySim::new_seeded(&game, None, "101per", &scene, None, false, Some(7)).unwrap();
        sim.redeemed_live_active = true;
        sim.runner.server.dialogue.gui_state = 0;
        sim.runner.server.dialogue.gui_owner = INVALID;
        sim.runner.server.cutscene.camera_mode = 0;

        let pc = sim.pc;
        let droid_id = 0x7001_0010u32;
        let hostile_id = 0x7001_0011u32;
        let door_id = sim
            .runner
            .server
            .area
            .as_ref()
            .unwrap()
            .list
            .iter()
            .find_map(|oid| match sim.runner.server.area.as_ref()?.objects.get(oid) {
                Some(Thing::Door(_)) => Some(oid.0),
                _ => None,
            })
            .expect("101per door");

        if let Some(area) = sim.runner.server.area.as_mut() {
            for (cid, tag) in [(droid_id, b"per_console_drd".as_slice()), (hostile_id, b"per_mine_drd".as_slice())] {
                let mut cr = tsl_world::Creature::new(ObjectId(cid));
                cr.object.tag = tag.to_vec();
                cr.object.current_hp = 30;
                cr.object.max_hp = 30;
                cr.combat_round.actions.push_back(tsl_world::round::RoundAction {
                    target: if cid == droid_id { hostile_id } else { droid_id },
                    ..Default::default()
                });
                cr.combat_round.creature_fields.push((tsl_combat::creature_field::IN_COMBAT.0, 1));
                area.list.push(ObjectId(cid));
                area.objects.insert(
                    ObjectId(cid),
                    Thing::Creature(Box::new(tsl_sim::area::Creature {
                        data: cr,
                        pathfind: tsl_walkmesh::Walker::new(cid, 0.4, 0.4, 1.8),
                    })),
                );
            }
            // Give the PC a classic door-bash attack action to prove non-creature Bash survives!
            if !area.objects.contains_key(&ObjectId(pc)) {
                let mut cr = tsl_world::Creature::new(ObjectId(pc));
                cr.object.tag = b"PLAYER".to_vec();
                cr.object.current_hp = 50;
                cr.object.max_hp = 50;
                area.list.push(ObjectId(pc));
                area.objects.insert(
                    ObjectId(pc),
                    Thing::Creature(Box::new(tsl_sim::area::Creature {
                        data: cr,
                        pathfind: tsl_walkmesh::Walker::new(pc, 0.4, 0.4, 1.8),
                    })),
                );
            }
            if let Some(Thing::Creature(p)) = area.objects.get_mut(&ObjectId(pc)) {
                p.data.combat_round.actions.push_back(tsl_world::round::RoundAction {
                    target: door_id,
                    ..Default::default()
                });
                p.data.combat_round.creature_fields.push((tsl_combat::creature_field::IN_COMBAT.0, 1));
            }
        }
        sim.runner.queue_mut(droid_id).add(kind::ATTACK, 1, vec![Param::Object(hostile_id)]);
        sim.runner.queue_mut(droid_id).add(kind::WAIT_FOR_END_OF_ROUND, 1, Vec::new());
        sim.runner.queue_mut(pc).add(kind::ATTACK, 2, vec![Param::Object(door_id)]);

        sim.suppress_classic_combat_for_redeemed();

        assert!(
            !tsl_sim::combat::in_combat(&sim.runner, droid_id),
            "activated console droid classic in_combat must be cleared under Redeemed combat"
        );
        assert!(
            !tsl_sim::combat::in_combat(&sim.runner, hostile_id),
            "hostile droid classic in_combat must be cleared under Redeemed combat"
        );
        assert!(
            sim.runner.creature_of(droid_id).unwrap().data.combat_round.actions.is_empty(),
            "activated droid classic creature-vs-creature round actions must be cleared"
        );
        assert!(
            sim.runner.server.state(droid_id).unwrap().actions.nodes.is_empty(),
            "activated droid classic ATTACK/WAIT_FOR_END_OF_ROUND queue nodes must be stripped"
        );
        assert!(
            sim.runner.creature_of(pc).unwrap().data.combat_round.actions.iter().any(|a| a.target == door_id),
            "PC door-bash round action must be preserved"
        );
        assert!(
            sim.runner.server.state(pc).unwrap().actions.nodes.iter().any(|n| n.kind == kind::ATTACK && n.object(0) == door_id),
            "PC door-bash ATTACK action must be preserved"
        );
    }

    #[test]
    fn peragus_prison_door_shield_and_t3m4_exile_holocall_follow_live_server_state() {
        let Some(game) = install() else { return };
        let Ok(mut res) = Resources::new(&game, Some("101per"), tsl_render::resources::DEFAULT_TEXTURE_PACK) else { return };
        let Ok(mut area) = Area::load(&mut res, "101per", true) else { return };
        let spot = area.entry.expect("101per entry");
        let spawn = crate::stand_in_campaign_exile(&mut res, &mut area, spot);
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let play = crate::play(&mut res, &mut area, &mut scene, spawn, crate::ini_camera(&game)).expect("play 101per");
        let pc_inst = play.instance.expect("pc instance");
        let mut sim = PlaySim::new(&game, None, "101per", &scene, Some(pc_inst)).expect("PlaySim 101per");
        sim.bootstrap_campaign_exile(&mut scene, play.player.pos, play.player.facing);

        // 1. Atton's holding cell door (`PrisonRoomDr` / `sw_door_per013`): live locked state turns
        //    shimmering translucent blue forcefield film ON immediately (zero heartbeat wait!).
        let (prison_id, prison_inst) = sim
            .doors
            .iter()
            .find_map(|(&did, &(inst, _))| {
                match sim.runner.server.area.as_ref()?.get(ObjectId(did)) {
                    Some(Thing::Door(d)) if d.object.tag.eq_ignore_ascii_case(b"PrisonRoomDr") => Some((did, inst)),
                    _ => None,
                }
            })
            .expect("101per must contain PrisonRoomDr");
        sim.sync_peragus_prison_door_shield(&mut scene);
        assert!(
            scene.door_energy_shield_active(prison_inst),
            "PrisonRoomDr energy shield must be active while locked and LocalBoolean(30)==0"
        );

        // Unlocking PrisonRoomDr & flipping LocalBoolean(30)=1 (exact Administration Console
        // `a_unlock_prison` -> `k_door_heart` outcome) must disable the shield immediately.
        if let Some(Thing::Door(d)) = sim
            .runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(prison_id)))
        {
            d.locked = 0;
        }
        tsl_nwscript::commands::locals::set(
            &mut sim.runner.server.state_mut(prison_id).locals,
            30,
            1,
            tsl_nwscript::commands::globals::Kind::Boolean,
        );
        sim.sync_peragus_prison_door_shield(&mut scene);
        assert!(
            !scene.door_energy_shield_active(prison_inst),
            "PrisonRoomDr energy shield must toggle cleanly OFF when unlocked by Admin Console"
        );

        // 2. Exile cyan holocall during `101t3m4.dlg`: start live conversation `101t3m4` on `t3m4`
        //    and verify the Exile PC body (+ attached head if present) toggles into cyan hologram
        //    mode with `holotex` loaded, then cleanly restores non-hologram when `101t3m4` ends.
        let t3_id = sim
            .runner
            .server
            .area
            .as_ref()
            .and_then(|a| {
                a.objects.iter().find_map(|(&oid, t)| match t {
                    Thing::Creature(c) if c.data.object.tag.eq_ignore_ascii_case(b"t3m4") => Some(oid.0),
                    _ => None,
                })
            })
            .expect("101per must contain t3m4");
        assert!(!scene.creature_hologram_active(pc_inst));
        assert!(
            tsl_sim::dialogue::start(&mut sim.runner, &mut sim.lenient, t3_id, sim.pc, "101t3m4", 0),
            "101t3m4 dialogue must start cleanly on t3m4"
        );
        sim.sync_peragus_t3m4_holocall(&mut scene);
        assert!(
            scene.creature_hologram_active(pc_inst),
            "Exile PC must render as cyan hologram while 101t3m4 holocall is active"
        );
        assert!(
            scene.gob_flags.holotex.is_some(),
            "holotex must be loaded for Exile cyan holocall"
        );
        if let Some(head) = scene.head_of(pc_inst) {
            assert!(
                scene.gob_flags.hologram(head),
                "Exile attached head must also have hologram flag active during 101t3m4"
            );
        }

        // End `101t3m4` conversation -> Exile must cleanly restore normal non-hologram rendering!
        tsl_sim::dialogue::destroy_object(&mut sim.runner, t3_id);
        sim.sync_peragus_t3m4_holocall(&mut scene);
        assert!(
            !scene.creature_hologram_active(pc_inst),
            "Exile PC must restore normal rendering immediately when 101t3m4 ends"
        );
        if let Some(head) = scene.head_of(pc_inst) {
            assert!(
                !scene.gob_flags.hologram(head),
                "Exile attached head must clear hologram flag when 101t3m4 ends"
            );
        }
    }

    #[test]
    fn classic_combat_and_breakable_bash_emit_damage_numbers_respecting_min_one_hp_and_toggle() {
        use tsl_net::ids::{ClientId, ServerId};
        use tsl_net::update::Attack as NetAttack;
        use tsl_render::damage_numbers::{CombatCallout, DamageNumberKind};

        let mut server = Server::blank_for_test();
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let wm = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = tsl_sim::area::Area::new(tsl_world::Area::new(ObjectId(1)), wm);

        let pc_id = ObjectId(0x10);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.object.set_position([0.0f32, 0.0, 0.0].map(f32::to_bits), false);
        area.objects.insert(
            pc_id,
            Thing::Creature(Box::new(tsl_sim::Creature {
                data: pc,
                pathfind: tsl_walkmesh::Walker::new(pc_id.0, 0.4, 0.5, 1.8),
            })),
        );

        let foe_id = ObjectId(0x20);
        let mut foe = tsl_world::Creature::new(foe_id);
        foe.object.set_position([2.5f32, 0.0, 0.0].map(f32::to_bits), false);
        area.objects.insert(
            foe_id,
            Thing::Creature(Box::new(tsl_sim::Creature {
                data: foe,
                pathfind: tsl_walkmesh::Walker::new(foe_id.0, 0.4, 0.5, 1.8),
            })),
        );

        let door_id = ObjectId(0x30);
        let mut door = tsl_world::Door::new(door_id);
        door.object.set_position([3.0f32, 1.0, 0.0].map(f32::to_bits), false);
        door.object.current_hp = 20;
        door.object.max_hp = 40;
        door.hardness = 5;
        area.objects.insert(door_id, Thing::Door(Box::new(door)));

        let chest_id = ObjectId(0x40);
        let mut chest = tsl_world::Placeable::new(chest_id);
        chest.object.set_position([4.0f32, 1.0, 0.0].map(f32::to_bits), false);
        chest.object.current_hp = 8;
        chest.object.max_hp = 25;
        chest.object.min_one_hp = 1;
        chest.hardness = 2;
        chest.has_inventory = 1;
        area.objects.insert(chest_id, Thing::Placeable(Box::new(chest)));

        server.area = Some(area);
        server.party.creatures.push(pc_id.0);
        let runner = Runner::new(server, tsl_nwscript::nss::Definitions::parse("").unwrap());
        let mut sim = PlaySim::for_test_runner(runner, pc_id.0, false);

        // 1. Classic creature normal hit, crit, miss, parry, and player-taken damage.
        let mk_attack = |target: ObjectId, result: u8, damage: u16| NetAttack {
            target: ClientId(ServerId(target.0).client().0),
            w12: 0,
            w14: 0,
            w08: 0,
            b5c: result,
            w64: 0,
            damage,
            b40: 0,
            b48: 0,
            b3a: 1,
            ..Default::default()
        };
        assert!(sim.record_classic_attack(pc_id.0, &mk_attack(foe_id, 1, 14), false).is_some());
        assert!(sim.record_classic_attack(pc_id.0, &mk_attack(foe_id, 2, 34), false).is_some());
        assert!(sim.record_classic_attack(pc_id.0, &mk_attack(foe_id, 4, 0), false).is_some());
        assert!(sim.record_classic_attack(pc_id.0, &mk_attack(foe_id, 8, 0), false).is_some());
        assert!(sim.record_classic_attack(foe_id.0, &mk_attack(pc_id, 1, 9), false).is_some());
        assert_eq!(sim.damage_numbers.len(), 5);
        assert_eq!(sim.damage_numbers.entries()[0].kind, DamageNumberKind::NormalDamage);
        assert_eq!(sim.damage_numbers.entries()[0].text, "14");
        assert_eq!(sim.damage_numbers.entries()[1].kind, DamageNumberKind::CriticalHit);
        assert_eq!(sim.damage_numbers.entries()[1].text, "34!");
        assert_eq!(sim.damage_numbers.entries()[2].kind, DamageNumberKind::Callout(CombatCallout::Miss));
        assert_eq!(sim.damage_numbers.entries()[3].kind, DamageNumberKind::Callout(CombatCallout::Parry));
        assert_eq!(sim.damage_numbers.entries()[4].kind, DamageNumberKind::PlayerDamageTaken);
        assert_eq!(sim.damage_numbers.entries()[4].text, "-9");

        // 2. Door bash via Classic NetAttack (penetrating + hardness-absorbed RESIST, while misses/non-hits emit nothing).
        let before_miss = sim.damage_numbers.len();
        assert!(sim.record_classic_attack(pc_id.0, &mk_attack(door_id, 4, 0), true).is_none());
        assert!(sim.record_classic_attack(pc_id.0, &mk_attack(door_id, 0, 0), true).is_none());
        assert_eq!(sim.damage_numbers.len(), before_miss, "missed/zero-result bash must not emit RESIST");

        assert!(sim.record_classic_attack(pc_id.0, &mk_attack(door_id, 1, 12), true).is_some());
        assert_eq!(sim.damage_numbers.entries().last().unwrap().text, "12");
        assert!(sim.record_classic_attack(pc_id.0, &mk_attack(door_id, 1, 0), true).is_some());
        assert_eq!(
            sim.damage_numbers.entries().last().unwrap().kind,
            DamageNumberKind::Callout(CombatCallout::Resist)
        );

        // 3. Placeable bash honoring Breakable::min_one_hp clamp (lethal raw damage clamps hp_after to 1!).
        let plan = sim
            .record_breakable_bash(pc_id.0, chest_id.0, 40, true, false)
            .expect("breakable bash plan");
        assert_eq!(plan.damage_applied, 38);
        assert_eq!(plan.hp_after, 1, "min_one_hp must clamp remaining HP at 1");
        assert!(!plan.broke_open, "min_one_hp placeable must not break open");
        assert_eq!(sim.damage_numbers.entries().last().unwrap().text, "38!");

        // 4. Disabling Floating Damage Numbers clears pool and suppresses all subsequent hits.
        sim.damage_numbers.set_enabled(false);
        assert!(sim.damage_numbers.is_empty());
        assert!(sim.record_classic_attack(pc_id.0, &mk_attack(foe_id, 1, 20), false).is_none());
        let muted = sim.record_breakable_bash(pc_id.0, door_id.0, 20, false, false).expect("plan");
        assert!(muted.spawned_number_id.is_none());
        assert!(sim.damage_numbers.is_empty());
    }
}
