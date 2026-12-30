# Audio, Dialogue, Cutscene & Fade Invariants

Covers module-transition state handoffs, dual audio systems, LIFO pause stacks, overlay VO, dialogue readiness/visibility, speaker orientation/locks, DLG stunts, fades, and mid-combat dialogue lifecycles.

---

## 1. Module Transitions & Audio Engine Hygiene

- **Outliving fields across `enter_module_from` / `enter` / `travelled_at`:**
  - Preserve `voice_exists`, `gui_feed`, `sliders.music/voice/effects`, `cutscene.fade_panel`, and `cutscene.dialog_fade_panel` (resetting `dialog_fade_panel = false` silently kills per-node `Wait::Fade` after the first loading zone).
  - Transfer or deterministically reset status-summary accumulators, alignment/XP notices, suppression counters, and pending camera/door timers without carrying stale object IDs.
- **Audio container fallbacks & initialization order:**
  - Fall back to probing raw WAV/MP3 container bytes when fake-WAV wrapper stripping meets plain streams.
  - Initialize runtime sound *before* constructing gameplay UI or running `OnModuleLoad`/`OnEnter` so module-entry cutscenes never fire before `voice_exists` is armed.
- **Dual audio engines (`AreaSound` vs. `UiAudio`):**
  - Update *both* systems' 3D listener pose before dispatching frame one-shots, forward live Options volume sliders to *both*, and audit ignored `Call::PlayOneShot` match arms (lockpick/mine/saber audio).
- **Audio LIFO pause-stack hygiene:**
  - Drain pause stacks (`pause_request` / `unpause_request`) to depth `0` on gameplay entry and `HideLoadScreen`.
  - When switching pause kinds on a LIFO `SoundSystem` (e.g., Space `2` -> Escape `4` -> close menu `2` -> unpause `0`), pop (`kind == 0`) before pushing the new level, reset tracked depth whenever `Sound::enter` creates a fresh `SoundSystem`, and route gameplay/modal pause sync through one single owner.
- **Continuous music, positional loops & overlay VO:**
  - Keep `Sound` music playing across `Loading::Ready` and confirm (seeking to prior `position_ms` when destination shares the same track).
  - Prune positional `walk_loops` when entities turn invisible or stop moving (`> 250 ms`), cache base `pitch_scale` against static artifacts, route `dlg.ambient_track` onto an unducked priority group, and defer `video_effect_held` teardown until comlink transmission closes.
  - `SoundFiles::index` (`engine/audio/src/files.rs`) scans `tsl_resman::overlays()` (`override/` + `StreamVoice/`) newest-wins alongside `Lips::new`, letting standard 48 kHz PCM16 `.wav` + `.lip` pairs in `--redeemed-pack` `override/` stream natively and pass `voice::exists`.

---

## 2. Pre-Join Visibility, `Static = 1` Placeables & Readiness

- **Visibility overrides (`always_sent`):** Include dialogue/cutscene owners, speakers, listeners, `AnimList` participants, cutscene actors (`Field::Cutscene != 0`), computer-dialog actors (`Field::Computer != 0`), and hologram creatures (`c.data.hologram != 0`) in `always_sent`, and gate dialogue readiness on `instance.is_some()`.
- **`Static = 1` placeables in `dialogue.rs::client_object_ready`:**
  - Only treat **non-static** placeables (`p.is_static == 0`) as client-held in `d.client_objects`.
  - `Static = 1` placeables (all 17 `invis_reaction` objects for `000react.dlg` plus 130+ invisible dialogue owners like `GrennPH`/`inviso_sion`) never receive dynamic `'A'` records and will hang forever in dialogue status 10 if treated as held.
- **Pre-join party hiding:** While `player_override.is_some()` during module transition (before `player_joins` / `CreateParty`), hide carried `party.creatures` from `GetObjectByTag`, `GetNearest*`, and `GetFirstObjectInArea` so `Mod_OnModLoad` scripts (e.g., `151har`'s `a_kreiafordlg151`) never start conversations against a deleted PC ID.

---

## 3. Speaker Orientation, Locks, Cameras & Doorway Forced-Moves

- **Early `OnEnter` dialog locks & FIFO command sequencing:**
  - Enable `dialogue.gui_feed = Some(...)` inside `PlaySim::with_server` *before* `run_load` (preserving it via `get_or_insert_with` in `PlayUi::with_sim`) and re-queue unresolved server objects in `apply_dialog_lock` so `OnEnter` `SetLockOrientationInDialog` calls (e.g., `107per`'s `a_106per_cut` locking Atton to the pilot console) are never dropped on initial/save load.
  - Sequence `SetLockOrientationInDialog`, `SetLockHeadFollowInDialog`, `SetDialogPlaceableCamera`, and `EnableVideoEffect`/`DisableVideoEffect` in FIFO order with `GuiArrival::Entry`/`Replies` (matching original `SendDialogEntry` turning speakers synchronously via `FUN_007c41f0` *before* `Script`/`Script2` runs, preventing Entry 0 `SetDialogPlaceableCamera` drops or 1-frame-late `a_disvid` clobbers); sync `t.cam.object.view()` into `t.camera` immediately inside `with_dialog_host`.
- **Looping pose serials & seated/meditating NPCs:**
  - Bump `motion.anim_serial` on every `WalkSim::set_animation` (modeling `CSWSObject::SetDirtyFlag(0)`) so re-applying the same looping pose ID (`0x28b2 -> 0x28b2` after a `CloseDialog` reset, e.g., `203tel` `203atton.dlg -> veteran.dlg` meditation) always re-syncs the client animator via `playsim.rs`.
  - Preserve script-assigned non-standing looping poses (`0x2730/0x2731` meditate/worship, `0x2799` sleep, `0x28b2/0x28b3` meditatesit/stand, `0x28b8..=0x28bc` sit chair) against passive mid-dialog `reset_talker`/`pause_talker` (while still resetting on `CloseDialog`), exempt `0x28b2 | 0x28b3` from `server_moved_stance` injured override, and preserve `pause=0, dialog=0` negative-duration script poses (`0x2730`, `0x2731`, `0x278a..0x278b`, `0x27a8`, `0x27b0`, `0x28b2`, `0x28b3`) when idle in `drive_animation`.
- **Facing application, disabled speakers & `SetOrientOnClick`:**
  - Apply dialogue `set_orientation` / `set_standing_facing` to *all* creature instances (`client.facing`, `client.mover.facing`, transform yaw), suspend `follow_creature` mirroring during conversations, honor script `SetFacing`/`SetFacingPoint` on driven PC (`synced_facing`), and ignore self-targeted orientation locks (`object == id`, e.g., Force Speed).
  - Refuse dialogue talk animations and turns (`CanPlayDialogAnimations` / `FUN_007c41f0`) for deactivated (`0x2786`), stunned, sleeping, or dead creatures.
  - Implement `SetOrientOnClick(oTarget, flag)` (`FUN_00699f60`) writing `c.data.not_reorienting = flag` (`+0x248`, inverted polarity vs. GFF `NotReorienting = (+0x248 == 0)`), and seed `dialog_locks.0` on save load and module entry (`with_sim` / `enter_at`) from creatures with `not_reorienting == 0` so seated/console-locked NPCs (e.g., Atton in `003ebo`) stay oriented across save/reload.
- **Angle-3 dialog cameras & doorway `ActionForceMoveToObject`:**
  - In `CameraDialog::set_up`, only hold an existing angle-3 shot (`self.angle == 3 && angle == 3`) when `self.blocked == 0 && (speaker == self.speaker || speaker == self.listener)` — otherwise a prior blocked angle-3 node (e.g., `003Atton` E37 -> E38) prevents cutting to the new speaker.
  - For `ActionForceMoveToObject` targeting a `Thing::Waypoint` with `range <= 1.0` on a safe walkmesh point, pass `move_range = 0.0` to BOTH `move_to_point` AND `CHECK_MOVE_TO_OBJECT_RADIUS` `range_a` (keeping completion `range_b = range`) so doorway retries (`203tel` guards `203_TSF1`/`203_TSF2` walking to `wp_tsf*_leave` past `adoor_intro`) never re-trim 1 m short inside the alcove.
  - Commit door walkmesh passability at `65%` of `opening1` when a door animation omits an explicit `"door"` event (`dor_tel14.mdl`); place doors & placeables **before** creatures in `Area::place` (`place.rs`) so `compute_safe_location` on save reload can never teleport a creature through/into a closed door; and orient along travel/waypoint direction when forced-move `NoPath` snaps to `goal`.

---

## 4. DLG `StuntList`, `Wait::Animation`, Fades & Mid-Combat Dialogues

- **`StuntList`, `Wait::Animation`, body swaps & `PowerItem`:**
  - Attach `d.stunts` (`Gob->offset_0x88`, e.g., `n_darthsion02` for `sion_cut.dlg`) ahead of base `chain` in `find_anim_scaled` on both body and head, re-sync every conversation frame for mid-cutscene `CreateObject` actors (`SetDialogAnimations`), default missing `motion.animation` to `c.data.object.animation` (not `0`), guard cutscene anims (`1000..=0x6bf`) from `stalled_in_pause`, and detach stunts on `CloseDialog`.
  - Treat undrained `WaitFlags & 4` entries in `gui_feed` as animation-active when `tracks_anims` is enabled (`Wait::Animation` guard for `Cut_Hands`, `L_Hand_Chop`), sync `anim_playing` after `entry_arrives`, sync `view_override` in headless `--drive`, and preserve active dialogue/fire-and-forget animations across `replace_client_creature` swaps.
  - Forward `ActionCall::PowerItem` (`client_weapon` + `client_power_items` -> `Scene::power_creature_hand`) so neutral (`faction == 5`) cutscene actors ignite lightsabers even when `SetCombatState` forces `0`.
- **Fades, `gui_state` & `SwitchPlayerCharacter`:**
  - Clear active dialog fade panels (`SetPanelAlpha(0)`) on `EntryGui`, `RepliesGui`, and `CloseDialog`.
  - Track `script_fade_out` explicitly — `Fade::set` initializes `elapsed = 0.1` (`0x3dcccccd`), so checking `fade.fade_in == 0 && fade.elapsed > 0.0` after `HIDE_FADE` permanently black-screens normal loads. Hold post-load fades while `hold_world_fade`, `fade_until_script`, active dialogs, non-zero `gui_state`, or active fade-out are set.
  - Wire `Query::GuiBusy` (`gui_state != 0`) and sync `area.header.trans_pending` so loading-zone triggers/doors never fire mid-dialogue.
  - Rebind dialogue player list, `PcSpeaker`, and conversation owners on mid-conversation `SwitchPlayerCharacter`.
- **Prevent mid-combat dialogue deadlocks:**
  - Handle `ClearCall::Set(field::DIALOG_50, 0)` in `ClearAllActions` (`SimClear::call`), release `gui_state = 0` in `Runner::destroy`/`Runner::deliver` (`script_event::DIALOGUE`), and prevent `BeginSim::set_dialog_state(0)` from clobbering active conversations.
  - Wire `SurrenderToEnemies`, `SurrenderRetainBuffs`, `ActionSurrenderToEnemies` (`kind::SURRENDER` `0x41`), `SurrenderByFaction`, `ChangeFactionByFaction`, `AdjustReputation`, `ChangeFaction`, and `ChangeToStandardFaction` combat-halt + `release_attackers`.
  - Suppress 3 s `RunCombatScript` and drain hostile/companion actions (`barks::clear_hostile`), clear `window.paused` when `overlay.in_conversation()`, and cast `u32`-backed `Object::current_hp` to `i32` before `< 1` checks.
- **Destroying a live conversation owner (`CSWSObject::~CSWSObject` `0x0053f050`):**
  - In `Runner::destroy` (`script.rs`), call `dialogue::destroy_object(self, id)` *before* removing `id` from `area.objects`: if `dialogue.object(id).dialog != 0`, invoke `steps::delete_dialog` (`FreeDialog` -> `life::cleanup` -> `CloseDialog` + `Leave` + AI restore, without running `EndConversation`/`EndConverAbort`); otherwise clear stale non-owner `conversation` participation.
  - Otherwise any dialogue entry whose script destroys the conversation owner mid-node (e.g., `203tel/203moza.dlg E27` `a_mozaleaves`, `203thgd1..4`, `207tel/benok.dlg E13`, `503ond/gormo.dlg E14`, and 16 `a_exit`/`a_exit_walk`/`a_exit_run` callers) leaves `gui_owner` and `gui_state = 1` orphaned forever while `InGameDialog::update_dialog` waits indefinitely for the deleted speaker.
- **Display names, ambient placeables & flashback summaries:**
  - Join non-empty `first` + `" "` + `last` in `dialogue::display_name`.
  - Leave `VO_ResRef = ""` on ambient/tactical terminal placeables (like holotables) unless intentionally voiced by an AI/droid.
  - Defer flashback/cutscene `statussummary_p` notifications (e.g., companion Influence Gain/Loss) until returning cleanly to the present module (`play_ui.rs::flush_summary`), and prefix skill-check dialogue branches explicitly with `[Success]` / `[Failed]`.
