# Combat, AI, Stealth, Mines & NWScript Invariants

Covers unified NWScript dispatch, party inventory persistence, AI/encounter registration, combat rules/cadence/feedback, stealth/cloaks, and AoE/mine/Security mechanics.

---

## 1. NWScript Dispatch, Party Persistence & AI Registration

- **Full `Runner::engine_call` dispatch & shadowing traps:**
  - Never call individual NWScript subsystem `answer` helpers directly (`script_ai::answer`, etc.) for cross-cutting routines like `AddAvailableNPCByTemplate` (`party_world`), `CreateItemOnObject` (`items`), or `EffectDeath` (`host::world`) — they silently return `None` with zero compile error. Always dispatch through `Runner::engine_call(name, args, self_obj)`.
  - Audit subsystem `answer(...)` arms called before `host::world` (such as `dialogue::answer`) so they never shadow later `cutscene.routine` handlers (`SetDialogPlaceableCamera`, `HoldWorldFadeInForDialog`) or `host.rs` (`ChangeObjectAppearance`) with no-op `Push(vec![])`.
- **Party member persistence (`AddPartyMember`, `RemovePartyMember`, `RemoveNPCFromPartyToBase`) & `TransferInventory`:**
  - Route `Runner::add_party_member` and `Runner::remove_party_member` (used by 46+ `RemoveNPCFromPartyToBase` scripts including `202tel:a_grenn_cut(7)` Telos confiscation, every planet's `tr_ehawk_custom` boarding trigger, 30+ `RemovePartyMember` scripts, and the Party Selection GUI in `gui_party.rs`) through `tsl_party::members::{add_npc_to_party, remove_npc_from_party, remove_npc_object}` so every removed companion (and assigned puppet) is saved to `party.npc_saved`/`party.puppet_saved` (`GAMEINPROGRESS:AVAILNPC<n>.utc`) *before* removal/deletion (and `enter_module_from` also persists `puppet_objects`).
  - In `PartyWorld::store_table`, only re-insert a removed member into `party.npc_objects` if `now` still holds its `NPC_OBJECTS[npc]` id (not `INVALID` after `remove_npc_object`), and clear `party.controlled` if it matched.
  - Implement `World::set_in_party` on `SimItems` (via a temporary `party_override`) so `tsl_items::party::transfer_inventory` reads `Repo::Creature(id)` rather than returning `Err(Left)` on `party == own`.
  - *(QA note: always pass `--saves <scratch_dir>` when driving `StartNewModule` headlessly so module-entry autosaves never overwrite the user's real `000001 - AUTOSAVE`.)*
- **Per-module AI re-registration, dynamic spawns & Match-mode loot:**
  - Re-register area encounters (`runner.enable_encounters()`) immediately after `run_load` (before client-mode early returns) and defensively add missing encounters to `server.ai` inside `encounter_entered` / `encounter_set_active`, or `OnEnter` fires while `AIUpdate` never ticks.
  - Every runtime `CreateObject` / `SetMine` path must call `server.ai.add(id, 0)` so `AIUpdate` (e.g., `CSWSTrigger::AIUpdate` setting `TRAP_SEEN = 0x27a0`) ticks.
  - In `Match` scene-sync mode, dynamically spawn newly created `Thing::Placeable` objects (`SpawnBodyBag` loot containers) and hide emptied/destroyed ones.

---

## 2. Rules Tables, Death Scripts, Combat Cadence & Feedback

- **Difficulty, GFF order, `skills.2da`, `i8` overflow & rules adapters:**
  - Map GFF creature ability order `[STR, DEX, INT, WIS, CON, CHA]` explicitly to UI order `[STR, DEX, CON, INT, WIS, CHA]`.
  - Never conflate UI `CClientOptions +4` (`0/1/2` -> `difficultyopt.2da`) with server `CServerInfo::SetDifficultyLevel` (`difficulty.2da`, where Normal = `2`; passing `1` clamps Critical Strike to `9`).
  - Always verify `skills.2da` indices against `engine/sim/src/adders.rs` (`STEALTH = 2`, `AWARENESS = 3` — never misdefine `SKILL_AWARENESS = 2`), and evaluate custom dialogue skill checks in `i32` (not `bench::skill_rank`'s `i8`, which wraps negative when buffed/edited above `127`).
  - Route `skill_rank`/`can_use_skill` through effective-stat calculators (ability mods, feats, items); guard `RulesView` against missing/non-creature `ObjectId`s (no `.expect()`), cap `effect_ticks::tick_list` restart loops, fall back to `send_feedback` instead of returning `Err(Left)` from `damage_resistance`/`damage_reduction` when `simulate == 0 && feedback == 0`, and default optional args on 2/3-arg `FortitudeSave`/`ReflexSave`/`WillSave`.
  - Canonicalize overlapping state (`AMBIENT_STATE +0x504` vs. `creature.ambient_animation`), clear `requested.remove(&id)` on death transitions (`0x2716`/`0x2718`/`0x27ac`), and guard turn-end auto-attack queuing on an empty queue + per-round serial.
- **Post-combat death scripts, `SetIsDestroyable` & `Area::OnHeartbeat`:**
  - In `sim/src/combat.rs::apply_record`, defer `DESTROY_OBJECT` (`11`) and `record.encounters_left` until **after** `record.scripts` (`SCRIPT_DEATH`), matching `OnApplyDeath` (`death.rs:152..274`) so equal-timestamp `DelayCommand(3.0, ...)` events queued on the dying creature (all 19 `a_gbl_react` -> `000react.dlg` party reaction scenes like `203tel/k_civ_death`, `262tel/k_deadsis` Handmaiden sisters, `005ebo/k_sith_death`) fire in FIFO order *before* the creature is destroyed and encounter `OnExhausted` sees `OnDeath` globals.
  - Sync `SetIsDestroyable` (`host.rs`) into `Thing::Creature(c).data.{is_destroyable, is_raiseable, dead_selectable}` (24 scripts across the game).
  - Tick `area_header.scripts[area_script::HEARTBEAT]` every 6000 ms in `Runner::module_update` (initialized in `load_area`) so `ARE OnHeartbeat` post-combat/main-plot triggers (`220tel/k_220area_hb`, `301nar/k_301_heartbeat` Visquis call, `506ond/k_506_heart`, `511ond/k_511_hb`, `711kor/k_hb_check_mines`) fire on schedule.
- **Combat round cadence, spell-round queues & `AIActionItemCastSpell` deletion timing:**
  - Reset `CSWSCreature +0x570` (`COMBAT_SCRIPT_TIMER = 3000`) when `EndCombatRound` runs `SCRIPT_ROUND_END` (`k_def_combend01`) so `AIUpdate` (`0x5699bc`) never double-fires combat AI in the same round.
  - Distinguish server `m_lQueuedActions` (`Calls::first_queued_action_kind`) from `combat_round.actions` (`round_action_first`): `EndCombatRound` suppresses `SCRIPT_ROUND_END` on server queue head `1` (`MOVE_TO_POINT`), and `IncrementTimer` holds an expired `SpellRound` while server queue head is `0xf` (`CAST_SPELL`).
  - In `CreateNewAttackActions` (`0x6da4f0`), only auto-queue a follow-up basic attack when `add_action && queue_empty`: `target == INVALID && queue_empty` sets `gone = 1`, non-hostile allies/dead/down clear `add_action`, and `spell_round != 0` against a hostile target checks distance `<= max_attack_range(c, target, 0, 1) + 2.0` (preventing ranged Force casts, self-buffs, ally heals, and pre-queued powers from clogging the combat queue).
  - In `use_charge`, mark depleted consumables `useable = 0` and `flags |= DELETING` immediately, filter `DELETING` in `ai_view` (`equipped_casts`/`repository_casts_of`) and `hud_actions`, and delay `DESTROY_OBJECT` (`1000 ms`) so `AIActionItemCastSpell` finishes its full 1500 ms throw without aborting at 833 ms (`0x5b86d4`) and `GetSpellCastItem()` survives projectile flight.
- **Combat feedback, save rolls & 100%-absorbed hits:**
  - Consume `record.sends` (stripping the leading sub-kind integer for `0x3e|0x3f|0x40|0x42|0x43|0x44|0x7e|0x86|0x8e`, deduplicated) and `record.broadcasts` (saving throws) in `combat.rs::apply_record`.
  - Deliver `(events::kind::FEEDBACK_MESSAGE, Data::Message)` in `script.rs` to `party.calls`, and emit a floating `"Absorbed"` note in `feedback_play.rs` when shields/damage resistance absorb an entire hit (e.g., T3's Shock Arm into a shielded droid).

---

## 3. Single-Source Stealth & Encounter Cloaks

- **Unified stealth state & movement speed:**
  - Route `UseSkill 6/7` and `ActionUseSkill(SKILL_STEALTH)` through one helper updating `perception.stealth_mode`, `STEALTH_MODE (+0x511)`, and `ACTIVITIES (+0x1120)` bit 0 together.
  - Enforce walk speed (both WASD `drive_numbers_for` and server `speed`/`ai_move_to_point`/`walker_runs`) while stealthed unless the creature has `FEAT_STEALTH_RUN` (`0xc5`) — never set `player_walking` alongside `stealth` (which double-halves speed).
  - Drain `CombatRecord.activities` via `set_activity(c, mask, false, 0)` (respecting `HELD_ACTIVITIES +0x1124`), break defender stealth on landed hostile `EFFECT_DAMAGE` (even if shield-absorbed), and wire `Call::BreakConcealment` to `set_stealth_mode(id, false, 0)`.
- **Cloak VFX (`8000`/`8001`/`8002`) & Harbinger Sith Assassins:**
  - Support `EffectVisualEffect(8000)` (`VFX_DUR_DISTORTION` / `ProgFX_Duration = 1800`) + `WillNotRender` + UTC `StealthMode`: propagate on spawn, sync `EnableRendering`, drive cloak shimmer (`8002` `0 -> 1`, `8001` strictly `1 -> 0` de-stealth, translucent alpha on body + children).
  - Persist `Field::Detect(1) (+0x19c)` and treat `on == was_on` as a no-op (prevents `8001` spam on `0x40` updates), match `ResetActivity` masks (`1 => 0x3fff`, `4 => 0xf`, `_ => 0x3f00`), and hide undetected stealthed non-party living creatures outside dialogue.

---

## 4. AoE Hazards, Mines, Controlled Leader & Security Feedback

- **AoE hazards & mine disarm wiring:**
  - Implement unlinked `CreateAreaOfEffect` (`linked_to_object == INVALID`), `GetSpellId`/`GetSpellTarget*` on placeables, and `GetSpellSaveDC`/`ResistForce` on AoEs.
  - Include `TRAP_TRIGGER` in owned triggers, honor `Placed::texture` overrides, propagate mine detection party-wide, and implement `AdderWorld::disarm_fields` (`DisableMine`/`RecoverMine` actions `6/0x7`) and `Call::ActionManager` in `object_ai.rs`.
- **Mine DC, detours, one-shot guard & active leader:**
  - Never double-count `detect_dc_of` (triggers/doors/placeables preload `dc_mod` from `traps.2da` / GFF; only fall back to `traps.2da` when `0`).
  - Trim non-direct smoothed paths (`trim_stop_short` after `REVERSED` restore) so detoured approaches stop outside `trap_radius`.
  - Use `active_leader(sim)` (`party[0]`) across `play_input.rs` (`sight_of`, `object`, `trap_bools`, `see_all`, `objects`, `context`, `hover`, `sticky`).
  - Mark one-shot triggers `State::trap_spent = true` as soon as `DESTROY_OBJECT` queues (preserving `tr.is_trap != 0` so `Call::Delete` still emits explosion VFX) so simultaneous party entries never multi-detonate.
- **Controlled leader vs. `party.creatures[0]` & Security feedback:**
  - Use `party.controlled_creature()` (not `party.creatures[0]`, which is `m_oidPCObject`) for `has_client_object`, `LockWorld::is_leader`, `OpenStore`, container looting, and action-callback clears.
  - Wire `Call::SkillData` (CC kind 9) -> Feedback Log `0x580` + 5-second `SetFeedbackInfo` (`id & 0x7fff_ffff`), read item property `0x25` (`cost_value`) for Security Spikes/Tunnelers, preserve `Param::Int(property)` across re-queues, apply `difficulty_mod` (`-5/0/+5`), and forward `handle_client_frame` `out.sent` `Call::Feedback`.
