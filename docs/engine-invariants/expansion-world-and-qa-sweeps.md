# Expansion Content, World Audits, Co-op & QA Harness Invariants

Covers 93-module headless sweeps, live `F7` combat switching, TSLRCM mod collisions, `phase_a.rs` clean-room expansions, minigame walkmesh overlays, co-op lobby, and `--drive` / worktree gotchas.

---

## 1. Headless Full-Game World Audit (`--audit-world` & `--audit-dialogues`)

Run headless 4-phase sweeps across all **93+ modules** wired to a null audio mixer (`Mixer::new(48000)`):
1. **Transitions & audio continuity:** Every loading-zone trigger & door + `GuiBusy` guard + arrival walkmesh + `TSL_LOAD_FADE` fade-in + music continuity.
2. **Entry scripts & interactables:** Every entry cutscene, floor trigger, interactive placeable, dialogue door, and `.bik` movie.
3. **Dialogues & VO/LIP:** Every `.dlg` with multi-branch reply exploration + static bounds/camera/VO/LIP audit of plot-gated nodes.
4. **Live combat & engine probes:** Every `Min1HP` boss/duel and custom combat-script creature (`OnDamaged`/`OnDeath`/`OnCombatRoundEnd`/`OnUserDefined`) in live combat + wave clears + engine invariant probes (`PROBE-1..6`).

---

## 2. Live `F7` Combat Switching, Mod Collisions & Expansion Architecture

- **Live `F7` Redeemed <-> Classic combat switching & free-cam softlock guard:**
  - Switching combat modes mid-combat (`apply_live_combat_mode` in `window.rs` / `redeemed_playtest.rs`) MUST unconditionally restore `play.driving = true` and clear transient pause/route/free-look/combat locks (`enter_action` / `enter_classic`).
  - Block `Tab` from toggling free-cam inside overlay play, and guarantee `Esc` / `F1` / `F8` always recover from free-cam with a HUD bark.
  - Verify Classic combat placeable bashing works for non-saber / droid party leaders (e.g., T3-M4 bashing locked containers in `001ebo` after returning to Classic via `F7`).
- **Mod / TSLRCM item icon collisions (`menu_data.rs::icon_resref`):**
  - TSLRCM's `override/brokenitem.uti` sets `base_item = 64, model_variation = 92`, colliding with Nar Shaddaa Maneuvering Flaps (`ip_pltuseitm_092`).
  - Normalize known collisions explicitly by ResRef/tag (`brokenitem` -> `ip_pltuseitm_010` while keeping `Airspeeder42` on `ip_pltuseitm_092`).
- **Clean-room in-memory expansion pattern (`engine/sim/src/phase_a.rs`):**
  - Keep read-only retail game installs completely untouched: register custom `.dlg` trees in `Dialogues::custom_dlgs`, dispatch custom dialogue conditionals/actions in `dialogue::run_vm`, dispatch custom placeable `OnUsed` object scripts in `Runner::run_script`, and persist globals (`<= 21` ASCII bytes, `KIND_NUMBER`) in `GLOBALVARS.res`.
  - Gate expansion spawning on `PlaySim::pack_mounted` (captured once on load and kept true across live `F7` combat-mode switches) so pure vanilla parity tests stay untouched while expansion content works in both Redeemed Action Combat and Classic Combat.
  - **Non-lethal sporting knockouts:** Hook `try_yield_unarmed_fighter` *before* `EffectDeath` in **both** Classic Combat (`engine/sim/src/combat.rs::died`) and Redeemed Action Combat (`engine/render/src/play_ui.rs::kill_sim_creature`) so tournament opponents yield cleanly at non-zero HP, return to `STANDARD_NEUTRAL`, stow/preserve player weapons in `party.items`, and trigger voiced post-bout concession dialogue.
  - **Patrol `.pth` discontinuities & real-walkmesh CI verification:** KOTOR II `.pth` graphs can disconnect across room corners (e.g., `301nar` West -> North ring promenade); keep custom NPC patrols on unobstructed direct-line stretches, and test every spawned entity against each module's real `.wok` walkmesh (`area.walkmesh.position_walkable(pt)` + `compute_height`, asserting `|pos.z - wok_z| < 0.06 m`).

---

## 3. Minigame Track Walkmesh Overlays & Co-op Lobby

- **Walkmesh room priority trap on minigame track overlays (`211tel`, `371nar`, `510ond`):**
  - `tsl_walkmesh::room_index` scans `walkmesh.rooms` in index order `0..N-1` across `±100 m` vertical `ROOM_REACH`. Appending a walkable custom deck after vanilla track rooms lets lower vanilla track faces win every walkmesh query (dropping the player 5–35 m below the deck).
  - Fix: clear `room.walkmesh = None` on the vanilla minigame track rooms (preserving `rooms.len()` and indices for `.vis` and `light_rooms`) before pushing the custom deck room, override BOTH client `area.entry` (`area.rs`) AND server `self.module.entry_position` (`server.rs::read_ifo`), and set `force_visible = true` for all creatures and placeables in the custom hub (`playsim.rs`).
- **Co-op Server Browser & Hotjoin (`tsl-lobby` / `redemption-lobby`):**
  - Phase 1: LAN UDP `5122` discovery + UPnP IGD port mapping + SHA-256 lobby passwords + hotjoin + live `F8` co-op toggle.
  - Phase 2: optional master lobby directory (`redemption-lobby` + Cloudflare Worker `docs/lobby-worker.js`).

---

## 4. Headless `--drive` / `--look` QA & Shared-Target Worktree Gotchas

- **`.vis` room visibility under `--look`:** In `redemption.exe --play`, `Scene::locate_light_room()` evaluates `.vis` room visibility from the **player's** room — not a `--look` override camera — so distant rooms (e.g., `301nard` viewed from Landing Pad `301nara`) appear culled until the player enters that room.
- **`--drive` syntax & parser split:**
  - Idle wait syntax is `:SECONDS` (empty key string) — passing `wait:0.2` actually holds `W` (run) and `A` (turn left).
  - `jump=TAG` teleports the **NPC** to the player.
  - `main.rs`'s `redeemed_pt` `--drive` loop parses keys/pad/freelook, whereas `store=`/`reply=`/`click=` live in `play_ui::drive`.
  - Avoid Windows drive-letter colons (`C:`) inside `--drive shot=PATH:SECS` (`split_once(':')` splits on `C:`).
  - Always pass `--saves <scratch_dir>` when driving `StartNewModule` headlessly so module-entry autosaves never overwrite the user's real `000001 - AUTOSAVE`.
- **Shared `CARGO_TARGET_DIR` across git worktrees:** When building inside a clean `git worktree` sharing `CARGO_TARGET_DIR` across branches, touch `engine/sim/src/lib.rs` and run `cargo build --release -p tsl-sim` before `tsl-render` if Cargo reports missing newly-added `tsl_sim` modules from a stale `.rlib` fingerprint.
