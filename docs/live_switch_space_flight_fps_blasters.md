# Project Redemption — Implementation Plan: Live Action/Classic Switching, Space Flight, and FPS Blasters

> **Status:** Design & implementation notes (pre-implementation)  
> **Scope:** 100% original Rust implementations under `PR-SCL v1.0` — zero third-party GPL code, zero external process bridges, zero modifications to retail KOTOR II game files on disk.  
> **Baseline:** `feat/redeemed-combat` (`tsl-anim`, `tsl-sim`, `tsl-minigame`, `tsl-render`)

---

## Cross-Cutting Principles

1. **Vanilla-by-default & non-destructive:** All three systems are opt-in and respect Project Redemption's read-in-place policy (`mods.ini` / `[Redemption Options]` outside the game install).
2. **Single authoritative RPG simulation (`tsl-sim`):** Regardless of combat mode, camera perspective, or flight minigame, `tsl-sim` remains authoritative for HP, FP, XP, inventory, cooldowns, saving throws, quest globals (`GLOBALVARS.res`), and module transitions.
3. **Clean modal boundaries:** Conversation (`Class::Dialog`) and modal screens (`Class::Gui`) always take immediate priority over combat switching, FPS ADS, and flight controls — matching the existing input-gating contract in `engine/render/src/window.rs`.
4. **Kill switches in config:** Each feature gets an independent toggle in user config (`mods.ini` / `ClientOptions`) so any feature can be turned off individually without affecting the others or blocking campaign progression.

---

## Feature 1: Live Action ↔ Classic Combat Switching

### Goal
Allow the player to switch seamlessly **mid-session (and mid-encounter)** between:
- **Action Mode (`Redeemed`):** Real-time `RedeemedPlaytest` combat, `tsl-anim` `PoseGraph`, swept hitboxes, hitstop, dodge i-frames, radial style wheel, and 8-slot Redeemed HUD.
- **Classic Mode (`Vanilla`):** Authoritative KOTOR II round-based combat (`tsl-combat` / `tsl-sim`), vanilla HUD, vanilla target reticle, combat action queue, and autopause — **without restarting the process or reloading the module**.

*(Optional hybrid sub-mode for later: "Classic + Free Jump/Movement", keeping KOTOR round resolution while allowing manual movement.)*

### Existing Hook Points
- `engine/anim/src/lib.rs`: `CombatAnimMode::{Vanilla, Redeemed}` already exists.
- `engine/render/src/client_options.rs`: `ClientOptions::redeemed_combat`, `mods.ini` persistence (`[Mods] RedeemedCombat`).
- `engine/render/src/window.rs`: `PlaytestHook` trait (`wants_combat_hud`, `wants_hide_vanilla_action_bar`, `on_key`, `on_pad`, `on_mouse_button`, `pre_play_frame`, `take_sim_vitals_sync`, `time_scale`).
- `engine/render/src/playsim.rs`: `PlaySim::redeemed_mode_active(scene)`, `sync_player(pos, facing)`, `set_external_companions(&[(u32, Vec3, f32)])`.
- `engine/render/src/redeemed_playtest.rs`: `RedeemedPlaytest` (owns `RedeemedAnimController`, `HitstopCoordinator`, `RobeClothSim`, `BlasterCombatState`, companion brains, and `play.pose_override`).
- `engine/render/src/play_ui.rs`: Drives `PlaySim`, `Play`, and vanilla HUD/action queue.

### Architecture & Implementation Notes

1. **Promote Mode State from Launch-Time Flag to Live Runtime Enum**
   - Introduce `pub enum LiveCombatMode { Classic, Action }` stored in a shared state struct (or on `RedeemedPlaytest` + mirrored to `PlaySim`).
   - Always mount `RedeemedPlaytest` when a `redeemed_anim.toml` pack is available (even if the player starts in `Classic`), keeping it dormant (`CombatAnimMode::Vanilla`) with zero per-frame cost when in `Classic`.
   - Keep `mods.ini` `[Mods] RedeemedCombat` as the **startup default** (and optional preference persistence).

2. **Hotkey & Controller Binding + Debounce**
   - Default toggle: e.g. `Tab` (hold or tap) / `F8` / `Back+RB` (or configurable in `[Keymapping]` / Redeemed Controls menu), ignored whenever `in_dialog || ui_capturing || menu_open`.
   - Add a short switch cooldown (`0.35 s`) and a brief non-blocking HUD toast (`"COMBAT MODE: ACTION"` / `"COMBAT MODE: CLASSIC"` using the existing top bark/status banner).

3. **Atomic Handoff Protocol (The Critical Part)**
   - **Action → Classic (`enter_classic`):**
     1. Immediately flush active Action transient state: cancel hitstop (`HitstopCoordinator::clear`), release bullet-time (`time_scale = 1.0`), close radial wheel, clear buffered inputs & evade i-frames, exit FPS ADS (see Feature 3).
     2. Push final Action world position & facing into `PlaySim::sync_player(pos, facing)` and clear `PlaySim::set_external_companions(&[])` so `tsl-sim` AI resumes full pathing/combat control of companions.
     3. Flush pending vitals/status writeback (`take_sim_vitals_sync`) and any active saber/Force form buff state back onto the `tsl-sim` creature effects so active forms remain consistent in Classic rounds.
     4. Set `play.pose_override = false` and crossfade (120 ms) or snap the PC/companion instances cleanly back to `tsl-sim` animation state so limbs don't freeze mid-swing.
     5. Return `wants_combat_hud() = false` and `wants_hide_vanilla_action_bar() = false` so `Viewer` / `PlayUi` immediately restores vanilla HUD, target reticle, autopause, and combat queue.
     6. Seed `tsl-sim` target selection with the player's current Action lock-on target (if alive and hostile) so Classic immediately targets the same enemy.
   - **Classic → Action (`enter_action`):**
     1. Unpause Classic tactical pause (if paused by autopause/Space) and clear stale queued Classic melee swings on the PC (preserve queued Force powers or let the currently casting spell finish).
     2. Read authoritative `SimPartySnapshot` (PC/companion positions, facing, equipped weapons, HP/FP, active Force/saber forms, current hostiles & their HP) and re-bind `RedeemedPlaytest` state cleanly.
     3. Re-sync `TslWalkmeshClamp` and ground height at the PC's current position; reset `RobeClothSim` velocities (no cloth explosion on handoff).
     4. Set `play.pose_override = true` on entering combat (or immediately if in Action exploration), restore `wants_combat_hud() = true`, and carry over the Classic target as the initial Action soft-lock target.
     5. Update `PlaySim::redeemed_mode_active` to query live mode (`live_mode == Action`) rather than only checking `scene.vfx.source.anim_packs.is_some()`.

4. **Edge Cases to Guard**
   - **Mid-attack / mid-knockdown / mid-death:** Block switching during PC death sequence, module load/transition, cutscene, or active dialogue. Switching mid-swing should cancel the active hit window immediately (no phantom hits after entering Classic).
   - **Save/Load:** Persist active mode or fall back cleanly to `mods.ini` default; never corrupt vanilla `GLOBALVARS.res` or `.sav` structures.
   - **Companion positions:** Ensure companions never teleport or overlap door blockers on handoff — snap to nearest valid walkmesh triangle via `tsl-walkmesh`.

### Phased Checklist & Verification
- [x] Phase 1.1: Replace static `redeemed_mode_active` checks in `playsim.rs` with a dynamic `redeemed_live_active` flag propagated from `Viewer` / `PlaytestHook` (`LiveCombatMode`).
- [x] Phase 1.2: Implement `RedeemedPlaytest::enter_classic` / `enter_action` (`set_live_enabled`) with clean handoff teardown/bootstrap (hitstop, radial wheel, cloth reset, companion handoff, HUD action-bar swap).
- [x] Phase 1.3: Wire `F7` live-switch hotkey (0.35 s debounce) + Main Menu & In-Game `Options -> Mods` toggle + non-blocking top bark mode toast + `mods.ini` persistence.
- [x] **Tests:** Offline unit tests in `window.rs`, `gui_menu.rs`, `gui_optmain_tests.rs`, and `client_options.rs` verifying Action ↔ Classic toggling mid-session, zero dialog/GUI input leaks, restored vanilla HUD flags, companion clearing, and `mods.ini` persistence.

---

## Feature 2: First-Person (FPS) Blasters & Aim-Down-Sights (ADS)

### Goal
Add a responsive **First-Person Blaster mode + Aim-Down-Sights (ADS)** for ranged weapons (blaster pistols, dual pistols, rifles, heavy repeaters, bowcasters, disruptors) that integrates natively with `RedeemedPlaytest`'s existing Gun-Fu combat, `FollowCamera`, and KOTOR II RPG attack/defense rolls.

### Existing Hook Points
- `engine/render/src/redeemed_gunfu.rs`: Already implements `BlasterCombatState`, `BlasterMode`, `BlasterShotKind` (`QuickShot`, `RapidShotBurst`, `PowerBlast`, `SniperShot`, `CloseCombatGunKata`), `BlasterShotRequest`, `SNIPER_CHARGE_THRESHOLD_S`, `QUICK_DRAW_*`, `SNIPER_HEADSHOT_CRIT_BONUS`, and `resolve_enemy_blaster_deflect`.
- `engine/render/src/redeemed_classes.rs`: `WeaponKind`, `BlasterDiscipline`, `HitZone` (`Head`, `Torso`, `Limbs`), `BalancedStrikeInput`, `compute_balanced_strike`, `int_weakpoint_crit_mult_bonus`.
- `engine/render/src/follow.rs`: `FollowCamera`, `CameraStyle`, `CameraOptions`, `AreaRays`, `keep_out_of_creatures`, `add_combat_impulse`, `camera(&self, fov)`.
- `engine/render/src/camera.rs` & `engine/render/src/gpu.rs`: Projection matrix / near-plane / view frustum rendering.
- `engine/render/src/redeemed_hud.rs`: 2D overlay renderer (for dynamic reticle, spread bloom, hitmarker, ADS vignette, and heat/ammo/charge indicator).

### Architecture & Implementation Notes

1. **Camera Perspective State Machine (`BlasterCameraMode`)**
   - Add a clean state machine inside `FollowCamera` (or an adapter layer owned by `Play` / `RedeemedPlaytest`):
     ```rust
     pub enum BlasterViewMode {
         ThirdPerson,
         OverShoulderAds { blend: f32 }, // optional transitional / fallback
         FirstPersonHip { blend: f32 },
         FirstPersonAds { blend: f32 },
     }
     ```
   - **Activation triggers:**
     - Only active when the PC has a ranged weapon equipped (`WeaponKind::BlasterPistol | DualPistols | BlasterRifle | HeavyBlaster`) and `LiveCombatMode == Action`.
     - **Toggle key** (e.g., `V` or `MMB` / `R3`) switches between Third-Person Gun-Fu and First-Person Blaster view.
     - **Hold RMB / LT** enters **ADS** (smoothly interpolating `blend: 0.0 -> 1.0` over `0.14 s`), narrowing FOV (e.g., `55° -> 38°` for pistols/rifles, `26°` for Sniper Shot charge) and lowering mouse/stick look sensitivity proportionally (`sens *= fov_ads / fov_hip`).
     - Auto-exits cleanly back to Third-Person on weapon swap to melee/lightsaber, dodge roll (optional or brief re-blend), dialogue start, modal GUI, or Classic mode switch.

2. **Eye-Anchor Placement & Body Visibility**
   - Anchor FPS eye position directly to the PC's head/eye height (`feet + Vec3::new(0.0, 0.0, eye_height)`) using `FollowCamera` yaw + unclamped vertical pitch (`-70° .. +75°`), with `AreaRays` short-sphere clearance so the camera never clips through ceilings or walls.
   - **Hide PC head/torso meshes** from the main camera pass while `blend > 0.75` (never mutate the underlying scene model — just toggle an instance render-mask flag on the PC's head/body meshes so shadows or mirrors still work and third-person restores instantaneously).

3. **Viewmodel Rendering Strategy (Two-Stage Approach)**
   - **Stage 1 (Fast, Zero Custom Art Required):** Reuse the player's actual equipped KOTOR II blaster `.mdl` (`w_blstrpstl_*`, `w_blstrrfl_*`, etc. — works automatically with modded weapons!) rendered as a camera-locked viewmodel with:
     - Dedicated near-plane / depth-clear viewmodel pass (or depth-range `[0.0, 0.05]`) so the barrel **never clips into walls**.
     - Procedural spring-damper **weapon sway** (lagging mouse yaw/pitch), **walk bob**, **recoil kickback + pitch impulse** (using `FollowCamera::add_combat_impulse`), **ADS center-alignment interpolation** (hip offset `(0.18, 0.38, -0.16)` → sight offset `(0.0, 0.28, -0.09)`), and dual-wield alternating recoil for dual pistols.
     - Muzzle flash billboard/light + bolt origin lerped from the viewmodel muzzle hook (`impact` / barrel tip) toward the center-screen raycast hit point so bolts visibly travel into the crosshair without parallax error.
   - **Stage 2 (Polish / Opt-in Pack):** Optional first-person arm/sleeve viewmodel rig in `redeemed_anim.toml` with reload/venting, holster/draw, and sniper-scope overlay animations.

4. **Raycast Aiming + KOTOR II RPG Integration**
   - Cast a 3D ray from the FPS camera center (`origin = eye`, `dir = forward`) against:
     1. Hostile creature hit capsules (separated into **Head**, **Torso**, **Limbs** bounding sub-capsules using skeleton head/torso bone positions for real weakpoint detection!).
     2. World walkmesh / room geometry (`AreaRays`) for bolt scorch marks (`ScorchMarkVisual`) and wall sparks.
   - **RPG Balance Rules (KOTOR build still matters):**
     - **ADS Attack Bonus:** Aiming down sights grants a modest, configurable attack roll bonus (e.g. `+2` to `+4` AB, scaled by `DEX` / `Weapon Focus: Blaster`) fed into `BalancedStrikeInput` — rewarding manual aim without invalidating feats or enemy Defense.
     - **Dynamic Spread Cone:** Hip-fire cone scales inversely with `DEX` and Blaster feats (`Rapid Shot`, `Targeting`), blooms per shot, and tightens tightly during ADS.
     - **HitZone & Crits:** True headshot rays pass `HitZone::Head` into `redeemed_classes.rs` (`SNIPER_HEADSHOT_CRIT_BONUS` + `int_weakpoint_crit_mult_bonus`), while Jedi/Sith targets still run `resolve_enemy_blaster_deflect` (so shooting a defending Sith Lord reflects bolts visually back past your face!).
     - **Close-Range Gun-Kata:** Pressing Heavy/Melee within `CLOSE_COMBAT_RANGE_M` (`2.2 m`) smoothly snaps out to brief third-person (or executes a first-person pistol-whip/point-blank stagger) so close combat stays fluid.

5. **FPS HUD Reticle (`redeemed_hud.rs`)**
   - Dynamic 4-tick crosshair whose gap reflects live spread angle, turns red over hostile capsules, pulses gold on crit/headshot hitmarkers, and shows Sniper Charge ring + Rapid Shot burst pips.
   - Respects `ClientOptions` crosshair/HUD visibility and hides immediately during `Class::Dialog` / `Class::Gui`.

### Phased Checklist & Verification
- [ ] Phase 2.1: Add `BlasterViewMode`, pitch/yaw FPS camera framing, FOV lerp, and PC mesh visibility flag in `follow.rs` / `scene.rs`.
- [ ] Phase 2.2: Add camera-space weapon viewmodel transform + procedural sway/recoil/ADS spring + depth-safe render pass in `gpu.rs`.
- [ ] Phase 2.3: Wire center-screen 3D raycast to hostile `Head`/`Torso`/`Limb` bone capsules + `AreaRays`, feeding `HitZone` + ADS AB bonus into `redeemed_gunfu.rs` and `redeemed_classes.rs`.
- [ ] Phase 2.4: Render dynamic spread crosshair, hitmarkers, and Sniper charge ring in `redeemed_hud.rs`.
- [ ] **Tests:** Unit tests for ray-vs-capsule `HitZone` classification, ADS FOV/sensitivity scaling, weapon-swap auto-exit, dialog auto-exit, and spread/recoil recovery curves.

---

## Feature 3: Playable 3D Space Flight

### Goal
Replace or augment selected space-travel cutscene beats and turret encounters with an **optional, pure-Rust 3D arcade space-flight mode** (flying the *Ebon Hawk* in 3D space between planets, dogfighting Sith fighters / Republic patrol / asteroid hazards), while keeping **100% vanilla story progression intact** if space flight is disabled or skipped.

### Existing Hook Points
- `engine/minigame/src/`: Already implements a full standalone minigame engine (`world.rs`, `game.rs`, `physics.rs`, `gunbank.rs`, `follower.rs`, `behavior.rs`, `play.rs`) with `Host` callbacks, 6-DOF kinematics (`State6`, `V3`, `Q4`), hit detection (`Hit`), and gun banks — currently built for vanilla turret/swoop minigames.
- `engine/render/src/gui_galaxy.rs` & `engine/sim/src/galaxy.rs`: Handles the Ebon Hawk galaxy map (`planetary.2da`, `TRAVEL_SCRIPT = "k_sup_galaxymap"`, planet selection, and custom hooks like the Malachor V Force Echo trigger).
- `engine/sim/src/movies.rs` & `engine/render/src/movie.rs`: Intercepts planetary arrival/departure Bink movies.
- `engine/render/src/scene.rs` & `engine/render/src/gpu.rs`: Renders `.mdl` meshes (`ebonhawk`, Sith fighters, asteroids, skybox/starfield `galaxy`), particle bursts, laser bolts, and post-processing.
- `engine/audio/src/system.rs`: Spatial/SFX playback (laser fire, engine hum, explosions, shield impacts, KOTOR II space combat music).

### Architecture & Implementation Notes

1. **Create a Dedicated Clean Crate or Module (`engine/minigame/src/space_flight.rs` or `tsl-space`)**
   - Keep flight simulation **100% renderer-agnostic and deterministic (fixed 60 Hz step)** — just like `tsl-minigame` and `tsl-anim` — so it can be unit-tested headlessly and driven by `tsl-render`.
   - Core state:
     ```rust
     pub struct SpaceFlightSim {
         pub scenario: SpaceScenarioId,
         pub player: ShipState,          // pos, vel, orient (Quat), ang_vel, throttle, boost, shields, hull, heat
         pub enemies: Vec<FighterAgent>, // Sith interceptor / turret / capital subsystem AI
         pub projectiles: Vec<SpaceBolt>,
         pub obstacles: Vec<SpaceObstacle>, // asteroids, debris, blockade ships
         pub objective: FlightObjective, // Survive / DestroyWave / ReachJumpPoint / EscapeBlockade
         pub outcome: Option<FlightOutcome>, // Victory, Defeat, Skipped
     }
     ```

2. **Flight Feel & Controls (Star Wars Arcade 6-DOF, Not Hardcore Sim)**
   - **Controls (KB/M + Gamepad):**
     - Mouse / Left Stick: Pitch & Yaw (with auto-bank roll into turns + optional manual roll `Q/E` or `LB/RB`).
     - `W/S` or `RT/LT`: Throttle up/down + **Afterburner Boost** (drains boost gauge, FOV widens `60° -> 74°`, engine trail elongates).
     - `Space` / `B`: **Barrel Roll / Evade** (brief i-frame maneuver to shake missile locks).
     - `LMB` / `A` / `RT`: Linked quad laser cannons (with weapon heat bar) + `RMB` / `X`: Proton torpedo / concussion missile lock-on (optional, unlocked by Ebon Hawk upgrades or workbench!).
     - Chase camera with velocity lag, banking lag, and target lead pip (`lead_pos = target.pos + target.vel * (dist / bolt_speed)`) so shooting moving fighters feels crisp and readable.

3. **Reusing Native Game Assets (Zero External Asset Dependencies)**
   - Read every ship, skybox, laser, explosion, and sound directly from the user's installed KOTOR II archives via `tsl-resman`:
     - Player ship: *Ebon Hawk* exterior model (from landing/space modules & `003ebo` / `m01aa`-style exteriors).
     - Enemies: Sith Fighter models (`stunt` / turret minigame fighters already in KOTOR II BIFs!).
     - Environment: Starfield skybox (`galaxy` / space skybox domes), planet sphere models from `planetary.2da` (`3D_PlanetDisplay` models scaled up as distant backdrops!), and asteroid/debris meshes.
     - Audio: Native blaster/turret SFX, explosions, shield alarm, and `mus_bat_*` / space combat tracks.

4. **Story Beat Integration & Non-Breaking Fallback**
   - **Trigger Points (KOTOR II Campaign):**
     1. **Peragus → Telos escape** (replacing or augmenting the Peragus turret flight / *Harbinger* escape beat).
     2. **Dxun / Onderon orbital blockade** (first arrival at Onderon when Sith/Onderon fighters intercept the *Ebon Hawk*!).
     3. **Telos Citadel Station orbital assault** (late-game Ravager / Sith fleet approach).
     4. **Optional Random Travel Encounters** between planets when clicking **Travel** on `gui_galaxy.rs` (gated by configurable encounter chance + cooldown).
     5. **Standalone Skirmish / Arena launch CLI** (`--space-flight <scenario>`) for fast iteration and testing without loading a late-game save.
   - **Clean Story Handoff (`SpaceFlightBridge`):**
     - Before entering flight, snapshot the pending destination module/transition (`Destination`) and suppress normal module load until `FlightOutcome` resolves.
     - On `Victory`: award optional XP / record campaign flag (or skip cleanly if vanilla save compatibility requires zero extra globals), play the normal arrival movie (optional), and commit the original `tsl-sim` module transition.
     - On `Defeat`: offer instant **Retry Flight** or **Skip to Arrival** so a player is never soft-locked in an RPG campaign.
     - When `[Redemption Options] SpaceFlight = 0` in `mods.ini`: completely bypasses the flight interceptor and executes the 100% vanilla `k_sup_galaxymap` / turret / movie path.

5. **Enemy AI & Encounter Pacing**
   - Keep flights punchy (**60–120 seconds** per story beat, not drawn-out grinds).
   - 3 simple, readable fighter states: `Approach` (strafe run toward player) → `BreakOff` (peel away after firing pass so enemies don't endlessly joust at 0 m) → `Evade` (bank when hit).
   - Clear diegetic HUD in `redeemed_hud.rs`: off-screen target edge arrows, lead reticle, shield/hull arcs, speed/boost bar, and objective counter (`SITH INTERCEPTORS: 4 / 8`).

### Phased Checklist & Verification
- [ ] Phase 3.1: Build deterministic `SpaceFlightSim` (ship kinematics, spring chase cam, lead calculation, laser/missile projectiles, sphere/OBB collisions, 3-state fighter AI) in `engine/minigame/src/space_flight.rs`.
- [ ] Phase 3.2: Add standalone `--space-flight <scenario>` harness in `tsl-render` using native KOTOR II starfield + *Ebon Hawk* + Sith fighter `.mdl` assets and a minimal space HUD.
- [ ] Phase 3.3: Wire flight scenarios into `gui_galaxy.rs` / `play_ui.rs` travel transition pipeline (Dxun blockade, Peragus escape, Telos approach, optional travel skirmishes) with `mods.ini` toggle and Retry/Skip fallback.
- [ ] Phase 3.4: Add optional *Ebon Hawk* upgrade tie-ins (shields/cannons scaling with party Repair/Computer Use or ship upgrades).
- [ ] **Tests:** Headless 60 Hz simulation tests (flight bounds, lead-pip math, wave completion → `Victory`, hull-zero → `Defeat`, disabled config → vanilla travel unaffected).

---

## Recommended Build Order

1. **Live Action ↔ Classic Switching** *(smallest surface area, unlocks instant side-by-side testing for everything else, ~1–2 focused sessions)*
2. **FPS Blasters & ADS** *(builds directly on existing `redeemed_gunfu.rs` + `FollowCamera` + `redeemed_hud.rs`, ~2–3 focused sessions)*
3. **Playable 3D Space Flight** *(largest new subsystem; start with standalone `--space-flight` prototype, then hook into `gui_galaxy.rs` transitions, ~3–5 focused sessions)*

---

## Future Ideas Backlog (Out of Scope for Initial Pass)
- **True 3D vertical traversal & jetpacks:** Native `tsl-walkmesh` jump/Force Jump arcs, ledge grab, and jetpack flight mode (no OpenJK needed).
- **Unblockable "red flash" telegraphs & boss weak-point tables:** Data-driven TOML attack rows with measured hit windows for `disturbances.rs` superbosses.
- **Gear-driven enemy AI:** Dynamic wrist flamers, stun rays, rockets, and grenades for HK-50/51 units and bounty hunters.
- **KJA Install Data Compatibility:** Auto-detecting a user's lawfully installed KJA `game/` or `k1game/` folder in `Options -> Mods` and hardening `tsl-formats` against any custom high-poly models or extended 2DAs.
