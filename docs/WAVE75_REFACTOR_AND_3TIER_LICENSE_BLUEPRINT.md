# Wave 7.5 Structural Refactor & 3-Tier Open-Core / Private-Enhancements Licensing Blueprint

**Document Status:** Binding Architectural Blueprint for Scheduled Wave 7.5
**Baseline Reference:** `main` @ `138e22a` (Project Redemption Workspace)
**Governing Directives:** `COORDINATION.md` Entry #107 (Wave 7.5 Zero-Behavior-Change Monolith Structural Refactor & Future-Game Reusability Charter) and Entry #114 (Locked 3-Tier Licensing & Crate-Boundary Mandate)
**Scope Constraint:** Documentation & architectural specification only. Zero runtime, Rust, manifest, license, or `pack/` modifications occur in this blueprint commit.

---

## Executive Summary

At `main` @ `138e22a`, the Project Redemption Rust workspace (`engine/Cargo.toml`) spans **1,018,114 lines of Rust** across **1,336 `.rs` files** and **32 workspace crates**, accompanied by **515 git-tracked files (`720.62 MB`)** in `pack/`. Concentration inside two crates now creates the primary bottleneck for both parallel engineering velocity and commercial/licensing separation:

1. **Monolith Concentration:** `tsl-render` alone holds **532,148 LOC (`52.3%` of the entire workspace)** across 443 files, and `tsl-sim` holds **177,920 LOC (`17.5%`)** across 230 files. Six hot files inside `engine/render/src/` (`redeemed_playtest.rs`, `space_combat.rs`, `play_ui.rs`, `window.rs`, `playsim.rs`, `redeemed_classes.rs`) account for **117,253 LOC (`22.0%` of `tsl-render`, `11.5%` of the entire workspace)** and **354 unit tests**.
2. **Enhancement-to-Core Ratio:** Forensic classification of live `main @ 138e22a` shows that **45.5% of `tsl-render` (`242,388 / 532,148` LOC)** and **50.8% of `tsl-sim` (`90,321 / 177,920` LOC)** consist of non-classic Tier 2/Tier 3 subsystems (Redeemed Action Combat, 6-DOF Starfighter Space Combat, Podracer Swoop & Surface Speeder, Undivided/Cycles/Chiasmic campaign expansion, online Co-op, Hot-Reload, PBR Environment Overhaul, and custom UI frameworks) intermixed with strict Classic KOTOR II replication code.
3. **Zero-Conflict Stage-1 Split Property:** Because Rust resolves `mod foo;` identically for `src/foo.rs` and `src/foo/mod.rs`, all six Wave 7.5 Stage-1 monolith directory splits can execute in **six parallel lanes with zero edits to `lib.rs` or `main.rs`** and zero file overlap (`git merge-tree` guaranteed `EXIT=0` across all 15 branch pairs), preserving 100% public API and `cargo test` parity.
4. **Clean 3-Tier Open-Core Separation:** Sole copyright ownership is verified on `HEAD` (`git shortlog -sn`: `429 NET_MASTER`, `3 Jack Thomas Mann, Jr.`). Introducing five narrow Tier 1 public extension traits (`CombatExtension`, `UiOverlayExtension`, `EnvAssetExtension`, `HotReloadHook`, `SimExtension`) allows the public **`PR-SCL v1.0`** repository to compile and run strict standalone Classic KOTOR II with **zero private dependencies**, while extracting **7 game-agnostic Tier 2 engine crates** (`All Rights Reserved`) for Jack's future commercial games and compiling **Tier 3 Project Redemption enhancements + `pack/`** (`All Rights Reserved`) into official `redemption.exe` releases through a private Cargo composition-root workspace.

---

## 1. Live Inventory of Workspace Crates & the 6 Monoliths (`main @ 138e22a`)

### 1.1 Workspace Crate Inventory (`engine/Cargo.toml`: 32 Live Members)

> **Baseline Delta Note (32 vs. 28 Crates):** Earlier planning notes referenced 28 crates; live `engine/Cargo.toml` on `main @ 138e22a` declares **32** workspace members (`1,018,114` total Rust LOC across `1,336` `.rs` files), reflecting the addition of `tsl-anim` (opt-in animation/IK/cloth engine), `tsl-lobby` (standalone co-op master lobby directory server), `tsl-web` (WebAssembly browser core), and `tsl-app`/`tsl-minigame`/`tsl-session` protocol separation. Every live member is inventoried below.

| # | Package (`engine/<dir>`) | `.rs` Files | Live LOC | Internal Workspace Deps | External Deps | Dev Workspace Deps | Binaries / Features | Target Wave 7.5 Tier |
| :- | :--- | -: | -: | :--- | :--- | :--- | :--- | :--- |
| 1 | `tsl-formats` (`formats`) | 47 | 15,115 | None (leaf) | `flate2` | None | -- | **Tier 1** (`PR-SCL v1.0`) |
| 2 | `tsl-rules` (`rules`) | 25 | 18,660 | None (leaf) | None | None | -- | **Tier 1** (`PR-SCL v1.0`; gate Tier 3 hooks in `stagger.rs`/`levelup.rs`) |
| 3 | `tsl-net` (`net`) | 65 | 25,123 | None (leaf) | None | `tsl-formats` | -- | **Tier 1** (`PR-SCL v1.0`) |
| 4 | `tsl-gui` (`gui`) | 26 | 16,199 | None (leaf) | None | `tsl-formats` | -- | **Tier 1** (`PR-SCL v1.0`) |
| 5 | `tsl-events` (`events`) | 16 | 5,880 | None (leaf) | None | `formats`, `nwscript`, `rules`, `world` | -- | **Tier 1** (`PR-SCL v1.0`) |
| 6 | `tsl-movies` (`movies`) | 19 | 4,095 | None (leaf) | None | None | -- | **Tier 1** (`PR-SCL v1.0`) |
| 7 | `tsl-app` (`app`) | 5 | 3,281 | None (leaf) | None | `tsl-session` | -- | **Tier 1** (`PR-SCL v1.0`) |
| 8 | `tsl-input` (`input`) | 9 | 2,342 | None (leaf) | None | `tsl-formats` | -- | **Tier 1** (`PR-SCL v1.0`) |
| 9 | `tsl-pazaak` (`pazaak`) | 4 | 1,784 | None (leaf) | None | None | -- | **Tier 1** (`PR-SCL v1.0`) |
| 10 | `tsl-lobby` (`lobby`) | 2 | 1,169 | None (leaf) | None | None | bin: `redemption-lobby` | **Tier 2** (`All Rights Reserved` -> `pr-coop-net`) |
| 11 | `tsl-resman` (`resman`) | 6 | 4,356 | `formats` | None | None | -- | **Tier 1** (`PR-SCL v1.0`) |
| 12 | `tsl-walkmesh` (`walkmesh`) | 33 | 19,548 | `formats` | None | None | feat: `test-mesh` | **Tier 1** (`PR-SCL v1.0`) |
| 13 | `tsl-nwscript` (`nwscript`) | 45 | 14,916 | `rules` | None | None | -- | **Tier 1** (`PR-SCL v1.0`) |
| 14 | `tsl-combat` (`combat`) | 24 | 14,390 | `rules` | None | None | -- | **Tier 1** (`PR-SCL v1.0`) |
| 15 | `tsl-items` (`items`) | 17 | 10,609 | `rules` | None | `formats`, `world` | -- | **Tier 1** (`PR-SCL v1.0`) |
| 16 | `tsl-party` (`party`) | 20 | 7,932 | `rules` | None | None | feat: `fake` | **Tier 1** (`PR-SCL v1.0`) |
| 17 | `tsl-ai` (`ai`) | 4 | 1,330 | `rules` | None | None | -- | **Tier 1** (`PR-SCL v1.0`) |
| 18 | `tsl-module` (`module`) | 27 | 11,393 | `formats`, `resman` | None | None | -- | **Tier 1** (`PR-SCL v1.0`) |
| 19 | `tsl-web` (`web`) | 1 | 137 | `formats` | None | None | `cdylib`+`rlib` | **Tier 1** (`PR-SCL v1.0`) |
| 20 | `tsl-anim` (`anim`) | 18 | 24,808 | `formats` | `glam`, `toml_edit` | None | bin: `anim_interpret` | **Split Tier 2 + Tier 3** (`pr-anim-ik-cloth` + `pr-redemption-anim`) |
| 21 | `tsl-session` (`session`) | 27 | 10,144 | `net` | None | None | -- | **Split Tier 1 + Tier 2** (classic BNX/loopback `8,862` L stays Tier 1; `coop.rs` `1,282` L -> `pr-coop-net`) |
| 22 | `tsl-actions` (`actions`) | 35 | 14,086 | `nwscript`, `rules`, `walkmesh` | None | None | -- | **Tier 1** (`PR-SCL v1.0`) |
| 23 | `tsl-world` (`world`) | 101 | 43,966 | `formats`, `resman`, `rules`, `items`, `combat`, `ai`, `module`, `nwscript`, `net` | None | None | -- | **Tier 1** (`PR-SCL v1.0`; gate `rules_view.rs` Undivided helper) |
| 24 | `tsl-dialogue` (`dialogue`) | 14 | 6,694 | `world` | None | `formats` | -- | **Tier 1** (`PR-SCL v1.0`) |
| 25 | `tsl-encounter` (`encounter`) | 6 | 1,610 | `world` | None | None | -- | **Tier 1** (`PR-SCL v1.0`) |
| 26 | `tsl-journal` (`journal`) | 3 | 1,119 | `rules`, `world` | None | `formats`, `resman` | -- | **Tier 1** (`PR-SCL v1.0`) |
| 27 | `tsl-objects` (`objects`) | 9 | 3,494 | `world`, `nwscript`, `actions` | None | `formats`, `rules` | -- | **Tier 1** (`PR-SCL v1.0`) |
| 28 | `tsl-minigame` (`minigame`) | 14 | 5,327 | `nwscript`, `world` | None | **`render`**, `items`, `formats` | -- | **Tier 1** (`PR-SCL v1.0`; sever `tsl-render` dev-dep cycle!) |
| 29 | `tsl-audio` (`audio`) | 27 | 10,580 | `formats`, `resman`, `world`, `net` | `symphonia` (`MPL-2.0`), `cpal` | None | feat: `playback` | **Tier 1** (`PR-SCL v1.0`, Sec 8.2 `MPL-2.0` carve-out) |
| 30 | `tsl-cli` (`tsl-cli`) | 14 | 7,959 | `formats`, `anim`, `resman`, `nwscript`, `walkmesh`, `world`, `audio`, `movies` | `png` | None | bin: `redemption-cli` | **Tier 1** (`PR-SCL v1.0`; make `tsl-anim` optional behind feature) |
| 31 | `tsl-sim` (`sim`) | 230 | 177,920 | 20 internal crates | None | `resman`, `walkmesh` | -- | **Split Tier 1 + Tier 3** (`62,431` L classic `src/` + `25,168` L `tests/` = `87,599` L + `SimExtension`; `90,321` L / 33 mods -> `pr-redemption-campaign`) |
| 32 | `tsl-render` (`render`) | 443 | 532,148 | 22 internal crates | `wgpu`, `winit`, `pollster`, `bytemuck`, `glam`, `png`, `toml_edit`, `gilrs` | `walkmesh` | bin: `redemption`; feat: `default`, `pad` | **Split Tier 1 + Tier 2 + Tier 3** (`~289.8K` L classic + 4 extension traits; `242.4K` L -> Tier 2/3 crates) |

**Critical Live Workspace Findings:**
- `tsl-render` compiles TWO targets from `engine/render/src/`: the library crate (`lib.rs`, 251 declared modules, `~302,514` LOC) AND the binary crate (`main.rs`, 101 binary-only modules, `~200,482` LOC). Four of the six monoliths (`redeemed_playtest.rs`, `play_ui.rs`, `playsim.rs`, `redeemed_classes.rs`) are binary-only modules in `main.rs`, while two (`space_combat.rs`, `window.rs`) are library modules in `lib.rs`.
- `tsl-minigame` currently declares `tsl-render` in `[dev-dependencies]`, forcing `cargo test -p tsl-minigame` to compile the entire `532,148`-LOC `tsl-render` crate and `wgpu`/`winit` stack just to cross-check math helpers. Wave 7.5 Stage 3 moves those shared math helpers into `tsl-minigame` (or a leaf `tsl-formats`/`tsl-world` helper) to sever the cycle.

### 1.2 Live Inventory & Coupling Matrix of the 6 Target Monoliths

| # | Monolith Path | Target Crate | Entry #107 LOC | Live LOC (`138e22a`) | Delta Since #107 | Size (Bytes) | Top Items | Impl Methods | `#[test]` Count | Incoming Module Refs (Render) | Top Outgoing Crate Deps |
| :- | :--- | :--- | -: | -: | -: | -: | -: | -: | -: | :--- | :--- |
| 1 | `engine/render/src/redeemed_playtest.rs` | `bin` (`main.rs`) | 58,882 | **60,178** | `+1,296` | 2,838,665 | 399 | 363+ | 156 | 4 (`play_ui` 16, `main` 1, `playsim` 1, `redeemed_hud` 1) | `tsl_render` (442), `tsl_anim` (27), `tsl_walkmesh` (22), `tsl_sim` (21), `tsl_formats` (16), `tsl_rules` (14), `tsl_world` (13), `tsl_audio` (10), `tsl_nwscript` (4) |
| 2 | `engine/render/src/space_combat.rs` | `lib` (`lib.rs`) | 18,364 | **18,364** | `0` | 899,684 | 99 | 157 | 39 | 4 (`phase_d_arcade` 54, `citadel_flight` 1, `lib` 1, `space_quests` 1) | `space_models` (36), `space_voice` (17), `sound_calls` (16), `tsl_audio` (8), `tsl_sim` (5), `tsl_resman` (3) |
| 3 | `engine/render/src/play_ui.rs` | `bin` (`main.rs`) | 14,436 | **15,030** | `+594` | 811,877 | 72 | 259 | 68 | 5 (`play_input` 4, `redeemed_playtest` 2, `loadgame` 1, `main` 1, `playsim` 1) | `tsl_render` (428), `tsl_sim` (280), `tsl_world` (98), `menu_data` (40), `gui_summary` (25), `client_options` (22), `tsl_formats` (20), `tsl_nwscript` (19) |
| 4 | `engine/render/src/window.rs` | `lib` (`lib.rs`) | 9,123 | **9,123** | `0` | 432,973 | 68 | 107 | 23 | 7 (`overlay` 10, `player` 4, `camera_view` 3, `control_follow` 1, `lib` 1, `player_speeder` 1, `telos_merc_ai` 1) | `tsl_sim` (89), `tsl_world` (76), `gamepad` (73), `overlay` (41), `hot_reload` (22), `tsl_walkmesh` (20), `tsl_nwscript` (18), `gpu` (18), `perf_telemetry` (15) |
| 5 | `engine/render/src/playsim.rs` | `bin` (`main.rs`) | 7,913 | **8,401** | `+488` | 463,907 | 26 | 90 | 48 | 20 (`play_ui` 11, `gui` 3, `newgame` 3, `play_ui/minigame` 2, +16 single-ref callers) | `tsl_sim` (190), `tsl_render` (176), `tsl_nwscript` (57), `tsl_world` (55), `tsl_formats` (22), `tsl_walkmesh` (16), `tsl_combat` (9) |
| 6 | `engine/render/src/redeemed_classes.rs` | `bin` (`main.rs`) | 5,217 | **6,157** | `+940` | 254,901 | 107 | 126 | 20 | 3 (`redeemed_playtest` 17, `main` 1, `redeemed_hud` 1) | `tsl_rules` (9), `tsl_anim` (2) (zero `crate::` render imports!) |
| **Total** | **6 Monoliths** | **2 lib / 4 bin** | **113,935** | **117,253** | **`+3,318`** | **5,702,007** | **771** | **1,102+** | **354** | -- | -- |

> **Secondary Large-File Watchlist (Post-Wave-7.5 / Crate Extraction Targets, NOT in Stage-1 Monolith Freeze):** `phase_d_arcade.rs` (`10,348` L), `redeemed_hud.rs` (`9,938` L), `redeemed_glb.rs` (`9,583` L), `telos_merc_ai.rs` (`7,521` L), `scene.rs` (`7,116` L), `swoop_driveby.rs` (`6,362` L), `malachor_bridge.rs` (`6,108` L), and `player_speeder.rs` (`5,437` L). These move cleanly at the whole-file level into Tier 2/Tier 3 crates during Stage 3 without needing Stage-1 surgery.

---

## 2. Exact Zero-Behavior-Change Submodule Split Maps (Stage 1)

**Universal Stage-1 Mechanical Invariants (Zero Behavior Change):**
1. **Zero `lib.rs` / `main.rs` Edits:** Every monolith `engine/render/src/<name>.rs` becomes `engine/render/src/<name>/mod.rs` plus cohesive sibling files in `engine/render/src/<name>/`. Module path `crate::<name>::*` remains 100% unchanged.
2. **Re-Export Parity:** Every `pub` and `pub(crate)` type, constant, and free function previously defined at root of `<name>.rs` is re-exported via `pub use` / `pub(crate) use` in `<name>/mod.rs`. External call sites require **zero edits**.
3. **Inherent `impl` Splitting:** Rust natively permits multiple `impl Foo { ... }` blocks across submodules of the defining module. Struct fields accessed by sibling submodules change visibility from private to `pub(super)` (never widening past the owning module directory).
4. **Pure Code Move Rule:** No formula tweaks, no clip-name edits, no audio/VFX edits, no test deletions or assertion relaxations. Every single `#[test]` count before and after the split must match identically.

### 2.1 Monolith 1: `engine/render/src/redeemed_playtest.rs` (`60,178` LOC -> `redeemed_playtest/`)

Aligns verbatim with Entry #107's canonical submodules (`mod`, `melee_hit`, `force_powers`, `blaster`, `droid`, `enemy_ai`, `pose_ik`, `camera`, `bosses`, `tests`) while factoring out four distinct live domains (`stats_forms`, `controls_menu`, `action_bar`, `sim_bridge`) plus `hook.rs` so no production submodule exceeds `7,100` LOC (max `7,074` L in `enemy_ai.rs`).

| Target Submodule | Exact Source Line Ranges (`main @ 138e22a`) | Exact LOC | Owned Types, Methods & Responsibilities | Tier Extraction Destination |
| :--- | :--- | -: | :--- | :--- |
| `redeemed_playtest/mod.rs` | `L1..=215`, `L8371..=8946`, `L13233..=13891`, `L15191..=15350`, `L15380..=15578`, `L18003..=18192`, `L18491..=18951`, `L19160..=19465`, `L27518..=28468`, `L32973..=34799`, `L40772..=41090`, `L42927..=43177` | 6,114 | Imports, `LoadedRedeemedPack`, `pub struct RedeemedPlaytest` (`pub(super)` fields), `new`, `enter_classic`/`enter_action`/`exit_combat_mode`, form/weapon/loadout selectors, `apply_menu_event`, `apply_drive_token`, `pre_play_frame_inner`, `post_play_frame_inner`, `handle_module_loaded`, `pub use` re-exports | Tier 3 (`pr-redemption-combat`) |
| `redeemed_playtest/hook.rs` | `L43178..=45101` | 1,924 | `impl PlaytestHook for RedeemedPlaytest` (`on_pad`, `on_key`, `on_mouse_button`, `draw`, vitals/kill/surrender/Telos bridges) | Tier 3 adapter implementing Tier 1 `CombatExtension` |
| `redeemed_playtest/stats_forms.rs` | `L216..=1770`, `L2127..=2493`, `L6849..=7027`, `L7132..=7429`, `L9172..=9308`, `L9556..=9592` | 2,573 | `LightsaberFormModifiers`, `ForceForm`, `ForceAlignment`, `ForcePowerTiers`, `EndgamePreset`, `CharacterCombatStats`, KOTOR II feat/spell decoders, `CharacterBuffState`, weapon/TWF/dueling math | Tier 3 (`pr-redemption-combat`) |
| `redeemed_playtest/force_powers.rs` | `L1771..=2126`, `L3912..=3922`, `L15142..=15175`, `L17695..=17863`, `L22063..=22258`, `L22336..=24546`, `L28820..=28865`, `L29461..=29565`, `L30873..=31192`, `L42674..=42758` | 3,533 | `ForcePower`, `ForceVaultState`, `cast_force_power`, `execute_force_payload`, `cast_drain_force`, `cast_throw_lightsaber`, `step_active_thrown_sabers`, Force Speed echoes, beam/whirlwind/push VFX cleanup | Tier 3 (`pr-redemption-combat`) |
| `redeemed_playtest/melee_hit.rs` | `L3739..=3911`, `L3923..=3942`, `L7708..=7862`, `L9593..=9694`, `L9740..=9909`, `L9950..=10342`, `L14271..=14623`, `L15002..=15102`, `L15131..=15141`, `L15176..=15190`, `L18255..=18490`, `L19752..=19949`, `L22012..=22062`, `L22259..=22335`, `L24547..=25128`, `L26880..=27517`, `L41091..=42673`, `L42759..=42926` | 5,026 | 5-substep swept saber/limb hitboxes (`HitZone`, `HurtCapsule`, `ActiveSweepState`, `swept_segment_vs_capsules`), stagger & Echo Duelist saves, 360-evade, `trigger_light`/`heavy`, trauma/dismemberment/death/respawn, `damage_enemy`, `step_swept_hitboxes`, `resolve_melee_hit_on_sparring_enemy`, sparks/audio | **Tier 2** (`pr-action-combat-core`: swept hitboxes + evade + hitstop/stagger) + Tier 3 adapter |
| `redeemed_playtest/blaster.rs` | `L3218..=3738`, `L9309..=9519`, `L9910..=9949`, `L10551..=10701`, `L12444..=12486`, `L15103..=15112`, `L15351..=15379`, `L17987..=18002`, `L19950..=21017`, `L34800..=36300` | 3,590 | `ActiveBlasterBolt`, passive/active blaster deflect, ranged accuracy/falloff, raycast/door-OBB impacts, `fire_player_blaster_light`/`heavy`, `execute_blaster_shot_request`, `step_blaster_bolts`, test bolt injectors | Tier 2 projectile/deflect core + Tier 3 adapter |
| `redeemed_playtest/droid.rs` | `L9118..=9171`, `L9695..=9718`, `L14265..=14270`, `L14624..=14646`, `L21018..=22011`, `L30439..=30637` | 1,300 | Playable droid skeleton/chassis detection (`T3-M4`, `HK-47`, `G0-T0`), dual droid blasters, ion heavy, thruster dash, `activate_droid_tech`, `activate_tech_gadget`, maintenance-droid detonation | Tier 3 (`pr-redemption-combat`) |
| `redeemed_playtest/enemy_ai.rs` | `L2494..=3217`, `L4370..=4782`, `L7447..=7667`, `L9719..=9739`, `L11668..=11679`, `L11772..=11890`, `L12401..=12443`, `L12487..=13232`, `L15113..=15130`, `L19466..=19751`, `L36301..=40771` | 7,074 | `SparringMode`, `TrainingOpponentChoice`, `EnemyArchetype`, `EnemyEncounterMemory`, `SparringEnemy`, cage fighter profiles, arena & module hostile spawners/binders, `step_sparring_enemies` | **Tier 2** (`EnemyEncounterMemory` + aggro FSM -> `pr-action-combat-core`) + Tier 3 adapter |
| `redeemed_playtest/bosses.rs` | `L3943..=4369`, `L25129..=26879` | 2,178 | `FURNACE_BARK_*` constants/VO maps, `FurnaceBossClip`, `FurnaceDroidPhase`, `FurnaceDroidState`, `BossSurrenderCutsceneState`, `FurnaceFireball`/`FirePool`/`FlameJet`, `sync_marauder_boss_mode`, surrender cutscene, overheat stagger, knockdown | Tier 3 (`pr-redemption-combat`) |
| `redeemed_playtest/pose_ik.rs` | `L7668..=7707`, `L8947..=9117`, `L11680..=11771`, `L11891..=12400`, `L13892..=14264`, `L14647..=15001`, `L17864..=17986`, `L18193..=18254` | 1,726 | `compute_player_fluidity_input`, `apply_player_post_pose_ik`, `step_player_cloth`, `apply_current_pose_immediate`, saber-body clearance, dual-wield & weaving-dodge pose refinement, arena weapon pool & saber visual/audio sync | **Tier 2** (`pr-anim-ik-cloth` callers) + Tier 3 adapter |
| `redeemed_playtest/camera.rs` | `L9520..=9555`, `L10343..=10550`, `L10702..=11667`, `L18952..=19159` | 1,418 | `co_translate_follow_camera_for_evade`, `enforce_redeemed_camera_standoff_and_framing_core`, `configure_combat_camera`, `ease_duel_lock_yaw`, closed-door/placeable/seam obstacle clamping, LOS & target-lock cycling | **Tier 2** (2D/3D obstacle clamping & lock-on camera -> `pr-action-combat-core`) |
| `redeemed_playtest/sim_bridge.rs` | `L7028..=7131`, `L7430..=7446`, `L15579..=17694` | 2,237 | `CompanionRuntime`, `ensure_player_instance_bound`, `apply_sim_snapshot_inner`, `reconcile_sim_hostiles_and_companions`, `apply_force_chain_replication`, `step_party_companions` | Tier 3 (`tsl-sim` bridge) |
| `redeemed_playtest/action_bar.rs` | `L7863..=8370`, `L28469..=28819`, `L28866..=29460`, `L29566..=30438`, `L30638..=30872`, `L31193..=32972` | 4,342 | `PlacedMineKind`/`GrenadeKind`/`RocketKind`/`RedeemedActionBarState`, atlas/spell/feat icon resolvers, medical/mine/grenade/wrist-rocket execution & stepping, Force Wheel dock/pad bridge, `build_action_bar_snap`, `build_hud_snapshot`, `draw_ui_layers` | Tier 3 (`pr-redemption-ui` + `pr-radial-ui` adapter) |
| `redeemed_playtest/controls_menu.rs` | `L4783..=6848`, `L45102..=45577` | 2,542 | `PadBind`, `PadAction`, `KeyAction`, `AudioSettings`, `ControlsConfig` TOML persistence, `MenuTab`, `ControlsMenuState`, standalone `--gui redeemed_controls` (`ControlsWindowApp`) | **Tier 2** (remappable pad/key config -> `pr-radial-ui`) + Tier 3 menu |
| `redeemed_playtest/tests.rs` (or `tests/{mod,controls,combat,force_wheel,bosses}.rs`) | `L45578..=60178` | 14,601 | All `156` unit tests preserved verbatim (`tests/` directory optional if chunked into `< 3,500` L files under `#[cfg(test)] mod tests`) | Parity gate (`156/156 PASS`) |

**Stage-1 Verification Command:** `cargo test --manifest-path engine/Cargo.toml -p tsl-render --bin redemption redeemed_playtest::` (`156/156 PASS`).

---

### 2.2 Monolith 2: `engine/render/src/space_combat.rs` (`18,364` LOC -> `space_combat/`)

Maps directly onto Entry #107's `space_combat/{mod,flight,ai,weapons,hud,render,tests}.rs` plus optional `missions.rs` to keep KOTOR II's 9-mission campaign script cleanly isolated from reusable 6-DOF flight/AI code.

| Target Submodule | Exact Source Line Ranges (`main @ 138e22a`) | Exact LOC | Owned Types, Methods & Responsibilities | Tier Extraction Destination |
| :--- | :--- | -: | :--- | :--- |
| `space_combat/mod.rs` | `L1..=128`, `L836..=1320`, `L2455..=3227`, `L4264..=4502`, `L4955..=5177` | 1,848 | Imports, audio channel helpers, core enums/structs (`FlightPadInput`, `ShipIff`, `RadarZoom`, `SpaceCameraMode`, `OrdnanceKind`, `TargetId`, `MissionObjectiveKind`, `SortieOutcomeSummary`, `PostSortieHandoff`, `MissionObjectiveState`), `SpacePlaytestLog`, `StarfighterState` struct & constructors, debrief/redeploy lifecycle | Tier 3 (`pr-redemption-space`) |
| `space_combat/flight.rs` | `L4503..=4742`, `L5319..=5477`, `L6276..=7608`, `L7929..=8230` | 2,034 | Basis vectors, cursor/aspect, FA-off inertial drift & high-G/PSM physics (`StarfighterState::step`), Force Reflex/Shield/Shockwave triggers, stealth baffles & heat signatures, camera spring-follow, RCS nozzle puffs, obstacle avoidance & `step_collisions` | **Tier 2** (`pr-flight-racing-sim` 6-DOF core) |
| `space_combat/ai.rs` | `L1321..=2454`, `L3228..=3872`, `L5478..=5753`, `L6193..=6275`, `L8231..=9191`, `L9516..=9583` | 3,167 | `SupplyFrigate`, `EnemyClass`, `AiBehavior`, `EnemyCraft`, `SubsystemKind`, `CapitalWarship`, `TurretUnit`, spawners (capital/frigate/enemy/clouds/asteroids), wave director, `step_dying_ships_and_capital`, `step_wingmen`, `step_enemies_and_capital`, boss repair drones & reactor core | **Tier 2** (generic dogfight/turret/capital AI -> `pr-flight-racing-sim`) + Tier 3 ship specs |
| `space_combat/missions.rs` *(or inside `ai.rs`)* | `L3873..=4263`, `L4743..=4954`, `L9192..=9515`, `L9584..=10548` | 1,892 | 9-mission KOTOR II objective builders (`build_mission_objectives`), Onderon orbital chaos, Telos Ambush Light/Dark/Undivided resolution (`step_telos_ambush`), `damage_mission_node`, `step_mission_objectives` | Tier 3 (`pr-redemption-space`) |
| `space_combat/weapons.rs` | `L5178..=5318`, `L5754..=6192`, `L7609..=7928`, `L10549..=11770` | 2,122 | LOS target sorting/cycling, PN homing missile & cluster ordnance launch (`launch_player_ordnance`), swiveling dorsal/ventral turrets (`update_turrets_and_fire`), 4-quadrant shields, frigate/fighter/subsystem damage, explosions, `step_projectiles_and_debris` | **Tier 2** (`pr-flight-racing-sim` weapons/shields) |
| `space_combat/render.rs` | `L129..=835`, `L11771..=13835`, `L15741..=16495` | 3,527 | `SpaceModelId`, `bake_space_model`, `load_space_models_subset`, `required_model_ids`, `build_scene`, 3D PBR cockpit interior (`emit_cockpit_interior`), dust streaks, flexible umbilical tether, setpieces, afterburner/RCS/glow/ribbon emitters, `setup_qa_shot`, `build_studio_showcase`, `compute_shadow_vp` | Tier 3 (`pr-redemption-space` + `tsl-resman` adapter) |
| `space_combat/hud.rs` | `L13836..=15740` | 1,905 | `build_hud` vector flight HUD, pause menu, 3-level tactical radar (`draw_tactical_radar`), outro cinema, fade-out, debrief & credit restock screen, mission objective HUD strings | **Tier 2** (generic HUD/radar -> `pr-flight-racing-sim`) + Tier 3 strings |
| `space_combat/tests.rs` | `L16496..=18364` | 1,869 | All `39` unit tests covering physics, FA-off, turrets, PN homing, 4-quadrant shields, stealth baffles, and all 9 missions | Parity gate (`39/39 PASS`) |

**Stage-1 Verification Command:** `cargo test --manifest-path engine/Cargo.toml -p tsl-render --lib space_combat::` (`39/39 PASS`).

---

### 2.3 Monolith 3: `engine/render/src/play_ui.rs` (`15,030` LOC -> `play_ui/`)

**Pre-Existing Submodule Preservation Notice:** `engine/render/src/play_ui/` **already exists on `main @ 138e22a`** with 5 live submodules declared at `play_ui.rs:518-526`:
- `play_ui/presentation.rs` (`799` L) -- script tutorial/message/datapad boxes
- `play_ui/minigame.rs` (`577` L) -- turret minigame session runner
- `play_ui/death.rs` (`385` L) -- `TempDeathUpdate` / death screen sequence
- `play_ui/detour_tests.rs` (`315` L) -- pathing detour tests
- `play_ui/reply_drive_tests.rs` (`83` L) -- dialogue reply drive tests

Moving `play_ui.rs` -> `play_ui/mod.rs` keeps all 5 existing files intact at their exact paths with zero rewrites!

| Target Submodule | Exact Source Line Ranges (`main @ 138e22a`) | Exact LOC | Owned Types, Methods & Responsibilities | Tier Extraction Destination |
| :--- | :--- | -: | :--- | :--- |
| `play_ui/mod.rs` | `L1..=527`, `L528..=1226`, `L4617..=4926`, `L6502..=6683`, `L7131..=7143`, `L7619..=8714`, `L9331..=9366`, `L9444..=9518`, `L9610..=9634`, `L9967..=10298` | 3,295 | Core structs (`TalkChange`, `AreaTransPanel`, `Talking`, `LoadingScreen`, `Clicked`, `MalachorReturnContext`, `pub struct PlayUi`), existing `mod {presentation,minigame,death,detour_tests,reply_drive_tests};`, constructors/INI/saves, `MovieTakeover`, loading screens, `draws`/`cursor_image_for`, core `impl Overlay for PlayUi` (`frame`, `travelled_at`, `finish_load`, `draw`) | **Tier 1** (`tsl-render` classic overlay) |
| `play_ui/conversation.rs` | `L1227..=2625` | 1,399 | `cutscene_frame`, `talk_to_tag`, `start_conversation`, `ensure_voice_exists`, bark bubble, `update_areatrans`, `sound_step`, `update_conversation`, `close_talk`, `sync_stunts`, `entry_arrives`, `reply_list_arrives`, `with_dialog_host`, `letterbox_frame`, `dialog_animations`, `pick`, `click` | **Tier 1** (`tsl-render` classic dialog) |
| `play_ui/menus.rs` | `L2626..=3648`, `L4116..=4405`, `L6482..=6501` | 1,333 | `TradeOpen`, `open_menu`, `menu_input`, `take_menu_requests`, `drive_screen`, video-effect/Force-Sight sync, `poll_trade`, `poll_malachor_bridge_exit`, `poll_pazaak`, `show_hud`/`update_hud`/`update_name`/`update_tooltip`, summary screen `summary_ctx`..`flush_summary` | **Tier 1** (classic menus; delegate Tier 3 Factions/Ledger/Combo-Builder/Malachor exit via `UiOverlayExtension`) |
| `play_ui/input.rs` | `L3649..=4115`, `L4406..=4616`, `L8715..=9330`, `L9899..=9966` | 1,362 | `set_target`, `passive_look`, `hover`, `game_key`, `activate_slot`, `press_swap_weapons`, `press_stealth`, `press_cancel_combat`, `select_step`, `click_on`, `mouse_picks`, `Overlay::{key,mouse_move,mouse_button,wheel,input_class,pad_hud_event}` | **Tier 1** (`tsl-render` classic input) |
| `play_ui/interact.rs` | `L5197..=5247`, `L6684..=7130`, `L7144..=7618`, `L9367..=9443`, `L9635..=9898` | 1,314 | `InteractKind`, `InteractCandidate`, `activate_placeable_interact`, `best_interactable`, `use_door_ahead`, plus Redeemed/Telos combat bridge methods (`sync_pc_vitals`, `use_medical/mine/grenade_item`, `kill_sim_creature`, `trigger_sim_boss_surrender`, KO aborts, Telos speeder/finisher hooks) | **Split Tier 1 + Tier 3** (classic interact stays Tier 1; Redeemed/Telos bridge migrates to `UiOverlayExtension` / `CombatExtension`) |
| `play_ui/hot_reload.rs` | `L9519..=9609`, `L14942..=15030` | 180 | `hot_reload_save_request`, `autosave_request`, `take_script_autosave`, `autosaved`, `hot_reload_defer_reason`, `mod hot_reload_guard_tests` | **Tier 1** (`HotReloadHook` impl) |
| `play_ui/headless.rs` | `L10299..=10356`, `L13902..=14941` | 1,098 | `Shots`, `Driven`, headless scripted driver `pub fn drive` | **Tier 1** (headless test harness) |
| `play_ui/tests.rs` | `L4927..=5196`, `L5248..=6481`, `L10357..=13901` | 5,049 | All 12 inline `#[cfg(test)]` modules (`bark_text`, `census_harness`, `mine_target`, `peragus_engine_fx_ui`, `talk_change`, `cancel_combat_button`, `door_line_and_turn`, `conversation_window`, `reply_choice`, `game_over_step`, `headless_clock`, `redeemed_vanilla_menu`) | Parity gate (`68/68 PASS`) |
| *(Pre-existing 5 files)* | Already separate on `main` | 2,159 | `death.rs`, `minigame.rs`, `presentation.rs`, `detour_tests.rs`, `reply_drive_tests.rs` (untouched) | **Tier 1** |

**Stage-1 Verification Command:** `cargo test --manifest-path engine/Cargo.toml -p tsl-render --bin redemption play_ui::` (`68/68 PASS`).

---

### 2.4 Monolith 4: `engine/render/src/window.rs` (`9,123` LOC -> `window/`)

| Target Submodule | Exact Source Line Ranges (`main @ 138e22a`) | Exact LOC | Owned Types, Methods & Responsibilities | Tier Extraction Destination |
| :--- | :--- | -: | :--- | :--- |
| `window/mod.rs` | `L1..=104`, `L2947..=3375`, `L3465..=3700`, `L3898..=3980`, `L5571..=5733` | 1,015 | `pub struct Play`, `door_ahead`, `impl Play` (`frame`, `move_creatures`, `use_door`, `commit_doors`, `camera`, `caps_lock`), `Active`, `pub struct Viewer`, `Viewer::new`/`run`/`set_free_look`, GPU init & loading presenter (`init_gpu`, `ensure_gpu`, `acquire_frame`, `present_loading`) | **Tier 1** (`tsl-render` classic host) |
| `window/sim_snapshot.rs` | `L105..=2471` | 2,367 | `BoltProjectileShape`, `WeaponBoltStyle`, `SimWeaponInfo`, `SimEquippedShield`, `SimCompanionRef`, `SimHostileRef`, `ClosedDoorObb`, `SimSolidObstacle`, `SimPartySnapshot`, `ServerFactionObjects`, `collect_party_consumables`, `SimPartySnapshot::from_server_with` | **Split Tier 1 + Tier 3** (generic `SimCombatSnapshot` stays Tier 1; Undivided/Telos fields move behind extension payload) |
| `window/playtest_hook.rs` | `L2472..=2946` | 475 | `RedeemedPlayerCombatFlags`, `TelosLiveHudContext`, `RedeemedSimHitEvent`, `RedeemedForcePushEvent`, `RedeemedCreatureStunEvent`, `LiveCombatMode`, `pub trait PlaytestHook` | **Primary Tier 1 / Tier 3 Seam** (refactored into `CombatExtension` + `UiOverlayExtension` in Stage 3) |
| `window/frame_loop.rs` | `L3376..=3464`, `L3701..=3897`, `L3981..=4658`, `L5042..=5347`, `L5734..=5920` | 1,457 | `FramePacer`, `apply_live_combat_mode`, `sync_overlay_hud_flags`, `drain_playtest_requests`, `sync_playtest_snapshot`, `Viewer::step`, `flush_arcade_completion`, `ViewerFocus`, `requests`, `autosave_now`, `load_slot`, `save_now`, `go_to` | **Tier 1** (classic loop; arcade & playtest hooks become optional trait calls) |
| `window/hot_reload.rs` | `L5348..=5570`, `L6720..=6772` | 276 | `poll_hot_reload`, `flush_playtest_before_hot_reload`, `hot_reload_viewer_defer_reason` | **Tier 1** (`HotReloadHook` consumer) + **Tier 2** (`pr-hot-reload` engine) |
| `window/input_events.rs` | `L4659..=5041`, `L5921..=6719` | 1,182 | `PadStep`, `poll_pad`, `handle_mouse_button`, `handle_key`, `impl ApplicationHandler for Viewer` (`resumed`, `window_event`, `device_event`, `about_to_wait`) | **Tier 1** (`winit` event pump) |
| `window/tests.rs` | `L6773..=9123` | 2,351 | `play_camera_tests`, `redeemed_platform_tests` (all `23` tests preserved verbatim) | Parity gate (`23/23 PASS`) |

**Stage-1 Verification Command:** `cargo test --manifest-path engine/Cargo.toml -p tsl-render --lib window::` (`23/23 PASS`).

---

### 2.5 Monolith 5: `engine/render/src/playsim.rs` (`8,401` LOC -> `playsim/`)

| Target Submodule | Exact Source Line Ranges (`main @ 138e22a`) | Exact LOC | Owned Types, Methods & Responsibilities | Tier Extraction Destination |
| :--- | :--- | -: | :--- | :--- |
| `playsim/mod.rs` | `L1..=529`, `L2629..=2759`, `L2901..=3002`, `L4569..=4937` | 1,131 | `ClientMode`, `ClientSide`, `Pumped`, `pub struct PlaySim`, constructors (`new`, `new_with_client`, `new_seeded`, `new_game`, `with_server`), `use_client`, `PlaySim::frame`, `fight_lines`, `sync_player`, `jump_player`, `take_transition`, `send_input`, ID lookups, `Drop` | **Tier 1** (`tsl-render` classic sim bridge) |
| `playsim/bootstrap.rs` | `L1060..=2276` | 1,217 | `set_save_dir`, `bootstrap_redeemed_party`, `equip_qa_showcase_party`, `setup_telos_surface_player_save`, `bootstrap_campaign_exile`, `rematch`, `enter_at` | **Split Tier 1 + Tier 3** (`enter_at`/`rematch` Tier 1; Redeemed/QA party bootstraps Tier 3) |
| `playsim/client_loopback.rs` | `L2277..=2628` | 352 | `--client messages` loopback pump: `pump_ring`, `client_frame`, `client_rebuilt`, `client_lines`, `sync_from_client`, `client_leaves_scene`, `hold_due`, `load_hold` | **Tier 1** (`tsl-session` loopback client) |
| `playsim/scene_sync.rs` | `L593..=633`, `L990..=1059`, `L3003..=4568` | 1,677 | `sync_room_replacement_colliders`, `apply_pending_pc_snap`, `set_external_companions`, `sync_custom_placeable_overrides`, `sync_trap_animations`, `sync_door_swing_timings`, `mirror_doors_placeables`, `sync_area_placeables`, `sync_peragus_prison_door_shield`, `sync_peragus_t3m4_holocall`, `sync_area_creatures`, `sync_party_now`, `sync_creature_force_sight`, `mirror_creatures`, `player_animation`, `follower_looks` | **Tier 1** (classic mirroring; custom placeable/shield/holocall hooks delegate to `EnvAssetExtension` / `CombatExtension`) |
| `playsim/extensions.rs` | `L530..=592`, `L634..=989`, `L2760..=2900` | 560 | `ensure_peragus_disturbance`, `ensure_phase_a`, `ensure_space_quests`, `ensure_hk47_turret_ready`, `open_vanilla_boarding_party_select`, `poll_space_quests`, `trigger_npc_space_quest_hook`, `try_purchase_tienn_umbilical`, `sync_phase_a_lights`, `sync_204tel_ithorian_emergency_lights`, `suppress_classic_combat_for_redeemed` | **Pure Tier 3 Seam** (`pr-redemption-campaign` + `pr-redemption-space`) |
| `playsim/tests.rs` | `L4938..=8401` | 3,464 | All `48` unit tests preserved verbatim | Parity gate (`48/48 PASS`) |

**Stage-1 Verification Command:** `cargo test --manifest-path engine/Cargo.toml -p tsl-render --bin redemption playsim::` (`48/48 PASS`).

---

### 2.6 Monolith 6: `engine/render/src/redeemed_classes.rs` (`6,157` LOC -> `redeemed_classes/`)

`redeemed_classes.rs` has **zero `crate::` render dependencies** (only `tsl_rules` x9 and `tsl_anim` x2), making it the cleanest monolith to split AND the fastest to lift out of `tsl-render` into Tier 2/Tier 3 crates in Stage 3.

| Target Submodule | Exact Source Line Ranges (`main @ 138e22a`) | Exact LOC | Owned Types, Methods & Responsibilities | Tier Extraction Destination |
| :--- | :--- | -: | :--- | :--- |
| `redeemed_classes/mod.rs` | `L1..=453` | 453 | Authentic KOTOR II Spell & Feat ID constants (`L19..=148`), `SaveTrack`, `MasteryGroup`, `KotorClass`, `AbilityScores`, `pub use` re-exports | Tier 3 (`pr-redemption-combat`) |
| `redeemed_classes/styles.rs` | `L454..=1783` | 1,330 | `ForceFormKind`, `UnarmedDiscipline`, `BlasterDiscipline`, `NonJediDiscipline`, `WeaponKind`, `ActiveStyle`, `StyleDescriptor`, `WeaponFormLayer`, `FeatFormKind`, `LayeredStyleState` (3-layer simultaneous form stacking) | Tier 3 (`pr-redemption-combat`) |
| `redeemed_classes/eligibility.rs` | `L1784..=2306` | 523 | `UnarmedMilestones`, `UnlockedUnarmedSet`, `FormEligibility`, `UnlockedFormSet` (earned unarmed & KOTOR II class/prestige form gating) | Tier 3 (`pr-redemption-combat`) |
| `redeemed_classes/passives.rs` | `L2307..=3044` | 738 | `AlignmentMasterySide`, `AlignmentMasteryBonus`, `UndividedProfileState`, `ClassPassives` (alignment mastery, Tactical Insight, Precise Shot, Finesse, Cantina Brawler) | Tier 3 (`pr-redemption-combat`) |
| `redeemed_classes/combat_math.rs` | `L3045..=4073` | 1,029 | `RedeemedD20Outcome`, `HitZone` multipliers, `PlayerPostureState` guard/posture, `EnemySaves`, `BossCcDiminishingReturns`, `TargetStatusFlags`, `ForceActionKind`, `ForceComboKind`, `detect_force_combo` | **Tier 2** (`PlayerPostureState`, `BossCcDiminishingReturns`, `HitZone` -> `pr-action-combat-core`) + Tier 3 d20/Force combos |
| `redeemed_classes/presets.rs` | `L4074..=4798` | 725 | `BuildPresetId`, `ClassBuildProfile`, `build_preset` (13 KOTOR II build & challenge presets) | Tier 3 (`pr-redemption-combat`) |
| `redeemed_classes/tests.rs` | `L4799..=6157` | 1,359 | All `20` unit tests preserved verbatim | Parity gate (`20/20 PASS`) |

**Stage-1 Verification Command:** `cargo test --manifest-path engine/Cargo.toml -p tsl-render --bin redemption redeemed_classes::` (`20/20 PASS`).

---

## 3. 3-Tier Crate & License Boundary Dependency Graph (Entry #114)

### 3.1 Dependency Topology (Strictly One-Way Downward Dependencies)

Tier 1 (`PR-SCL v1.0`) **NEVER** depends on Tier 2 or Tier 3. Tier 2 (`All Rights Reserved`, game-agnostic) **NEVER** depends on Tier 1 (`tsl-*`) or Tier 3. Only Tier 3 adapters and the private official composition root (`redemption-official`) bridge Tier 1 traits to Tier 2 foundation crates and Tier 3 KOTOR II enhancements.

```mermaid
flowchart TD
    subgraph T1["Tier 1: Public KOTOR II Replication Core (PR-SCL v1.0, Public Repo)"]
        T1F["Leaf Core: tsl-formats, tsl-rules, tsl-net, tsl-gui, tsl-input, tsl-events, tsl-movies, tsl-app, tsl-pazaak"]
        T1M["Mid Core: tsl-resman, tsl-walkmesh, tsl-nwscript, tsl-combat, tsl-items, tsl-party, tsl-ai, tsl-module, tsl-actions, tsl-world, tsl-dialogue, tsl-encounter, tsl-journal, tsl-objects, tsl-minigame, tsl-audio, tsl-session-core, tsl-web"]
        T1S["tsl-sim (Classic Sim + pub trait SimExtension)"]
        T1R["tsl-render (Classic wgpu + Viewer + Overlay + CombatExtension, UiOverlayExtension, EnvAssetExtension, HotReloadHook)"]
        T1B["Public Binaries: redemption-classic, redemption-cli"]
        T1F --> T1M
        T1M --> T1S
        T1S --> T1R
        T1M --> T1R
        T1R --> T1B
        T1M --> T1B
    end

    subgraph T2["Tier 2: Private Reusable Next-Gen Engine Foundation (All Rights Reserved, Private Repo)"]
        P1["pr-action-combat-core"]
        P2["pr-anim-ik-cloth"]
        P3["pr-radial-ui"]
        P4["pr-damage-numbers"]
        P5["pr-hot-reload"]
        P6["pr-flight-racing-sim"]
        P7["pr-coop-net + redemption-lobby"]
        P2 --> P1
    end

    subgraph T3["Tier 3: Private Project Redemption Enhancements & pack/ (All Rights Reserved, Private Repo)"]
        E1["pr-redemption-anim (MDL/2DA/s_female02 adapter)"]
        E2["pr-redemption-combat (Action Combat, 3-Layer Forms, Combo Builder, Bosses)"]
        E3["pr-redemption-campaign (33 Sim Expansion Mods: Undivided, Cycles, Chiasmus, Phase A-D)"]
        E4["pr-redemption-space (9-Mission Starfighter, Podracer Swoop, Surface Speeder)"]
        E5["pr-redemption-env (PBR GLB Overhaul, Sky Domes, Planetary Lighting, Hazards)"]
        E6["pr-redemption-ui (Factions, BG3 Ledger, Ship Selector, Co-op UI, Updater)"]
        PK["pack/ (515 tracked files / 720.62 MB: GLBs, Orpheus-3B WAV+LIP, Textures, TOMLs)"]
        APP["redemption-official (--features redemption-enhancements -> official redemption.exe)"]
        E1 --> E2
        E2 --> APP
        E3 --> APP
        E4 --> APP
        E5 --> APP
        E6 --> APP
        PK -.runtime mount.-> APP
    end

    T1R -.implements traits.-> E2
    T1R -.implements traits.-> E5
    T1R -.implements traits.-> E6
    T1S -.implements SimExtension.-> E3
    T1M -.ODYSSEY adapters.-> E1
    T1M -.ODYSSEY adapters.-> E4

    P1 --> E2
    P2 --> E1
    P3 --> E2
    P3 --> E6
    P4 --> E2
    P5 --> APP
    P6 --> E4
    P7 --> E6
```

---

### 3.2 Tier 1 -- Public KOTOR II Replication Core (`PR-SCL v1.0`, Public Repo)

**Standalone Build Guarantee:** Cloning ONLY the public repository (`project-redemption`) and running `cargo build --release -p tsl-render -p tsl-cli` and `cargo test --workspace` MUST succeed with zero external private repos, zero missing path dependencies, and zero disabled tests, launching and playing strict Classic KOTOR II (Prologue through Malachor V, read-in-place from the user's lawful installation).

#### Tier 1 Crates & Scope (27 Whole Crates + Classic Portions of 3 Split Crates; Remaining 2 = `tsl-lobby` [Tier 2] & `tsl-anim` [Split Tier 2/3] -> 32/32 Accounted)
- **Whole Tier 1 Crates (27):** `tsl-formats`, `tsl-resman`, `tsl-nwscript`, `tsl-walkmesh`, `tsl-rules`, `tsl-module`, `tsl-dialogue`, `tsl-items`, `tsl-journal`, `tsl-party`, `tsl-pazaak`, `tsl-encounter`, `tsl-events`, `tsl-objects`, `tsl-actions`, `tsl-ai`, `tsl-app`, `tsl-combat`, `tsl-input`, `tsl-gui`, `tsl-audio` (`MPL-2.0` `symphonia` carved out under `PR-SCL v1.0` Sec. 8.2), `tsl-movies`, `tsl-minigame` (after severing `tsl-render` dev-dep), `tsl-net`, `tsl-world`, `tsl-cli` (with `tsl-anim` made optional), `tsl-web`.
- **Tier 1 Halves of Split Crates (3):**
  - `tsl-session` (`8,862` LOC classic `netlayer`, `bnx`, `memory`, `owner`, `tcp`, `transport`, `predict`, `admin`; `coop.rs` `1,282` L extracted to Tier 2/3).
  - `tsl-sim` (`62,431` LOC classic `src/` + `25,168` LOC `tests/` = `87,599` LOC classic Aurora/Odyssey server simulation + `SimExtension` trait; 33 expansion modules `90,321` L extracted to Tier 3 `pr-redemption-campaign`).
  - `tsl-render` (`~289,760` LOC classic wgpu PBR/Odyssey shader renderer, rooms, lightmaps, skinned creatures, walkmesh player controller, follow/dialog cameras, vanilla GUI/HUD/save-load/chargen/trade/pazaak/workbench screens, `Viewer`, `Overlay`, `PlayUi`, `PlaySim`, and the 4 public render extension traits).
- **Tier 1 Hygiene Scrub Required in Stage 3:**
  - `tsl-rules`: keep vanilla d20 rules in Tier 1; gate `stagger.rs` (`1,664` L) and Undivided prestige hooks in `levelup.rs`/`stats.rs`/`lib.rs` behind neutral rule-extension callbacks or move purely Redemption prestige IDs into Tier 3 while keeping authentic `classes.2da` lookup in Tier 1.
  - `tsl-world`: keep `rules_view.rs` classic-only; move Redemption-specific `PR_UND_*` proximity helpers to Tier 3.
  - `tsl-render::overlay::Overlay` and `tsl-render::window::PlaytestHook`: strip concrete Tier 3 struct imports (`crate::swoop_driveby::*`, `crate::player_speeder::*`, `crate::telos_tank_boss::*`, `crate::phase_d_arcade::*`, `crate::perf_telemetry::*`) and replace them with the five neutral Tier 1 extension traits defined below.

#### Exact Public Rust Trait / Plugin Hook Boundary (Zero Private Dependencies in Tier 1)

All five traits live inside public Tier 1 crates (`tsl-render::ext` and `tsl-sim::ext`), use strictly Tier 1 or `std`/`glam`/`wgpu`/`winit` types, and ship with zero-cost `Noop*` default implementations so Classic KOTOR II runs with zero overhead when no extension is registered.

```rust
// --- 1. engine/render/src/ext/combat.rs (Tier 1, PR-SCL v1.0) ---
// Replaces concrete Tier-3 leakage in `window::PlaytestHook`.
pub struct CombatFrameInput<'a> {
    pub dt: f32,
    pub paused: bool,
    pub move_input: glam::Vec2,
    pub walking: bool,
    pub scene: &'a mut crate::scene::Scene,
    pub play: &'a mut crate::window::Play,
}

pub enum CombatSimCommand {
    SyncActorVitals { sim_id: u32, hp: i16, fp: i16 },
    SyncHostileHp { sim_id: u32, hp: i16 },
    KillActor { sim_id: u32 },
    UseInventoryItem { kind: CombatItemKind, resref: String },
    ConsumeShieldSlot { slot_bit: u32 },
    BreakStealth,
    ShowBark { text: String, duration_s: f32 },
    InteractAhead,
    CycleTarget { dir: i8 },
    CustomEvent { tag: &'static str, actor_id: u32, value_i32: i32, pos: [f32; 3] },
}

pub trait CombatExtension {
    fn is_live_enabled(&self) -> bool { false }
    fn set_live_enabled(&mut self, _enabled: bool, _announce: bool, _scene: &mut crate::scene::Scene, _play: Option<&mut crate::window::Play>) {}
    fn time_scale(&self) -> f32 { 1.0 }
    fn wants_combat_hud(&self) -> bool { false }
    fn wants_hide_vanilla_action_bar(&self) -> bool { false }
    fn wants_ui_capture(&self) -> bool { false }
    fn in_active_combat(&self) -> bool { false }
    fn set_overlay_state(&mut self, _in_dialog: bool, _ui_capturing: bool) {}
    fn sync_sim_snapshot(&mut self, _snap: &crate::window::SimPartySnapshot) {}
    fn mask_pad_frame(&self, frame: &crate::gamepad::PadFrame) -> crate::gamepad::PadFrame { *frame }
    fn on_pad(&mut self, _name: &str, _ids: Option<(u16, u16)>, _frame: Option<&crate::gamepad::PadFrame>, _scene: &mut crate::scene::Scene, _play: Option<&mut crate::window::Play>) -> bool { false }
    fn on_key(&mut self, _code: winit::keyboard::KeyCode, _pressed: bool, _repeat: bool, _shift: bool, _alt: bool, _scene: &mut crate::scene::Scene, _play: Option<&mut crate::window::Play>) -> bool { false }
    fn on_mouse_button(&mut self, _btn: winit::event::MouseButton, _pressed: bool, _looking: bool, _scene: &mut crate::scene::Scene, _play: Option<&mut crate::window::Play>) -> bool { false }
    fn on_mouse_move(&mut self, _x: f32, _y: f32, _size: (u32, u32)) {}
    fn pre_play_frame(&mut self, ctx: &mut CombatFrameInput<'_>) -> glam::Vec2 { ctx.move_input }
    fn post_play_frame(&mut self, _ctx: &mut CombatFrameInput<'_>, _pad: Option<&mut (dyn crate::gamepad::Pad + 'static)>) -> Option<String> { None }
    fn drain_sim_commands(&mut self) -> Vec<CombatSimCommand> { Vec::new() }
    fn active_companion_overrides(&self) -> Vec<(u32, glam::Vec3, f32)> { Vec::new() }
    fn active_buff_counts_by_actor(&self) -> Vec<(u32, u8)> { Vec::new() }
    fn sync_globals(&mut self, _globals: &mut tsl_nwscript::commands::globals::Image, _load: bool) {}
    fn globals_dirty(&self) -> bool { false }
    fn on_module_loaded(&mut self, _scene: &mut crate::scene::Scene, _play: &mut crate::window::Play) {}
    fn prewarm_gpu(&mut self, _device: &wgpu::Device, _queue: &wgpu::Queue, _format: wgpu::TextureFormat) {}
    fn draw(&mut self, _device: &wgpu::Device, _queue: &wgpu::Queue, _target: &wgpu::TextureView, _format: wgpu::TextureFormat, _size: (u32, u32), _gamma: f32, _camera: &crate::camera::Camera) {}
}

// --- 2. engine/render/src/ext/ui_overlay.rs (Tier 1, PR-SCL v1.0) ---
// Decouples Factions tab, BG3 Combat Ledger, Combo Builder, Ship Selector, Damage Numbers, and Co-op UI.
pub trait UiOverlayExtension {
    fn id(&self) -> &'static str;
    fn wants_input_capture(&self) -> bool { false }
    fn suppress_vanilla_hud(&self) -> bool { false }
    fn on_key(&mut self, _code: winit::keyboard::KeyCode, _pressed: bool) -> bool { false }
    fn on_pad(&mut self, _frame: &crate::gamepad::PadFrame) -> bool { false }
    fn on_mouse_move(&mut self, _x: f32, _y: f32, _size: (u32, u32)) {}
    fn on_mouse_button(&mut self, _btn: winit::event::MouseButton, _pressed: bool) -> bool { false }
    fn step(&mut self, _dt: f32, _server: Option<&tsl_sim::server::Server>, _scene: &mut crate::scene::Scene) {}
    fn draw(&mut self, _device: &wgpu::Device, _queue: &wgpu::Queue, _target: &wgpu::TextureView, _format: wgpu::TextureFormat, _size: (u32, u32), _gamma: f32, _camera: &crate::camera::Camera) {}
}

// --- 3. engine/render/src/ext/env_asset.rs (Tier 1, PR-SCL v1.0) ---
// Decouples pack/ PBR GLB overrides, planetary sky domes, lighting TOMLs, and room replacements.
pub struct EnvModelOverride {
    pub path: std::path::PathBuf,
    pub strip_collision: bool,
}

pub trait EnvAssetExtension {
    fn resolve_model_override(&self, _module: &str, _resref: &str, _is_character: bool) -> Option<EnvModelOverride> { None }
    fn resolve_sky_dome_texture(&self, _module: &str) -> Option<std::path::PathBuf> { None }
    fn apply_area_lighting(&self, _module: &str, _area: &mut crate::area::Area) {}
    fn apply_room_replacements(&self, _module: &str, _scene: &mut crate::scene::Scene) {}
    fn resolve_texture_upgrade(&self, _resref: &str) -> Option<std::path::PathBuf> { None }
    fn on_area_loaded(&mut self, _module: &str, _scene: &mut crate::scene::Scene) {}
}

// --- 4. engine/render/src/ext/hot_reload.rs (Tier 1, PR-SCL v1.0) ---
// Minimal host lifecycle hook; sentinel file protocol & deployer live in Tier 2 `pr-hot-reload`.
pub enum HotReloadPollAction {
    Continue,
    FlushAndSave { slot_folder: String, slot_number: u32, slot_name: String },
    ExitCleanly,
}

pub trait HotReloadHook {
    fn poll(&mut self, _can_save_now: Result<(), &'static str>) -> HotReloadPollAction { HotReloadPollAction::Continue }
    fn on_save_written(&mut self, _save_dir: &std::path::Path) -> Result<(), String> { Ok(()) }
    fn on_save_failed(&mut self, _reason: &str) {}
}

// --- 5. engine/sim/src/ext.rs (Tier 1, PR-SCL v1.0) ---
// Decouples ALL 33 Tier-3 campaign expansion modules (90,321 LOC) across the 16 Tier-1 sim hook sites.
pub trait SimExtension {
    fn on_area_loaded(&mut self, _server: &mut crate::server::Server, _module: &str) {}
    fn patch_dialogue(&self, _resref: &str, _dlg: &mut tsl_formats::gff::Struct, _server: &crate::server::Server) {}
    fn dispatch_custom_script(&mut self, _script: &str, _caller: tsl_world::ObjectId, _server: &mut crate::server::Server) -> Option<i32> { None }
    fn on_save_loaded(&mut self, _server: &mut crate::server::Server) {}
    fn on_before_save(&mut self, _server: &mut crate::server::Server) {}
    fn on_module_transition_intercept(&mut self, _dest: &mut crate::transition::Destination, _server: &crate::server::Server) {}
    fn filter_kill_xp(&self, _victim: tsl_world::ObjectId, _base_xp: i32, _server: &crate::server::Server) -> i32 { _base_xp }
    fn resolve_party_ai_default(&self, _creature: &tsl_world::Creature, _explicit_override: bool) -> Option<u8> { None }
    fn extra_prestige_classes(&self, _creature: &tsl_world::Creature, _globals: &tsl_nwscript::commands::globals::Image) -> Vec<u8> { Vec::new() }
}
```

---

### 3.3 Tier 2 -- Private Reusable Next-Gen Engine Foundation (`All Rights Reserved`, Private Repo)

Every Tier 2 crate MUST be **100% game-agnostic**: zero `tsl-*` crate dependencies, zero KOTOR II ResRefs, zero `GLOBALVARS.res` / `PR_*` key strings, zero `"s_female02"` bone names, and zero `swkotor2.ini` / `SAVEGAME.sav` assumptions. The table below documents each crate's exact scope AND every live leak discovered by our forensic audit on `main @ 138e22a` that MUST remain behind an adapter trait in Tier 3.

| Tier 2 Crate (`pr-*`) | Live Source Modules (`main @ 138e22a`) | Est. Extracted LOC | Allowed External Deps | Public Reusable API Surface | Forensic Leak Audit (MUST Stay Behind Adapter Traits in Tier 3!) |
| :--- | :--- | -: | :--- | :--- | :--- |
| **`pr-action-combat-core`** | `redeemed_playtest/{melee_hit,blaster,enemy_ai,camera}`, `redeemed_classes/combat_math`, `redeemed_gunfu.rs` (`4,027` L), `hivemind_ai.rs` (`2,327` L), `combo_hitbox_preview.rs` (`3,215` L), `perf_telemetry.rs` (`2,345` L) | ~18,500 | `glam`, `bytemuck` | 5-substep swept-segment vs hurt-capsule solver (`HitZone`, `HurtCapsule`, `swept_segment_vs_capsules`), `PlayerPostureState`, `BossCcDiminishingReturns`, 360-evade & obstacle/OBB clamping, `EnemyEncounterMemory` adaptation FSM, blaster heat/vent/scope FSM, networked squad hivemind coordinator, lock-on standoff camera, zero-alloc frame & JSONL session telemetry | **Leaks flagged:** `redeemed_playtest.rs` has `294` KOTOR literals (`"gui_actuse"`, `"ii_drdrepeqp_001"`, `"PR_UND_PRESTIGE"`, `"n_hk50"`) + 9 `tsl_*` crates; `hivemind_ai.rs` has `23` droid template literals (`"c_drdmine"`, `"c_drdmkone"`, `"c_drdmktwo"`) + `tsl_rules`; `combo_hitbox_preview.rs` has `11` `PR_STYLE_*`/`PR_UFC_*` literals + `tsl_formats`/`tsl_nwscript`; `perf_telemetry.rs` has `24` `"101per"`/`"plc_*"` test fixtures; `redeemed_gunfu.rs` has `1` `tsl_formats` ref. **Fix:** Parameterize archetype IDs, style IDs, and telemetry tags as opaque `u32`/`&str` tokens; move KOTOR II tables to Tier 3. |
| **`pr-anim-ik-cloth`** | `engine/anim/src/{graph,cloth,ik,fluidity,hitstop,hit_window,root_motion,mask,pose,combo,event}.rs` (`~16,800` L) + `anim_runtime.rs` (`1,041` L) | ~16,800 | `glam`, `toml_edit` | 5-layer masked `PoseGraph` with inertialization & rest-pose crossfades, `BoneMask`, `RobeClothSim` (verlet/collider cape & robe physics), `HumanFluidityLayer` (lean/bank/pelvic sway springs), `TwoHandHiltLockIK`, `ExtendedRigSolver`, `HandGripPoseSolver`, `HitstopCoordinator`, `HitCursor`, `RootMotionExtractor`, `WalkmeshClamp` trait (`TriWalkmeshClamp`), generic `ComboFsm` | **Leaks flagged:** `tsl-anim` currently has **48 `tsl_formats` refs** and **40 `"s_female02"` / `"s_male02"` / `"p_visasbb"` literals** across `cloth.rs`, `combo.rs`, `graph.rs`, `ik.rs`, `mask.rs`, `pose.rs`, `root_motion.rs`, `event.rs`, plus `tsl-render` (3) and `tsl-world` (1) refs in tests; `anim_runtime.rs` has `tsl_walkmesh` (11), `tsl_formats` (3), and 5 `"s_female02"` literals. **Fix:** Introduce `pub trait SkeletonLayout` + `pub trait AnimClipSource` + `BoneRoleMap` struct in `pr-anim-ik-cloth`; isolate `tsl_formats::mdl::Model`, `TwoDaPatch`, `LightsaberForm`, and `s_female02` bone maps in Tier 3 `pr-redemption-anim`. |
| **`pr-radial-ui`** | `gamepad.rs` (`559` L), `force_wheel.rs` (`4,425` L), `gui_combo_builder.rs` (`3,291` L), `faction_reputation.rs` (`3,009` L), `gui_combat_ledger.rs` (`1,749` L), `controls_menu` core | ~11,200 | `bytemuck`, `gilrs` (optional) | `Pad` trait + `PadFrame`, hold-to-open slow-mo radial wheel FSM with zero-flash tap grace & release-suppression latch (`mask_pad_frame`), virtual-canvas chamfered quad/icon/text emitter (`WheelVertex`), slot-grid combo builder widget, faction reputation graph solver, breakdown combat ledger table, remappable input config | **Leaks flagged:** `gamepad.rs` is ALREADY **0 leaks** (`0 tsl_*`, `0` KOTOR literals -- ready for immediate extraction!); `force_wheel.rs` has **102 KOTOR literals** (`"PR_FW_LOADOUT"`, `"gui_open"`, `"gui_close"`, `"ip_*"`, `spells.2da` IDs) + `tsl_world`/`tsl_nwscript`/`tsl_resman`/`tsl_formats`; `gui_combo_builder.rs` has `29` literals (`"gui_click"`, `"PR_CMB_U0..2"`) + `tsl_nwscript`; `faction_reputation.rs` has `26` `PR_REP_*`/`PR_UNDIVIDED_PTS` literals + `tsl_sim`; `gui_combat_ledger.rs` imports `tsl_rules`/`tsl_sim`/`tsl_world`/`tsl_gui`. **Fix:** Genericize wheel entries (`RadialEntryId(u32)`), SFX callbacks (`FnMut(UiSfxKind)`), persistence codecs (`to_ascii`/`from_ascii`), and combat ledger rows; bind `PR_*` globals & `spells.2da`/`classes.2da` in Tier 3 `pr-redemption-ui`. |
| **`pr-damage-numbers`** | `damage_numbers.rs::core` (`~1,250` L of `1,979` L) | ~1,250 | `bytemuck`, `glam` | Bounded `DamageNumberPool` (`MAX_FLOATING_NUMBERS`), ease-out rise/pop/fade animation curves, deterministic 8-lane radial anti-stacking, 3D-to-2D viewport projection with behind-camera & frustum culling, 2D quad vertex emission (`DamageNumberVertex`) | **Leaks flagged:** **`damage_numbers::core` ALREADY has ZERO `tsl_*` deps and ZERO KOTOR literals** (pre-architected per Entries #107/#114!). Only `damage_numbers::kotor_adapter` references `tsl_net` (3), `tsl_world` (2), `tsl_audio` (2), `tsl_formats` (1). **Fastest Stage-3 extraction (~1-hour move)!** |
| **`pr-hot-reload`** | `hot_reload.rs` (`755` L) + `tools/hot_reload_deploy.ps1` (`332` L) | ~750 | None (`std` only!) | Atomic sentinel protocol (`REQUEST_FILE`/`READY_FILE`), poll/retry/defer state machine (`HotReloadCoordinator`), JSON receipt codec (`ReadyPayload`), generic `SnapshotVerifier` trait, zero-force-kill deployer script parameterized by exe/process/sentinel names | **Leaks flagged:** `hot_reload.rs` has **0 `tsl_*` crate deps**, but embeds **7 KOTOR literals** (`"SAVEGAME.sav"`, `"savenfo.res"`, `"PR_HOTRELOAD"`, `HOT_RELOAD_SLOT_NUMBER = 99`). **Fix:** Move `SAVEGAME.sav`/`savenfo.res` verification into a `SnapshotVerifier` trait callback and parameterize sentinel/slot names via `HotReloadConfig`. |
| **`pr-flight-racing-sim`** | `space_combat/{flight,ai,weapons,hud}` + `phase_d_arcade.rs` (`10,348` L) + `swoop_driveby.rs` (`6,362` L) + `player_speeder.rs` (`5,437` L) | ~22,500 | `glam` | 6-DOF quaternion starfighter flight physics, FA-off inertial drift, high-G/PSM, RCS puffs, PN homing missiles, 4-quadrant directional shields, swiveling turrets, 3-level tactical radar, 60 FPS spline hover-racing with slipstream drafting & 3-tier hyper-drift, ground-skimming hovercraft controller & drive-by AI | **Leaks flagged:** `space_combat.rs` has `tsl_audio` (8), `tsl_sim` (5), `tsl_resman` (3), `"plc_spchunk1..4"`; `phase_d_arcade.rs` has `tsl_sim` (22), `tsl_audio` (19), `tsl_formats` (17), `tsl_resman` (3), `"chitin.key"`, `"plc_swpbike1..2"`, `"swkotor2.ini"`; `swoop_driveby.rs` has `tsl_walkmesh` (28), `tsl_rules` (6), `"p_baodur"`; `player_speeder.rs` has `tsl_walkmesh` (24), `tsl_sim` (6), `"p_exile"`, `"PR_TEL_SPEEDER_ST/FL"`, `"gui_actuse"`. **Fix:** Replace `tsl_walkmesh` queries with a `GroundHeightSampler` trait, `tsl_audio` with an `AudioEventSink` trait, and `tsl_sim` state sync with opaque `VehicleOutcome` structs. |
| **`pr-coop-net`** | `engine/lobby/` (`tsl-lobby`, `1,169` L) + `coop_net.rs` (`1,392` L) + `engine/session/src/coop.rs` (`1,282` L) + generic host/guest transport from `coop.rs` (`2,288` L) | ~4,800 | None (`std` only!) | Standalone public master lobby HTTP/JSON directory server (`redemption-lobby`), LAN/VPN UDP discovery beacons (`PRCB`/`PRCQ`), UPnP IGD SSDP+SOAP automatic port mapping, password-gated lobby browser model, binary framing & hot-join state-transfer transport | **Leaks flagged:** `tsl-lobby` is ALREADY **0 leaks** (`0 tsl_*`, `0` KOTOR literals, `0` external deps -- ready for immediate extraction!); `coop_net.rs` has `tsl_session` (1) and `"003ebo"` (2 in tests); `session/src/coop.rs` has `tsl_net` (2) and 7 KOTOR literals (`"SAVEGAME.sav"`, `"savenfo.res"`, `"n_darkjedi"`); `coop.rs` has `tsl_nwscript` (15), `tsl_sim` (7), `tsl_world` (4), `"chitin.key"`. **Fix:** Carry world-snapshot blobs as opaque `Vec<u8>` payloads in `pr-coop-net`; keep GFF/save/party serialization in Tier 3 `pr-redemption-ui` (`coop_adapter`). |

---

### 3.4 Tier 3 -- Private Project Redemption Enhancements & `pack/` (`All Rights Reserved`, Private Repo)

#### Tier 3 Crate & Asset Inventory
| Tier 3 Crate / Asset Bundle | Live Source Scope (`main @ 138e22a`) | Live LOC / Size | Contents & Responsibilities |
| :--- | :--- | -: | :--- |
| **`pr-redemption-anim`** | `engine/anim/src/{manifest,catalog,twoda_patch,stance,bin/anim_interpret}.rs` + `s_female02` MDL adapters | ~8,000 LOC | Odyssey `MDL`/`MDX` clip-pack mounting (`redeemed_anim.toml`), safe `1800..=9999` `TwoDaPatch` delta engine, `s_female02`/`s_male02` bone-role tables, 7 Lightsaber Forms (`0x102..=0x108`), Teras Kasi unarmed catalog, `anim_interpret` 60 Hz QA CLI |
| **`pr-redemption-combat`** | `redeemed_playtest/` (adapters), `redeemed_classes/` (KOTOR classes/3-layer forms/presets), `redeemed_hud.rs` (`9,938` L), `redeemed_gunfu` adapter, `damage_numbers::kotor_adapter`, `telos_merc_ai.rs` (`7,521` L), `telos_tank_boss.rs` (`4,491` L), `telos_base_deathtrap.rs` (`2,814` L), `telos_runtime.rs` (`2,880` L), `peragus_hazards.rs` (`1,584` L) | ~88,000 LOC | Redeemed Action Combat `CombatExtension` impl, 3-Layer Form Stacking, Custom Combo Builder adapter, Force Wheel `PR_FW_LOADOUT` adapter, Peragus/Telos superbosses & hazards, `RedeemedUiRenderer` |
| **`pr-redemption-campaign`** | 33 `engine/sim/src/*.rs` expansion modules (`phase_{a,b,c,d}`, `undivided`, `undivided_prestige`, `cycles_echoes`, `torment_philosophy`, `telos_palindrome`, `companion_cycles`, `dual_companions`, `cut_the_threads`, `faction_bridge`, `citadel_{orbital,hangar_shop,offgrid_rooms}`, `telos_{tsf_dispatch,ambush,surface_politics}`, `midgame_factions`, `{dantooine,onderon}_politics`, `korriban_echoes`, `onderon_diplomat`, `ithorian_attack`, `polar_vision`, `planetary_whispers`, `resonance_cascades`, `kreia_telepathy`, `alignment_choices`, `early_wisint_checks`, `oppose_force`, `swoop_bench`) + `playsim/extensions.rs` + `telos_tank_golem_narrative.rs` (`4,877` L) + `malachor_bridge.rs` (`6,108` L) | ~101,900 LOC | Full `SimExtension` impl covering Undivided path & Prestige Classes, Cycles & Sith Emperor postgame, Chiasmic Ring narrative, Dynamic Living Swoop Leaderboards, `207tel` Fight Dojo & Party Relay, Cut the Threads / TSF Embargo, Galactic Faction Reputation & planetary politics |
| **`pr-redemption-space`** | `space_combat/{mod,missions,render}` + `space_models.rs` (`4,408` L) + `space_boarding.rs` (`4,878` L) + `space_quests.rs` (`2,676` L) + `space_voice.rs` (`596` L) + `citadel_flight.rs` (`3,337` L) + `gui_ship_selector.rs` (`4,259` L) + `gui_swoop_upgrade.rs` (`478` L) + Podracer Swoop / Surface Speeder KOTOR adapters | ~31,500 LOC | 9-Mission Starfighter Space Combat, Ebon Hawk cockpit & turrets, Module 074 Hangar Ship Selector, 3D orbital boarding, Podracer Swoop career, Telos Surface Utility Speeder & Swoop Drive-By |
| **`pr-redemption-env`** | `env_overhaul.rs` (`2,465` L), `redeemed_glb.rs` (`9,583` L), `texture_upgrade.rs` (`3,115` L), `planetary_lighting.rs` (`848` L), `sun_shadow.rs` (`548` L), `weapon_overhaul.rs` (`645` L), `nar_shaddaa{,_env}.rs` (`3,759` L), `peragus_atmosphere.rs` (`1,042` L), `telos_ascent_skybox.rs` (`1,006` L), `telos_surface.rs` (`2,338` L), `polar_{academy,snow}.rs` (`2,752` L), `restoration_shields.rs` (`1,685` L), `{dxun_onderon,dantooine_korriban,malachor_emperor}_env.rs` (`2,423` L), `echo_map.rs` (`3,317` L) | ~35,500 LOC | Full `EnvAssetExtension` impl: PBR `.glb` environment/NPC/weapon overrides, per-planet panoramic sky domes, planetary lighting TOML, room submesh replacements, Echo Map |
| **`pr-redemption-ui`** | `gui_factions.rs` (`1,249` L), `gui_combat_ledger.rs` (`1,749` L), `gui_combo_builder` adapter, `coop_menu.rs` (`1,276` L), `coop` KOTOR save/party adapter, `updater.rs` (`1,422` L), `audit_{dialogues,world}.rs` (`3,381` L) | ~10,500 LOC | `UiOverlayExtension` impls for Pause Factions tab, BG3 Combat Ledger, Custom Combo Builder, Co-op Server Browser & guest CharGen, SHA-256 auto-updater |
| **`pack/`** (Clean-Room Assets) | `pack/models/*.glb` (`74` files, `397.29 MB`), `pack/override/*.{wav,lip}` (`187` WAV + `187` LIP, `260.10 MB`), `pack/textures/*` (`51` files, `60.91 MB`), `pack/ui/*` (`14` files, `2.23 MB`), `pack/env_models.toml` + `pack/lighting/planetary_lighting.toml` (`0.09 MB`) | **515 files (`720.62 MB`)** | 100% original clean-room PBR 3D models, bespoke Orpheus-3B AI voice acting + `LIP V1.0` sync, custom sky domes, icons, lighting, and animation packs |

#### Exact Cargo Workspace & Feature Bridge (Public Repo vs. Official `redemption.exe`)

> **Critical Cargo Engineering Constraint:** Cargo resolves `[dependencies]` metadata for ALL optional path dependencies in a manifest even when a feature is disabled. Therefore, the public repository's `engine/render/Cargo.toml` MUST **NEVER** declare `pr-redemption-* = { path = "...", optional = true }` pointing at private repos, or `cargo build` in a public clone will fail immediately with `failed to read Cargo.toml`!

**Locked Cargo Bridge Pattern (Public Core + Private Composition-Root Overlay):**

1. **Public Repo (`project-redemption`, `PR-SCL v1.0`):**
   - `engine/Cargo.toml` lists ONLY Tier 1 crates.
   - `engine/render/Cargo.toml` exposes `tsl-render` as a library (`src/lib.rs`) exporting `Viewer`, `Overlay`, `PlayUi`, `PlaySim`, `run_with_extensions(...)`, and the 4 public traits (`CombatExtension`, `UiOverlayExtension`, `EnvAssetExtension`, `HotReloadHook`), plus its default Classic binary (`[[bin]] name = "redemption"` constructing `Viewer` with `Noop*` extensions).
   - Feature flag `[features] default = ["pad"]` has **zero** private crate references.
2. **Private Umbrella Workspace (`project-redemption-private/Cargo.toml`, `All Rights Reserved`):**
   - Mounts the public repo cleanly at `core/` (via git submodule or pinned sibling checkout), Tier 2 foundation crates at `foundation/pr-*`, and Tier 3 crates at `enhancements/pr-redemption-*`.
   - Defines a thin private composition-root binary crate **`app/redemption-official/Cargo.toml`** (`[[bin]] name = "redemption"`, `license-file = "../../LICENSE-PROPRIETARY"`):

```toml
# project-redemption-private/app/redemption-official/Cargo.toml (Private Repo ONLY)
[package]
name = "redemption-official"
version = "0.1.0"
edition = "2024"
license-file = "../../LICENSE-PROPRIETARY"
publish = false

[[bin]]
name = "redemption"
path = "src/main.rs"

[dependencies]
tsl-render = { path = "../../core/engine/render" }
tsl-sim = { path = "../../core/engine/sim" }
pr-hot-reload = { path = "../../foundation/pr-hot-reload", optional = true }
pr-redemption-combat = { path = "../../enhancements/pr-redemption-combat", optional = true }
pr-redemption-campaign = { path = "../../enhancements/pr-redemption-campaign", optional = true }
pr-redemption-space = { path = "../../enhancements/pr-redemption-space", optional = true }
pr-redemption-env = { path = "../../enhancements/pr-redemption-env", optional = true }
pr-redemption-ui = { path = "../../enhancements/pr-redemption-ui", optional = true }

[features]
default = []
redemption-enhancements = [
    "dep:pr-hot-reload",
    "dep:pr-redemption-combat",
    "dep:pr-redemption-campaign",
    "dep:pr-redemption-space",
    "dep:pr-redemption-env",
    "dep:pr-redemption-ui",
]
```

3. **Official Release Build Command (Private Release CI & Sole Release Master):**
   - Public Classic KOTOR II build (zero private crates):
     `cargo build --manifest-path core/engine/Cargo.toml --release -p tsl-render --bin redemption -p tsl-cli --bin redemption-cli`
   - Official full Project Redemption release build (Tier 1 + Tier 2 + Tier 3 + `pack/`):
     `cargo build --manifest-path Cargo.toml --release -p redemption-official --features redemption-enhancements --bin redemption`
   - Inside `redemption-official/src/main.rs`, `#[cfg(feature = "redemption-enhancements")]` instantiates and injects the Tier 3 extension bundle (`CombatExtension`, `Vec<Box<dyn UiOverlayExtension>>`, `EnvAssetExtension`, `HotReloadHook`, `SimExtension`) into `tsl_render::run_with_extensions(...)`. When `--no-redeemed` is passed at runtime or `--features redemption-enhancements` is omitted at compile time, `Noop*` implementations run strict Classic KOTOR II bit-identically.

---

## 4. Compile-Time & Build-Contention Payoff Plan

### 4.1 Root Causes of Current Build Latency & Contention (`main @ 138e22a`)

1. **Single-Crate Codegen Bottleneck (`tsl-render` = `532,148` LOC):** Rust's incremental compilation granularity is the **crate**. Editing 1 line in `damage_numbers.rs` (`1,979` L), `force_wheel.rs` (`4,425` L), or `space_combat.rs` (`18,364` L) forces `rustc` to re-check, borrow-check, and re-link the entire `lib` (`302K` L) AND `bin` (`200K` L) targets of `tsl-render` (including `wgpu`/`winit` monomorphizations).
2. **`tsl-sim` Monolith Recompilation (`177,920` LOC):** Editing 1 dialogue line in `dantooine_politics.rs` forces recompiling the entire `178K`-LOC `tsl-sim` crate AND re-linking `tsl-render` (`532K` L) for any integration test.
3. **Dev-Dependency Inversion (`tsl-minigame` -> `tsl-render`):** Running `cargo test -p tsl-minigame` currently pulls in all 22 dependencies of `tsl-render` plus `wgpu`/`winit`.
4. **Cross-Swarm `CARGO_TARGET_DIR` Lock Serialization:** Under Rule 11 (`C:` disk hygiene), multiple sibling swarms share `C:\Users\Jack\project-redemption\engine\target` (or per-swarm scratch targets). Whenever two parallel workers touch files inside `tsl-render`, `cargo` blocks on `.cargo-lock` and invalidates each other's incremental `tsl-render` fingerprints, causing cascading full-crate rebuilds.

### 4.2 Quantified Payoff Across Stage 1 vs. Stage 3

| Engineering Metric | Baseline (`main @ 138e22a`) | After Stage 1 (Submodule Splits) | After Stage 3 (3-Tier Crate Extraction) | Primary Driver |
| :--- | :--- | :--- | :--- | :--- |
| Largest single `.rs` file | `60,178` LOC (`redeemed_playtest.rs`) | `<= 7,100` LOC (prod) / `<= 3,500` L (tests) | `<= 5,500` LOC | 6 monolith directory splits |
| `tsl-render` crate LOC | `532,148` LOC (`52.3%` of workspace) | `532,148` LOC (same crate boundary) | **`~289,760` LOC (`-45.5%`)** | Tier 2 + Tier 3 crate extraction |
| `tsl-sim` crate LOC | `177,920` LOC (`17.5%` of workspace) | `177,920` LOC | **`87,599` LOC (`-50.8%`)** | 33 expansion modules -> `pr-redemption-campaign` |
| Hot-loop unit test target (`damage_numbers` / `hot_reload` / `radial_ui` / `anim_ik_cloth`) | Rebuilds `tsl-render` (`302K`-`532K` LOC + `wgpu`/`winit`) | Rebuilds `tsl-render` (`--bin` or `--lib`) | **Rebuilds `0.75K`-`16.8K` LOC leaf crate (`0` `wgpu`/`winit`!)** | Independent Tier 2 crates (`5x-15x` faster edit-test loop) |
| `cargo test -p tsl-minigame` transitive compile footprint | `tsl-minigame` + full `tsl-render` (`> 650K` LOC) | Same until Stage 3 | **`tsl-minigame` + `world`/`nwscript` (`~75K` LOC, `-88%`)** | Severing `tsl-minigame` -> `tsl-render` dev-dep |
| Parallel merge conflicts across 4 swarms | High on `redeemed_playtest.rs`, `play_ui.rs`, `playsim.rs`, `window.rs` | **Near-zero** (domain-isolated submodules) | **Zero across Tier 1 / Tier 2 / Tier 3 crates** | Disjoint module & crate ownership |
| `CARGO_TARGET_DIR` contention across sibling swarms | High (every Lane A/B/C/80bf edit invalidates `tsl-render` or `tsl-sim`) | Reduced via targeted test filters | **Minimized:** Tier 2/3 unit tests compile independent rlibs; Rustc parallelizes leaf crates across `-j 8` | Fine-grained crate DAG + optional `sccache` wrapper |

### 4.3 Parallel-Swarm Build Hygiene Protocol (Rule 11 Compatible)
- **Disjoint Crate Testing:** After Stage 3, workers modifying `pr-damage-numbers`, `pr-hot-reload`, `pr-radial-ui`, `pr-anim-ik-cloth`, `pr-action-combat-core`, `pr-flight-racing-sim`, `pr-coop-net`, or `pr-redemption-campaign` run `cargo test -p <crate>` **without compiling `tsl-render` or `redemption-official`**, reserving full binary link checks strictly for final integration & `@qa-critic` gates.
- **Target Isolation Without Disk Bloat:** Continue forbidding per-worktree `engine/target` directories (`WORKTREE_TARGET_EXISTS=False`, Rule 11). Each active swarm uses either one shared swarm-level scratch `CARGO_TARGET_DIR` (pruned immediately on wave retirement) or `RUSTC_WRAPPER=sccache` over small per-lane target dirs so compiled third-party deps (`wgpu`, `winit`, `symphonia`) are cached once on disk with zero `.cargo-lock` stalls.

---

## 5. Legal & Repository Split Execution Checklist (Entry #114)

> **MANDATORY LEGAL REVIEW NOTICE (NOT LEGAL ADVICE):** This checklist captures engineering and governance mechanics directed by Entry #114. **BEFORE publishing the split repositories, adopting `CLA.md`, introducing `LICENSE-PROPRIETARY`, or distributing official `redemption.exe` binaries that link `PR-SCL v1.0` Tier 1 crates with `All Rights Reserved` Tier 2/3 crates and `MPL-2.0` (`symphonia`) dependencies, Jack MUST have an independent intellectual-property / software-licensing attorney review:**
> 1. Sole-author dual-licensing & proprietary-linking language across `LICENSE-PR-SCL`, `LICENSE-PROPRIETARY`, `CLA.md`, `LEGAL.md`, and `CONTRIBUTING.md`;
> 2. Interaction between `PR-SCL v1.0` Section 5 (strong copyleft), Section 8.2 (`MPL-2.0` Sec. 3.3 Larger Work compatibility for `symphonia`), and official combined binaries distributed by the sole copyright holder;
> 3. Enforceability of `PR-SCL v1.0` Section 1 (anti-regulatory-capture exclusion and TDM opt-out) across target jurisdictions; and
> 4. Interoperability/provenance posture and trademark non-endorsement notices in `LEGAL.md`.

### 5.1 Copyright Ownership & Historical Commit Boundary
- [ ] **Confirm Sole Authorship Snapshot Prior to Split:** Re-run `git shortlog -sn --all` immediately before the Wave 7.5 cutover commit (verified at `main @ 138e22a`: `487 NET_MASTER`, `3 Jack Thomas Mann, Jr.` across `--all`; `429 + 3` on `HEAD` -- 100% sole author, zero third-party commits).
- [ ] **Document Historical Commit Non-Revocation:** Record clearly in `LEGAL.md` and release notes that historical commits published publicly prior to the Wave 7.5 split remain licensed under `PR-SCL v1.0` at those exact historical SHAs for compliant Authorized Licensees who already received them; the 3-tier boundary governs Wave 7.5+ forward development, newly extracted Tier 2/3 crates, and future official releases.
- [ ] **Freeze External PR Merges Until Checklist Item 5.3 Completes:** Maintain a strict hard lock rejecting/pausing any external contributor PRs into the public repository until `CLA.md` and updated `CONTRIBUTING.md` / `LEGAL.md` are live and attorney-reviewed.

### 5.2 Per-Crate `license-file` & SPDX Header Hygiene
- [ ] **Split Root License Files (Remove Single Workspace-Wide Assumption Across Mixed Trees):**
  - Public Tier 1 repo root: keep `LICENSE` (and alias/name `LICENSE-PR-SCL` verbatim with `PR-SCL v1.0` including Section 1 intact). Set `[workspace.package] license-file = "../LICENSE-PR-SCL"` (or `"../LICENSE"`) in public `engine/Cargo.toml` and `license-file.workspace = true` in every Tier 1 crate `Cargo.toml`.
  - Private Tier 2 repo (`pr-engine-foundation`) & Private Tier 3 repo (`project-redemption-enhancements`): place `LICENSE-PROPRIETARY` (`All Rights Reserved`) at repo root and explicitly declare `license-file = "../../LICENSE-PROPRIETARY"` (and `publish = false`) in EVERY Tier 2 and Tier 3 crate `Cargo.toml` -- **never** inherit `license-file.workspace = true` from a mixed-license umbrella workspace.
- [ ] **Apply Deterministic Pure-ASCII SPDX / Copyright Headers Across All Split Files:**
  - Tier 1 (`PR-SCL v1.0`) source files:
    ```rust
    // Copyright (c) 2026-2027 Project Redemption Contributors
    // SPDX-License-Identifier: LicenseRef-PR-SCL-1.0-or-later
    ```
  - Tier 2 & Tier 3 (`All Rights Reserved`) source files:
    ```rust
    // Copyright (c) 2026-2027 Jack Thomas Mann, Jr. All Rights Reserved.
    // SPDX-License-Identifier: LicenseRef-Proprietary
    ```
- [ ] **Verify Third-Party Crate Notice Compliance:** Generate and ship a `THIRD_PARTY_NOTICES.txt` (via `cargo-about` or automated `Cargo.lock` audit) in BOTH public Classic releases and official `redemption.exe` releases, explicitly fulfilling upstream attribution and `MPL-2.0` Sec. 3.3 source-availability notices for unmodified `symphonia` crates (`tsl-audio`).

### 5.3 Mandatory Pre-External-PR Contributor Safeguards (`CLA.md`, `CONTRIBUTING.md`, `LEGAL.md`)
- [ ] **Author & Attorney-Review `CLA.md` (Public Repo Root):** Require every external contributor to execute a Contributor License Agreement (outbound `PR-SCL v1.0 or later` + inbound perpetual, irrevocable, worldwide copyright & patent license to Jack Thomas Mann, Jr. / Project Redemption maintainer permitting dual-licensing and linking with proprietary Tier 2/3 components in official releases, while keeping `PR-SCL v1.0` Section 1 anti-regulatory-capture compliance mandatory).
- [ ] **Update `CONTRIBUTING.md` (Public Repo Root):** Replace DCO-only sign-off instructions with DCO 1.1 + mandatory `CLA.md` acceptance workflow (e.g., automated CLA bot check on PRs), explicit notice that official `redemption.exe` releases link `PR-SCL v1.0` Tier 1 crates with proprietary Tier 2/3 enhancements, and retain Rules 1-6 (no retail game assets, no leaks, read-in-place, no Excluded Entities/Systems, AI disclosure).
- [ ] **Update `LEGAL.md` (Public Repo Root):** Add a clear "Open-Core 3-Tier Architecture & Official Binary Notice" subsection explaining:
  1. What is in the public `PR-SCL v1.0` repository (strict standalone Classic KOTOR II core + public extension traits);
  2. What is proprietary (`All Rights Reserved`) in private repositories (reusable next-gen engine crates + Project Redemption enhancements + clean-room `pack/`);
  3. How the sole copyright holder (and CLA-covered contributions) authorize linking Tier 1 + Tier 2/3 for official `redemption.exe` releases without impairing community rights to build and modify Tier 1 under `PR-SCL v1.0`; and
  4. Preserved Section 1 anti-regulatory-capture prohibition verbatim.

### 5.4 Git Repository Split & Private Workspace Overlay Workflow
- [ ] **Create 3 Repositories with Clean Visibility & Branch Protection:**
  1. `project-redemption` (**Public**, `PR-SCL v1.0`): `engine/` (Tier 1 crates only), `docs/` (Tier 1 core architecture & public guides), `tools/qa/` (public gates), `LICENSE`, `LEGAL.md`, `CONTRIBUTING.md`, `CLA.md`, `CREDITS.md`, `README.md`, public `.github/workflows/{ci,release}.yml` (builds & tests standalone Classic KOTOR II with ZERO `pack/` or Tier 2/3 references).
  2. `pr-engine-foundation` (**Private**, `All Rights Reserved`): `crates/pr-{action-combat-core,anim-ik-cloth,radial-ui,damage-numbers,hot-reload,flight-racing-sim,coop-net}/`, `LICENSE-PROPRIETARY`, private CI running `cargo test --workspace` proving **zero `tsl-*` dependencies**.
  3. `project-redemption-enhancements` (**Private**, `All Rights Reserved`): `core/` (git submodule pinned to public `project-redemption`), `foundation/` (git submodule pinned to `pr-engine-foundation`), `enhancements/pr-redemption-{anim,combat,campaign,space,env,ui}/`, `app/redemption-official/`, `pack/` (LFS or tracked private asset pack), `tools/assets/` (Blender/Orpheus-3B pipelines), `tools/hot_reload_deploy.ps1`, `LICENSE-PROPRIETARY`, and private release workflow building official `redemption.exe` + `redemption-cli.exe` + `redemption-lobby.exe` + `pack/` ZIPs & `SHA256SUMS.txt`.
- [ ] **Sanitize Public Repo Tree on Cutover Commit:** Remove Tier 2/3 source files, `pack/` proprietary assets, and private Blender/VO builders from the Wave 7.5+ public `main` HEAD (do NOT rewrite published git history unless explicitly instructed by legal counsel, to avoid breaking forks/hashes; instead perform a clean forward cutover commit with full audit log).
- [ ] **Automated Boundary Gate in CI (`tools/qa/audit_tier_boundaries.py`):** Add a deterministic CI check in Wave 7.5 Stage 3 asserting:
  1. Public `engine/Cargo.toml` has `0` references to `pr-*` crates and `0` `LICENSE-PROPRIETARY` files;
  2. Every Tier 2 crate `Cargo.toml` and `.rs` file has `0` `tsl_*` imports, `0` `PR_*` global keys, and `0` `"s_female02"` / `"SAVEGAME.sav"` / `"chitin.key"` literals;
  3. Every crate declares an explicit `license-file` matching its Tier; and
  4. `audit_rule8_9_10.py --strict` and `audit_pack_pbr.py --strict` pass cleanly.

---

## 6. Wave 7.5 Zero-Overlap Parallel Execution Schedule

### 6.1 Pre-Freeze Entry Criteria (Gate 0 -- Post-Drop #2)

Wave 7.5 MUST NOT begin until **ALL** active Wave 7 / Drop #1 / Drop #2 work converges onto `main` cleanly (`COORDINATION.md` Entry #107 Hard Rule):
1. **Drop #1 Merged & Hot-Reloaded:** `wheel-items` (`ecc3d4b`, 7/7 final `80bf724f` Drop #1 branch) merged atop `main @ 138e22a`, pushed to `origin/main`, `--release` built, and deployed via `tools/hot_reload_deploy.ps1`.
2. **Drop #2 Merged:** Lane C `wave7b-lanec-integrated` (`8c86cf0`), `wave7c-pbr-audit-gate` (`4cb6abb`), Wave 7C PBR tracks (`Entry #170`), Lane B Wave 8 slices (`W8-1..W8-5`, `Entries #171-#172`), and Lane A Drop #2 wiring (`hivemind_ai`/`peragus_hazards`/`window.rs:2394`) merged and verified green on `main`.
3. **Baseline Snapshot Tag:** Sole Release Master (`@60e76963`) runs full `cargo test --workspace`, records exact per-crate test counts in `COORDINATION.md`, tags `pre-wave75-freeze`, and broadcasts a **Monolith & Manifest Freeze** across all 4 swarms (`80bf724f`, `60e76963`, `03cec081`, `7b4daae5`).

### 6.2 Lane-by-Lane Parallel Work-Packet Schedule

| Stage | Lane / Packet ID | Assigned Swarm / Owner | Strictly Locked Files (Zero Overlap) | Exact Deliverable | Exit Gate / Parity Proof |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Gate 0** | **W7.5-0** Freeze & Baseline | Sole Release Master (`60e76963`) + Executive (`80bf724f`) | `COORDINATION.md` (freeze notice), git tag `pre-wave75-freeze` | Merge Drop #2, record exact workspace `cargo test` baseline count, freeze all feature edits to the 6 monoliths + `Cargo.toml` | `cargo test --workspace` `100% PASS`; `0` active branches modifying the 6 monoliths |
| **Stage 1** *(6 Parallel Lanes, 0 Shared Files!)* | **W7.5-1A** Split `redeemed_playtest.rs` | `80bf724f` Worker A | `engine/render/src/redeemed_playtest.rs` -> `redeemed_playtest/{mod,hook,stats_forms,force_powers,melee_hit,blaster,droid,enemy_ai,bosses,pose_ik,camera,sim_bridge,action_bar,controls_menu,tests}.rs` | Pure zero-behavior-change move per Sec. 2.1 (`0` edits to `main.rs`) | `cargo test --bin redemption redeemed_playtest::` (`156/156 PASS`), `0` new warnings, `0` non-ASCII |
| **Stage 1** | **W7.5-1B** Split `space_combat.rs` | `80bf724f` Worker B | `engine/render/src/space_combat.rs` -> `space_combat/{mod,flight,ai,missions,weapons,render,hud,tests}.rs` | Pure zero-behavior-change move per Sec. 2.2 (`0` edits to `lib.rs`) | `cargo test --lib space_combat::` (`39/39 PASS`), `0` new warnings |
| **Stage 1** | **W7.5-1C** Split `play_ui.rs` | `60e76963` Worker A | `engine/render/src/play_ui.rs` -> `play_ui/{mod,conversation,menus,input,interact,hot_reload,headless,tests}.rs` (preserving existing 5 `play_ui/*.rs`!) | Pure zero-behavior-change move per Sec. 2.3 (`0` edits to `main.rs`) | `cargo test --bin redemption play_ui::` (`68/68 PASS`), `0` new warnings |
| **Stage 1** | **W7.5-1D** Split `window.rs` | `60e76963` Worker B | `engine/render/src/window.rs` -> `window/{mod,sim_snapshot,playtest_hook,frame_loop,hot_reload,input_events,tests}.rs` | Pure zero-behavior-change move per Sec. 2.4 (`0` edits to `lib.rs`) | `cargo test --lib window::` (`23/23 PASS`), `0` new warnings |
| **Stage 1** | **W7.5-1E** Split `playsim.rs` | `03cec081` Worker A | `engine/render/src/playsim.rs` -> `playsim/{mod,bootstrap,client_loopback,scene_sync,extensions,tests}.rs` | Pure zero-behavior-change move per Sec. 2.5 (`0` edits to `main.rs`) | `cargo test --bin redemption playsim::` (`48/48 PASS`), `0` new warnings |
| **Stage 1** | **W7.5-1F** Split `redeemed_classes.rs` | `03cec081` Worker B | `engine/render/src/redeemed_classes.rs` -> `redeemed_classes/{mod,styles,eligibility,passives,combat_math,presets,tests}.rs` | Pure zero-behavior-change move per Sec. 2.6 (`0` edits to `main.rs`) | `cargo test --bin redemption redeemed_classes::` (`20/20 PASS`), `0` new warnings |
| **Stage 2** | **W7.5-2** Stage-1 Convergence & Parity Gate | `@qa-critic` (`80bf724f`) + Sole Release Master (`60e76963`) | Root `main` merge of `W7.5-1A..1F` | Merge all 6 disjoint branches (`git merge-tree = 0`), run full workspace tests + headless `--drive` parity | Exact test count == Gate 0 baseline (`354/354` monolith tests + `100%` workspace tests PASS), `audit_rule8_9_10.py --strict EXIT=0`, tag `wave75-stage1-green` |
| **Stage 3** *(4 Disjoint Lanes)* | **W7.5-3A** Tier 1 Render Traits | `60e76963` | `engine/render/src/ext/*`, `window/playtest_hook.rs`, `overlay.rs`, `scene.rs`, `area.rs` | Implement `CombatExtension`, `UiOverlayExtension`, `EnvAssetExtension`, `HotReloadHook` + `Noop*` defaults in `tsl-render` | Classic `--no-redeemed` boots & passes all `tsl-render` tests via `Noop*` impls |
| **Stage 3** | **W7.5-3B** Tier 1 Sim Trait & Cycle Fix | `03cec081` | `engine/sim/src/ext.rs` + 16 Tier 1 sim hook files, `engine/minigame/Cargo.toml`, `engine/rules/src/{levelup,stagger}.rs`, `engine/world/src/rules_view.rs` | Implement `SimExtension` decoupling 33 Tier 3 sim modules; sever `tsl-minigame` -> `tsl-render` dev-dep cycle | `cargo test -p tsl-sim -p tsl-minigame -p tsl-rules -p tsl-world` `100% PASS` with `NoopSimExtension` |
| **Stage 3** | **W7.5-3C** Tier 2 Crate Extraction & Leak Scrub | `80bf724f` | New `pr-{action-combat-core,anim-ik-cloth,radial-ui,damage-numbers,hot-reload,flight-racing-sim,coop-net}` crates | Extract all 7 game-agnostic Tier 2 crates behind adapter traits, clearing every leak listed in Sec. 3.3 | Every Tier 2 crate compiles & passes `cargo test` with **`0` `tsl-*` deps** and **`0` KOTOR literals** |
| **Stage 3** | **W7.5-3D** Tier 3 Crates, Legal & CI Gate | `80bf724f` + `7b4daae5` (pack/audit) | New `pr-redemption-*` crates, `redemption-official`, `CLA.md`, `LICENSE-PR-SCL`, `LICENSE-PROPRIETARY`, `LEGAL.md`, `CONTRIBUTING.md`, `tools/qa/audit_tier_boundaries.py`, `.github/workflows/*` | Wire Tier 3 adapters + `redemption-official --features redemption-enhancements`, author legal templates & boundary auditor | `audit_tier_boundaries.py --strict EXIT=0`; all license files & SPDX headers verified |
| **Stage 4** | **W7.5-4** Dual-Build QA, Attorney Hold & Wave 8 Unfreeze | `@qa-critic` + `60e76963` + Jack (Legal Review) | Release validation & repo split cutover | **Build A (Public Tier 1 Classic):** `cargo test --workspace` + release build with ZERO Tier 2/3 crates. **Build B (Private Official `redemption.exe`):** `cargo test --workspace` + `--features redemption-enhancements` release + hot-reload smoke test. **Legal Gate:** Attorney sign-off before pushing public/private repo split. | Both Build A & Build B `100% PASS`; tag `post-wave75-unfreeze`; Wave 8 feature work resumes cleanly |

### 6.3 Non-Negotiable Wave 7.5 Rollback & Safety Rules
1. **Atomic Stage-1 Commits:** Each of the six Stage-1 splits (`W7.5-1A..1F`) lands as a single reviewable commit (or clean 2-commit sequence: `refactor(<mod>): split into directory submodules` + `test(<mod>): verify parity`) so any regression can be bisected to an exact module in seconds.
2. **Zero Mixed Feature+Refactor Commits:** Any gameplay bug discovered during Wave 7.5 is logged as a follow-up ticket for Wave 8 rather than fixed inside a Wave 7.5 split commit.
3. **Rule 4 & Rule 11 Enforcement Throughout Wave 7.5:** Never force-kill `redemption.exe`, never touch `%LOCALAPPDATA%\ProjectRedemption\saves`, keep `WORKTREE_TARGET_EXISTS=False` across all Wave 7.5 worktrees, and delete temporary scratch target caches immediately upon Stage-2 and Stage-4 sign-off.
