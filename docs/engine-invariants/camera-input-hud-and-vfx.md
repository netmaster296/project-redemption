# Camera, Locomotion, VFX, HUD, Input & Minigame Invariants

Covers camera ownership, locomotion & weapon/VFX lifecycles, HUD projection & menu hygiene, per-frame CPU/GPU caching, turret minigames, exterior fleet battles, and custom overlays.

---

## 1. Cameras, Sight, Locomotion & Party Motion

- **`FollowCamera` (`CSWCameraOnAStick`) state ownership:**
  - `CameraStyle` fields (`distance`, `height`, `pitch`) are copied into `StickCamera` once on style load, and `FollowCamera::frame` overwrites top-level mirror fields (`eye_height`, `tilt`) from `stick.*` every tick.
  - Dynamic gameplay cameras (aerial vaults, boss framing) must mutate **`stick.eye_height`**, **`stick.distance`**, **`stick.height`**, and **`stick.tilt`** directly — and restore all of them cleanly on exit.
- **Camera-order sight & double-motion clobber:**
  - Evaluate `step_sight` with the **active** placed/security camera (not trailing follow camera) so actors in security monitors/cutscenes and their attached heads/weapons aren't culled.
  - Never run two creature-motion drivers (`PlaySim` + `Play::move_creatures`) against the same entity in one frame (the second pass sees zero displacement and snaps NPCs/droids to `cpause1`).
- **Locomotion transitions & doors:**
  - Sync door walkmesh commit (`open_state`) to opening-animation duration rather than logical frame-0 `current_open_state`.
  - Never slam `drive_pick(0.0)` to `PAUSE` on a single zero-delta high-FPS render frame while server move/approach is active; still run zero-dt `scene.update(scene.time)` during pause when new/rebuilt meshes arrive.
  - Guard both `PAUSE -> MOVE` (`stalled_in_pause`) and `MOVE -> PAUSE` (`stalled_in_move`), enforce `10.0 mm/s` follower deadband, and suppress droid walk-loop audio when XY stalls (`>= 120 ms`) or rate `< 0.05`.
- **Prevent mid-combat party teleportation:**
  - Handle `ClearCall::ResetPartySlot(slot)` by resetting `ClientFollow.image` (`reset_follow_slot`), and reset `ClientFollow.image` alongside `reset_all_follow_data` on leader switch (`hud_apply` & `gui_party`).
  - Populate blocking creature `hit` via `HitWalkerObjects` in `test_direct_line`.
  - Smooth mid-range `0.45..6.0 m` server crowd-unsticking nudges (`slide_creature_position`) while keeping `<= 0.45 m` 1:1 and `>= 6.0 m` instant.
- **Cutscene/interaction animation playback speed (`Mover::look`, `drive_creature`, `set_animation`):**
  - Clamp `Mover::look` displacement-derived speed to `1.5x` natural gait so mid-walk teleports (e.g., `a_pcmapjump` on the Ebon Hawk galaxy map) never spike `anim.speed` to 5–20x.
  - Guard `drive_creature`'s velocity-driven rate scaling on `!in_cutscene_anim && !stationary`, and reset `inst.rate = 1.0` / `c.anim.speed = 1.0` in `Scene::set_animation`, looping/pause resets, `ingame_dialog_scene`, and `ai_scene` so `compuse`/dialogue animations always play at 1.0x.
- **Approach-to-FF transitions, client animation lengths & debilitated pose priority:**
  - When a creature stops `WALK`/`RUN` with a fire-and-forget action (`0x279d` `disablemine`, medpac, shield) already in `c.anim.queue`, return to `c.anim.looping` (`scene.rs` & `ai_scene.rs`) instead of picking a different looping stance (`PAUSE`/`READY`) that calls `queue.clear()`.
  - Wire `SimInteract::client_animation` via cached `UseClient::anim_info` so `AIActionPlayAnimation` uses real model clip lengths + `fire_and_forget` flags (`1.2 s` instead of `4.5 s` for mine actions), and wire `mines.rs` `Call::PlaySoundSet` to `use_client::voice_chat`.
  - Include debilitated animation IDs (`0x274a | 0x2785 | 0x2786 | 0x278c | 0x2799 | 0x279a | 0x279b | 0x27a6 | 0x28a0 | 0x28a1 | 0x28a2 | 0x28b0 | 0x28b2`) in `playsim.rs`/`creature_now.rs` animation priority so same-tick `ClearAllActions` (`RUN -> PAUSE`) never stomps `paralyzed`/`disabled`/`horror`/`stun`.
  - Ignore `DURATION_TYPE_TEMPORARY` effects with `!(seconds > 0.0)` in `script_ai.rs` (prevents Carbonite's `fDuration = -2.0` on a made save from triggering a 1-frame stun glitch).

---

## 2. Weapon Attachments, Force Casts & VFX Lifecycle

- **Attachment order & unequipped hands:**
  - Pose scene instances in attachment-depth order (`body -> weapon -> emitter`), sync Frame N `base` transforms, and terminate `SpecialAttackFx` as soon as the attack swing completes.
  - Detach (`attach = None`) unequipped hand items in `set_hand` so `SceneBase::hide_items(false)` after cutscenes never resurrects an old weapon alongside the new one.
  - Map `"root"` alias to the model root (`parent.is_none()`) in `node_of`, filter `!inst.hidden` in `held_item`, preserve full rotation when `attach_mode != 3`, and check `c.times.iter().any(|&k| k <= t)` on frame 0 for `DETONATE` emitters (required for Critical Strike / Power Attack / Flurry VFX).
- **Force casts & stock VFX quality:**
  - Retract/hide lightsabers during two-handed Force casts (`Shock/Lightning/Storm`, `Push/Wave`) with a `~0.20–0.45 s` post-cast reignite delay + trail suppression while `FullAction` fades back to stance.
  - Visually verify stock `visualeffects.2da` IDs on light/mid-tone frames — some stock impacts (e.g., `1014`) emit opaque dark pepper-dot clouds that muddy silhouettes; prefer clean luminous ring/spark IDs.
- **Kept, ground-targeted & lightning VFX:**
  - Stopping a kept VFX during `Impact` (`phase == 1`) must transition to cessation/gone (never strand `phase == 1`), and 0-ms `"cessation"` clips mark `gone = true` immediately.
  - Thread `point: [f32; 3]` + `travel_ms` through `Cast` VFX for ground-targeted projectiles (`target == INVALID`, grenades). Map non-humanoid action/security/throw animations in `server_to_client`, filter `"cpause1"` beside `"pause1"`, keep `ItemCastSpell` alive (`animating`/`preserve_ready`), exempt standing flourish (`0x27ae`/`0x2806`), and break `WALK/RUN` `!stationary` deadlocks.
  - Re-run `place_at_target` if a lightning emitter (Force Shock) ticked once with `target == None`, guard `blend_interior`/`lay_first_segment`/`lay_last_segment` against `< 2` control points, and cap lightning `eff_dist <= 40 m`, `rate <= 128`, control points `<= 24`, particles `<= 128`.
- **Beam & looping VFX teardown:**
  - Emit `Request::Delete` from `Visuals::forget` before removing an entity.
  - Sweep expired `looping_visual_deadlines` on non-creature doors/placeables in `update_effect_list`.
  - Clear all VFX targeting or sourced from removed instances in `Scene::remove_object` (`clear_vfx_for_instances`), and auto-unload orphaned beams (`l.other.is_some()`) in `vfx_frame` when either endpoint is hidden/missing.

---

## 3. HUD Projection, Menus, Input & Per-Frame Performance

- **3D-to-2D projection & `AreaMap`:**
  - Pass resized 3D framebuffer viewport `[0, 0, fb.w, fb.h]` into `AurCamera::world_to_screen` (scaled into `gui.w/h`), update `style_fov` on module transitions (`set_fov`), and refresh reticle/target-menu/minimap projections *after* `play.frame` and `self.camera`.
  - Skip zero-scale/non-finite meshes in `BoxTree`, respect `out_of_place` in `GetCenterPoint`, and avoid double-dividing split flipbooks in `texture_frames`.
  - Sync `AreaMap` fog-of-war bits + `RevealWholeMap`/`RevealMapPoint` back to server state and serialize in `save_git` (`SaveMaps`, struct `0x65`).
- **Native GUI, hotbar, gamepad & click-through hygiene:**
  - Use additive pipeline (`One, One`) for TXI additive icons; allow `Class::ListBox` child `ROW{i}` in `item_events`; route `LBL_TARGET{i}` hover to `BTN_TARGET{i}` + cycle arrows; re-arm `SOUND_C`/`gui_levelup` in `show_hud(true)`.
  - Implement `Screen::left` + `clear_new_flag` on `Inventory`/`Equip`; keep single-click strictly for selection/examine (double-click/Enter/action button to equip/install/craft), updating examine text on hover without auto-equipping and restoring the selected row's description on `Screen::left`.
  - Track `lmb_captured_gui` across press/release and cover target-strip backdrops in `menu_hit` so releasing LMB off a HUD button never clicks through into world-attack targeting.
  - Wire `statussummary_p` (`STATUS_SUMMARY`, 0.25 s post-dialog delay for Influence `9`/`10`) and `"Party Member Down"` auto-pause (reason `9`) + switch to next living member.
  - Populate 3-line `LBL_ACTIONDESC` + `tutorial.2da` popups and re-anchor `LBL_ACTIONDESC`/`LBL_ACTIONDESCBG` edge-to-edge above `LBL_MOULDING3` (`align_action_desc`) instead of Aspyr's widescreen-drifting anchor 4.
  - Route gameplay gamepad D-Pad/A/B (`pad_hud_event`) across target slots (`6..9`, including `DisableMine`/`RecoverMine` with TLK names `0x172`/`0x5fb`) and personal action bar (`0..6`).
  - Gate hotbar medical/repair consumables (`0x1a` droids vs `0x19/0x2d/0x2f` humans) strictly on the active leader's race (never party-wide) and block them from Slot 2 (`kind & 4`).
  - Keep the live `pause_p` banner single-line (flattening embedded `\n`) and tucked high (`y = 6` OOB, `LBL_CMBTMSGBG.bottom + 2` in combat).
- **Menu active-member sync, zero-frame feedback & `sync_hud` projection guard:**
  - Reset `InGameMenu::member = 0` on fresh `open` (`current.is_none()`) and `close` (`gui_menu.rs`) so Inventory/Equip always open on the controlled leader.
  - Call `self.feedback.take(...)` *before* `hud_frame::gather` / `hud_state.update` in `play_ui.rs` for 0-frame `SetFeedbackInfo` delivery (`*Skill Too Low*`, `*Failed*`).
  - Use lightweight `hud_frame::gather_projections` in `sync_hud` instead of double-running `gather` — and **ALWAYS pass `refresh_slots = false`** from `gui_hud::State::refresh_projections` to `update_target` so projection-only `FrameIn { target_menu: None }` never wipes `self.target_lists`/`self.target_kind` or hides target action buttons (`Bash`/`Security`/`Set Mine`/combat/mine slots).
  - Call `ui.sync_hud(...)` every frame inside headless `--drive` (`play_ui.rs`) so headless tests mirror `window.rs` 1:1.
- **Per-frame CPU/GPU combat performance hygiene:**
  - Skip `with_view` in `AiCall::UpdateEffectList` when `c.data.effects.is_empty()`; dirty-check `Equip::update` via `slots_fingerprint`.
  - Use single-creature `combat::with_creature_view` in `equip_damage`, `menu_data`, `heartbeat::regenerate`, `combat::update_combat_information`, `hud_frame.rs`, and `hud_actions.rs` instead of cloning the full area.
  - Keep an exact `combat::round::tick` fast-path when `paused == 0` and the timer doesn't expire.
  - Cache `FrameLights` once per frame (`gob_lights.rs`/`scene.rs`), `UseClient` via `use_client_key`, lazy `OnceCell` `SimSenses::view` & `Instance::hit_cache` (`scene_hits.rs`), persistent GPU uniform/quad/post buffers (`gpu.rs`, `gui.rs`), `OnceLock` env vars, and skip CPU skinning for non-drawn items.

---

## 4. Turret Minigames (`Class::MiniGame`), Fleet Battles & Custom Overlays

- **Turret minigames & blackout cutscene auto-pause guard:**
  - Never run `DoPassiveSelection` or `auto_pause_frame` while `minigame_on() || input_class == 1 || area_header.has_mini_game != 0` OR while a blackout/script fade covers the screen (`fade_until_script || hold_world_fade || script_fade_out || !input_active || (fade_panel && fade.alpha >= 0.5)`).
  - Clear `window.paused` in `Class::MiniGame` (otherwise `Enemy Sighted` auto-pause freezes turrets or black-screen cutscene preludes like `107per` `FINISHED=1` `turend` before `DelayCommand(1.0)` fires).
  - Match `CSWCCreature::AttachToScene` (`0x77d840`) by detaching *all* `party.creatures` (not just `pc`) while a minigame is hosted so followers like T3-M4 never stand outside the Ebon Hawk.
  - Keep `inst.sight.visible = true` in `minigame_host::sync` so distant intro cutscenes (`106percut`) never leave the turret barrel/crosshair occluded.
  - Map `Class::MiniGame` gamepad `0xd9 | 0x16` + RT to fire (`Space`), `0xfd` (Start) to pause (`Escape`), and stick aiming to `Axes::pad`.
  - In `kill_xp::award`, attribute minigame self-damage/barrel kills to the PC and bypass the 30 m `KillMessage` clamp, and draw `self.feedback` floaties during `minigame_on`.
- **Live outside-window fleet separation (`malachor_bridge.rs`):**
  - Place opposing fleets in strictly disjoint depth bands (e.g., Republic `Y=206..238` vs. Mandalorian `Y=304..362`) with slow sweeping curved approach corridors clear of cockpit bounds.
  - Run per-frame pairwise separation solvers (`resolve_capital_ship_separations`, `resolve_fighter_separations`) verified by a headless `120 s` (`3,600` frames) zero-overlap unit test.
  - Keep close-range arrival blasts tight (`fx_explode_01` scale `~1.4`, not `4.6`), and anchor live exterior blaster bolts to moving ship turret coordinates with staggered cooldowns + rate-limited positional retail SFX (`mgs_ebon_fire`, `mgs_sith_fire`, `mgs_sithfly1..4`, `mgs_sith_expl1..3`, `as_ship_hit_1..3`).
- **Custom combat/playtest overlays over `PlayUi`:**
  - Always respect `overlay.input_class()`: hide custom bars during `Class::Gui | Class::Dialog`, yield PC pose overrides during `Class::Dialog`, offset boxes clear of native party portraits, and compose identically in headless `--screenshot` / `--drive` runs.
