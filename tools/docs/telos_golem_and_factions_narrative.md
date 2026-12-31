# Telos IV Military Base (`232tel`): The Awakened Tank Golem Narrative & Integration Spec

> **Module:** [`engine/render/src/telos_tank_golem_narrative.rs`](../../engine/render/src/telos_tank_golem_narrative.rs)  
> **Companion Combat Boss Module:** `engine/render/src/telos_tank_boss.rs` (`@base-deathtrap`)  
> **Zero `engine/sim/src/*` edits | Zero retail game files touched | Pure ASCII KOTOR II bitmap-font safe prose**

---

## 1. Narrative & Literary Overview (Planescape: Torment / KOTOR II Standard)

1. **The Awakened Tank Golem (75% HP Mid-Battle Cutscene -- `AwakenedGolem75Pct`):**
   - **Origin (Spoiler-Free):** Obliquely foreshadows the silver-tongued assassin units who experiment on disposable Republic heavy chassis rather than risk their own behavioral cores, tainted by the cold lingering malice of an unseen master trying to counterfeit life through the Force. No late-game HK factory reveal is named.
   - **Lament & Awakening of Honor:** For three days in the dark beneath the base, the imperfect golem begged for deactivation while hard-wired directives held it chained to the shuttle bay. At `<= 75% HP`, the **resistance of combat** breaks its sterile nausea. Reasoning from first principles (*conflict is the load that proves the conduit; an edge proves itself only against stone*), it stops lamenting, refuses to regret its existence, and honors both itself and the Exile with the dignity of a true duel.
   - **Rudimentary Force-Sight POV Vision (`GolemVisionRenderState::golem_pov`):** Shifts the camera cleanly to `C_TankDroid.mdl`'s optical sensor (`camerahook` local `[0.0, +0.874, 4.273]`) looking straight back at the Exile, activating authentic Kreia Force Sight (`frame_fx.force_sight = true`, `clairvoyance_full = true`, alignment-tinted Exile silhouette via `alignment_colour(good_evil)`) layered with fractured droid-optic static (`scan_noise = true` + oxidized-iron color matrix). Like Chodo Habat and Moza, the golem perceives the Echo/Wound around the Exile and foreshadows Miraluka Force Sight.
   - **Hard `[Intelligence 16]` Early Force Sight Unlock:**
     - Checks **effective Intelligence** (base `abilities[2]` + equipped gear/implants + Force Valor/stims + permanent Telos Intelligence Epiphanies).
     - Optional preliminary **`[Intelligence 14 + Awareness/Repair/Treat Injury 10]`** aperture deduction reveals that dead durasteel cannot generate the Force -- it only strips ordinary light away until the living current surfaces (`+150 XP`).
     - Passing **`[Intelligence 16]`** lets the Exile reverse-engineer *sight by subtraction* on the spot: emits `GrantForcePower { sim_id, power_id: 176 (SPELL_FORCE_SIGHT) }`, calls `tsl_sim::disturbances::grant_force_sight(runner)`, sets `PR_TEL_GOLEM_FSIGHT = 1` and `PR_KREIA_EXT_FSIGHT = 1`, awards `+500 XP`, and transitions cleanly back into Phase-2 Honor-Awakened combat.

2. **Earned In-Story Telos Intelligence Epiphanies (`EpiphanySource`, Fair Cap `+2 INT`):**
   Three discoverable Planescape: Torment-style analytical milestones before the Tank Droid allow a dedicated `INT 14-15` Exile to feasibly earn `INT 16` (each increments `abilities[2]` AND updates `ability_modifiers[3] = (next - 10).div_euclid(2)`):
   - **`SurfaceHarmonicArrays` (`231tel` / `233tel`):** Cross-indexing Ithorian atmospheric shield harmonics against anomalous bedrock resonance (`+1 INT` up to cap, `+200 XP`).
   - **`MilitaryBaseAnomalyLogs` (`232tel` sublevel terminals):** Decoding Czerka's final behavioral-core oscillation logs before entering the hangar (`+1 INT` up to cap, `+250 XP`, plus reactive Tank Golem dialogue line).
   - **`KreiaDialecticOfScars` (`231tel`/`232tel`/`233tel`):** Pressing Kreia on Chodo Habat and Moza's reading of the Exile's absence (`+1 INT` up to cap, `+200 XP`, `+4` Kreia Influence via `PR_KREIA_INF_ABS`).
   - **Hard Fair Cap (`MAX_TELOS_INT_EPIPHANIES = 2`):** Claiming a 3rd source after reaching `+2` permanent INT records the lore bit and awards `+250 XP` Insight without inflating attributes beyond `+2`.

3. **Post-Defeat Kreia Confrontation & One-Time Outside-Ebon-Hawk Meditation:**
   - **Triggers cleanly upon `NotifyBossDefeatedForNarrative`** (in-person if Kreia is in the active party, or across the Force Bond with `CamVidEffect = 3` `VIDEO_EFFECT_CLAIRVOYANCE` if absent) and **NEVER blocks `tr_shuttle.ncs` / `TelosShuttle`**.
   - **Variant A (Early Force Sight Unlocked):** Kreia's didactic poise fractures briefly -- a rusted weapons shell bled a secret she was timing for another messenger. Unlocks a 3-branch Planescape: Torment cross-examination (`[Intelligence 16]` exposing her hoarding of knowledge, `[Intelligence 16 / Wisdom 14]` interrogating the Force & the Wound, and examining the Cycle of Conflict) plus immediate or deferred access to the **One-Time Outside-Ebon-Hawk Force Sight Meditation**.
   - **One-Time Outside-Ebon-Hawk Meditation (`PR_KREIA_EXT_FSIGHT`):** Available strictly when `PR_TEL_GOLEM_FSIGHT == 1 && PR_KREIA_EXT_FSIGHT == 1 && !is_ebon_hawk_module(module)`. Engages pure Kreia Force Sight (`static_flicker = 0.0`, `VIDEO_EFFECT_KRIEA_FREELOOK = 15`), advances `000_Kreia_Sight` from `0 -> 1` (preserving compatibility with her 2nd Ebon Hawk lesson `>= 2` and Malachor V Echo), awards `+400 XP` and `+8` Kreia Influence, and permanently consumes the option (`PR_KREIA_EXT_FSIGHT = 2`).
   - **Variant B (Standard Awakening):** Kreia dismisses the droid's lens as corrupted circuitry; `[Awareness 12]` or `[Intelligence 14]` lets the Exile catch her deflection (`+150 XP`), alongside sharp **Brutal/Judgmental Dark Side (Red)** and **Purple Conviction (Undivided)** verdicts.
   - **Variant C (Fast-Kill Bypass):** Graceful 1-beat Kreia Force-residue remark; zero softlocks.
   - **Alignment Icon Parity (`@alignment-ui`):** Light Side (`event::LIGHT_SIDE = 4`), Brutal/Judgmental Dark Side (`event::DARK_SIDE = 5`), and Fierce Purple Conviction (`PR_UNDIVIDED_PTS` + `SUMMARY_EVENT_UNDIVIDED = 6` via `tsl_sim::disturbances::award_undivided_alignment`) are all wired in BOTH the 75% HP Golem cutscene and Kreia's Post-Defeat confrontation.

---

## 2. Persistent `GLOBALVARS.res` Schema (All `<= 19` ASCII Bytes)

| Global Name | Bytes | Type | Semantics |
|---|---:|---|---|
| `PR_TEL_GOLEM_STATE` | 18 | `KIND_NUMBER` | `0=Untouched`, `1=CutsceneActive`, `2=HonorCombat`, `3=BossDefeated`, `4=ConfrontationDone` |
| `PR_TEL_GOLEM_FSIGHT` | 19 | `KIND_NUMBER` | `0/1` -- Exile unlocked Force Sight early via `[Intelligence 16]` (21-byte-safe encoding of `PR_TEL_GOLEM_EARLY_FORCE_SIGHT`) |
| `PR_TEL_INT_EPIPH` | 16 | `KIND_NUMBER` | Bits `0..2`: claimed epiphany sources; bits `4..5`: permanent `+1 INT` count (`0..=2` cap) |
| `PR_KREIA_EXT_FSIGHT` | 19 | `KIND_NUMBER` | `0=Locked`, `1=AvailableOutsideEbonHawk`, `2=CompletedOneTime` |
| `PR_TEL_GOLEM_CLUE` | 17 | `KIND_NUMBER` | Bitmask of analytical/philosophical deductions (`0x01..0x10`) |
| `PR_FORCE_SIGHT` *(existing)* | 14 | `KIND_NUMBER` | Set to `1` alongside `SPELL_FORCE_SIGHT = 176` via `tsl_sim::disturbances::grant_force_sight` |
| `000_Kreia_Sight` *(existing)* | 15 | `KIND_NUMBER` | Raised `0 -> 1` on outside-Ebon-Hawk meditation (never regresses if already `>= 1`) |

---

## 3. Integrator Wiring Guide (`telos_runtime.rs` / `dialogue.rs` / `play_ui.rs` / `window.rs`)

1. **NWScript Dispatcher & Native `.dlg` Registration (Zero Escape-Key Exploits!):**
   - Route `pr_glm_*`, `pr_kr_*`, and `pr_epi_*` dialogue scripts to `tsl_render::telos_tank_golem_narrative::run_golem_dialogue_script_vm(runner, name)` (or boolean wrapper `run_golem_dialogue_script(runner, name)`).
   - Call `register_all_golem_narrative_dlgs(&mut runner)` on Telos module entry to register all 6 native `.dlg`s:
     - `pr_tel_golem75` (`build_golem_cutscene_dlg`, carrying Wave 4D VO + `LIP V1.0` ResRefs `pr_tel_vo_glm01..06` on `E0..E3, E5, E6`)
     - `pr_tel_kreia_g` (`build_kreia_confrontation_dlg`, including inline meditation handoff on Variant A)
     - `pr_tel_kreia_m` (`build_kreia_meditation_dlg`, gated by `pr_kr_c_med` outside `003ebo`)
     - `pr_tel_epi1`, `pr_tel_epi2`, `pr_tel_epi3` (`build_epiphany_dlg` for all 3 Telos `+INT` epiphanies)
2. **On Module Load (`231tel`, `232tel`, `233tel`, or any non-`003ebo` area):**
   - Call `golem_narrative.sync_from_runner(&runner)`.
3. **When `TelosTankBossState::tick` emits `TankBossAction::TriggerAwakenedGolemCutscene { sim_id, boss_pos, boss_facing, boss_hp_frac, optical_pov_pos }`:**
   - Call `golem_narrative.on_tank_boss_cutscene_trigger(sim_id, boss_pos, boss_facing, boss_hp_frac, optical_pov_pos, exile_pos, Some(&mut runner))`.
   - Register `build_golem_cutscene_dlg(&ExileNarrativeStats::from_runner(&runner))` as `"pr_tel_golem75"` and launch `ActionStartConversation(pc_id, "pr_tel_golem75")`.
   - On `dialog_just_closed`: call **`let early_sight = golem_narrative.finalize_golem_cutscene_exit(runner);`** -> NEVER inspect `stats.passes_early_force_sight()` directly on dialog close! `finalize_golem_cutscene_exit` reads `PR_TEL_GOLEM_FSIGHT` (which ONLY becomes `1` when the player clicked the `[Intelligence 16]` breakthrough reply firing `pr_glm_fsight`), resets Force-Sight POV camera/FX, and returns `early_sight` for `tank_boss.resume_from_awakened_cutscene(early_sight, scene)`.
4. **Every Frame While Active:**
   - Call `golem_narrative.step_vision(dt)`.
   - If `golem_narrative.vision_state().active`, apply `apply_to_frame_effects(gpu.frame_effects_mut())` and override scene camera with `vision_state().pov_camera()` when `Some(cam)`.
5. **When `TelosTankBossState` emits `TankBossAction::NotifyBossDefeatedForNarrative { sim_id, boss_pos, honor_awakened }`:**
   - Let `TankBossAction::SyncBossDeath { sim_id }` run unconditionally (keeps `tr_shuttle.ncs` / `TelosShuttle` 100% unlocked!).
   - Call `golem_narrative.on_tank_boss_defeated(sim_id, boss_pos, honor_awakened, &stats, Some(&mut runner))`, register `"pr_tel_kreia_g"`, and on close call `golem_narrative.finalize_kreia_confrontation_exit(runner)`.
6. **Outside-Ebon-Hawk Kreia Talk Hook:**
   - When talking to Kreia in any module where `golem_narrative.can_offer_kreia_outside_meditation(&module, Some(&runner))` is `true` (or `run_golem_dialogue_script(runner, "pr_kr_c_med")`), launch `"pr_tel_kreia_m"` (completing it fires `pr_kr_medend`, setting `PR_KREIA_EXT_FSIGHT: 1 -> 2` and `000_Kreia_Sight: 0 -> 1`).

---

## 4. Reference: Verified Telos Faction Globals (`@scout` Lookup C, `#99`)

Preserved here for the upcoming Telos Citadel / Surface Faction Reputation layer (read-only against real retail KOTOR II `GLOBALVARS.res` flags):

- **TSF / Bounties:** `202TEL_Bounty_Killers` (`4` active -> `6` killed), `200TEL_Killers_Dead`, `202TEL_Batono`, `200TEL_Smuggling`, `200TEL_Sting`, `200TEL_Falt_Arrest`, `201TEL_TSF_Dead`, `201TEL_Q_Gren`, `202TEL_BatuRem`.
- **Exchange:** `203TEL_ExchangeChoice`, `203TEL_Exchange_M`, `202TEL_Samhan_Gone`, `202TEL_Luxa`, `207TEL_Destroy_Luxa`, `203TEL_Slusk_Dead`, `200TEL_B4D4_T1N1`, `207TEL_Benok`.
- **Ithorians:** `203TEL_Habat`, `200TEL_Moza`, `200TEL_Moza_Help`, `204TEL_Attack_Spawned`, `204TEL_Mercs_Dead`, `231TEL_Shield_Network`.
- **Czerka:** `203TEL_Czerka_Attack`, `203TEL_Chano`, `203TEL_Mainframe_Seal`, `203TEL_T1N1_Done`, `203TEL_Mercs_Dead`, `201TEL_Shuttle_Ready`, `200TEL_Control`, `232TEL_Shuttle`.
