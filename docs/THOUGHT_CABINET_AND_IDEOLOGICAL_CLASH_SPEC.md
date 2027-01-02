# Thought Cabinet & Ideological Clash System -- Tier 2 Foundation & Tier 3 Campaign Blueprint

**Document Status:** Binding Architectural & Campaign Specification (Entry #184 & Entry #185)
**Governing Directives:** `COORDINATION.md` Entry #91 (Triumvirate Redemption & Trayus Core Kreia Creative Hold), Entry #181 (3-Tier Segregation: Public Core / Private Reusable Foundation / Openly Releasable KOTOR II Modded Experience), Entry #184 (Thought Cabinet & Ideological Clash System = Tier 2 Crate #8), Entry #185 (Journal Screen Home for 2004 OG Xbox Convictions UI), and `docs/WAVE75_REFACTOR_AND_3TIER_LICENSE_BLUEPRINT.md`.
**Companion Specs:** [`CHIASMIC_NARRATIVE_BLUEPRINT.md`](CHIASMIC_NARRATIVE_BLUEPRINT.md) | [`EXILE_CYCLES_AND_RPG_SYSTEMS_SPEC.md`](EXILE_CYCLES_AND_RPG_SYSTEMS_SPEC.md) | [`WAVE75_REFACTOR_AND_3TIER_LICENSE_BLUEPRINT.md`](WAVE75_REFACTOR_AND_3TIER_LICENSE_BLUEPRINT.md)

> [!CAUTION]
> **ACTIVE CREATIVE HOLD (`[JACK SIGN-OFF REQUIRED -- ENTRY #91 HOLD]`):**
> Final Trayus Core Kreia (`904mal` / `907mal`) redemption dialogue and broken-blade ending scripts remain **strictly held pending Jack's explicit written sign-off**. Section 3.3 documents ONLY the clash framework and locked Entry #91 invariants (mandatory full combat + abandoning lies for truth + preserving canonical Oracle Prophecy wired to live campaign state). NO swarm may draft, commit, or lock final Trayus Core Kreia redemption lines until Jack signs off.

---

## 1. Tier 2 vs. Tier 3 Architecture & Dependency Map (Entry #181 + Entry #184)

Per **Entry #181**, Project Redemption enforces a strict three-tier boundary so the game-agnostic Thought Cabinet & Ideological Clash engine remains reusable across Jack's future commercial RPGs without leaking private engine code into public Tier 1 or openly releasable Tier 3 KOTOR II content:

1. **Tier 1 (`PR-SCL v1.0`, Public Repo `project-redemption`):** Classic KOTOR II replication core (`tsl-*` crates) + the 5 neutral extension traits (`CombatExtension`, `UiOverlayExtension`, `EnvAssetExtension`, `HotReloadHook`, `SimExtension`). Tier 1 has **zero** awareness of `pr-thought-cabinet`.
2. **Tier 2 (`All Rights Reserved`, Private Repo `pr-engine-foundation` -- Crate #8 `engine/pr-thought-cabinet/`):** 100% pure-`std`, game-agnostic Thought Processing, Inner Dissonance, Dialectical Clash, and `ShatteredWillEffect` engine.
   - **Hard Tier 2 Invariants:** ZERO `tsl-*` dependencies, ZERO `glam`/`wgpu` dependencies, ZERO KOTOR / Star Wars / Odyssey / Exile / Nihilus / Sion / Traya / Force / Jedi / Sith string literals anywhere in `Cargo.toml` or `src/` (enforced continuously by the crate's built-in `tier2_zero_forbidden_domain_literals_and_pure_ascii` test and `tools/qa/audit_tier_boundaries.py`), pure 7-bit ASCII, `0` BOM, `0` `#[allow(dead_code)]`.
3. **Tier 3 (Openly Releasable KOTOR II Modded Experience -- `pr-redemption-campaign`, `pr-redemption-combat`, `pr-redemption-ui`):** Thin KOTOR II content and integration layer that registers the 12 concrete KOTOR II philosophies, sparks them from module/dialogue events (`101per..904mal`), injects `[Conviction: ...]` dialogue tags into runtime `.dlg` patches, runs Triumvirate and postgame `OpponentCreed` duels, feeds `ShatteredWillEffect` into action/classic combat adapters, persists state in `PR_THOUGHT_CAB`, and draws the 2004 OG Xbox `Convictions` sub-view inside the Journal screen.

```mermaid
flowchart TD
    subgraph T1["Tier 1: Public Classic Core (PR-SCL v1.0)"]
        SIM["tsl-sim (SimExtension + Image::extended)"]
        RND["tsl-render (CombatExtension + UiOverlayExtension + Journal Screen)"]
        RUL["tsl-rules (Classic d20 Saves & Combat)"]
    end

    subgraph T2["Tier 2: Private Reusable Foundation (All Rights Reserved -- Crate #8)"]
        CAB["pr-thought-cabinet::cabinet (ThoughtCabinet, StatModifiers, DissonanceReport, TC1 Codec)"]
        CLS["pr-thought-cabinet::clash (OpponentCreed, CreedPillar, IdeologicalClash, OpponentCreedRegistry)"]
        SHW["pr-thought-cabinet::shattered_will (ShatteredWillProfile, ShatteredWillEffect, SW1 Codec)"]
        ACC["pr-action-combat-core (Tier 2 Poise, Parry & Boss AI Scaling)"]
        CAB --> CLS
        SHW --> CLS
    end

    subgraph T3["Tier 3: Openly Releasable KOTOR II Modded Experience"]
        CMP["pr-redemption-campaign::thought_triggers (12 Philosophies, Module Sparks, Conviction DLG Patches, Triumvirate Creeds)"]
        CMB["pr-redemption-combat::conviction_combat (StatModifiers + ShatteredWillEffect -> Boss Fight Modifiers)"]
        UI["pr-redemption-ui::journal_convictions (2004 OG Xbox Journal -> Convictions Sub-View)"]
    end

    CAB --> CMP
    CLS --> CMP
    SHW --> CMB
    CAB --> CMB
    CAB --> UI
    ACC --> CMB

    SIM -.SimExtension.-> CMP
    RUL -.d20 Will Save & Stats.-> CMB
    RND -.CombatExtension.-> CMB
    RND -.UiOverlayExtension.-> UI
```

### 1.1 Tier 2 Public API -> Tier 3 KOTOR II Binding Matrix

| Tier 2 Type (`pr-thought-cabinet`) | Role in Reusable Engine | Tier 3 KOTOR II Binding |
|---|---|---|
| `ThoughtDefinition` / `ThoughtId` | Validated ASCII `<= 32` B philosophy spec (`wrestling_modifiers`, `internalized_modifiers`, `dialogue_tags`, `contradicts`, `synergizes_with`, `repudiation_will_cost`) | Static catalog of 12 KOTOR II philosophies in `pr-redemption-campaign::thought_triggers` |
| `ThoughtCabinet` | Slot cap (`3 -> 6`), `spark`, `begin_internalizing`, `advance_progress`, `repudiate`, `active_dissonance`, `effective_modifiers`, `has_dialogue_tag`, `encode_compact`/`decode_compact` | Owned per playthrough on campaign state; serialized cleanly into `PR_THOUGHT_CAB` (`14 B`, `Image::extended` `KIND_STRING`, `0` vanilla slots) |
| `DissonanceReport` | Detects active/internalized contradictions, penalizes `resolve_bonus` and `clash_conviction_bonus`, exposes hypocrisy vulnerabilities | Drives Journal `INNER DISSONANCE` warning badge AND lets Nihilus/Sion/Traya/Emperor exploit ideological hypocrisy in clash rounds |
| `OpponentCreed` / `CreedPillar` / `OpponentCreedRegistry` | Multi-pillar adversary dogma with `weakness_tags`, `counter_tags`, `base_difficulty`, `base_attack_pressure`, and `ShatteredWillProfile` | Registers Darth Nihilus, Darth Sion, Darth Traya, Fallen Atris, Postgame Sith Emperor, and future postgame bosses uniformly |
| `IdeologicalClash` / `ClashMove` / `ClashRoll` / `ClashVerdict` | Deterministic (zero hidden RNG) round-by-round dialectical duel resolving `IdeologicalVictory`, `Stalemate`, or `ShatteredWill` | Driven by `tsl-sim` dialogue/encounter hooks supplying d20 rolls + WIS/INT/Persuade bonuses; victory unlocks redemption path, defeat triggers `ShatteredWillEffect` |
| `ShatteredWillEffect` | Finite, clamped penalties (`will_save_penalty`, `resource_regen_mult`, `poise_stability_mult`, `parry_window_mult`, `opponent_damage_mult`, `opponent_aggression_bonus`) | Applied directly to `redeemed_playtest` / `pr-action-combat-core` & Classic d20 Will Saves for the mandatory boss fight following ideological defeat |

---

## 2. Complete 12-Philosophy KOTOR II Roster (Rule 12 Anti-AI-Slop Standard)

Every philosophy below obeys **Rule 12 (Anti-AI-Slop)** and **Rule 13 (1-2 Sentence Chunking)**: zero vague `"echo"` filler, zero LLM aphorisms, zero announced literary devices. Each thought is anchored to a **concrete, verifiable physical event, place, or decision** across Peragus -> Telos -> Four Shattered Worlds -> Rebuilt Dantooine Enclave (`650dan`) -> *Ravager* -> Malachor V.

All 12 `contradicts` and `synergizes_with` edges form a **100% closed, symmetric graph** over the exact 12 IDs (`<= 32` ASCII bytes each). Hybrid internalization progress uses normalized **Meditation / Experience Units (`required_progress`)**: passive exploration ticks (`+0.25 u/min` in active modules), combat/quest XP conversion (`+1.0 u` per `250 XP`), and focused *Ebon Hawk* / safe-zone meditation (`+3.0 u` per session).

### 2.1 Master 12-Philosophy Matrix

| # | Thought ID (`<= 32 B`) | Title | Concrete World Discovery Trigger | Req. Units | Wrestling Penalty (While Processing) | Internalized Boon (Permanent) | Unlocked `[Conviction]` Tags | Contradicts (Inner Dissonance) | Synergizes With | Triumvirate & Postgame Clash Counters |
|---:|---|---|---|---:|---|---|---|---|---|---|
| 1 | `severance_by_choice` | **Severance by Choice** | Peragus Morgue (`101per`): choosing `"I don't want this. Not again, never again."` (`PR_OPPOSE_FORCE` bit 0) or inspecting the shift-three lock logs while declining Kreia's Force-bond push. | `10.0` | `-2` Presence, `-1` Resolve | `+2` Resolve, `+2` Intellect, `+3` Clash Conviction | `conv_severance`, `conv_autonomy` | `doctrine_of_dominion`, `hunger_as_honesty` | `ledger_of_unpaid_debts`, `burden_of_the_living`, `pattern_of_ruin` | **Breaks:** Nihilus P1, Sion P2, Traya P2, Emperor P1 |
| 2 | `ledger_of_unpaid_debts` | **The Ledger of Unpaid Debts** | Citadel Station (`201tel`/`202tel`/`204tel`): auditing TSF impound manifests, Chodo Habat's restoration shortfalls, and Jana Lorso's salvage bills after seeing every faction price favors like cargo. | `10.0` | `-1` Presence, `-1` Defense | `+2` Intellect, `+1` Insight, `+2` Clash Conviction | `conv_ledger`, `conv_leverage` | `mercy_without_interest` | `severance_by_choice`, `mask_of_necessity` | **Breaks:** Traya P1, Emperor P2. **Backfires:** Sion P3 |
| 3 | `mercy_without_interest` | **Mercy Without Interest** | Citadel & Telos Surface (`204tel`/`231tel`/`302nar`): funding Ithorian restoration or shielding Nar Shaddaa refugees while rejecting Kreia's lecture that aid weakens the recipient. | `10.0` | `-2` Attack, `-1` Poise | `+2` Resolve, `+2` Presence, `+10%` Resource Regen | `conv_mercy`, `conv_stewardship` | `ledger_of_unpaid_debts`, `doctrine_of_dominion`, `hunger_as_honesty` | `burden_of_the_living`, `unbroken_witness` | **Breaks:** Nihilus P3, Sion P1. **Backfires:** Traya P1 |
| 4 | `iron_of_conflict` | **The Iron of Conflict** | Telos Military Base (`232tel`) or Dxun (`401dxn`): surviving the Awakened Tank Golem's 75% HP reckoning where a doomed machine claims honor in open combat, or clearing the Mandalorian Battle Circle. | `12.0` | `-2` Insight, `-1` Presence | `+2` Attack, `+2` Poise, `+1` Resolve | `conv_crucible`, `conv_martial_honor` | `mask_of_necessity` | `endurance_past_grief`, `judgment_of_the_blade` | **Breaks:** Nihilus P2, Sion P1. **Backfires:** Sion P2 (without evidence) |
| 5 | `unbroken_witness` | **The Unbroken Witness** | Polar Academy (`262tel`): confronting Atris's vault of hoarded Sith holocrons behind walls of ice after refusing to let the surviving Masters rewrite Malachor. | `12.0` | `-1` Attack, `-2` Poise | `+3` Insight, `+2` Resolve, `+2` Clash Conviction | `conv_witness`, `conv_unvarnished_truth` | `mask_of_necessity` | `mercy_without_interest`, `judgment_of_the_blade`, `pattern_of_ruin` | **Breaks:** Traya P1, Traya P3, Fallen Atris P1/P2 |
| 6 | `mask_of_necessity` | **The Mask of Necessity** | Nar Shaddaa & Goto's Yacht (`301nar`/`352nar`): examining G0-T0's ledgers showing smugglers, bounties, and quiet murders propping up a bankrupt Republic's shipping lanes. | `12.0` | `-2` Resolve, `-1` Insight | `+2` Intellect, `+2` Presence, `+1` Defense | `conv_pragmatism`, `conv_realpolitik` | `unbroken_witness`, `burden_of_the_living`, `iron_of_conflict` | `ledger_of_unpaid_debts`, `doctrine_of_dominion` | **Breaks:** Emperor P2. **SEVERE BACKFIRE:** Traya P1 (her own doctrine!) |
| 7 | `doctrine_of_dominion` | **Doctrine of Cold Dominion** | Telos Surface / Citadel / Onderon (`231tel`/`233tel`/`204tel`/`506ond`): passing cold lethal verdicts on Czerka mercenaries, parasites, or Vaklu opportunists (`PR_ALIGN_CHOICE_M` / `PR_THREADS_CUT`). | `12.0` | `-2` Insight, `-10%` Resource Regen | `+3` Attack, `+2` Resolve, `+2` Clash Conviction | `conv_dominion`, `conv_cold_judgment` | `mercy_without_interest`, `severance_by_choice` | `mask_of_necessity`, `judgment_of_the_blade`, `hunger_as_honesty` | **Breaks:** Sion P3, Emperor P3. **Backfires:** Nihilus P1 |
| 8 | `endurance_past_grief` | **Endurance Past Grief** | Dxun Jungle & *Ebon Hawk* (`401dxn`/`003ebo`): repairing shield arrays beside Bao-Dur and watching Clan Ordo rebuild from wreckage without romanticizing Malachor's dead. | `12.0` | `-1` Intellect, `-1` Attack | `+3` Poise, `+2` Defense, `+2` Resolve | `conv_endurance`, `conv_survival` | `hunger_as_honesty` | `iron_of_conflict`, `burden_of_the_living` | **Breaks:** Sion P2, Sion P3 |
| 9 | `pattern_of_ruin` | **The Pattern of Ruin** | Dantooine Sublevel Enclave & Mikal's Archive (`605dan`/`003ebo` `pr_cyc_arch`): cross-checking Mikal's Republic casualty records across the Great Hyperspace War, Exar Kun, Mandalorian Wars, and Jedi Civil War. | `14.0` | `-2` Poise, `-1` Defense | `+3` Intellect, `+2` Insight, `+2` Clash Conviction | `conv_cycles`, `conv_historian` | `hunger_as_honesty` | `severance_by_choice`, `unbroken_witness` | **Breaks:** Traya P2, Emperor P1, Emperor P2 |
| 10 | `judgment_of_the_blade` | **Judgment of the Blade** | Korriban Secret Tomb (`711kor/kreia_vs`): standing centered in the tomb vision and declaring `"You are too dangerous to be left alive."` (`PR_ALIGN_CHOICE_M` bit 0 / `PR_UNDIVIDED_PTS`). | `14.0` | `-1` Presence, `-1` Resolve | `+2` Attack, `+2` Defense, `+2` Insight, `+2` Clash Conviction | `conv_measure`, `conv_undivided` | `hunger_as_honesty` | `iron_of_conflict`, `unbroken_witness`, `doctrine_of_dominion` | **Breaks:** Nihilus P2, Traya P3, Emperor P3 |
| 11 | `burden_of_the_living` | **Burden of the Living** | Rebuilt Dantooine Enclave Fulcrum (`650dan`): standing alone in the circular chamber after the Council tries to sever you and Kreia breaks them, choosing to return to Telos rather than vanish beyond the Rim. | `14.0` | `-2` Intellect, `-10%` Resource Regen | `+3` Resolve, `+2` Presence, `+2` Poise, `+3` Clash Conviction | `conv_responsibility`, `conv_return` | `mask_of_necessity`, `hunger_as_honesty` | `severance_by_choice`, `mercy_without_interest`, `endurance_past_grief` | **Breaks:** Nihilus P3, Sion P1, Traya P2 |
| 12 | `hunger_as_honesty` | **Hunger as Honesty** | Korriban Academy & *Ravager* Approach (`702kor`/`851nih`): reading Sith tomb inscriptions and walking the *Ravager*'s dead crew decks, concluding every empire feeds on someone and only the Sith admit it. | `14.0` | `-2` Resolve, `-2` Presence | `+3` Attack, `+15%` Resource Regen, `-1` Defense | `conv_predator`, `conv_stark_hunger` | `mercy_without_interest`, `severance_by_choice`, `endurance_past_grief`, `pattern_of_ruin`, `judgment_of_the_blade`, `burden_of_the_living` | `doctrine_of_dominion` | **Breaks:** Traya P3, Sion P1. **SEVERE BACKFIRE:** Nihilus P1 & P2 (feeds his creed!) |

### 2.2 Repudiation Costs & Slot Unlock Schedule

- **Starting Capacity:** `base_slots = 3` (available immediately on Peragus once the first thought sparks).
- **Unlockable Slots (`unlock_slot()` up to `max_slots = 6`):**
  - **Slot 4:** Unlocked upon departing Telos Polar Academy (`262TEL_Escape_Telos > 0`) or reaching Level 8.
  - **Slot 5:** Unlocked upon completing 2 of the Four Shattered Worlds (or reaching Level 14 / Prestige Class unlock).
  - **Slot 6:** Unlocked at the Rebuilt Dantooine Enclave Fulcrum (`650DAN_Revelation != 0` / `650DAN_Rebuilt != 0`).
- **Repudiation Discipline:** Repudiating a slotted (`Internalizing` or `Internalized`) thought immediately frees the slot, permanently marks the thought `Repudiated` on that playthrough, and adds `repudiation_will_cost` (`2..=4`) to `repudiation_strain` (which lowers Resolve and Clash Conviction until recovered via resting aboard the *Ebon Hawk* or leveling up). Dismissing an unslotted `Sparked` thought costs `0` strain.

---

## 3. Triumvirate & Postgame Boss Ideological Clash Blueprint

**Universal Combat Law (Entry #90 & Entry #91):**
- **ZERO Speech-Skip Bosses:** Winning an ideological clash NEVER bypasses physical combat. Every Sith Lord and postgame boss MUST still be defeated with lightsaber, martial craft, or Force mastery.
- **Win = Redemption Door Opens:** `ClashVerdict::IdeologicalVictory { redemption_eligible: true, .. }` unlocks the adversary's hard-won, grounded redemption path (while still letting the Exile choose extermination if desired).
- **Lose = `ShatteredWillEffect` Makes Combat Harder:** `ClashVerdict::ShatteredWill { effect, shattered_pillar_id }` binds concrete, finite combat penalties (`will_save_penalty`, `resource_regen_mult`, `poise_stability_mult`, `parry_window_mult`, `opponent_damage_mult`, `opponent_aggression_bonus`) directly onto the ensuing boss fight, scaled by severity (`Shattered` 100% if 0 pillars broken, `Fractured` 75% if 1 of 3 broken, `Shaken` 50% if 2 of 3 broken).

### 3.1 Darth Nihilus (`852nih` *Ravager* Bridge) -- *Creed of Inevitable Hunger*

- **Opponent ID:** `darth_nihilus` | **Base Attack Pressure:** `5` | **Round Limit:** `10`
- **Psychological Thesis:** Nihilus is no longer a man who can lay down his saber and apologize; his creed is pure, silent consumption -- the conviction that everything bound to the Force is merely fuel waiting to be emptied.

| Pillar Index & ID | Title | Max Resolve | Base DC | Weakness Tags (Break Pillar) | Counter Tags (Backfire!) |
|---:|---|---:|---:|---|---|
| 0 (`inevitable_appetite`) | **Inevitable Appetite** | `10` | `15` | `conv_severance`, `conv_autonomy`, `ev_visas_severed_bond` | `conv_predator`, `conv_stark_hunger`, `conv_dominion` |
| 1 (`predator_and_prey`) | **Predator and Prey** | `10` | `16` | `conv_crucible`, `conv_measure`, `conv_undivided`, `ev_malachor_survivor` | `conv_predator`, `conv_stark_hunger` |
| 2 (`nothing_worth_sparing`) | **Nothing Worth Sparing** | `11` | `16` | `conv_mercy`, `conv_responsibility`, `ev_citadel_stands` | `conv_stark_hunger` |

- **Ideological Victory (`redemption_eligible = true`) -- Silent "Final Crucible" (Entry #91 Lock):**
  - Triggers `telos_palindrome.rs::NihilusCruciblePlan` (`show_ui_prompt = false`, `spoken_exposition = false`, `skip_combat = false`).
  - Completely wordless -- ZERO UI banner, ZERO explanatory subtitle. Confronted with another Wound that refuses both terror and appetite, Nihilus abandons frantic feeding and shifts into a **disciplined, harder Final Crucible** (tighter saber recovery cadence, layered Force Drain/Wave pressure, higher poise) to temper the Exile for Sion and Traya.
- **Ideological Defeat (`ShatteredWill` -- `Void-Hollowed`):**
  - Full `Shattered` Profile (`0/3` pillars broken; scaled `75%` at `Fractured`, `50%` at `Shaken`):
    - `will_save_penalty = -5`
    - `resource_regen_mult = 0.45` (Force regeneration cut by 55% as the *Ravager*'s drain gnaws at an unanchored mind)
    - `poise_stability_mult = 0.70`
    - `parry_window_mult = 0.80`
    - `opponent_damage_mult = 1.25`
    - `opponent_aggression_bonus = 0.25`

### 3.2 Darth Sion (`903mal` Malachor V) -- *Creed of Immortal Spite*

- **Opponent ID:** `darth_sion` | **Base Attack Pressure:** `5` | **Round Limit:** `12`
- **Psychological Thesis:** Sion mistakes the agony holding his cracked flesh together for invincibility. Each mandatory combat wave in `903sion.dlg` (`a_erode_sion`) pairs steel with one clash exchange, preserving 100% Vanilla + TSLRCM outcomes (including `attsion.dlg` untouched!).

| Pillar Index & ID | Title | Max Resolve | Base DC | Weakness Tags (Break Pillar) | Counter Tags (Backfire!) |
|---:|---|---:|---:|---|---|
| 0 (`weakness_of_compassion`) | **Weakness of Compassion** | `10` | `15` | `conv_mercy`, `conv_crucible`, `conv_responsibility`, `conv_predator` | `conv_pragmatism` |
| 1 (`the_forces_leash`) | **The Force's Leash** | `10` | `16` | `conv_severance`, `conv_endurance`, `conv_survival`, `ev_traya_betrayal` | `conv_martial_honor` |
| 2 (`unpayable_pain`) | **Unpayable Pain** | `12` | `17` | `conv_endurance`, `conv_dominion`, `conv_cold_judgment`, `ev_sion_discarded` | `conv_ledger` |

- **Ideological Victory (`redemption_eligible = true`) -- Eroded Will & Immediate Death on Redemption (Entry #91 Lock):**
  - Integrates additively with `telos_palindrome.rs::SionErosionPlan` and retail `a_erode_sion`.
  - After surviving Sion's mandatory multi-round duel and breaking all three pillars, his rage-tether snaps; he chooses to lay down his hatred and **dies on the spot upon redemption**, preserving exact Vanilla + TSLRCM transitions to `903kreia` and `904mal`.
- **Ideological Defeat (`ShatteredWill` -- `Cracked Resolve`):**
  - Full `Shattered` Profile (`0/3` pillars broken):
    - `will_save_penalty = -4`
    - `resource_regen_mult = 0.75`
    - `poise_stability_mult = 0.50` (Sion's heavy overhead slams shred guard stability)
    - `parry_window_mult = 0.70`
    - `opponent_damage_mult = 1.35`
    - `opponent_aggression_bonus = 0.30`

### 3.3 Darth Traya (`904mal` / `907mal` Trayus Core) -- *Creed of the Lying Force*

> [!CAUTION]
> **ENTRY #91 CREATIVE HOLD -- FINAL TRAYUS CORE KREIA SCRIPT AWAITS JACK'S SIGN-OFF:**
> The pillar table and `ShatteredWillProfile` below define ONLY the Tier 2/Tier 3 clash wiring harness. **The final Trayus Core Kreia redemption dialogue, post-battle surrender lines, and survival/death staging remain strictly HELD pending Jack's explicit sign-off.** All locked Entry #91 invariants remain mandatory: (1) full personal duel + three floating lightsabers (`c_lightsaber001..003`), (2) core redemption theme of **abandoning lies and manipulation for unvarnished truth**, and (3) **preserving the canonical Oracle Prophecy** wired dynamically to live campaign state.

- **Opponent ID:** `darth_traya` | **Base Attack Pressure:** `6` | **Round Limit:** `12`

| Pillar Index & ID | Title | Max Resolve | Base DC | Weakness Tags (Break Pillar) | Counter Tags (Backfire!) |
|---:|---|---:|---:|---|---|
| 0 (`the_necessary_lie`) | **The Necessary Lie** | `11` | `17` | `conv_witness`, `conv_unvarnished_truth`, `conv_ledger`, `ev_exposed_manipulation` | `conv_pragmatism`, `conv_realpolitik`, `conv_mercy` |
| 1 (`compulsory_liberation`) | **Compulsory Liberation** | `12` | `17` | `conv_severance`, `conv_cycles`, `conv_responsibility`, `ev_malachor_choice` | `conv_dominion` |
| 2 (`the_student_needs_strings`) | **The Student Needs Strings** | `12` | `18` | `conv_witness`, `conv_measure`, `conv_undivided`, `conv_predator` | `conv_leverage` |

- **Ideological Victory (`redemption_eligible = true`) -- Truth Over Lies + Oracle Prophecy (Entry #91 Held Scene):**
  - Unlocks the Trayus Core broken-blade redemption gate once Jack signs off on the final script: compels Kreia to drop every remaining lie and hidden string in favor of plain truth, while executing her canonical Oracle Prophecy over companions, factions, and worlds.
- **Ideological Defeat (`ShatteredWill` -- `Unmoored Doubt`):**
  - Full `Shattered` Profile (`0/3` pillars broken):
    - `will_save_penalty = -6` (severe vulnerability to Traya's Force Crush / Insanity / Drain checks)
    - `resource_regen_mult = 0.55`
    - `poise_stability_mult = 0.65`
    - `parry_window_mult = 0.65` (tight parry timing against the three floating lightsabers)
    - `opponent_damage_mult = 1.30`
    - `opponent_aggression_bonus = 0.35`

### 3.4 Postgame & Extensible Adversary Registry (`OpponentCreedRegistry`)

Because `OpponentCreedRegistry` stores arbitrary validated `OpponentCreed` instances keyed by `opponent_id`, future postgame encounters register cleanly in Tier 3 without modifying a single line of Tier 2 `pr-thought-cabinet`:

| Opponent ID | Campaign Slot | Creed Name | Pillar Count | Redemption / Resolution Payoff | Shattered Will Label |
|---|---|---|---:|---|---|
| `fallen_atris` | `262tel` (B' Return) | *Creed of Frozen Purity* | 2 (`vault_of_ice`, `martyr_of_order`) | Stripped of holocron excuses (`PAL_BIT_ATRIS_REDEEMED` / `PAL_BIT_ATRIS_UNDIV`) after mandatory Polar duel | `Frost-Bitten Doubt` (Moderate) |
| `sith_emperor` | `pr_emp_meet` (Postgame Outer Frame) | *Creed of the Clangorous Cycle* | 3 (`determinism_of_cycle`, `manufactured_wars`, `inevitable_throne`) | Unlocks high-WIS/INT dialectical synthesis outcomes (`PR_EMP_OUTCOME 1..=4`) without relaxing `PR_EMP_UNLOCK` anti-cheese gates | `Weight of Centuries` (Severe, `will -6`, `regen 0.50x`, `dmg 1.35x`) |
| `postgame_*` *(Extensible)* | Future Unknown Space / Postgame Bosses | Registered dynamically via `OpponentCreedRegistry::register` | `2..=4` | Plugs straight into `IdeologicalClash` + `ShatteredWillEffect` combat hooks with zero Tier 2 edits | Boss-specific `ShatteredWillProfile` |

---

## 4. 2004 OG Xbox Menu UX, Save Persistence & Wave 7.5+ Wiring Plan

### 4.1 2004 OG Xbox UI Home: `Convictions` Sub-View Inside the Journal Screen (Entry #185 Lock)

Per **Jack's Entry #185 decision**, the Thought Cabinet UI lives specifically as a **`Convictions` sub-view inside the existing Journal screen** (alongside **Active Quests**, **Completed Quests**, and **Messages Log**) -- keeping the 9-tab Pause Menu bar completely uncrowded!

```text
+======================================================================================+
|  JOURNAL   [ ACTIVE QUESTS ]  [ COMPLETED ]  [ MESSAGES ]  [[ CONVICTIONS ]]  (LB/RB)|
+======================================================================================+
|  SLOTS: 4 / 6 UNLOCKED   |  INNER DISSONANCE: [!] 1 CONFLICT   |  STRAIN: 0          |
+-----------------------------------------+--------------------------------------------+
|     2004 WIREFRAME THOUGHT LATTICE      |  SELECTED: SEVERANCE BY CHOICE             |
|                                         |  STATUS  : INTERNALIZED (100%)             |
|        (1)==============(2)             |--------------------------------------------|
|       [INT]   Synergy  [INT]            |  "You did not wait for the Council to cut  |
|         |                 \             |   you loose. You made the cut yourself and |
|         |                  \            |   walked away standing."                   |
|        (3)~~ Dissonance ~~(4)           |                                            |
|       [WRST 62%]        [INT]           |  ACTIVE MODIFIERS:                         |
|                                         |   +2 Resolve  +2 Intellect  +3 Conviction  |
|        (5: LOCKED)      (6: LOCKED)     |  DIALOGUE TAGS:                            |
|      [2 Worlds Clear]  [Dantooine 650]  |   [Conviction: Severance]  [Autonomy]      |
|                                         |--------------------------------------------|
|  SPARKED IDEAS (UNSLOTTED):             |  RELATIONSHIPS:                            |
|   > The Iron of Conflict       [12.0u]  |   Synergy  : Burden of the Living          |
|   > The Pattern of Ruin        [14.0u]  |   Conflict : Doctrine of Cold Dominion     |
+-----------------------------------------+--------------------------------------------+
|  [A] Begin Processing   [X] Hold: Repudiate (-3 Will Strain)   [B] Back   [D-Pad]Nav |
+======================================================================================+
```

**Locked 2004 Visual & Interaction Invariants:**
1. **Authentic 2004 OG Xbox Grammar:** Slate-teal translucent wireframe borders (`#3A7C88` / `#7FE0E8` highlights, amber-gold `#E6B44C` synergy links, jagged red `#D64545` dissonance links), crisp bitmap typography, zero modern web-UI gradients or glassmorphism.
2. **Slot Progress Rings:** Each occupied slot node renders a segmented octagonal/circular 2004 wireframe progress ring (`0%..100%`) showing hybrid internalization progress (`Internalizing` thoughts pulse softly; `Internalized` thoughts lock solid teal-gold).
3. **Researching (Wrestling) vs. Internalized Stat Cards:** Selecting a `Sparked` thought previews its wrestling trade-off and required progress units; selecting an `Internalizing` thought displays live temporary wrestling penalties + completion percentage; selecting an `Internalized` thought displays permanent boons, active synergy pairs, and unlocked `[Conviction: ...]` dialogue tags.
4. **Live Inner Dissonance Warning Badge:** Whenever `ThoughtCabinet::active_dissonance().has_dissonance()` is true, the header illuminates an amber-red `[!] INNER DISSONANCE` badge showing exact `resolve_bonus` and `clash_conviction_penalty` deductions plus a warning that ideological opponents can exploit the contradiction.
5. **Repudiate Confirmation Modal:** Holding `X` (gamepad) or clicking `Repudiate` opens a 1-box pure-ASCII confirmation modal displaying the exact `repudiation_will_cost` strain penalty and warning that the philosophy cannot be casually re-slotted.
6. **Hybrid Internalization Pacing (Default):** Progress advances continuously from exploration time (`+0.25 u/min`), earned XP (`+1.0 u` / `250 XP`), and safe-zone / *Ebon Hawk* meditation (`+3.0 u`), emitting clean `CabinetEvent::ThoughtInternalized` notifications.
7. **`[Conviction: ...]` Dialogue Option Prefix:** When a patched or custom dialogue reply checks `cabinet.has_dialogue_tag(tag)`, the reply displays a pure 7-bit ASCII prefix such as `[Conviction: Severance]` (distinct from `[Intelligence 16]` / `[Wisdom 16]`, zero Unicode glyphs).

### 4.2 Rule 5 Save Persistence (`PR_THOUGHT_CAB`, `<= 21` ASCII Bytes)

Registered in `COORDINATION.md` Section 3.5 (Entry #184):

| Global Key | Byte Len | Type / Storage | Encoding Contract |
|---|---:|---|---|
| **`PR_THOUGHT_CAB`** | `14 B` (`<= 21 B`) | `Image::extended` `KIND_STRING` (`0` vanilla slots consumed) | Stores `ThoughtCabinet::encode_compact()` verbatim (`TC1\|<unlocked>/<max>\|<strain>\|<rep_count>\|<entries>`). Pure 7-bit ASCII, deterministic `BTreeMap` order, exact integer millipoint progress, atomic rollback on malformed data, seamless preservation across manual saves, quicksaves, and `000099 - PR_HOTRELOAD` deploys! |

- **Active Mid-Boss Clash Debuff Persistence (Optional Follow-Up):** If a player saves between losing an ideological clash and finishing the combat encounter, `ShatteredWillEffect::encode_compact()` (`SW1|...`) persists cleanly in a single sibling `Image::extended` string key if registered (`PR_SHATTERED_WL`, `15 B` `<= 21 B`), or re-derives cleanly from the clash outcome flag.

### 4.3 Exact Wave 7.5+ Cross-Swarm Wiring Plan (Zero Overlap)

| Execution Wave & Lane | Owner Swarm | Target Crate / Modules | Concrete Integration Scope | Hard Guardrails |
|---|---|---|---|---|
| **Done Now (Pre-Freeze)** | `80bf724f` (`@thought-cabinet`) | `engine/pr-thought-cabinet/*`, `docs/THOUGHT_CABINET_AND_IDEOLOGICAL_CLASH_SPEC.md` | Standalone Tier 2 Crate #8 (`std` only, 100% unit tests PASS, `0` KOTOR literals) + complete Tier 2/3 blueprint | 100% NEW files; `0` edits to `engine/Cargo.toml`, `lib.rs`, or any existing file |
| **Post-Wave 7.5 Stage 1 (Lane A UI & Combat)** | `60e76963` (Lane A) | `pr-redemption-ui` (`journal` sub-view via `UiOverlayExtension`), `pr-redemption-combat` (`CombatExtension` + `pr-action-combat-core` adapter) | Build 2004 OG Xbox Journal -> `Convictions` wireframe lattice, progress rings, Dissonance badge, Repudiate confirmation; apply `StatModifiers` to character stats & `ShatteredWillEffect` to boss fight poise, parry window, resource regen, Will save, opponent damage, and aggression | Never leak `pr-thought-cabinet` into public Tier 1 `engine/Cargo.toml`; obey Entry #181 composition-root linking |
| **Post-Drop #2 / Wave 7.5 (Lane B Narrative)** | `03cec081` (Lane B) | `pr-redemption-campaign` (`thought_triggers.rs`, `telos_palindrome.rs`, `torment_philosophy.rs`, `cycles_echoes.rs`) | Register all 12 KOTOR II philosophies, wire module sparks (`101per..904mal`), inject `[Conviction: ...]` dialogue tags via Escape-safe commit scripts, wire `OpponentCreed` clashes for Nihilus (`NihilusCruciblePlan`), Sion (`SionErosionPlan`), Fallen Atris, and Postgame Emperor | **Strictly preserve Entry #91 Creative Hold on final Trayus Core Kreia script**; Rule 10 bespoke Orpheus-3B VO for new spoken lines; Rule 12/13 pure-ASCII terse prose |
| **Optional Polish (Lane C Visual/Audio)** | `7b4daae5` (Lane C) | `pack/ui/pr_tc_*.tga` (12 monochrome 2004 wireframe icons) | Optional 2004-era teal wireframe glyphs for each philosophy inside the Journal Convictions lattice | Full Rule 7/8 pack-tracking audit; zero non-2004 modern styling |
