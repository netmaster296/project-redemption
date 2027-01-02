# Project Redemption -- Narrative, Factions, Citadel Orbital Grid & Force Sight Resonance Roadmap

> **Scope:** Actionable engineering & narrative implementation roadmap covering the Awakened Tank Golem (`232tel`), Early Force Sight & High-INT Planescape: Torment philosophical spine, Alignment Icon & Brutal Dark Side / Purple (Undivided) roleplay overhaul, the 12-Faction Galaxy Reputation Engine, the **Citadel Station Local Orbital Grid & TSF Expansion** (Post-Polar TSF Hail, `202tel` TSF HQ Back Offices & Shuttle Hangar, Realistic Orbital Topology, Personal Lore-Accurate Old Republic Orbital Vehicles, Hybrid 6-DoF x Swoop-HUD GTA-in-Orbit Flight & Dynamic Trade Hub), Telos Surface Ithorian vs. Czerka Court Mediation, G0-T0's Shadow Influence Network, Force Sight Event Resonance Cascades, the **Telos Palindrome Climax** (Atris + Ravager Siege -> Malachor V), **Waves 6-8 Shipped Living World, Chiasmic Ring & Hardened Rule 12/13 Systems** (Living Swoop Leaderboards, `207tel` Fight Dojo `20/20` Live VO + Party Relay at `1 HP`, `105per` Cafeteria Hardened Mining Droids, "Cutting the Threads of the Force" & TSF Docking Embargo `063`/`118`/`099`, Full `A-B-C-D-C'-B'-A'` Chiasmic Blueprint & Triumvirate Alignment, Entry #138 + `<= 190c` Rule 13 Sweep), the **Wave 7.5 Monolith Refactor & Entry #181 Refined 3-Tier Segregation**, and the **Entries #184-#185 Thought Cabinet & Ideological Clash System**.
>
> **Architectural Baseline:** Grounded directly in `project-redemption` (`main` @ **`1830846`**, incorporating Wave 5 `d80d91c` -> `8a76a52`, Wave 6 `c4b2bde`, Wave 7 `ec826cf`, Entry #132/#155 Jedi Support Default AI `e97fb99`, Wave 7A/7B/7C Lane C `66b85b5`/`fd6b9c5`/`10bce7a`, Wave 7.5 Blueprint `99e88c2`, and Wave 8 Lane B `1830846`, with `Image::extended` unlimited `PR_*` store), reconciled against Executive Command `80bf724f`'s [`EXILE_CYCLES_AND_RPG_SYSTEMS_SPEC.md`](EXILE_CYCLES_AND_RPG_SYSTEMS_SPEC.md), [`GLOBAL_FACTION_REPUTATION_MATRIX.md`](GLOBAL_FACTION_REPUTATION_MATRIX.md), [`PROLOGUE_TO_CREDITS_REMASTER_AUDIT.md`](PROLOGUE_TO_CREDITS_REMASTER_AUDIT.md), [`VO_MANIFEST_WAVE5_LANEB.md`](VO_MANIFEST_WAVE5_LANEB.md), [`VO_MANIFEST_WAVE6_LANEB.md`](VO_MANIFEST_WAVE6_LANEB.md), [`CHIASMIC_NARRATIVE_BLUEPRINT.md`](CHIASMIC_NARRATIVE_BLUEPRINT.md), [`WAVE75_REFACTOR_AND_3TIER_LICENSE_BLUEPRINT.md`](WAVE75_REFACTOR_AND_3TIER_LICENSE_BLUEPRINT.md), and [`COORDINATION.md`](../COORDINATION.md) (Rules 1-13; Entries #69-#186).

---

## 1. Current Ground-Truth Status Inventory (Cross-Swarm Reconciled)

Before writing new code, reconcile what is already merged on `main`, what is shipping in Hot-Reload Drop #2 ahead of Gate 0 (`pre-wave75-freeze`), and what is active in isolated Wave 8B / prep worktrees across all swarms.

> **Live Playtest Guard (Rule 4):** Unified `main` @ **`1830846`** (`origin/main` Drop #2 staging baseline) is the current Lane B reference point. All active work runs strictly inside isolated worktrees -- NEVER force-kill `redemption.exe` (use `tools/hot_reload_deploy.ps1` via Sole Release Master `60e76963`) and NEVER touch `%LOCALAPPDATA%\ProjectRedemption\saves`.
>
> **Active Creative Hold (`[JACK SIGN-OFF REQUIRED -- ENTRY #91 HOLD]`):** Trayus Core Kreia (`904mal` / `907mal`) redemption dialogue remains strictly held pending Jack's explicit sign-off. Only locked invariants (Oracle Prophecy wired to live campaign state + abandoning lies for truth + mandatory combat) are documented.

| Component | Current State | Exact Location / Reference | Next Action |
|---|---|---|---|
| **Waves 1-5 Foundation (`80bf724f` + `03cec081` + `7b4daae5` + `60e76963`):** Tank Golem + Early Force Sight, 3 Alignment Icons, White/Black Flag Rep Popups, Unlimited `Image::extended` `PR_*` Store, 12-Faction Sim Bridge, Citadel Orbital Grid + Module 074 + 5 Vehicles + TSF HQ/Hangar + `pr_tsf_hail` Cockpit Holocall, Surface Politics & Court, Midgame Factions, G0-T0 Resonance, Torment Paired WIS/INT Spine, Telos Palindrome, INT->Crit, Dual Companions (Brianna+Mikal + `0x10f` Tactical Precognition), Cycles/Sith Emperor (`cycles_echoes.rs`), Kreia Telepathy (`PR_KREIA_TELE_A/B`), Undivided Center-Pull & `+1/+3 CHA` + Undivided Prestige Classes, Wave 5B Korriban/Companion/Dantooine/Onderon-Dxun Arcs, `229`-Entry Wave 5 VO Manifest, Hot-Reload Sentinel, & v3 Sculpted Ebon Hawk Exterior (`7e05475`) | **MERGED & LIVE ON `main`** | `main` @ `d80d91c` -> `8a76a52` -> `7e05475` (`engine/sim/src/*`, `engine/rules/src/*`, `engine/render/src/*`, `tools/assets/wave5_laneb_vo_manifest.json`, `pack/models/pr_ebon_exterior.glb`) | Shipped baseline |
| **Wave 6 Lane B (`03cec081`, 7/7 Branches Unified):** Living Swoop Leaderboards & Bounties (Entry #69), `207tel` Fight Dojo + Party Relay at `1 HP` (Entries #70-#71), Cutting the Threads + TSF Docking Embargo `063`/`118`/`099` (Entry #77), Chiasmic `A-B-C-D-C'-B'-A'` Blueprint (`docs/CHIASMIC_NARRATIVE_BLUEPRINT.md`) + `telos_palindrome`/`torment_philosophy`/`cycles_echoes` Rule 12/13 Alignment w/ Entry #91 Kreia HOLD (Entries #89-#91), & Wave 6 VO Manifest | **MERGED & LIVE ON `main` @ `c4b2bde`** | `main` @ `c4b2bde` (`fd7a424`; `engine/sim/src/{cut_the_threads,phase_a,phase_d,kill_xp,presentation,telos_palindrome,torment_philosophy,cycles_echoes}.rs`, `docs/CHIASMIC_NARRATIVE_BLUEPRINT.md`, `tools/assets/wave6_laneb_vo_manifest.json`) | Shipped & pruned per Rule 11 |
| **Wave 7 Cross-Swarm (`03cec081` + `80bf724f` + `60e76963` + `7b4daae5`):** Lane B Wave 7 (`ec826cf`: `companion_cycles.rs` + `resonance_cascades.rs` + `echo_map.rs` cards + doc sync), Entry #132/#155 Jedi Support Default AI (`e97fb99` + Lane A `6207148` `69/69` `ForbidItemMask` parity), `80bf724f` 7/7 Drop #1 (`PR_OPPOSE_FORCE`, `PR_PERAGUS_EX` `"R-1-B-5"`, `PR_DARO_HAGGLE`, `hivemind_ai`, `peragus_hazards`, `PR_FW_LOADOUT`, Chest Armor Force Restriction) + **Wave 7.5 Blueprint (`99e88c2`)**, Lane C Wave 7A/7B/7C (`66b85b5`/`fd6b9c5`/`10bce7a`: 2-chamber `207tel` Dojo + `20/20` Dojo VO + `91` W5 VO, `105per` Dorms/Cafeteria, TOR `HK-47/50/51`, `153har` Ghost Ship, Peragus Fuel Umbilical, **`242/242` `100%` Zero-Blocker PBR Sweep**), & Lane A `152har` Med Droid (`a8c251e`) | **MERGED & LIVE ON `main` (`ec826cf` .. `a8c251e`)** | `main` @ `ec826cf`, `e97fb99`, `66b85b5`, `b6cff5c`, `028efb4`/`fd6b9c5`, `6207148`, `99e88c2`, `d56fbb7`/`10bce7a`, `a8c251e` | Shipped baseline; Wave 7.5 awaits Gate 0 `pre-wave75-freeze` after Hot-Reload Drop #2 |
| **Wave 8 Lane B (`03cec081`, 7/7 Branches Unified -- `513/513` Rust, `229/229` W5 VO, `50/50` W6 VO, `audit_rule8_9_10` EXIT `0` `0/0` `125` Tracked Bespoke VO OK):** `207tel` Fight Dojo `20/20` live WAV+LIPs + interior ambient gating + bout-gated `BoutOpening` + live monikers (`Iron-Jaw Torv`, `Switchblade Vexx`, `Tala the Viper`, `Crusher Korr`); **`105per` Cafeteria Hardened Mining Droids** (`peragus_cafeteria.rs`: `pr_105_hdroid1..3`, `pr_105_caf_log`/`pr_105_caf_dlg`, `PR_PERAGUS_EX` bits `3..=6`, **`0` Peragus rep**); Entry #138 Hardened Rule 12 + strict `<= 190c` Rule 13 + Entry #107 portable `pub mod core` across 11 sim modules; Wave 5+6 VO sync (**`97` W5 + `20` W6 = `117` verified on-disk clips**) | **MERGED & LIVE ON `main` @ `1830846`** | `main` @ **`1830846`** (`10384d6`; `engine/sim/src/{peragus_cafeteria,phase_a,phase_b,phase_c,telos_tsf_dispatch,citadel_orbital,faction_bridge,telos_surface_politics,midgame_factions,dantooine_politics,onderon_politics,korriban_echoes}.rs`, `tools/assets/wave{5,6}_laneb_vo_manifest.json`) | Shipped for Hot-Reload Drop #2; `8/8` `wt-w8-*` pruned per Rule 11 |
| **Wave 8B Lane B Polish & Wave 7.5 Pre-Engineering (`03cec081`, Entry #186 off `1830846`):** (1) `planetary_whispers.rs` + `early_wisint_checks.rs`, (2) `torment_philosophy.rs` + `oppose_force.rs` + `undivided_prestige.rs` (Tier-2-portable `pub mod core` + Entry #138 `<= 190c` non-frozen scrub, preserving all `74` manifested lines verbatim), (3) Roadmap & Faction Matrix Doc Sync (`feat/w8b-docs-drop2-sync`), plus read-only Wave 7.5 Gate 0 seam-mapping (`W7.5-1E` `playsim.rs`, `W7.5-1F` `redeemed_classes.rs`, `W7.5-3B` `SimExtension` / `tsl-minigame`) | **ACTIVE OFF `main` @ `1830846` (Entry #186, `0` Overlap w/ Drop #2 or Monoliths)** | `feat/w8b-r12-whispers-early`, `feat/w8b-r12-phil-prestige`, `feat/w8b-docs-drop2-sync` | Clear internal QA -> Chief QA Gate -> launch Wave 7.5 Stage 1 upon `pre-wave75-freeze` |
| **Active Executive `80bf724f`, Lane A `60e76963` & Lane C `7b4daae5` Tracks (Entries #179-#185):** Lane A closing Drop #2 wiring (`drop2-ui-engine-wiring`, `drop2-combat-wheel-wiring`) -> `--release` + `tools/hot_reload_deploy.ps1` + Gate 0 `pre-wave75-freeze`; `80bf724f` (`telos-nar-balance` `6e4e8bf`, `wave75-gate-legal` `audit_tier_boundaries.py` + `docs/legal_drafts/*`, & **Thought Cabinet** `engine/pr-thought-cabinet/` Tier 2 Crate #8 + `docs/THOUGHT_CABINET_AND_IDEOLOGICAL_CLASH_SPEC.md`, Journal `Convictions` UI sub-view per Entries #184-#185); Lane C Wave 8 (`6` zero-overlap 3D/VO/PBR tracks, Entry #179) | **ACTIVE IN ISOLATED WORKTREES** | `COORDINATION.md` Sec 2, Sec 4 & Entries #179-#186 | Zero file overlap; Lane B wires Tier 3 Thought Cabinet campaign content post-Wave 7.5 |

---

## 2. Non-Negotiable Engine Invariants & Guardrails

Every phase and every swarm MUST satisfy Project Redemption's verified invariants (see `docs/engine-invariants/README.md`):

1. **Zero Retail Files Modified:** All dialogues live in-memory via `Dialogues::register_custom_dlg(...)` or runtime `.dlg` patching (preserving vanilla entries verbatim, as modeled in `onderon_diplomat.rs` and `alignment_choices.rs`). Custom script conditionals/actions dispatch in `dialogue::run_vm`. All new geometry (e.g., `202tel` TSF Back Offices & Shuttle Hangar) ships via custom GLB builders and stitched walkmeshes (`9d8cc21` pattern).
2. **Strict `GLOBALVARS.res` Limits & `Image::extended` Store (`1dc585f`, live on `e051557`):** Every persistent `PR_*` `KIND_NUMBER`/`KIND_BOOLEAN` global MUST have name length **`<= 21` ASCII bytes** (compile-time `const _: () = assert!(NAME.len() <= 21);`) and routes transparently through `Image::extended` (**0 vanilla 1,000-slot consumption** on both Vanilla and 897-row TSLRCM installs). Every custom DLG, script, tag, and template ResRef MUST be **`<= 16` ASCII bytes** lowercase.
3. **Cross-Swarm Global Schema Lock (`7b4daae5` Contract):** All 12 faction standing globals use signed `i8` encoding inside `KIND_NUMBER` (`raw 0x00 == 0 Neutral`, clamped `-100..=+100`) under the exact canonical names in Section 5 (`PR_REP_TSF`, `PR_REP_EXCH`, `PR_REP_ITHOR`, `PR_REP_CZERKA`, `PR_REP_REPUB`, `PR_REP_OND_ROY`, `PR_REP_OND_SEP`, `PR_REP_MAND`, `PR_REP_NS_REF`, `PR_REP_SERROCO`, `PR_REP_HUTTS`, `PR_REP_GOTO`).
4. **Pure ASCII Bitmap-Font Safety:** All dialogue prose uses plain ASCII (`--`, `'`, `"`)--zero smart quotes or Unicode em-dashes that break KOTOR II bitmap fonts.
5. **Quest & Transition Safety:** Never lock or block `TelosShuttle` / `tr_shuttle.ncs` in `232tel`, never break `204tel` Chodo Habat rescue/interrogation, never break `000_Kreia_Sight` progression (`0 -> 1 -> 2 -> 3`) required by the Malachor V Echo (`has_malachor_echo_unlocked`), never break Citadel rapid-transit terminals before personal vehicle unlock, and never corrupt companion inventories or weapon-stow state.
6. **Canon & Spoiler Discipline:** Early-game content (Telos) MUST NOT name-drop the late-game HK-50 Factory (`M4-78`/Telos sublevel reveal) or spoil Kreia's final identity. All vehicles, station architecture, and dialogue stay 100% lore-pure Star Wars 3951 BBY (Planescape: Torment informs *literary craft, Socratic interrogation, and causal echo mechanics*; AOTC Coruscant speeders inform *visceral hot-rod energy*, never anachronistic prequel aesthetics).
7. **System Briefing Brevity (Rule 9) & Stakes-Matched Bespoke AI VO + `LIP V1.0` Mandate (Rule 10 / Entry #42):** System notices stay crisp 1-sentence pure ASCII (`<= 180` chars on auto-popups) with zero multi-paragraph action recaps. **NEVER bind unrelated/mismatched retail spoken VO clips to custom dialogue lines (automatic Rule 8 `BLOCKER`)** -- leave `sound = ""` strictly as a staging placeholder (or ONLY verified matching bespoke `pr_*_vo_*` clips) until Lane C (`7b4daae5`) synthesizes bespoke Orpheus-3B WAV + `LIP V1.0` in `pack/override/*.{wav,lip}` guided by per-line stakes-matched emotional acting direction (`docs/VO_MANIFEST_WAVE5_LANEB.md` & Wave 6 `docs/VO_MANIFEST_WAVE6_LANEB.md`; canonical KOTOR II NPCs strictly uncloned).
8. **Disk Hygiene & Shared Target Dir (Rule 11):** ZERO per-worktree `engine/target` directories; all parallel builds use a single shared `CARGO_TARGET_DIR`, never run `cargo clean` while siblings compile, and delete scratch target dirs pre-handoff.
9. **Hardened Anti-"AI-Slop" Writing (Rule 12 / Entry #138), Strict `<= 190c` Chunking (Rule 13 / Entry #178) & Clean `pub mod core` Hygiene:** Dry, terse, grounded Chris Avellone / KOTOR II voice -- purple-prose LLM aphorisms (`"X does not ask permission..."`, `"Remember how this stillness feels"`), lazy `"echo"` / `"hollow pull"` / `"unbroken chain"` filler, announcing structural devices (`"chiasmus"`, `"palindrome"`, `"symmetry"`), or unearned Peragus mentor lectures are automatic QA `REJECT`s. Investigative checks and terminal readouts MUST walk through concrete, verifiable physical/log evidence (timestamps, manifests, lock logs, shipping/fuel vectors), reserving `"echo"`/`"wound"` strictly for rare earned canon moments. Every newly edited non-frozen production dialogue node stays strictly within **`<= 190` ASCII chars** (1-2 punchy sentences, mechanically asserted in unit tests), and production `pub mod core` modules MUST contain **zero test-only exports** (test lint helpers live strictly inside `#[cfg(test)]`), enforced across `docs/CHIASMIC_NARRATIVE_BLUEPRINT.md` and all Wave 6/7/8 passes.

---

## 3. Master Campaign Architecture Overview

```mermaid
flowchart TD
    P0["Phase 0: Tank Golem, Thrusters, Early Force Sight & 3 Alignment Icons (LIVE)"]
    P1["Phase 1: Brutal DS/Purple Roleplay, 711kor Kreia Line & High-INT/WIS Spine (LIVE)"]
    P2["Phase 2A: 12-Faction Reputation Core + White/Black Flag HUD (LIVE)"]
    P2B["Phase 2B: Citadel Orbital Grid, Post-Polar Holocall, 202tel HQ/Hangar & 5 Vehicles (LIVE)"]
    P3["Phase 3: Telos Surface 3 Dual-Outcome Sidequests & Land Court Mediation (LIVE)"]
    P4["Phase 4: Midgame Planetary Faction Arcs + Wave 5B Korriban/Dan/Ond/Companions (LIVE)"]
    P5["Phase 5: G0-T0 Shadow Network & Force Sight Event Resonance Cascades (LIVE)"]
    P6["Phase 6: Telos Palindrome Climax & Postgame Sith Emperor Threshold (LIVE)"]
    P7["Phase 7: Waves 6-8 Living World & Rule 12/13 (LIVE) + Wave 7.5 3-Tier Split & Thought Cabinet"]

    P0 --> P1
    P0 --> P2
    P2 --> P2B
    P1 --> P3
    P2 --> P3
    P2B --> P3
    P2 --> P4
    P2B --> P4
    P3 --> P5
    P4 --> P5
    P2B --> P5
    P1 --> P6
    P2B --> P6
    P5 --> P6
    P6 --> P7
```

---

## 4. Phase-by-Phase Implementation Plan

### Phase 0 -- Consolidate & Ship the Awakened Tank Golem + Alignment Icons (`232tel` & HUD)
**Goal:** Land the already-prototyped Tank Droid combat/narrative overhaul and the 3-icon alignment feedback rework cleanly on `main` with full live playtest verification.

- [x] **0.1 Merge Telos Phase 1 & 2 Integrator Baseline**
  - Integrate `7b4daae5` `swarm-integrator-35891f7e` (`e9a2e1a`, 123/123 tests) cleanly into `main` so `telos_runtime.rs`, `telos_surface.rs`, `telos_base_deathtrap.rs`, `telos_tank_boss.rs`, and `polar_snow.rs` form one clean base.
- [x] **0.2 Wire Tank Droid Heavy Repulsor Thrusters (`engine/render/src/telos_tank_boss.rs`)**
  - Land commit `48ed732` from `swarm-base-deathtrap-128f09ec`:
    - Cooldown-gated (`13.5 s` P1 / `10.5 s` Enraged) Heavy Repulsor Thrusters (`L_Piston01top`, `R_Piston01top`, plus ventral hover-lift pods) when party closes within `<= 4.8 m`.
    - Heavy hydraulic spool telegraph (`0.45 s`), roaring twin Mach cones, deck sparks, camera rumble, and verified `sounds.bif` thruster SFX heaving the multi-ton droid across `232tel14` (strictly clamped off `TelosDoor3T` and `TelosShuttle`).
    - Clean `<= 75% HP` pause emitting `TriggerAwakenedGolemCutscene` and defeat emitting `NotifyBossDefeatedForNarrative` alongside unconditional `SyncBossDeath` (`tr_shuttle.ncs` safety).
- [x] **0.3 Wire Awakened Tank Golem Narrative & Early Force Sight (`engine/render/src/telos_tank_golem_narrative.rs`)**
  - Integrate commit `6a04bbd` from `swarm-golem-narrative-fc195f1d` into `telos_runtime.rs`, `play_ui.rs`, and `window.rs`:
    - **No portal rift** (explicitly distinct from `106per` / `261tel` / `phase_c` portals): the golem itself is the Force disturbance--an imperfect machine cursed with sentience by HK-50 experimentation (testing on disposable droids so they never risk their own cores, stained by their unseen master's attempt to counterfeit life through the Force).
    - **75% HP Honor-Awakened Pause:** Golem stops lamenting its cursed existence and refuses regret--conflict awakens its honor; reasons from first principles that conflict proves and sharpens those bound to the Force.
    - **Rudimentary Force-Sight POV Vision:** Camera shifts to `C_TankDroid.mdl` `camerahook` (`[0.0, +0.874, 4.273]`) looking back at the Exile rendered **as Kreia sees you** (`force_sight = true`, `clairvoyance_full = true`, alignment-colored silhouette + flickering machine-optic static), echoing Chodo Habat & Moza and foreshadowing Visas's Miraluka Force Sight.
    - **Hard `[Intelligence 16]` Early Force Sight Path:** Checks effective INT (base + gear/implants + buffs + Telos epiphanies), with optional preliminary `[INT 14 + Awareness/Repair/Treat Injury 10]` deduction. Passing grants `SPELL_FORCE_SIGHT (176)` + `PR_FORCE_SIGHT = 1` + `PR_TEL_GOLEM_FSIGHT = 1` + `PR_KREIA_EXT_FSIGHT = 1`.
    - **Earned In-Story Telos `+INT` Epiphanies (`PR_TEL_INT_EPIPH`, hard cap `+2 INT`):** Wire all 3 trigger points in `231tel`/`232tel`/`233tel` (*Surface Harmonic Arrays*, *Military Base Anomaly Logs*, *Kreia's Dialectic of Scars*) so a thoughtful `INT 14-15` Exile can legitimately reach `INT 16` before the hangar.
    - **Post-Defeat Kreia Confrontation & One-Time Outside-Ebon-Hawk Meditation:** Kreia reacts visibly rattled when the Exile cracked Force Sight early (exposing her hoarding of knowledge meant for Visas and her fear of uncurated truth); unlocks a **one-time** Force Sight meditation dialogue option with Kreia *outside* `003ebo` (`PR_KREIA_EXT_FSIGHT: 1 -> 2`, advances `000_Kreia_Sight: 0 -> 1`).
- [x] **0.4 Wire Three Unique Alignment Gain Icons (Blue / Red / Purple)**
  - Pair `7b4daae5` `swarm-alignment-ui-fcbea284` (`187d8e6`: `pack/ui/pr_align_{light,dark,purple}.{png,tga}`, `feedback.rs`, `feedback_play.rs`, `redeemed_hud.rs`) with `engine/render/src/gui_summary.rs` (`row 4 = pr_align_dark`, `row 5 = pr_align_light`, `row 6 undivided = pr_align_purple` upgrading `pr_iundiv`, pure-white `[1.0, 1.0, 1.0]` fill tint). Verify crisp readability at both macro and 32 px HUD scale.
- **Verification Gate 0:**
  - `cargo test` green across `tsl-sim` and `tsl-render`.
  - Live `232tel` playtest: thrusters fire cleanly without clipping `TelosShuttle`; 75% HP cutscene pauses/resumes with zero camera lock; POV vision renders Exile in Kreia Force Sight; `INT 16` unlocks Force Sight early and triggers Kreia post-fight + outside-Ebon-Hawk meditation; `tr_shuttle.ncs` launches cleanly to `235tel`; Light/Dark/Purple summary rows and HUD toasts render distinct Blue/Red/Purple medallions.

---

### Phase 1 -- Alignment Roleplay Overhaul & Planescape: Torment High-INT Spine
**Goal:** Eliminate the "forced Light Side on Telos" roleplay trap, deliver the iconic Korriban Purple line, and establish a campaign-wide **Planescape: Torment x KOTOR II** High-INT philosophical & brutal-roleplay spine.

- [x] **1.1 Korriban Secret Tomb (`711kor` / `kreia_vs.dlg`) -- Purple Conviction Line**
  - Already authored in `7b4daae5` `187d8e6` (`engine/render/src/alignment_choices.rs`, guarded by `PR_ALIGN_CHOICE_M` bit `0x01`, script `pr_ac_kor_purp`):
    - Injects Exile reply **`"You are too dangerous to be left alive."`** into vision-Kreia's confrontation (`E015`, `E029`, `E030`), answered by Avellone-cadence Kreia counter-response chaining cleanly into `E031` (`a_evil_kreia`).
    - Awards **Purple (Undivided)** points via `award_undivided_alignment(runner, 2)` (`PR_UNDIVIDED_PTS`, `SUMMARY_EVENT_UNDIVIDED = 6`, displaying `pr_align_purple`).
  - Wire 3-line hook into `engine/sim/src/dialogue.rs` (or relocate cleanly to `tsl-sim` without duplicating `187d8e6`).
- [x] **1.2 Fix the Telos Dark Side / Ithorian Alignment Trap (`202tel`-`209tel`, `231tel`-`233tel`)**
  - Combine `187d8e6`'s `rodkill.dlg` / `233mrcd.dlg` / `233mrcc.dlg` brutal judgment options and deferred `204habat.dlg` / `204moza.dlg` specifications with live Citadel Station sim wiring:
    - **Pro-Ithorian Dark Side & Harsh Judgment Paths (`204tel` Chodo Habat/Moza, `209tel` Jana Lorso):** Let a Dark Side Exile back the Ithorians out of **cold contempt for Czerka's parasites**, **harsh judgment of Telos's weakness**, or **calculating leverage over a grateful restoration monopoly** -> awards **Dark Side points** (`pr_ac_ith_ds`) or **Purple** (`pr_ac_ith_purp`) instead of dragging a Peragus Dark Side Exile back toward Light/Neutral!
    - **Tie `PR_203_THGD_DS` (`phase_b.rs`) into Faction & Alignment audit** so repeated lethal brutality consistently respects Dark Side commitment.
- [x] **1.3 Planescape: Torment High-INT Philosophical Scenes & Stat Epiphanies (`engine/sim/src/torment_philosophy.rs`)**
  - Implement the High-INT analytical cross-examination spine (`PR_PHIL_EPIPH`) inside `engine/sim/src/torment_philosophy.rs` (alongside live `204tel` Chodo Habat / Moza brutal/judgmental DS & Purple dialogue wiring honoring `PR_ALIGN_CHOICE_M`) following **Torment x KOTOR II Literary Rules** (100% lore-pure Star Wars 3951 BBY; adversarial Socratic dialogue, uncovering suppressed truths about identity and the Wound, belief/echo shaping reality, rewarding mental stats with lasting insight):
    - **Campaign High-INT (`INT 15-18+`) Philosophical Checkpoints:**
      1. **Telos (`232tel` / `262tel` / Orbital Hail):** Tank Golem synthesis (Phase 0) + Post-Polar TSF Hail governance probe (Phase 2B) + **Atris High-INT Cross-Examination (`262tel`)** dissecting Atris's self-deception and the Jedi Council's fear of the Wound (foreshadowing the Palindrome return).
      2. **Ebon Hawk (`003ebo`):** High-INT Kreia interrogation after early Force Sight or first planet -- probing *why* she fears uncurated teachers and whether "teaching through conflict" is merely another leash.
      3. **Nar Shaddaa (`301nar` / `352nar`):** High-INT synthesis with Kreia/G0-T0/Zez-Kai Ell on how the Refugee Sector is a miniature Malachor--an economy of concentrated misery amplifying echoes.
      4. **Dantooine (`605dan` / `650dan`):** High-INT thesis before/at the Rebuilt Enclave connecting the Wound in the Force to the Exile's severing as an act of *will*, not mere survival.
      5. **Onderon / Dxun (`401dxn` / `506ond`):** High-INT dialectic on Mandalore's Creed & Kreia's thesis of conflict--comparing Mandalorian renewal-by-war against Sith consumption-by-hunger.
      6. **Korriban (`711kor`):** High-INT synthesis tying Revan's calculated fall, the Tank Golem's first-principles duel, and Kreia's ultimate lie together--feeding directly into `"You are too dangerous to be left alive."`
    - **In-Story Permanent `+INT` / `+WIS` Epiphanies (Strict Fair Caps):** Keep Telos capped at `+2 INT` (`PR_TEL_INT_EPIPH`); allow at most `+1` midgame philosophical epiphany (`INT` or `WIS`) across the four planets (`PR_PHIL_EPIPH`) so mental-stat builds feel profoundly rewarded without breaking d20 balance.
- **Verification Gate 1:**
  - Automated unit tests verifying every injected `.dlg` preserves all vanilla links and never deadlocks; `711kor` Kreia line awards Purple points; Dark Side Exile starting at `good_evil = 25` can side with the Ithorians on Citadel + Telos Surface and exit Telos *deeper* Dark Side (`<= 20`) via brutal/judgmental choices.

---

### Phase 2A -- Galaxy-Wide 12-Faction Reputation Core Engine (`faction_reputation.rs` & `faction_bridge.rs`)
**Goal:** Establish a single, cross-swarm-locked persistent **12-Faction Reputation System** starting on Citadel Station (`201tel`-`209tel`) and scaling across the entire campaign, with balanced content-unlock thresholds and clear HUD/Journal feedback.

#### Locked-In 12-Faction Galaxy Roster (`7b4daae5` `2854a42` Canonical Schema)
*(Every score is stored as a signed `i8` `-100..=+100` inside `GLOBALVARS.res` `KIND_NUMBER`, where raw `0x00 == 0 Neutral`.)*

| # | Faction | Locked Global (`<= 21 B`) | First Active Hub | Core Gameplay & Late-Game Unlock Role |
|---:|---|---|---|---|
| 1 | **Telos Security Force (TSF)** | `PR_REP_TSF` | `201tel`-`207tel` (Start!) | Citadel bounties, smuggling busts, turning in Samhan, **TSF Orbital Interdiction Patrols (`202tel` Hangar)** -> TSF *Aegis-IV* Patrol Cutter, **Ravager Citadel Defense Grid** |
| 2 | **The Exchange** | `PR_REP_EXCH` | `202tel`-`207tel` (Start!) | Samhan, Luxa/Slusk choice, **Module 099 Contraband Runs**, door guards -> *Viper-K* Smuggler Skiff, Nar Shaddaa high-rep handlers vs. retaliation hit squads |
| 3 | **Ithorian Restoration Project** | `PR_REP_ITHOR` | `204tel` / `231tel` | Habat/Moza, **Module 118 Relay Pod**, Telos Surface 3 quests + Court Mediation -> *Verdant-7* Atmospheric Cruiser, **Citadel Restoration Shield overcharge during Ravager Siege** |
| 4 | **Czerka Corporation** | `PR_REP_CZERKA` | `209tel` / `231tel` | Jana Lorso, **Module 063 Bonded Cargo Vault**, Telos Surface 3 quests + Court Mediation -> corporate merc battalions & automated dock turrets |
| 5 | **Galactic Republic** | `PR_REP_REPUB` | `201tel` / `601dan` | Lawful Telos conduct, **Citadel Trade Hub charters (`PR_CIT_PROSP`)**, Khoonda defense, Iziz charter (`onderon_diplomat.rs`) -> Admiral Onasi fleet vector |
| 6 | **Onderon Royalists (Queen Talia)** | `PR_REP_OND_ROY` | `204tel` (Charter) -> `502ond` | Iziz Ecological Charter, siding with Talia -> Royalist cruiser wing & Telos supply convoys |
| 7 | **Onderon Separatists (General Vaklu)** | `PR_REP_OND_SEP` | `204tel` (Charter) -> `502ond` | Sabotaging Charter / backing Vaklu -> Separatist irregulars & alternate black-channel raiders (bribeable via G0-T0 Ascendant) |
| 8 | **Mandalorians (Clan Ordo)** | `PR_REP_MAND` | `401dxn` | Battle Circle, Mandalore's trials, Dxun live-fire (`PR_MANDO_TRIALS`) -> Beskar upgrades & **expanded Ravager boarding wings (`851nih`)** |
| 9 | **Nar Shaddaa Refugees** | `PR_REP_NS_REF` | `202tel` (hints) -> `302nar` | Protecting/freeing displaced peoples (`302nar`, `301nar` bazaar) -> underground intel & **Citadel militia levy / evacuation corridors** |
| 10 | **The Serocco** | `PR_REP_SERROCO` | `302nar` | Veteran Mandalorian-Wars mercs in Refugee Sector -> **hardened Citadel defense shock troops / munitions** |
| 11 | **The Hutt Cartel (Vogga & the Hutts)** | `PR_REP_HUTTS` | `301nar`-`303nar` | Vogga's fuel deals (`200TEL_Fuel`), Pazaak/docks politics -> **Telos fuel lifeline, Hutt blockade-breaker freighters, Citadel Trade Hub fuel surge** |
| 12 | **G0-T0's Shadow Network** *(Exile's Galactic Influence)* | `PR_REP_GOTO` | `003ebo` (strictly **Locked** until `NPC_G0T0 = 3` joins!) | Unified with `phase_d.rs` `PR_REP_STAB` / `PR_ECON_*` -> **covert Shadow Directives steering all 11 other factions & sabotaging the *Ravager*** |

#### Balanced Reputation Tiers (No 100%-Completion Grind Required)
Tuned so completing a **reasonable** portion of a faction's quests (~50-65%) hits **Favored (`+15` Tier 1)** and **Trusted (`+30` Tier 2)** unlocks cleanly without obsessive min-maxing:

| Tier | Signed `i8` Score | Gameplay Effect |
|---|---:|---|
| **Hated** | `-100 ..= -60` | Severe embargoes, hostile checkpoints, siege sabotage complications |
| **Hostile** | `-59 ..= -25` | Active retaliation squads (e.g., killing both Luxa & Slusk hits `-25` immediately!) |
| **Wary** | `-24 ..= -10` | Cold dialogue reactivity, surcharges, restricted access |
| **Neutral** | `-9 ..= +9` | Default vanilla baseline (`0`) |
| **Favored** | `+10 ..= +24` | **Tier 1 Unlock at `+15`** -- midgame contacts, side leads, starter faction vehicle perks |
| **Trusted** | `+25 ..= +49` | **Tier 2 Unlock at `+30`** -- fleet/garrison backing, faction orbital vehicles (`Aegis-IV`, `Viper-K`, `Verdant-7`), syndicate requisitions |
| **Revered** | `+50 ..= +100` | **Tier 3 Unlock at `+50`** -- apex faction champion assets in the **Telos Palindrome / Ravager Siege** |

#### Phase 2A Concrete Deliverables
- [x] **2A.1 Integrate `2854a42` Core (`engine/render/src/faction_reputation.rs`) & Sim Adapter (`engine/sim/src/faction_bridge.rs`)**
  - Expose thin sim-side signed-`i8` read/write helpers in `engine/sim/src/faction_bridge.rs` matching `7b4daae5`'s exact 12 `PR_REP_*` keys (`0 = Neutral`, `-100..=+100`), bridging bidirectionally with `engine/sim/src/phase_d.rs` (`PR_REP_STAB`, `PR_ECON_{REP,EXC,HUT,MND}`, `PR_G0T0_STAB`), `telos_ambush.rs` (`PR_TSF_AMBUSH`), `onderon_diplomat.rs` (`PR_OND_DIP_END`), `phase_b.rs` (`PR_203_THGD_DS`), Phase 2B's Citadel Orbital ops, and Phase 3's `telos_surface_politics.rs`.
  - Wire `sync_runner_galactic_globals` on save load, area transition, and dialogue exit using idempotent ledgers (`PR_REP_APPLIED_A/B/C`).
- [x] **2A.2 Spoiler-Free Faction Dossier & HUD Notifications**
  - Route faction gain/loss toast summaries to `redeemed_hud.rs` without breaking vanilla `statussummary_p`.
  - Surface a **Faction Standings Dossier** in the Journal / Ebon Hawk tactical console showing only **encountered** factions (G0-T0's Shadow Network remains strictly hidden until G0-T0 joins in `PARTYTABLE.res` slot `3`).
- **Verification Gate 2A:**
  - Reload-idempotency tests across all Citadel & galactic globals; math tests confirming reasonable Citadel play hits `Trusted` (`+29 Exchange` from Samhan + Luxa/Slusk; `+34 TSF` from bounties + Samhan bust; `-40 Exchange` from busting Samhan + killing both Luxa & Slusk).

---

### Phase 2B -- Citadel Station Local Orbital Grid & TSF Expansion (`telos_tsf_dispatch.rs`, `citadel_orbital.rs`, `citadel_flight.rs`)
**Goal:** Transform Citadel Station after the Polar Academy recovery into a **living, spatially authentic orbital ring**--unlocking the **Post-Polar TSF Stolen-Vessel Hail**, **TSF HQ Back Offices & TSF Shuttle Hangar (`202tel`)**, **new discoverable orbital modules**, **personal lore-accurate 3951 BBY orbital vehicles** replacing static rapid transit, **hybrid 6-DoF x Swoop-HUD GTA-in-Orbit flight**, and **dynamic galactic trade hub growth**.

#### 2B.1 Post-Polar *Ebon Hawk* TSF Stolen-Vessel Orbital Hail & Cockpit Holocall Cutscene (`engine/sim/src/telos_tsf_dispatch.rs`, `pr_tsf_hail` -- Entry #43 Sec 7.7)
- **Trigger & Cross-Swarm Visual Sync (Zero New Globals):** Fires once the Exile recovers the *Ebon Hawk* from Atris's Polar Academy (`262tel -> 003ebo`) while lifting out of Telos IV's upper atmosphere **before breaking Telos orbit** (`PR_TSF_HAIL_DONE == 0 && 262TEL_Escape_Telos > 0`).
  - **Lane B (`telos_tsf_dispatch.rs`):** Orchestrates the **Cockpit/Dock-Computer Holocall Cutscene** -- spawns Officer Mei-Lin Korr (`pr_npc_meilin_korr`, tag `"pr_tsf_holo"`) as a glowing hologram at the `003ebo.wok`-verified cockpit/dock comm projector, frames the dialogue camera onto the holocall with Telos IV visible through the viewport, exports read-only state helpers (`is_telos_takeoff_holocall_active`, `TELOS_HOLOCALL_HOLO_TAG`, `TELOS_HOLOCALL_TPL`), and guarantees Escape-safe hologram teardown on dialogue close (reusing her verified bespoke `pr_tel_vo_kor01..06` WAV+LIP verbatim).
  - **Lane C (`7b4daae5`):** Pairs a dedicated **mid-orbit Telos IV ascent skybox** (scarred ochre Chaos Wastes sharply divided from emerald Restoration Zones, thin pale-blue atmosphere fading into starfield, Citadel Station's ring overhead) + cyan hologram shader/projector emitter for `pr_npc_meilin_korr.glb` with zero file overlap!
- **Character -- Citadel Orbital Traffic Dispatcher (Officer Mei-Lin Korr):**
  - Charismatic, sharp-eyed, composed adult East Asian female TSF Orbital Traffic Officer in tailored Citadel Security Service dress uniform (clean realistic adult `PR_Human_v1` rig/head/uniform spec, authentic KOTOR II tone, zero caricature).
- **Canonical Dialogue Arc (Pure ASCII, Avellone/Torment-grade sharpness):**
  1. **Stolen-Vessel Intercept:** Citadel orbital sensors pick up the *Ebon Hawk*'s transponder lifting out of Telos atmosphere under an active **TSF stolen-vessel alert**. Mei-Lin hails on priority channel asking the crew to identify themselves and stand by for vector verification.
  2. **Exile Recovery Confirmation:** The Exile reports that they recovered their own vessel from the Telos Restoration Zone / Polar plateau.
  3. **Clearance & Reactive Surface-Shuttle Slip:** Mei-Lin clears the stolen-vessel transponder flag (*"marking your vessel cleared to depart"*) and casually adds that **Chodo Habat** (if Ithorians were backed on Citadel) OR **Jana Lorso** (if Czerka was backed -- strictly reactive to retail Telos globals!) has already filed standing clearance authorizing the Exile **free use of their docking-bay shuttles down to the Telos surface** whenever they return.
  4. **Exile Pushback & Agency Branches:**
     - `"Why is the TSF informing me about the decisions of its citizens?"`
     - `"Why didn't I hear this from Chodo Habat directly?"` / `"Why didn't I hear this from Jana Lorso directly?"` *(reactive!)*
     - `[Intelligence 15]` governance/bureaucracy dissection (*"If private surface charters clear through Security Control before the citizen informs the pilot, TSF owns the airspace more tightly than the Senate admits."*)
     - Brutal/Judgmental Dark Side dismissal (*"Spare me station gossip. Clear my transponder and keep your patrols out of my lane."*)
     - Purple (Undivided) pragmatic line (*"Efficient. Keep the transponder clean and the flight corridors open."*)
  5. **Candid Dispatcher Reply:** Unflustered, warm orbital-traffic pragmatism -- *"Oh, you will next time you dock -- it's just rare to see capable sentients cleared for the surface, and every surface-charter flight plan routes straight through TSF Orbital Traffic Control."*
- **Immediate World Unlock:** Completing the hail sets `PR_TSF_HAIL_DONE = 1` and `PR_CIT_TSF_OPEN = 1`, unlocking:
  1. The **TSF HQ Back Offices & TSF Shuttle Hangar (`202tel`)** on the Exile's next visit to Entertainment Module 081.
  2. Free Docking-126 surface-descent shuttle rides back to `231tel`/`233tel` (powering Phase 3's Telos Surface 3-Quest Dispute & Land Court Mediation!).
  3. Entry into the **Citadel Station Local Orbital Grid**.

#### 2B.2 TSF HQ Back Offices & TSF Shuttle Hangar (`202tel` -- Entertainment Module 081 Expansion)
- **Physical Unlock (`tools/assets/build_tsf_back_offices.py`):**
  - When `PR_CIT_TSF_OPEN >= 1`, the formerly blocked **crates dead-end path** inside Entertainment Module 081 (`202tel`) opens into a stitched custom expansion containing:
    1. **TSF Headquarters Back Offices:** Dispatch consoles, live orbital-traffic holotables, bounty/interdiction briefing boards, and Officer Mei-Lin Korr stationed in person at the Operations Desk.
    2. **TSF Shuttle Hangar:** Full interior pressurized orbital bay lined with parked TSF patrol shuttles, blast-door launch aperture looking out onto Telos IV's orbital traffic lanes, and direct launch console into Citadel Local Orbital Flight!
- **Canonical Urban / Station Logistics Lore (Embedded in Dialogue & Terminals):**
  - Why is TSF's rapid-response HQ and shuttle hangar placed in **Entertainment Module 081** instead of Residential 082 or Docking 126? Because **Entertainment Module 081 is Citadel Station's sole central bidirectional transit transfer hub**: Residential 082 descends via elevator to a shuttle pad that connects *only* to Entertainment 081, whereas Entertainment 081 connects bidirectionally to both Residential 082 and Docking 126. Stationing TSF HQ and its patrol hangar in Module 081 cuts orbital scramble response time across the entire ring in half!
- **Interactive Gameplay Inside `202tel` Expansion:**
  - **TSF Orbital Operations Terminal:** Accepts TSF anti-smuggling orbital interdiction contracts, displays live Citadel Trade Hub prosperity (`PR_CIT_PROSP`), and unlocks the **TSF *Aegis-IV* Patrol Cutter** once `PR_REP_TSF >= +25` (`Trusted`).
  - **Officer Mei-Lin Korr (In-Person Desk NPC):** Reactive commentary on your Telos political faction, your personal orbital craft, active smuggling surges around Module 099, and late-game Ravager defense preparations.

#### 2B.3 Citadel Station Orbital Grid & Realistic Topology Map

Citadel Station's modules are **realistically separated in 3D orbit around Telos IV**--connected early-game by public rapid-transit shuttle corridors along the canon backbone (`082 <-> 081 <-> 126`) and later navigated freely in 3D orbital flight once you purchase a personal craft, unlocking **5 new off-grid dockable modules**!

```mermaid
flowchart LR
    subgraph CANON["Canon Core Ring (Public Rapid Transit + Personal Flight)"]
        R082["Residential Module 082 (203tel / 204tel) - Elevator to Shuttle Pad; Public Transit connects ONLY to 081"]
        E081["Entertainment Module 081 (202tel) - Central Bidirectional Hub + TSF HQ Back Offices & TSF Shuttle Hangar"]
        D126["Docking Module 126 (201tel / 208tel / 209tel) - Starport Docks & Chodo/Jana Surface-Descent Shuttles"]
        R082 <-->|"Public Rapid Transit & Orbital Lane"| E081
        E081 <-->|"Public Rapid Transit & Orbital Lane"| D126
    end

    subgraph NEWMODS["Discoverable & Dockable Orbital Modules (Personal Orbital Vehicle Required)"]
        M074["Module 074: Outer Trade Concourse & Vehicle Yard (Buy/Upgrade Craft + Trade Hub Prosperity)"]
        M099["Module 099: Undercity Salvage & Black-Market Slip (Exchange Safehouse & Illicit Tuner)"]
        M118["Module 118: Ithorian Atmospheric Relay Pod (Restoration Telemetry & Eco-Shield Lab)"]
        M132["Module 132: TSF Orbital Interdiction Checkpost (Heavy Sensor Array & Patrol Refuel)"]
        M063["Module 063: Czerka Bonded Cargo Vault (Corporate Freight & Black-Budget R&D)"]
    end

    SURF["Telos IV Surface (231tel / 233tel Restoration Zone)"]

    E081 -.->|"Personal Free-Flight / TSF Scramble"| M132
    E081 -.->|"Personal Free-Flight"| M099
    D126 -.->|"Personal Free-Flight (Primary Trade Lane)"| M074
    D126 -.->|"Personal Free-Flight"| M063
    D126 -.->|"Free Chodo/Jana Surface Shuttle"| SURF
    R082 -.->|"Personal Free-Flight"| M118
    M074 -.->|"Outer Orbital Ring Highway"| M063
    M074 -.->|"Outer Orbital Ring Highway"| M099
    M118 -.->|"Telemetry Link"| SURF
```

```text
                       CITADEL STATION LOCAL ORBITAL GRID (TELOS IV ORBIT)
   =============================================================================================

        [Module 118: Ithorian Relay Pod]            [Module 132: TSF Interdiction Checkpost]
             (Personal Flight Only)                          (Personal Flight / TSF Patrol)
                      |                                                    |
                      : (off-grid approach)                                : (TSF scramble lane)
                      v                                                    v
     +---------------------------------+        +----------------------------------------+
     | RESIDENTIAL MODULE 082          |        | ENTERTAINMENT MODULE 081 (202tel)      |
     | (203tel / 204tel)               |<======>| CENTRAL BIDIRECTIONAL TRANSIT HUB      |
     | Elevator -> Shuttle Pad         | Public | + TSF HQ Back Offices (Post-Polar!)    |
     | (Public Transit: 081 ONLY)      | Shuttle| + TSF Shuttle Hangar (Crates Unlocked) |
     +---------------------------------+        +----------------------------------------+
                                                     ^                       :
                                                     | Public Shuttle        : (smuggler vector)
                                                     v                       v
                                                +---------------------+  +-----------------------+
     +---------------------------------+        | DOCKING MODULE 126  |  | Module 099:           |
     | Module 063:                     |< - - ->| (201/208/209tel)    |  | Undercity Salvage &   |
     | Czerka Bonded Cargo Vault & Lab |  Free  | Starport & Surface  |  | Black-Market Slip     |
     | (Personal Flight Only)          | Flight | Descent Shuttles    |  | (Exchange Safehouse)  |
     +---------------------------------+        +---------------------+  +-----------------------+
                      ^                              |        :                      ^
                      |                              | Free   : (main trade lane)    |
                      |                              | Surface:                      |
                      |                              v Shuttlev                      |
                      |                    [Telos IV Surface] +--------------------------------+
                      +--------------------(231tel / 233tel)  | Module 074:                    |
                          Outer Ring Commercial Traffic Lane  | Outer Trade Concourse &        |
                                                              | Personal Orbital Vehicle Yard  |
                                                              +--------------------------------+

   LEGEND:  <=====> Canon Public Rapid Transit Backbone (082 <-> 081 <-> 126)
            < - - > Personal Orbital Vehicle Free-Flight & Gridded Traffic Highways
```

#### 2B.4 Replacing Rapid Transit with Personal Lore-Accurate Old Republic Orbital Vehicles (`engine/sim/src/citadel_orbital.rs`)
- **Progression Loop:**
  1. **Early Citadel (Pre-Polar):** Standard public rapid-transit shuttle runs fixed canon hops (`082 <-> 081 <-> 126`).
  2. **Post-Polar Unlock (`PR_TSF_HAIL_DONE == 1`):** Players gain access to the **TSF Shuttle Hangar (`202tel`)** and **Module 074 Vehicle Yard**, replacing abstract rapid-transit teleports with live, seamless **personal orbital free-flight** between every canon and discoverable module (while still keeping an optional instant-dock autopiloted transit shortcut once a module has been discovered so players never feel forced into busywork).
- **5 Purchasable & Upgradeable 3951 BBY Old Republic Orbital Models (`PR_CIT_VEH`):**

| Model ID | Vehicle Name | Lore Role & Visual Identity (3951 BBY Authentic) | Unlock Gate | Speed / Agility | Hull / Shields | Hardpoints & Signature Trait |
|---:|---|---|---|---|---|---|
| `1` | **Czerka *TS-40* Utility Orbital Shuttle** | Sturdy post-Mandalorian-Wars commuter shuttle; angular utility hull, twin side pods | Starter purchase (Module 074) | Moderate (`240 km/h` cruise / `380 km/h` boost) | Solid hull, light shields | Single nose repeater; generous cargo rack for trade runs |
| `2` | **Corellian *CX-9* Interceptor Runabout** | **Old Republic 3951 BBY "orbital muscle car"** -- AOTC Coruscant speeder hot-rod spirit rendered pure Old Republic: low swept twin-boom prow, exposed glowing twin ion-manifold cowls, throaty booster roar | Credits purchase (Module 074) | **Blazing** (`360 km/h` cruise / `560 km/h` boost), razor pitch/yaw/roll | Light-medium hull, agile shield cycle | Twin overcharged laser cannons; tightest dogfight & traffic-weaving turn radius |
| `3` | **TSF *Aegis-IV* Patrol Cutter** | Armored Citadel Security interceptor; matte slate-blue hull with amber strobe beacons | `PR_REP_TSF >= +25` (`Trusted`) + `202tel` TSF Hangar | Fast (`310 km/h` cruise / `480 km/h` boost) | Heavy armor, strong shields | Twin repeating blasters + **Ion Disable Cannons** (non-lethal smuggler capture bonus) |
| `4` | **Exchange *Viper-K* Smuggler Skiff** | Low-profile charcoal & crimson contraband runner; baffled thruster nozzles | `PR_REP_EXCH >= +25` OR `PR_REP_HUTTS >= +25` (Module 099) | Very Fast (`340 km/h` cruise / `530 km/h` boost) | Light hull, sleek profile | Dual disruptor cannons + **ECM Sensor Mask** (evades TSF orbital checkpoints) |
| `5` | **Ithorian *Verdant-7* Atmospheric Cruiser** | Graceful curved bio-alloy orbital/surface shuttle; emerald-white trim | `PR_REP_ITHOR >= +25` (Module 118) | Smooth (`280 km/h` cruise / `430 km/h` boost) | Medium hull, **Apex Deflector Shields** | Dual defensive pulse turrets + rapid shield regen & zero atmospheric turbulence |

- **4 Persistent Upgrade Tracks (`0..=3` each, purchased at Module 074 / 099 / 118 / 132):**
  - `PR_CIT_V_ENG` -- Ion Manifold & Afterburner Thrusters (cruise speed, boost ceiling, thermal recovery)
  - `PR_CIT_V_WPN` -- Blaster / Ion / Disruptor Capacitors (fire rate, disable power, capacitor heat)
  - `PR_CIT_V_SHD` -- Deflector Shield Generator & Hull Plating (shield pool, regen delay, collision resilience)
  - `PR_CIT_V_ECM` -- Transponder Scrambler / Orbital Sensor Suite (module discovery sweep range, stealth cloak window vs. TSF interdiction scanners, lead-target pip)

#### 2B.5 Hybrid Flight Controls, Swoop-Style HUD & Local GTA-in-Orbit Loop (`engine/render/src/citadel_flight.rs`)
Explicitly engineered as **dense, tactile local orbital flight around Citadel Station** (GTA-in-orbit energy--weaving through superstructure trusses, gridded traffic highways, and docking cradles--NOT an empty-void capital fleet battle):

- **Hybrid Controls (`space_combat.rs` 6-DoF Foundation):**
  - Full **6-DoF Pitch, Yaw, Roll, Forward/Reverse Throttle, Afterburner Boost, and Brake / Hover-Docking Assist** so players can bank smoothly around Citadel's orbital rings, reverse-thrust into narrow docking slips, or whip tight hairpin turns around pylon arms.
- **Swoop Racing-Style HUD (`phase_d_arcade.rs` Visual Grammar):**
  - Crisp **km/h speedometer**, vertical throttle gauge, redline boost-heat meter, directional docking-cradle rings, weapon/shield/sensor-heat pips, and a live **Citadel Orbital Grid Tactical Minimap** displaying all discovered modules, active traffic corridors, TSF patrol blips, and smuggler pings.
- **Living Gridded Orbital Traffic & Lore-Accurate Speed:**
  - Multi-lane structured orbital highways populated by autonomous NPC civilian shuttles, cargo barges, TSF patrol cutters, and Exchange courier skiffs with real lane-keeping and collision-avoidance steering.
  - Transit speeds and inter-module distances feel genuinely monumental--modules hang cleanly separated against Telos IV's blue-and-scarred curvature below, taking ~15-40 seconds of exhilarating flight between rings rather than instantaneous teleportation.
- **Orbital Combat & Faction Missions (`PR_CIT_TSF_OPS`, `PR_CIT_EXC_OPS`, `PR_CIT_ESC_OPS`):**
  1. **Free Roam & Off-Grid Discovery:** Explore Citadel's outer ring to ping, discover (`PR_CIT_MODS`), and dock at Modules `074`, `099`, `118`, `132`, and `063`.
  2. **TSF Anti-Smuggling Interdiction:** Scramble from `202tel` TSF Hangar or Module 132 to intercept Exchange runners weaving through gridded civilian traffic; disable or destroy contraband skiffs (`+PR_REP_TSF`, `-PR_REP_EXCH`, `+PR_REP_REPUB`, credits).
  3. **Exchange Contraband & Blockade Runs:** Launch from Module 099 or Docking 126 carrying illicit cargo; slip past Module 132 sensor rings using ECM baffles or dogfight pursuing TSF patrol cutters (`+PR_REP_EXCH`, `-PR_REP_TSF`, black-market upgrades & credits).
  4. **Galactic Trade Hub Escort & Dynamic Citadel Evolution (`PR_CIT_PROSP`):** Protect Republic, Ithorian, Czerka, and Hutt commercial freighters entering Citadel lanes. As Republic stability (`PR_REP_STAB`), Vogga's fuel (`200TEL_Fuel`), and Republic/Exchange investment increase `PR_CIT_PROSP` (`0..=100`), **Citadel Station visibly evolves into a booming galactic trade hub**:
     - Traffic density, exterior docking-ring lighting, and active freighter convoys scale upward.
     - Module 074 unlocks higher-tier ship upgrades, rare galactic traders, and Republic/Exchange brokerage offices.
     - Directly reinforces Citadel's orbital defense grid when Darth Nihilus's *Ravager* arrives in **Phase 6**!
- **Verification Gate 2B:**
  - `cargo test -p tsl-sim telos_tsf_dispatch citadel_orbital` and `cargo test -p tsl-render citadel_flight` green.
  - Post-Polar hail triggers reliably on `262tel -> 003ebo` departure, dynamically swaps Chodo Habat vs. Jana Lorso, sets `PR_TSF_HAIL_DONE = 1` & `PR_CIT_TSF_OPEN = 1`, and opens the `202tel` crates dead-end cleanly without breaking any vanilla `202tel` walkmesh or rapid transit.
  - All 5 orbital vehicles, 4 upgrade tracks, 8 modules (3 canon + 5 discoverable), 6-DoF kinematics, Swoop-HUD readouts, gridded traffic lanes, and `<= 21`-byte globals pass deterministic unit tests.

---

### Phase 3 -- Telos Surface Political Expansion: Ithorian vs. Czerka Disputes & Land-Dispute Court Mediation (`231tel` / `233tel` / `204tel` / `209tel`)
**Goal:** Use the post-Polar free Docking-126 surface-descent shuttles (unlocked via Phase 2B's TSF Hail!) to let the Exile return to Telos Surface's overhauled paradise and adjudicate the Ithorian-Czerka ecological war with real political cost.

- [x] **3.1 Three Dual-Outcome Telos Surface Sidequests (`engine/sim/src/telos_surface_politics.rs`)**
  - **Locked Globals (`2854a42` Contract):** `PR_TEL_DISPUTE_Q1`, `PR_TEL_DISPUTE_Q2`, `PR_TEL_DISPUTE_Q3` (`1` = Ithorian, `2` = Czerka, `3` = Balanced/Metered Compromise), plus brutal Dark Side / Purple roleplay flavors for *both* Ithorian and Czerka resolutions!
    1. **Quest 1 -- Restoration Shield Aquifer Diversion (`PR_TEL_DISPUTE_Q1`, `231tel` + Module 118 orbital telemetry hook):** Route shield pylon groundwater cooling to Ithorian seeding basins (`+8 Ithorians, -6 Czerka`), tap conduits for Czerka's salvage rig (`+8 Czerka, -6 Ithorians`), or engineer a metered load-split (`+4 Ithorians, +4 Czerka, +4 Republic`).
    2. **Quest 2 -- Canyon Salvage & Eco-Zone Boundary Markers (`PR_TEL_DISPUTE_Q2`, `233tel`):** Dismantle illegal Czerka boundary transponders (`+8 Ithorians, -6 Czerka`), lock salvage claim beacons (`+8 Czerka, -6 Ithorians`), or file an independent TSF/Republic survey audit (`+5 TSF, +4 Republic, +3 Ithorians, +3 Czerka`).
    3. **Quest 3 -- Military Sublevel Reclamation Charter (`PR_TEL_DISPUTE_Q3`, `232tel` + Module 063 orbital follow-up):** Hand geo-stabilizer telemetry to Ithorians (`+9 Ithorians, -7 Czerka`), assign sublevel salvage rights to Czerka (`+9 Czerka, -7 Ithorians`), or seal logs under TSF/Republic custody with a shadow copy (`+6 Republic, +5 TSF, +4 GotoShadowNetwork`).
- [x] **3.2 The Land-Dispute Court Mediation (`PR_TEL_COURT_RULING`)**
  - **Trigger:** Once all 3 sidequests conclude (`PR_TEL_DISPUTE_Q1..3 != 0`), Citadel Arbitration summons the **Exile as sworn Mediator**.
  - **Torment-Style Legal & Philosophical Arbitration:** Opposing counsel cites your exact 3-quest record (calling out split-decision hypocrisy!).
  - **Verdicts (`2854a42` Contract):**
    - `1` -- **Rule for Ithorians:** `+20 Ithorians`, **`-30 Czerka`** -> Full-power Surface Shield Pylons (`+14 Defense`, `+10 Fuel`), but angry Czerka strips dock cranes (`-8 Defense`).
    - `2` -- **Rule for Czerka:** `+20 Czerka`, **`-30 Ithorians`** -> Automated Dock Turrets (`+10 Defense`), but Restoration Shield Grid degrades (`-10 Defense`, `-8 Fuel`).
    - `3` -- **High-INT (`16+`) / Persuade Third-Way Compromise:** `-10 Ithorians`, `-10 Czerka`, `+10 Republic`, **`+10 GotoShadowNetwork`** -> Neither gets monopoly, yet *both* shield pylons and dock turrets operate under Republic receivership (`+16 Defense`, `+12 Fuel`) and feed G0-T0's latent leverage!
- **Verification Gate 3:**
  - All 3 quests playable in any order with walkmesh-verified spawns clear of `231tel`/`233tel` grass, shields, and swoop/merc AI zones; Court Mediation reflects exact Q1-Q3 history and feeds `RES_COURT_WAVE`.

---

### Phase 4 -- Midgame Planetary Faction Webs (Nar Shaddaa, Onderon, Dxun, Dantooine, Korriban)
**Goal:** Wire every remaining faction's midgame content unlocks (`Favored +15`, `Trusted +30`, `Hostile <= -25`) across the four Jedi Master worlds and tie trade/fuel gains back into Citadel Station's orbital ring (`PR_CIT_PROSP`).

- [x] **4.1 Nar Shaddaa (`301nar`-`352nar`): Exchange, Refugees, Serocco, and The Hutts**
  - **The Exchange (`PR_REP_EXCH`):** `>= +15` triggers `RES_EXCH_CONDUIT` (Exchange Back-Channel Handler & Visquis intel); `<= -25` triggers `RES_EXCH_FEUD` (Exchange Retaliation Hunters referencing Citadel Station & Module 099!).
  - **Nar Shaddaa Refugees (`PR_REP_NS_REF`) & The Serocco (`PR_REP_SERROCO`):** Protecting refugees (`302NAR_Refugee_Favor`) and allying/leveraging the Serocco (`302NAR_Serroco`) unlock `RES_REF_LEVY` (relocating Nar Shaddaa veterans as Citadel defense militia via G0-T0).
  - **The Hutt Cartel (`PR_REP_HUTTS`):** Securing Vogga's fuel (`200TEL_Fuel` / `351NAR_Fuel_Shipment`) boosts `PR_REP_HUTTS`, `PR_REP_TSF`, `PR_REP_REPUB`, surges **Citadel Orbital Trade Hub Prosperity (`PR_CIT_PROSP`)**, and powers `RES_FUEL_LINE` / `RES_HUTT_FLAK`.
- [x] **4.2 Onderon (`501ond`-`512ond`) & Dxun (`401dxn`-`404dxn`): Royalists, Separatists & Mandalorians**
  - **Onderon Royalists (`PR_REP_OND_ROY`) vs. Separatists (`PR_REP_OND_SEP`):** Reactive continuity from Telos's Iziz Ecological Charter (`PR_OND_DIP_END`) and Grenn's TSF Fleet Ledger (`RES_TSF_INTEL`) culminating in `500OND_Civil_War` (`RES_OND_FLEET`).
  - **Mandalorians -- Clan Ordo (`PR_REP_MAND`):** Dxun Battle Circle, `411DXN_Complete`, and `PR_MANDO_TRIALS` unlock `RES_MAND_PACT` (expanded Clan Ordo boarding wings on the *Ravager*).
- [x] **4.3 Dantooine (`601dan`-`650dan`) & Korriban (`701kor`-`711kor`)**
  - **Galactic Republic (`PR_REP_REPUB`):** Khoonda defense (`602DAN_End`) powers `RES_REP_BAST` (synchronizing Admiral Onasi's jump vector & investing Republic trade credits into Citadel Module 074).
  - **Korriban (`711kor`):** Integrates Phase 1's Kreia Purple line (`"You are too dangerous to be left alive."`) and High-INT Wound/Conflict synthesis.
- **Verification Gate 4:**
  - Every planetary faction has verified positive and negative hooks, zero softlocks if hostile/allied, and live Citadel Trade Hub reactivity when returning to Telos orbit.

---

### Phase 5 -- G0-T0's Shadow Network & The Force Sight "Resonance of Events" Engine
**Goal:** Deliver **G0-T0's Shadow Network** as the Exile's covert galactic hand, paired with **Force Sight Event Resonance** (`PR_RESONANCE_A/B`) where early choices visibly ripple on the Echo Map and unlock playable midgame planetary & orbital content.

- [x] **5.1 G0-T0's Shadow Network (`PR_REP_GOTO`, `PR_GOTO_UNLOCKED`, Unifying `phase_d.rs`)**
  - Strictly **Locked** until G0-T0 joins (`PARTYTABLE.res` slot `3` / `PR_ECON_UNLOCKED >= 1`), safely banking latent leverage (e.g., Land Court Compromise `+10`).
  - **Shadow Directives Console (aboard `003ebo` with G0-T0):** Execute covert cross-planet and Citadel Orbital interventions (`PR_G0T0_DIR_MASK`) -- channel Republic/Exchange investment into Module 074 (`PR_CIT_PROSP`), launder contraband corridors via Module 099, requisition Exchange mines (`RES_GOTO_EXCH`), deploy Hutt flak freighters (`RES_HUTT_FLAK`), relocate Serocco/Refugee levies (`RES_REF_LEVY`), or even bribe Vaklu's raiders onto Sith flanks when **Ascendant (`>= +35`)**!
- [x] **5.2 Force Sight "Resonance of Events" Cascade Engine (`echo_map.rs` + `faction_reputation.rs`)**
  - Upgrade `echo_map.rs` from passive Echo visualization to interactive **Resonance Flashpoints** (`Dormant -> Sensed -> Active` across all 12 catalog nodes in `PR_RESONANCE_A/B`):
    - **Early Force Sight Payoff:** Players who cracked Force Sight early via the `232tel` Tank Golem `INT >= 16` path immediately perceive Telos -> Nar Shaddaa / Onderon / Citadel Orbital resonances (`RES_EXCH_CONDUIT`, `RES_EXCH_FEUD`, `RES_TSF_INTEL`, `RES_COURT_WAVE`) on their very first Galaxy Map open!
    - **Apex Node (`RES_PALINDROME` -- Shadow Hand Over Telos):** Requires Force Sight + G0-T0 Ascendant (`>= +35`) + 3+ active resonances -> plants transponder/fuel traps across Citadel's orbital ring that cripple the *Ravager*'s dorsal batteries (`+25` sabotage factor)!
- **Verification Gate 5:**
  - Opening the Galaxy Map with `PR_FORCE_SIGHT == 1` (tested via BOTH early Tank Golem `INT >= 16` and vanilla Visas paths) renders live `Sensed`/`Active` Resonance Flashpoints; activating nodes updates `PR_RESONANCE_A/B` and triggers destination encounters cleanly.

---

### Phase 6 -- The Telos Palindrome Climax (`262tel` -> Citadel Orbital & Station Siege -> `851nih`/`852nih` -> `901mal-904mal`)
**Goal:** Fulfill the campaign's structural palindrome--`Peragus -> Telos` mirrored by **`Telos (Atris + Ravager Siege) -> Malachor V`**--where every faction standing, Citadel Orbital Grid upgrade, G0-T0 shadow directive, Force Sight resonance, and High-INT/Alignment conviction converges.

- [x] **6.1 Act I of the Palindrome -- Confronting Atris (`262tel` Polar Academy)**
  - Visual/atmosphere overhaul of `262tel` (zero overlap with `7b4daae5`'s `261tel` south door) + reactive High-INT, Early Force Sight, and Alignment branches feeding `atris_polar_morale_shift` (`+15 Redeemed`, `+12 UndividedJudgment`, `-12 Slain`, `0 Unresolved`).
- [x] **6.2 Act II of the Palindrome -- Battle of Citadel Station & Orbital Ring Defense (`201tel`-`209tel` + `citadel_flight.rs`)**
  - Bind `evaluate_ravager_convergence` (`citadel_defense_rating`, `orbital_fuel_readiness`, `goto_sabotage_factor`, `palindrome_tier`) to both interior Citadel corridors AND **Citadel Station's Orbital Grid**:
    - **TSF & `202tel` Shuttle Hangar (`Allied/Trusted`):** Officer Mei-Lin Korr coordinates scrambled TSF *Aegis-IV* wings from Entertainment 081 + Module 132 sensor lock + Grenn's station security turrets.
    - **Citadel Trade Hub Prosperity (`PR_CIT_PROSP`) & Personal Orbital Craft:** Upgraded Module 074 defense relays, booming Republic/Hutt convoys, and optional **pre-boarding local orbital dogfight sortie** in your upgraded personal vehicle (e.g., Corellian *CX-9* or *Aegis-IV*) clearing Sith landing craft across Citadel's gridded lanes before boarding the *Ravager*!
    - **Ithorians (`Module 118` + Surface Court) vs. Czerka (`Module 063` + Dock Turrets):** Overcharged Restoration Shields vs. Czerka corporate shock mercs & dock turrets--or BOTH under the High-INT Third-Way Compromise!
    - **Exchange (`Module 099`) / Hutts / Serocco / Refugees / Onderon / Republic / G0-T0 Shadow Network:** Visible allied irregulars, Hutt flak freighters, Onderon cruiser wing, and G0-T0's dorsal-battery transponder sabotage (`RES_PALINDROME`)--OR hostile sabotage complications if you forged mortal Nemeses!
- [x] **6.3 Act III of the Palindrome -- Assault on the *Ravager* (`851nih` / `852nih`) -> Malachor V (`901mal`-`904mal`)**
  - **Mandalorians (`PR_REP_MAND >= +20`):** Expanded Clan Ordo breacher wings fighting alongside Mandalore & Visas aboard `851nih`.
  - **Visas Marr Meditation Parity (`851nih46`):** Preserve `undivided.rs`'s Purple Smoke meditation alongside Light/Dark, acknowledging Early Force Sight (`PR_TEL_GOLEM_FSIGHT`) if the Exile unlocked it on Telos.
  - **Bridge to Malachor V (`901mal`-`904mal`):** Carry `PR_TEL_PALINDROME` into Trayus Core (`904mal`) and `phase_c.rs`'s post-Kreia climax so the final philosophical reckoning mirrors the entire journey from Peragus through Telos and back to Malachor V.
- **Verification Gate 6:**
  - End-to-end save-state matrix across 3 archetypes through `262tel` -> Citadel Orbital & Station Siege -> `851nih` -> `852nih` -> `904mal`:
    1. **High-INT Purple (Undivided) Architect** (Early Force Sight, Third-Way Court Mediation, Ascendant G0-T0 Shadow Network, upgraded Corellian *CX-9*, Korriban Purple line -> *Triumphant Palindrome Convergence*).
    2. **Brutal Judgmental Dark Side Pro-Ithorian Exile** (Sided with Ithorians via harsh contempt, stayed Dark Side through Telos, Exchange *Viper-K* + Module 099 + Serocco/Separatist leverage).
    3. **Lawful Light Side Republic Champion** (TSF *Aegis-IV* + `202tel` Hangar patrols + Ithorian/Republic/Royalist/Refugee/Mandalorian coalition + booming Module 074 Trade Hub).

---

### Phase 7 -- Waves 6-8 Living World & Rule 12/13 Systems, Full Chiasmic Ring Architecture (`A-B-C-D-C'-B'-A'`), Wave 7.5 Refined 3-Tier Split & Thought Cabinet

> **Status:** Wave 6 Lane B (`c4b2bde`), Wave 7 Lane B (`ec826cf`), Entry #132/#155 Jedi Support Default AI (`e97fb99`), Executive Wave 7 (`b6cff5c`), Wave 7A/7B/7C Lane C (`66b85b5`/`fd6b9c5`/`10bce7a`), Wave 7.5 Blueprint (`99e88c2`), and **Wave 8 Lane B (`1830846`, `513/513` Rust tests, `229/229` W5 VO, `50/50` W6 VO, `audit_rule8_9_10` EXIT `0` `0/0` `125` Tracked Bespoke VO OK)** are ALL **MERGED & LIVE ON `main` @ `1830846`**! Wave 8B Lane B polish runs off `1830846` (Entry #186) while Lane A deploys Hot-Reload Drop #2 and tags Gate 0 (`pre-wave75-freeze`).

- [x] **7.1 Dynamic Living Swoop Leaderboards & Rival Record-Reclaim Bounties (Entry #69 -- MERGED ON `main` @ `c4b2bde`, `phase_d.rs` + `phase_d_arcade.rs`)**
  - Persistent sorted multi-entry boards across **Telos** (`Nikylitis`, `Requel Sorm`, `Ov Darum`), **Nar Shaddaa** (`Queedle`, `Nodobo`, `Redros`), **Onderon** (`Panar`, `M'sadaar`, `Jonra Far`), and **Dantooine** (`Verr-K`, `Doran`, `Kess`) + **Top 4 player runs** per track (`43` `PR_SWP_*` `<= 13` B `Image::extended` globals, `0` vanilla slots; `SwoopLeague::Standard` strictly isolated from Master/Apex).
  - Up to **3 escalating rival comeback tiers/track** shaving `0.35-0.85 s` (clamped above each track's physical floor so every record stays beatable), announced by Pit Chief Rixx / Track Marshals / HoloNet Upset Banner and paying **`1,000 / 1,750 / 2,500 cr`** Championship Reclaim Prize Purses (zero infinite-credit or faction-rep farming).
  - Zero-diff side-channel (`set_pending_swoop_board` / `take_pending_swoop_board`) keeping `main.rs` and `window.rs` untouched while rendering `[BOUNTY]` 3D tags, 1280x720 Living Standings card, and 7-row Finish Modal.
- [x] **7.2 `207tel` Underground Fight Dojo, Party Relay at `1 HP` & `20/20` Live VO Parity (Entries #70, #71, #88 #15, #112, #178 -- MERGED ON `main` @ `c4b2bde` + `66b85b5` + `1830846`, `phase_a.rs`)**
  - Expanded 2-chamber bookcase dojo (`pr_tel_ring_room.glb` / `pr_tel_dojo_bookcase.glb`), `~10 m` UFC Octagon bounds, secret bookcase door trigger (`pr_dojo_bcase` / `pr_dojo_open`), and all **`20/20` live on-disk Orpheus-3B WAV+LIP clips** (`pr_ufc_ann_01..12` + `pr_ufc_ftr_01..08`) live-wired in `phase_a.rs` (`1830846`).
  - **Wave 8 Live Moniker & Acoustic Parity (`23d0b12` -> `1830846`):** Ambient dojo VO is strictly gated to the dojo interior (eliminating Cantina wall bleed and intro double-play); legacy `S_OBJ_RING_ENTRY` (`walk_into_telos_dueling_ring`) skips `AnnouncerCue::BoutOpening` unless a bout is active (`if is_unarmed_ring_bout(runner)`); all 4 fighter display names, `pr_ufc_circuit` journal states (`5/6/7/_`), and dialogues match Jax Vorn's live spoken monikers (**`Iron-Jaw Torv`**, **`Switchblade Vexx`**, **`Tala the Viper`**, **`Crusher Korr`**; creature tags `pr_ufc_torv`/`pr_tel_vexx`/`pr_tel_tala`/`pr_tel_korr` unchanged), with Torv/Vexx victory E0 bound verbatim to live `pr_ufc_ftr_02`/`pr_ufc_ftr_04`.
  - **Party Relay Cage Matches (`PR_UFC_RLY_MASK`, `PR_UFC_DOJO_IDX`):** On `1 HP` non-lethal KO, remaining conscious companions (Exile / Comp1 / Comp2 resolved via `Party::npc_of`) step in turn-by-turn after resetting opponent HP to `100%`, teleporting both fighters to fresh Octagon corners, stowing weapons per slot, and roaring `"AND NOW -- THE NEXT CONTESTANT!!"`. If all 3 party members fall, fade to black, restore stowed weapons, unlock the Octagon, and spawn all 3 together in the main dojo lounge **at `1 HP`** (no free full heal, zero softlock).
- [x] **7.3 "Cutting the Threads of the Force" & "All Roads Lead to Telos" TSF Docking Embargo (`063`/`118`/`099`) (Entry #77 -- MERGED ON `main` @ `c4b2bde`, `cut_the_threads.rs`)**
  - Generic `cut_the_threads::core` + KOTOR II adapter using ONLY locked `Image::extended` globals (`PR_THREADS_CUT`, `PR_TSF_HEAT`, `PR_TEL_DOCK_PORT`; `0` vanilla slots).
  - Murdering non-hostile plot keyholders drops lootable access datapads (`pr_ctt_dp_*`) and sets brutal anti-softlock progression states (vanilla hostile bosses like Azkul, Slusk, Luxa, Overseer strictly excluded).
  - **Strict Anti-Farm XP (`kill_xp.rs`):** Unarmed civilians & unarmed plot keyholders grant **strictly `0 XP`** (+ Dark Side & severe faction rep slash); unprovoked hub violence spawns walkmesh-grounded escalating security squads (**TSF Troopers -> Heavy Riot -> Tactical Officers**, **Khoonda Militia**, **Iziz Garrison**, **Nar Shaddaa Enforcers**, capped at `4` active) granting **real combat XP**.
  - **TSF Docking Embargo (`presentation.rs` `StartNewModule("201TEL")` when `PR_REP_TSF <= -25`):** Docking Module `126` denies approach (`pr_ctt_embargo`); Exile routes cleanly to **Czerka Mod `063`** (`PR_REP_CZERKA >= 0`), **Ithorian Mod `118`** (`PR_REP_ITHOR >= 0`), or **Exchange Undercity Mod `099`** (`PR_REP_EXCH >= -9`: `250 cr` fee if Neutral `-9..=+9`, `0 cr` free if Favored+ `>= +10`; `500 cr` emergency unlogged clamp fallback if all three below threshold) -- **zero softlock**.
- [x] **7.4 Full Chiasmic Ring Architecture (`A-B-C-D-C'-B'-A'`), `PR_OPPOSE_FORCE` Orthogonality & Triumvirate Specs (Entries #85, #89-#91, Rules 12 & 13 -- MERGED ON `main` @ `c4b2bde`)**
  - Canonical spec authored in [`docs/CHIASMIC_NARRATIVE_BLUEPRINT.md`](CHIASMIC_NARRATIVE_BLUEPRINT.md) and mirrored 1:1 in `torment_philosophy.rs`, `telos_palindrome.rs`, and `cycles_echoes.rs` (`ChiasmicRingArc`, `BeliefCreed`, `ForgedBeliefProfile`, `evaluate_forged_belief`, `NihilusCruciblePlan`, `SionErosionPlan`; `0` new Wave 6 globals).
  - **Alignment-Independent Force Opposition (`PR_OPPOSE_FORCE`, owned by `80bf724f` `oppose_force.rs`, MERGED ON `main`):** Seeded on Peragus (`"I don't want this. Not again, never again."`) with strictly `0` alignment drift across Light, Dark, and Undivided builds; consumed read-only across `torment_philosophy.rs`, `telos_palindrome.rs`, `cycles_echoes.rs`, `companion_cycles.rs`, and `resonance_cascades.rs`.
  - **Mandatory Boss Combat & Triumvirate Locks (Entries #90-#91):** Zero boss speech-skips; every adversary may be redeemed or exterminated after live combat:
    - **Atris (`B'` `262tel`):** Denial/hoarding dismantled in combat + `atrend3` reckoning (`PAL_BIT_ATRIS_*`).
    - **Darth Nihilus (`B'` `852nih` -- Silent "Final Crucible"):** If redeemed, resolves **wordlessly with ZERO UI prompt (`show_ui_prompt = false`) and ZERO spoken exposition (`spoken_exposition = false`)** to fight **HARDER** to temper the Exile for Malachor V.
    - **Darth Sion (`A'` `903mal`):** Dies the instant redeemed (rage alone sustained his broken body), preserving 100% vanilla + TSLRCM (`903sion`, `a_erode_sion`, `attsion`) outcomes.
    - **Darth Traya / Kreia (`A'` `904mal` / `907mal` -- `[JACK SIGN-OFF REQUIRED -- ENTRY #91 HOLD]`):** Preserves canonical **Oracle Prophecy** (wired dynamically to live 12-faction/companion/Cycles state) + core theme of **abandoning lies for truth** + mandatory combat (`TRAYUS_CORE_KREIA_REDEMPTION_HOLD = true`). **NO swarm may finalize Trayus Core Kreia redemption dialogue without Jack's explicit sign-off.**
  - **Wave 5 & Wave 6 Stakes-Matched VO Manifests (Synced on `main` @ `1830846`):**
    - `tools/assets/wave5_laneb_vo_manifest.json` (`229/229` EXIT `0`): **`97` `existing_verified_vo`** on-disk (`91` Wave 7A clips flipped in `a6cd315`), `10` `queued_orpheus_synthesis`, `48` `queued_kreia_telepathy_dsp`, `74` `canonical_silent_no_clone`.
    - `tools/assets/wave6_laneb_vo_manifest.json` (`50/50` EXIT `0`): **`20` `existing_verified_vo`** on-disk (`pr_ufc_ann_01..12` + `pr_ufc_ftr_01..08`), `23` `queued_orpheus_synthesis`, `7` `canonical_silent_no_clone`.
- [x] **7.5 Wave 7 Companion, Resonance, Galaxy Map Card & Jedi Support Default AI Pass (Entries #119, #132, #138, #141, #155 -- MERGED ON `main` @ `ec826cf` & `e97fb99`)**
  - `engine/sim/src/companion_cycles.rs`: Hardened Rule 12/13 scrub on non-manifested player lines (keeping all 28 Wave 5 manifested NPC strings verbatim), pure-core refactor, and alignment-orthogonal `[Oppose the Force]` (`PR_OPPOSE_FORCE`) reactions for Atton, Bao-Dur, Visas, Mandalore, and HK-47.
  - `engine/sim/src/resonance_cascades.rs` + `engine/render/src/echo_map.rs`: Hardened Rule 9/12/13 concrete-evidence scrub (keeping both Wave 5 manifested G0-T0 lines `E11`/`E12` verbatim), pure-core cascade evaluator, Wave 6/7 planetary ripples reacting to `PR_THREADS_CUT`, `PR_TSF_HEAT`, `PR_TEL_DOCK_PORT`, and `PR_OPPOSE_FORCE`, and dedicated `echo_map.rs` Wave 7 flashpoint HUD cards.
  - **Entry #132/#155 Default Jedi Support AI (`e97fb99` + Lane A `6207148`):** Default party/Exile `Jedi Support` AI (`AISTATE=13`/`0x0d`) with live HUD & save latch paired with `69/69` retail `spells.2da` `ForbidItemMask` armor-restriction parity.
- [x] **7.6 Wave 8 Shipped Deliverables: `105per` Cafeteria Hardened Mining Droids, Hardened Rule 12 / `<= 190c` Rule 13 Sweep & Active Wave 8B Polish (Entries #124 #2, #138, #178, #186 -- MERGED ON `main` @ `1830846`)**
  - **`105per` Peragus Dormitories Cafeteria Hardened Mining Droids (`engine/sim/src/peragus_cafeteria.rs`, `59ee935` + live `phase_a::ensure_module_spawns` hook `10384d6`):**
    - Spawns 3 battle-scarred mining droids (**`pr_105_hdroid1..3`**) grounded on live `105per.wok` around the Cafeteria (`105PERo`) sunken pit and upper north concourse (`>= 1.80 m` clearance from all 6 Lane C `pr_per105_cafe_barricade` colliders, `Race = 5`, `FactionID = 1`, `HP 34..46`, `AC 3..4`, `CR 2.5..3.0`, linked into Lane A `MiningDroidHivemind`, awarding real combat XP).
    - Spawns the interactive **Miner Barricade Case** (`pr_105_caf_log`, native `PLC_MetalBox` row `72`) hosting Foreman Renn's shift-three lockout log (`pr_105_caf_dlg`, `<= 190c` Rule 13 verified, one-shot salvage `125 XP`, and Exile-only `[Intelligence 13 / Computer Use 5]` Maintenance Admin routing cross-check `150 XP`).
    - Persists strictly in **free bits `3..=6` of existing `Image::extended` global `PR_PERAGUS_EX`** (`0` new global keys, `0` vanilla slots, **strictly `0` Peragus faction reputation changes**).
  - **11-Module Entry #138 Hardened Rule 12 + `<= 190c` Rule 13 + Entry #107 Portable `pub mod core` Sweep (`1830846`):** Enforced across `telos_tsf_dispatch`, `citadel_orbital`, `faction_bridge`, `telos_surface_politics`, `midgame_factions`, `dantooine_politics`, `onderon_politics`, `korriban_echoes`, `phase_b`, `phase_c`, and `peragus_cafeteria` (`OVER_190=0`, `0` test-only production exports, all `206` live/manifested voiced lines preserved 100% verbatim).
  - **Active Wave 8B Polish (Entry #186 off `1830846`):** Extending the identical Tier-2-portable `pub mod core` + `<= 190c` Rule 13 + Entry #138 standard to the remaining 5 unlocked Lane B sim modules (`planetary_whispers.rs`, `early_wisint_checks.rs`, `torment_philosophy.rs`, `oppose_force.rs`, `undivided_prestige.rs`) while keeping all `74` manifested lines verbatim.
- [ ] **7.7 Scheduled Wave 7.5 Zero-Behavior-Change Monolith Refactor & Entry #181 Refined 3-Tier Segregation (`99e88c2` + Entries #107, #114, #181)**
  - **Timing Gate:** Blueprint [`docs/WAVE75_REFACTOR_AND_3TIER_LICENSE_BLUEPRINT.md`](WAVE75_REFACTOR_AND_3TIER_LICENSE_BLUEPRINT.md) is **MERGED ON `main` @ `99e88c2`**. Stage 1 monolith splits launch strictly after Sole Release Master `60e76963` ships Hot-Reload Drop #2 and tags Gate 0 **`pre-wave75-freeze`**. Lane B has already completed read-only seam-mapping for Stage 1 (`W7.5-1E` `playsim.rs`, `W7.5-1F` `redeemed_classes.rs`) and Stage 3 (`W7.5-3B` `engine/sim/src/ext.rs` `SimExtension` + `tsl-minigame` dev-dep cycle sever).
  - **Monolith Split Targets (`0` behavior changes, full `cargo test` green parity):** `redeemed_playtest.rs`, `space_combat.rs`, `play_ui.rs`, `window.rs`, `playsim.rs`, and `redeemed_classes.rs`.
  - **Jack's Refined Three-Tier Crate & License Architecture (Entry #181 -- Supersedes Entry #114 Tier 3 Privacy Framing, Mandatory Across All 5 Swarms):**
    1. **Tier 1 -- Public KOTOR II Replication Core (`PR-SCL v1.0`, Public Repo `project-redemption`):** Standalone Classic KOTOR II / Odyssey replication (`tsl-*` crates) + 5 neutral public Rust extension traits (`CombatExtension`, `UiOverlayExtension`, `EnvAssetExtension`, `HotReloadHook`, `SimExtension`).
    2. **Tier 2 -- Private Reusable Next-Gen Engine Foundation (`All Rights Reserved`, PRIVATE Repo `pr-engine-foundation`):** STRICTLY game-agnostic, reusable engine crates usable across Jack's other projects (**8 crates**: `pr-action-combat-core`, `pr-anim-ik-cloth`, `pr-radial-ui`, `pr-damage-numbers`, `pr-hot-reload`, `pr-flight-racing-sim`, `pr-coop-net` + `redemption-lobby`, AND **`pr-thought-cabinet`** per Entry #184). **Hard Invariants:** ZERO `tsl-*` dependencies, ZERO KOTOR / Star Wars / Odyssey string literals, and ZERO Tier 3 content coupling.
    3. **Tier 3 -- Openly Releasable KOTOR II Modded Experience + `pack/`:** KOTOR II-specific modded content, quests, 12-faction/Undivided/Cycles/Chiasmic campaign, Thought Cabinet KOTOR II philosophies (`pr-redemption-campaign`, KOTOR II glue adapters, clean-room `pack/` PBR GLBs & Orpheus-3B VO) -- cleanly decoupled from Tier 2 so Jack can release the full modded Project Redemption experience openly to the community (prebuilt official modded releases + open KOTOR II mod/content layer) **WITHOUT exposing or copyleft-tainting private Tier 2 reusable engine source!** Tier 3 depends on Tier 1 + clean interfaces and MUST NEVER vendor or leak Tier 2 proprietary source into public Tier 1 or Tier 3 trees.
    4. **Automated Boundary Gate & Legal Drafts (`80bf724f` `@wave75-gate-legal`):** `tools/qa/audit_tier_boundaries.py` enforces all 3 tier boundaries distinctly, paired with attorney-reviewable `docs/legal_drafts/{CLA_DRAFT.md, LICENSE_PROPRIETARY_DRAFT.txt, THIRD_PARTY_NOTICES_DRAFT.md}` scoping `All Rights Reserved` strictly to Tier 2 while documenting clean separation for openly releasable Tier 3 modded content.
- [ ] **7.8 Thought Cabinet & Ideological Clash System (Entries #184 & #185 -- Tier 2 Crate #8 + Post-Wave-7.5 Tier 3 Campaign Wiring)**
  - **Tier 2 Reusable Core (`engine/pr-thought-cabinet/`, Crate #8, Private Repo `pr-engine-foundation`):** Standalone `std`-only cabinet, clash, and finite/clamped `ShatteredWillEffect` engine (`0` `tsl-*`/`glam`/`wgpu` deps, `0` KOTOR/Star Wars literals) authored by `80bf724f`, persisting compact pure-ASCII state in newly reserved **`PR_THOUGHT_CAB`** (`14 B`, `Image::extended` `KIND_STRING`, `0` vanilla slots).
  - **Tier 3 KOTOR II Campaign Layer (`docs/THOUGHT_CABINET_AND_IDEOLOGICAL_CLASH_SPEC.md`, Lane B `03cec081` Wiring Queued Post-Drop #2 / Post-Wave 7.5):** Defines **12 concrete Rule-12 anti-AI-slop KOTOR II philosophies** rooted in lived world triggers (Peragus -> Telos -> Four Worlds -> Fulcrum -> Ravager -> Malachor V), wrestling penalties vs. internalized boons, contradiction dissonance, `[Conviction: ...]` dialogue unlocks, and Triumvirate (`Nihilus`, `Sion`, `Traya`) + postgame `OpponentCreed` ideological duels (win -> redemption path; lose -> `Shattered Will` combat debuffs; **Entry #91 Trayus Core Kreia HOLD strictly intact**).
  - **Locked 2004 OG Xbox UI Home (Entry #185, Lane A `60e76963` Wiring Post-Wave 7.5 Stage 1):** Lives strictly as a **`Convictions` sub-view inside the Journal screen** (alongside `Active Quests` / `Completed Quests` / `Messages Log` via D-Pad/bumper or tab button so the 9-tab Pause Menu bar stays uncrowded) featuring a 2004 OG Xbox holographic wireframe thought lattice, slot progress rings, Researching vs. Internalized stat cards, live **Inner Dissonance** warning badge, Repudiate confirmation dialog, and hybrid internalization pacing (exploration time + XP/meditation).

---

## 5. Persistent `GLOBALVARS.res` Budget Summary (All `<= 21` ASCII Bytes, Cross-Swarm Locked)

> **Full 120-Plot Retail + 19-Module Custom Reputation Matrix, Strict Post-Droid-Rescue Gate (`203TEL_DroidInt_1 >= 4`, ZERO Peragus impact), & White/Black Flag HUD Spec:** see [`GLOBAL_FACTION_REPUTATION_MATRIX.md`](GLOBAL_FACTION_REPUTATION_MATRIX.md).

| Phase | Global Name | Bytes | Encoding / Semantics | Owner / Contract |
|---|---|---:|---|---|
| 0 | `PR_TEL_GOLEM_STATE` | 18 | `u8` (`0..=4`) Tank Golem lifecycle | `7b4daae5` (`6a04bbd`) |
| 0 | `PR_TEL_GOLEM_FSIGHT` | 19 | `u8` (`0/1`) Early Force Sight via `INT 16` | `7b4daae5` (`6a04bbd`) |
| 0 | `PR_TEL_INT_EPIPH` | 16 | `u8` Telos `+INT` epiphany mask + cap (`+2`) | `7b4daae5` (`6a04bbd`) |
| 0 | `PR_KREIA_EXT_FSIGHT` | 19 | `u8` (`0/1/2`) Outside-Ebon-Hawk meditation | `7b4daae5` (`6a04bbd`) |
| 0 | `PR_TEL_GOLEM_CLUE` | 17 | `u8` Golem/Kreia philosophical deduction mask | `7b4daae5` (`6a04bbd`) |
| 1 | `PR_ALIGN_CHOICE_M` | 17 | `u8` bitmask (`711kor` Purple bit 0, `231`/`233`/`204tel` bits 1..4) | `7b4daae5` (`187d8e6`) |
| 1 | `PR_PHIL_EPIPH` | 13 | `u8` Campaign-wide High-INT Torment checkpoint bitmask | Current Swarm |
| 2A | `PR_REP_TSF`, `PR_REP_EXCH`, `PR_REP_ITHOR`, `PR_REP_CZERKA`, `PR_REP_REPUB`, `PR_REP_OND_ROY`, `PR_REP_OND_SEP`, `PR_REP_MAND`, `PR_REP_NS_REF`, `PR_REP_SERROCO`, `PR_REP_HUTTS`, `PR_REP_GOTO` | 10-14 | Signed `i8` (`0 = Neutral`, `-100..=+100`) -- 12 canonical factions | `7b4daae5` (`2854a42`) Locked |
| 2A | `PR_REP_APPLIED_A`, `PR_REP_APPLIED_B`, `PR_REP_APPLIED_C` | 16 | `u8` idempotent event-award ledger bitmasks | `7b4daae5` (`2854a42`) Locked |
| 2A | `PR_GOTO_UNLOCKED` | 16 | `u8` (`0/1`) G0-T0 Shadow Network party unlock cache | `7b4daae5` (`2854a42`) Locked |
| 2A | `PR_REP_BRG_MASK`, `PR_REP_ECON_SYNC` | 15-16 | `u8` sim-bridge idempotency & `phase_d.rs` economy sync guards | `03cec081` (`f22d949`) |
| 2B | `PR_TSF_HAIL_DONE`, `PR_CIT_TSF_OPEN` | 15-16 | `0/1` Post-Polar TSF hail cleared & `202tel` TSF Back Offices/Hangar unlocked | `03cec081` (`f22d949`) |
| 2B | `PR_TSF_PATROL_Q`, `PR_TSF_DISPATCH_F` | 15-17 | `u8` TSF Anti-Smuggling Patrol Warrant & Officer Korr dispatch flags | `03cec081` (`f22d949`) |
| 2B | `PR_CIT_INIT`, `PR_CIT_MODS`, `PR_CIT_VEH`, `PR_CIT_VEH_OWN` | 10-14 | `u8` orbital init, discovered modules (`074/099/118/132/063`), active & owned vehicle masks | `03cec081` (`f22d949`) |
| 2B | `PR_CIT_V_ENG`, `PR_CIT_V_WPN`, `PR_CIT_V_SHD`, `PR_CIT_V_ECM` | 12 | `u8` (`0..=3`) personal orbital vehicle upgrade tiers | `03cec081` (`f22d949`) |
| 2B | `PR_CIT_PROSP`, `PR_CIT_INV_REP`, `PR_CIT_INV_EXC` | 12-14 | `u8` Citadel Galactic Trade Hub prosperity (`0..=100`) & Republic/Exchange investment tiers | `03cec081` (`f22d949`) |
| 2B | `PR_CIT_TSF_OPS`, `PR_CIT_EXC_OPS`, `PR_CIT_ESC_OPS`, `PR_CIT_SHOP_F` | 13-14 | `u8` completed TSF/Exchange/Trade orbital sorties & Module 074 shop/kiosk flags | `03cec081` (W1 + W2) |
| 3 | `PR_TEL_DISPUTE_Q1..3`, `PR_TEL_DISP_BRF`, `PR_TEL_DISP_METH` | 15-17 | `u8` Telos Surface 3 dual-outcome sidequests, briefings & resolution-method mask | `7b4daae5` + `03cec081` |
| 3 | `PR_TEL_COURT_RULING` | 19 | `u8` (`0..=3`) Land-Dispute Court Mediation verdict | `7b4daae5` (`2854a42`) Locked |
| 4 | `PR_MID_FAC_A`, `PR_MID_FAC_B` | 12 | `u8` midgame planetary faction hub idempotent ledgers (`midgame_factions.rs`) | `03cec081` Wave 2 |
| 5 | `PR_RESONANCE_A`, `PR_RESONANCE_B`, `PR_RES_EXEC_A`, `PR_RES_EXEC_B` | 13-14 | `u8` Force Sight x G0-T0 Resonance Nodes (`0..11`) & active execution masks | `7b4daae5` + `03cec081` W2 |
| 5 | `PR_G0T0_DIR_MASK` | 16 | `u8` G0-T0 Shadow Network 6 covert directives executed (`resonance_cascades.rs`) | `03cec081` Wave 2 |
| 6 | `PR_TEL_PALINDROME`, `PR_PAL_SIEGE_A`, `PR_PAL_SIEGE_B` | 14-17 | `u8` Telos Palindrome Siege convergence, allied/sabotage & Trayus mirror flags | `03cec081` Wave 2 |
| W5 | `PR_W5_WISINT_M`, `PR_PHIL_WIS_M`, `PR_TSF_CYCLE_F` | 13-14 | `u8` Wave 5A paired WIS/INT Cycle cross-examination bitmasks (`midgame_factions`, `telos_surface_politics`, `torment_philosophy`, `telos_tsf_dispatch`; `Image::extended`, 0 vanilla slots) | `03cec081` Wave 5A (Merged on `main`) |
| W5 | `PR_KREIA_TELE_B`, `PR_CYCLE_MASK_A`, `PR_CYCLE_MASK_B` | 15 | `u8` shared Executive/Lane B planetary Kreia Force-Bond telepathic whispers (`planetary_whispers.rs` `bits 0..7`) & Prologue-to-Postgame Cycles milestone masks (`Image::extended`, 0 vanilla slots) | `80bf724f` + `03cec081` Wave 5 (Merged on `main`) |
| W5 | `PR_UND_PRESTIGE` | 15 | `u8` (`0=None, 1=Echo Duelist [+3 INT], 2=Echo Historian [+3 WIS], 3=Echo Manipulator [+3 CHA], 4=Classic via Undivided`; `undivided_prestige.rs`, `Image::extended`, 0 vanilla slots) | `03cec081` Wave 5 (Merged on `main`) |
| W5 | `PR_KOR_ECHO_M`, `PR_COMP_CYC_M`, `PR_DAN_POL_M`, `PR_OND_POL_M` | 12-13 | `u8` Wave 5B Korriban Salvage/Archive (`korriban_echoes.rs`), `003ebo` Companion Cycles (`companion_cycles.rs`), Dantooine Khoonda/Salvager (`dantooine_politics.rs`), & Onderon/Dxun Blockade (`onderon_politics.rs`) bitmasks (`Image::extended`, 0 vanilla slots) | `03cec081` Wave 5B (Merged on `main`) |
| W5 | `PR_EARLY_WI_M`, `PR_MIKAL_JOINED`, `PR_HAND_JOINED`, `PR_MIKAL_TEACH`, `PR_CYCLE_TIER`, `PR_EMP_UNLOCK`, `PR_EMP_OUTCOME`, `PR_KREIA_TELE_A` | 13-15 | `u8` Early WIS/INT checks, universal dual companions + Mikal `0x10f`, Cycles/Postgame Sith Emperor state, & early Kreia Telepathy (`Image::extended`, 0 vanilla slots) | `80bf724f` Wave 5 (Merged on `main`) |
| W6 | `PR_THREADS_CUT`, `PR_TSF_HEAT`, `PR_TEL_DOCK_PORT` | 11-16 | `u8` Entry #77 severed plot-thread bitmask, escalating hub security heat (`0..=100`), & Telos Embargo alternate dock port (`0=126, 1=063, 2=118, 3=099`; `Image::extended`, 0 vanilla slots) | `03cec081` Wave 6 (Merged `c4b2bde`) |
| W6 | `PR_UFC_RLY_MASK`, `PR_UFC_DOJO_IDX` | 15 | `u8` Entries #70-#71 `207tel` Fight Dojo & Party Relay bout tracking (`phase_a.rs`; `Image::extended`, 0 vanilla slots) | `03cec081` Wave 6 (Merged `c4b2bde`) |
| W6 | `PR_SWP_{S2,M2,S3,M3,S4,M4,CB,CA,RS,RM}_{TEL,NAR,OND,DAN}`, `PR_SWP_PROGR`, `PR_SWP_LAST_T`, `PR_SWP_NOTIF` | 12-13 | 43 `u8` Entry #69 Living Swoop Leaderboard Top-4 run slots, 3-tier rival comeback times/bounties, & cross-planet pacing (`phase_d.rs`; `Image::extended`, 0 vanilla slots) | `03cec081` Wave 6 (Merged `c4b2bde`) |
| W7-W8 | `PR_OPPOSE_FORCE`, `PR_PERAGUS_EX`, `PR_DARO_HAGGLE` | 13-15 | `u8` Alignment-independent Force opposition (`oppose_force.rs`, read-only in Lane B), `PR_PERAGUS_EX` (bits `0..=2` `"R-1-B-5"` splice + **Wave 8 bits `3..=6` `105per` Cafeteria Hardened Mining Droids & Forensic Cache**, `0` new globals, `0` Peragus rep), & Module 074 Daro Persuade haggle tier (`5%/10%/15%`; `Image::extended`, 0 vanilla slots) | `80bf724f` W7 + `03cec081` W8 (Merged `1830846`) |
| W7 | `PR_FW_LOADOUT`, `PR_COMBO_LOADOUT` | 13-16 | Sticky per-party Force/Item Wheel loadout (`b6cff5c`, Merged) & Entry #95 2004-Grid Custom Combo Builder serialization (`Image::extended`, 0 vanilla slots) | `80bf724f` + `60e76963` Wave 7 |
| W7.5+ | `PR_THOUGHT_CAB` | 14 | `KIND_STRING` (`Image::extended`, 0 vanilla slots) -- Entry #184 Tier 2 Crate #8 (`pr-thought-cabinet`) compact pure-ASCII serialization for the 12-philosophy Thought Cabinet (Journal `Convictions` sub-view per Entry #185) | `80bf724f` Tier 2 + `03cec081` Tier 3 (Post-W7.5) |

---

## 6. Open Design & Cross-Swarm Integration Decisions

1. **Dantooine Khoonda Settlers (Resolved -> Folded into Republic):** Confirmed in `7b4daae5` `2854a42` -- Khoonda defense (`602DAN_End`) feeds **#5 Galactic Republic (`PR_REP_REPUB`)** and **The Exchange (`PR_REP_EXCH`)**, keeping the 12-faction matrix crisp.
2. **Surface Disputes & Court Mediation Timing:** Enabled immediately upon receiving free Docking-126 surface shuttle clearance from the **Post-Polar TSF Hail (`PR_TSF_HAIL_DONE == 1`)** (and optionally playable earlier on first visit to `231tel`/`233tel`), with Court Mediation unlocking once `PR_TEL_DISPUTE_Q1..3 != 0` and carrying Orbital Relay (`Module 118` / `Module 063`) reactivity if resolved post-Polar.
3. **Entry #91 Creative Hold (Trayus Core Kreia Redemption):** `telos_palindrome.rs` enforces `TRAYUS_CORE_KREIA_REDEMPTION_HOLD = true` and `docs/CHIASMIC_NARRATIVE_BLUEPRINT.md` carries 3 explicit `[JACK SIGN-OFF REQUIRED -- ENTRY #91 HOLD]` markers. Post-combat Traya redemption dialogue (and future Tier 3 Thought Cabinet Traya clash lines) stays strictly unfinalized until Jack signs off.
4. **Cross-Swarm Convergence (`80bf724f`, `60e76963`, `03cec081`, `7b4daae5`, `efbe5371`):** Synchronized via [`COORDINATION.md`](../COORDINATION.md) (through Entry #186) atop live `main` @ `1830846`. Zero file overlap enforced across active Wave 8B / Drop #2 tracks ahead of Gate 0 (`pre-wave75-freeze`), the Wave 7.5 Monolith Refactor (`99e88c2` + Entry #181 Refined 3-Tier Segregation), and post-Wave-7.5 Tier 3 Thought Cabinet campaign wiring (Entries #184-#185).
