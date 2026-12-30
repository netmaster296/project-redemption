# Bootstrap, Saves, Startup & Packaging Invariants

Covers clean-room launch paths, save/load serialization, autosaves, startup caching, DWM loading presentation, and portable release packaging.

---

## 1. Save Paths, Win32 Free-Space Probes & Launch Bootstrap

- **Redirected user-data save paths:** User-data folders (e.g., `%LOCALAPPDATA%\ProjectRedemption\saves`) may not exist on first launch.
  - Always `create_dir_all` parent directories before creating save slots.
  - Win32 `GetDiskFreeSpaceExW` returns `0` free bytes on nonexistent leaf directories — walk up to the nearest existing ancestor before probing free space.
  - Verify quicksave is not gated on legacy `--save-to`.
- **Asset-backed UI & real GUI launch path:**
  - Replace stripped proprietary executable resource readers with game-data TPC/TGA/PNG -> RGBA decoders (matching bottom-up/top-down row orientation and cursor hotspots).
  - Verify the real user launch flow (`--gui` -> New Game / Load Game) activates modern systems (dynamic actor spawning, weapon attachments, holograms, `doortypes.2da`, reticles) instead of silently falling back to a legacy mode.
- **Direct module launch bootstrap (`--play --scripts` without `--save`/`--bic`):**
  - Without a synthetic PC + party, `sim.pc == INVALID` and `party.creatures` stays empty — crashing Equipment (`rules_view` `with_view` panic), freezing minimap discovery at 0 cells, hiding party members, and silencing PC-gated dialogue triggers.
  - When bootstrapping a synthetic PC + party: set `stats.faction = 0`, populate `level_stats` with `N` hit-die records matching `classes[0].level` (otherwise `regenerate_hit_points` clamps HP down to `1` on frame 2), set `party.controlled = Some(pc)`, register party followers with `server.ai` + `FollowLeader`, and guard menu/rules helpers against `INVALID` handles.

---

## 2. Template Saves, Autosaves, `IncludeInSave = 0` & Launcher Audio

- **Launcher / load-panel audio teardown:**
  - Guard `saveload_done` with `!self.done` so confirming Load Game never re-triggers `DisplayMainMenu` music.
  - Stop and clear menu/load audio before waiting on a gameplay child process.
- **Complete top-level GFF preservation in `template_state`:**
  - Copy *every* carried top-level GFF struct (`CameraList`, `AreaProperties`, etc.) — omitting `AreaProperties` writes all-zero music/ambient track IDs into saves.
  - Fall back to the base module `.git` when a saved `.git` has all-zero `AreaProperties` to self-heal older saves.
- **Module-entry load & autosave order:**
  - Run `finish_load` / `load_hold` before `gpu.load_scene`, `Loading::Ready`, and `000001 - AUTOSAVE` (gated by `modulesave.2da` `AutoSaveOnEnter` + `Options -> Gameplay -> AutoSave`).
  - Keep fallback to `enter_module_without_save`, and never overwrite `Session::source` (`sim.save_dir`) with the ephemeral autosave folder while a real source slot is active.
  - Wire NWScript `DoSinglePlayerAutoSave` (`autosave_pending` -> `app_frame` -> `autosave_requested`), call `overlay.autosaved(&res)` to clear `last_save_folder`, and append `"Auto Save"` (`0x639`) to the Feedback Log.
- **`IncludeInSave = 0` modules (`107per`, `421dxn`, `505ond`, `950cor`):**
  - When `!env.include(module)`, emit `pifo.ifo` on save and fall back to fresh module templates + `pifo.ifo` (or highest-XP saved `.sav` `Mod_PlayerList[0]`) on load so transition autosaves never fail with `SAVEGAME.sav has no state for the save's module`.

---

## 3. Save-Load Persistence Invariants (Spawns, Stacks & Ambient Loops)

- **Persist `CreatnScrptFird = 1` on spawn & guard `scale_at_spawn`:**
  - Always set `c.data.creation_script_fired = 1` alongside `state.spawned = true` in `Runner::spawn_in` and `replay::mark_ai_script`.
  - Guard `scale_at_spawn` on `creation_script_fired == 0 && pc_level_at_spawn == 0`, and treat `pc_level_at_spawn != 0` as already spawned on load (self-heals legacy saves).
  - Without this, every save/load compounds `autobalance.2da` `VPMult` HP exponentially (`9 -> 27 -> 73 -> 235`) and re-runs `OnSpawn` loot scripts (`k_def_grenspn_dr` / `a_pergren`) that spawn extra grenades.
- **Item stack coalescing & TLK `Loc` hygiene:**
  - In `save/gff.rs::loc_data`, omit cached TLK strings (`&[]`) when `loc.fetched == true` — otherwise saved items gain inline `strings` while freshly loaded items have `strings: []`, breaking `same_item` stacking and splitting Computer Spikes / Repair Kits / Parts across stacks so single-stack script checks fail.
  - Compare `Loc` via `loc_equal` in `git.rs::same_item`.
  - Pass real `Server::talk_table()` instead of `&NoTalk` across all sim loaders (`server.rs`, `create.rs`, `encounters.rs`, `party.rs`, `party_world.rs`, `spawn.rs`, `dialogue.rs`).
  - Run `coalesce_party_items` on `inventory.res` load to self-heal existing saves.
- **Save-load ambient looping animations (`save.rs` & `load.rs`):**
  - Retail KOTOR II Cantina musicians (`k_ptar_bith_ud`, `k_bith_userdef`) and dancers (`k_ptar_dancer_ud`, `k_dancer_ud`) guard `EventUserDefined(1001)` behind a one-shot local boolean (already `1` in saved games), whereas **`EventUserDefined(1011)`** unconditionally calls `ClearAllActions()` and restarts the `ActionPlayAnimation(16/17)` + `ActionDoCommand` loop.
  - Persist `Creature.animation` and `ActionList` nodes on save (`save.rs`), and fire `EventUserDefined(1011)` + restore `k_bar_spawn*` seated poses (`0x28b9`/`0x28ba`) and `k_dancer_spawn` dance pose on `LoadKind::Save` (`load.rs`) so both new and legacy saves resume smoothly.

---

## 4. Startup Caching, DWM Loading Presentation & Release Packaging

- **Fast startup via `tsl-resman` `PACKED_CACHE`:**
  - `Resources::new` / `ResMan::add` is called 5–6× across startup, `PlaySim`, `Gui::world`, and module transitions.
  - Cache immutable `chitin.key` / `.erf` / `.rim` indices in `tsl-resman`'s process-wide `PACKED_CACHE` keyed by `(PathBuf, file_len, modified)` storing `(Arc<Vec<PathBuf>>, Arc<HashMap<Name, Span>>)` — eliminates redundant 35,000-entry BIF/ERF re-parses while auto-invalidating mutated `.sav` archives.
- **Synchronous Windows DWM loading screen presentation (`window.rs`):**
  - Presenting one loading frame right before blocking CPU/GPU load work can leave Windows DWM displaying the prior frame during the stall.
  - Call `present_loading_sync()` (2 swapchain presents + `device.poll(wgpu::PollType::Wait)`) at stepped progress checkpoints (`12% -> 60% -> 90% -> 100%`) across save loads, quickloads, saves, and module transitions, keeping the vanilla auto-dismiss default (`WaitOnLoadScreen=0`).
- **3-way release binary sync & open-window etiquette:**
  - Never kill a user's open `redemption.exe` window when `cargo build` reports `os error 5` (`Access is denied`).
  - After every release build, verify all 3 shipped executable paths (`engine/target/release/redemption.exe`, `redemption.exe`, `dist/redemption.exe`) are synced byte-identically (skipping locked root only if the user's live window holds it).
- **Clean-room portable release packaging (`tools/package_release.ps1`):**
  - Bundle `redemption.exe`, `redemption-cli.exe`, `redemption-lobby.exe`, the clean-room `pack/` overlay, license/legal docs, `README_QUICKSTART.txt`, and `SHA256SUMS.txt`.
  - Reject any forbidden retail file extensions: `.key`, `.bif`, `.rim`, `.erf`, `.mod`, `.tlk`, `.bik`, `.tpc`, `.utc`, `.utp`, `.utd`, `.dlg`, `.ncs`.
  - Always smoke-test the extracted zip from a directory outside the repository.
