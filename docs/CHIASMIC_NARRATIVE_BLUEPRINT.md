# Project Redemption -- Chiasmic Narrative Blueprint, Forged Belief System & Rule 12/13 Style Sheet

> **Canonical Narrative Architecture & Writing Contract (Lane B `03cec081` / Entries #85, #89-#91, #98, #106-#109)**
> **Baseline:** `main` @ `8a76a52` (Unified Wave 5 Baseline + `Image::extended` Unlimited `PR_*` Store)
> **Cross-Swarm Bus:** [`COORDINATION.md`](../COORDINATION.md) (Rules 4, 5, 7-13; Sections 3.5, 4.2, 4.4, 6)
> **Companion Specs:** [`EXILE_CYCLES_AND_RPG_SYSTEMS_SPEC.md`](EXILE_CYCLES_AND_RPG_SYSTEMS_SPEC.md) | [`NARRATIVE_FACTIONS_RESONANCE_ROADMAP.md`](NARRATIVE_FACTIONS_RESONANCE_ROADMAP.md) | [`PROLOGUE_TO_CREDITS_REMASTER_AUDIT.md`](PROLOGUE_TO_CREDITS_REMASTER_AUDIT.md) | [`GLOBAL_FACTION_REPUTATION_MATRIX.md`](GLOBAL_FACTION_REPUTATION_MATRIX.md) | [`VO_MANIFEST_WAVE5_LANEB.md`](VO_MANIFEST_WAVE5_LANEB.md)

> [!CAUTION]
> **ACTIVE CREATIVE & LOCK HOLDS (BINDING ACROSS ALL SWARMS):**
> 1. **`[JACK SIGN-OFF REQUIRED -- ENTRY #91 HOLD]` -- Trayus Core Kreia (`904mal` / `907mal`):** Jack is still finalizing Kreia's Trayus Core redemption scene. Section 3.4 locks ONLY the non-negotiable invariants (preserve canonical Oracle Prophecy wired to live campaign state + core theme of abandoning lies for truth + mandatory combat). **NO swarm may draft, finalize, or lock Trayus Core Kreia redemption dialogue without Jack's explicit sign-off.**
> 2. **Entry #106 / #108 File Locks (`80bf724f`):** `oppose_force.rs`, `early_wisint_checks.rs`, `planetary_whispers.rs`, `kreia_telepathy.rs`, `citadel_hangar_shop.rs`, `undivided.rs`, `undivided_prestige.rs`, `menu_data.rs`, `redeemed_playtest.rs`, `redeemed_hud.rs`, `play_ui.rs`, `playsim.rs`, `force_wheel.rs`, `gui_character.rs`, `gui_menu.rs`, and `pack/*` are locked by sibling swarms. Lane B reads `PR_OPPOSE_FORCE` read-only and never edits locked sibling files.
> 3. **Entries #95-#97 Backlog HOLDs:** Held combat/UI features (Gun-Fu overheat/`L3+R3`, 2004-Grid Combo Builder, BG3 Combat Ledger, Tight Proximity-Scaled Undivided Gate, 3-Layer Form Stacking, Enemy Parry/Hivemind, Earned Unarmed Forms) are out of scope here.
> 4. **Entry #107 Wave 7.5 Monolith Freeze:** Do NOT split engine monolith files mid-Wave 6/7; keep new Wave 6/7 logic cleanly factored along generic core vs. KOTOR II adapter boundaries.

---

## 1. Canonical Full Chiasmic Ring Architecture (`A - B - C - D - C' - B' - A'`)

### 1.1 The Governing Thesis

*Knights of the Old Republic II: Project Redemption* is structured as a complete **literary chiasmus** (ring composition) hinging on a single fulcrum: the **Rebuilt Dantooine Jedi Enclave (`650dan`)**.

- The **Outward Echo (`A -> B -> C`)** begins in isolation, amnesia of purpose, and flight from Malachor's shadow. Across Peragus, Telos, and the Four Shattered Worlds, the Exile stops reacting blindly and forges a coherent personal **System of Beliefs** out of lived friction -- faction bargains, broken worlds, Force echoes, and companion bonds.
- The **Fulcrum (`D`, `650dan`)** reverses the direction of motion. The surviving Jedi Masters finally name what the Exile is; Kreia drops her cover as Darth Traya and destroys or strips the old certainty; the Exile stops running from the wound and turns back into the fire with a belief system forged in experience.
- The **Inward Echo (`C' -> B' -> A'`)** walks the exact same sequence in mirror polarity. Every station, question, and enemy from the first half returns inverted -- and now the Exile uses that forged creed to dismantle the belief systems of **Fallen Atris, Darth Nihilus, Darth Sion, and Darth Traya** in mandatory blade-and-Force combat.
- The **Outer Frame (`pr_emp_meet`)** encloses the whole ring: an earned postgame threshold across Unknown Space where the Exile confronts the **Sith Emperor** after proving mastery over optional content, Force Sight, and the Cycle itself.

```mermaid
flowchart TD
    O1["Outer Frame: Unknown Space Cadence (Centuries of Repeating Wars)"] --> A
    A["A: Peragus & Harbinger (101per..106per, 151har..154har) -- Wake Cut Off on Dead Rock; First Sion Contact"] --> B
    B["B: Telos IV Arrival & Polar Academy (201tel..209tel, 231tel..233tel, 261tel..262tel) -- Suspect & Refugee; Judged by Atris"] --> C
    C["C: Four Shattered Worlds Outward Spiral (Nar Shaddaa, Dxun/Onderon, Dantooine, Korriban) -- Forge Personal Belief System"] --> D
    D["D: FULCRUM -- Rebuilt Dantooine Enclave (650dan) -- Masters Name the Wound; Traya Unmasked; Creed Crystallizes"] --> CP
    CP["C': Echoes Answer Back Inward Spiral (003ebo & Planetary Reckonings) -- Companions & Factions Respond to Forged Creed"] --> BP
    BP["B': Telos IV Return, Fallen Atris & Ravager (220tel..222tel, 262tel, 851nih..853nih) -- Citadel Stands or Burns; Judge Atris; Nihilus Crucible"] --> AP
    AP["A': Malachor V & Trayus Core (901mal..907mal) -- Walk Willingly Onto Deadest Rock; End Sion; Face Traya"] --> O2
    O2["Outer Frame Climax: Postgame Sith Emperor Threshold (pr_emp_gate / pr_emp_meet) -- Break, Defy, Claim, or Deadlock the Cycle"]
```

### 1.2 The Anti-Exposition Law (Entry #89 + Rule 12)

> **NEVER announce the chiasmus aloud.** Characters must never tell the player "look at the symmetry," "observe the palindrome," or "our story has come full circle."

A ring composition works because the player **notices the mirror themselves** through five concrete craft tools:

1. **Inverted Physical Staging:** Waking stripped of gear in a Peragus morgue beside an unknown old woman (`A`) vs. walking fully armed into Trayus Core to face that same woman on a throne of ash (`A'`). Standing prisoner before Atris on Telos's ice (`B`) vs. standing over a broken Atris in the same chamber (`B'`). Boarding the drifting ghost cruiser *Harbinger* (`A`/`B` border) vs. boarding the rotting ghost dreadnought *Ravager* (`B'`).
2. **Mirrored Questions:** *"Why did you walk away from the Force?"* (`A`/`B`) inverts into *"What will you build without hiding behind it?"* (`B'`/`A'`). *"Who is pulling the strings on this station?"* (`B`) inverts into *"Who answered when you called the station to arms?"* (`B'`).
3. **Echoed Mundane Details:** Peragus's dead fuel pipeline and locked airlocks (`A`) answer back in Telos's fuel lifeline, Citadel docking bays, and orbital shield relays (`B` -> `B'`). The cold steel of a kolto bay (`101per` / `152har`) echoes in the *Ravager*'s silent bridge (`852nih`).
4. **Reversed Power Dynamics:** Suspect -> Commander (`B -> B'`); Prey -> Predator/Judge (`A -> A'`); Student -> Peer (`C -> C'`).
5. **Terse, Earned Callbacks:** One sharp factual sentence recalling a concrete choice made earlier (e.g., Peragus's isolation, the Tank Golem beneath Telos, Vogga's fuel contract, who held Citadel Station), never a three-sentence thesis statement.

### 1.3 Complete Chiasmic Ring Pairing Table (Verified on `main` @ `8a76a52`)

| Ring Pair | Outward Half (`A / B / C`) | Inward Half (`C' / B' / A'`) | Verified Modules & Retail / PR DLGs | Inverted Staging, Echoed Detail & Power Reversal |
|---|---|---|---|---|
| **`A <-> A'`** | **Peragus II & *Harbinger*:** Wake half-dead on a burned-out mining rock with no weapon and no Force; stranger sits up from a morgue slab (`101kreia`); first brush with Darth Sion aboard a drifting Republic warship (`152har`/`153har`). | **Malachor V & Trayus Core:** Walk willingly onto the deadest rock in the galaxy at peak power; end Darth Sion across a broken blade (`903mal`); confront the morgue-slab stranger as Darth Traya (`904mal`). | Outward: `101per..106per`, `151har..154har` (`101kreia`, `101atton`, `152kreia`, `medcon`, `153sion`). Inward: `901mal..907mal` (`903sion`, `903kreia`, `904kreia`, `904end`). | **Staging:** Morgue slab -> Trayus Core. **Detail:** Silent kolto flatline & cut comm lines -> Malachor's roaring storm & severed echoes. **Power:** Fleeing Sion down a dead corridor -> breaking Sion's will to stand. |
| **`B <-> B'`** | **Telos IV Arrival & Polar Ice:** First living threshold after meeting the Sith Lords; held as a suspect by TSF (`201tel..202tel`); caught between Ithorian restoration and Czerka salvage (`204tel`, `209tel`, `231tel..233tel`); judged in chains by Atris (`262tel/atris.dlg`). | **Telos IV Return, Fallen Atris & *Ravager*:** Last living threshold before Malachor; Citadel Siege (`220tel..222tel`) lives or burns by `B`'s faction web (`PR_PAL_SIEGE_A/B`); Exile judges fallen Atris (`262tel/atrend2,atrend3`); boards Nihilus's *Ravager* (`851nih..853nih`), dark twin of *Harbinger*. | Outward: `201tel..209tel`, `231tel..233tel`, `261tel..262tel` (`204habat`, `204moza`, `202grenn`, `203lorso`, `atris`). Inward: `220tel..222tel`, `262tel`, `851nih..853nih` (`grenn`, `habat`, `221mand`, `222mand`, `atrend2`, `atrend3`, `851medit`, `852visas`, `852nih`, `852sacri`, `852end`, `pr_pal_brief`, `pr_pal_mand`, `pr_pal_goto`). | **Staging:** Standing accused on Polar ice -> standing over Atris among broken holocrons; derelict *Harbinger* -> rotting *Ravager*. **Detail:** Citadel fuel/docking politics -> Citadel orbital defense tally. **Power:** Suspect -> Commander & Judge. |
| **`C <-> C'`** | **Four Worlds Outward Spiral:** Search for the lost Masters across Nar Shaddaa (`301nar..352nar`), Dxun/Onderon (`401dxn..512ond`), Dantooine (`601dan..610dan`), and Korriban (`701kor..711kor`); gather broken companions; trace `PR_CYCLE_MASK_A` bits `0x04..0x80`; test alignment & `PR_OPPOSE_FORCE`. | **Echoes Answer Back Inward Spiral:** Companions (`companion_cycles.rs`, `dual_companions.rs`), factions (`faction_bridge.rs`, `resonance_cascades.rs`), and the Meditative Archive (`pr_cyc_arch`) converge around the Exile's crystallized creed before the Telos/Malachor endgame run. | Outward: `301nar..352nar`, `401dxn..512ond`, `601dan..610dan`, `701kor..711kor` (`kreiatch`, `mandalore`, `kavar`, `605kreia`, `malak`, `kreia_tm`, `kreia_vs`, `disc_enc`). Inward: `003ebo` (`atton`, `baodur`, `visasmarr`, `mandalore`, `hk47`, `disciple`, `kreia`, `pr_cyc_arch`, `pr_und_kreia`, `pr_und_party`). | **Staging:** Scattering outward across ruined battlegrounds -> gathering inside the *Ebon Hawk* hull before the final drop. **Detail:** Disconnected local wars -> one verified cadence (`PR_CYCLE_MASK_A`). **Power:** Asking others what happened -> naming what must break. |
| **`D` (Fulcrum)** | **Rebuilt Dantooine Jedi Enclave (`650dan`):** Exact narrative hinge of the ring. | **Point of Inversion:** Masters name the Wound and move to sever the Exile again; Kreia unmasks as Darth Traya and breaks the Council; the Exile's Outward experiences lock into a declared **Forged Belief System**. | `650dan` (`650jedi`, `650kreia`, `krealone`, `krehand1`, `krevis1`). Retail globals: `650DAN_Rebuilt`, `650DAN_Revelation`, `650DAN_Jedi_End`, `650DAN_Masters_Dead`. | **Staging:** Entering the circular chamber as a student asking for answers -> leaving it alone after the Council falls. **Power:** Flight ends here; deliberate return begins here. |
| **Outer Frame** | **Centuries Before `A`:** Great Hyperspace War -> Exar Kun -> Mandalorian Wars -> Jedi Civil War -> First Jedi Purge projecting escalating echoes beyond the Outer Rim. | **Postgame Threshold (`A'` -> Beyond):** After Traya falls and all optional mastery gates (`PR_CYCLE_MASK_B == 0x3F`, `PR_CYCLE_TIER == 4`, Force Sight, `WIS 18 + INT 18`) hold, `pr_emp_gate` opens `pr_emp_meet` against the **Sith Emperor**. | `904mal` / `907mal` / `003ebo` (`pr_cyc_arch`, `pr_emp_gate`, `pr_emp_meet`). Globals: `PR_CYCLE_MASK_A`, `PR_CYCLE_MASK_B`, `PR_CYCLE_TIER`, `PR_EMP_UNLOCK`, `PR_EMP_OUTCOME`. | **Staging:** Stepping from Malachor's ash across an unseen border (`POS_904MAL_EMP_GATE = [-4.20, -2.50, 1.9477]`). **Power:** Tested pawn of a centuries-old rhythm -> equal adversary naming the rhythm to its architect. |

### 1.4 Live Codebase Alignment Map (Zero Duplicate Systems)

Every chiasmic beat maps onto an existing, verified module on `main` @ `8a76a52` (or a locked `80bf724f` sibling module):

| Subsystem / File | Role in Chiasmic Ring | Wave 6 / 7 Ownership & Alignment Action |
|---|---|---|
| `engine/sim/src/early_wisint_checks.rs` | `A -> B` Peragus / *Harbinger* / Citadel WIS/INT seeds (`PR_EARLY_WI_M`, `PR_CYCLE_MASK_A` bit 0) | **LOCKED by `80bf724f` (`peragus-narrative`)** -- Rule 12/13 scrub + Entry #98 Atton blames HK-50. Lane B read-only. |
| `engine/sim/src/oppose_force.rs` | Alignment-independent `"Oppose / Reject the Force"` path (`PR_OPPOSE_FORCE`) | **LOCKED by `80bf724f` (`peragus-narrative`)** -- Seeds `"I don't want this. Not again, never again."` on Peragus. Lane B read-only consumer! |
| `engine/sim/src/alignment_choices.rs` | `B` & `C` Brutal DS & Purple conviction (`711kor/kreia_vs`, `231tel/rodkill`, `233mrcd`, `233mrcc`, `PR_ALIGN_CHOICE_M` bits `0..=3`) | Live on `8a76a52`; already pure ASCII and crisp. |
| `engine/sim/src/torment_philosophy.rs` | `B -> C -> D` High-INT/WIS philosophy spine (`PR_PHIL_EPIPH/2`, `PR_PHIL_WIS_M`, `PR_PHIL_TIER`) + `204tel` pro-Ithorian ruthless DS/Purple (`PR_ALIGN_CHOICE_M` bit 4) | **Lane B (`@tsf-dispatch` `feat/w6-chiasmic-alignment`):** Enforce Rule 12/13 chunking, wire read-only `PR_OPPOSE_FORCE` awareness at `262tel`/`650dan`, ensure zero slop or announced chiasmus. |
| `engine/sim/src/companion_cycles.rs` & `dual_companions.rs` | `C -> C'` *Ebon Hawk* companion reckoning (`PR_COMP_CYC_M`, `PR_HAND_JOINED`, `PR_MIKAL_JOINED`, `PR_MIKAL_TEACH`) | Live on `8a76a52`; supplies dual-companion & companion-belief inputs to `D` / `B'` / `A'`. |
| `engine/sim/src/telos_palindrome.rs` | `B' -> A'` Atris Return (`atrend2`/`atrend3`), Citadel Siege (`221tel`/`222tel`), *Ravager* (`851nih`/`852nih`), Trayus Core (`904kreia`) | **Lane B (`@tsf-dispatch` `feat/w6-chiasmic-alignment`):** Scrub announced `"palindrome"`/`"symmetry"` meta-words (`L1983`, `L2174`, `L2299`), chunk per Rule 13, wire Forged Belief & Nihilus/Sion hooks per Sec 3, **strictly honoring Entry #91 Kreia HOLD**. |
| `engine/sim/src/cycles_echoes.rs` | `C' -> Outer Frame` Meditative Archive (`pr_cyc_arch`) + Postgame Sith Emperor (`pr_emp_meet`, `PR_EMP_UNLOCK`, `PR_EMP_OUTCOME`) | **Lane B (`@tsf-dispatch` `feat/w6-chiasmic-alignment`):** Scrub Rule 12/13 bloat, add read-only `PR_OPPOSE_FORCE` recognition inside `pr_cyc_arch` and `pr_emp_meet` without relaxing `PR_EMP_UNLOCK` anti-cheese gates. |
| `engine/sim/src/cut_the_threads.rs` | `B -> C -> B'` Unprovoked lethal autonomy, zero-XP civilian anti-farm, TSF Embargo (`PR_THREADS_CUT`, `PR_TSF_HEAT`, `PR_TEL_DOCK_PORT`) | **Lane B (`@faction-rep` `feat/w6-cut-the-threads`):** Feeds brutal/sovereign belief telemetry into `B'` Citadel return & Trayus Oracle Prophecy invariants. |

---

## 2. The Forged Belief System (`PR_OPPOSE_FORCE` & State Graph)

### 2.1 Core Mechanical Law (Entry #90)

Belief in Project Redemption is not a menu preset picked at character creation. It is **forged across the Outward Echo (`A -> B -> C`)**, **crystallized at the Dantooine Fulcrum (`D`, `650dan`)**, and **tested in steel and argument across the Inward Echo (`C' -> B' -> A' -> Outer Frame`)**.

Three hard rules govern every belief-driven encounter:

1. **Four Distinct Belief Axes, Strictly Orthogonal:** The alignment-independent **"Oppose / Reject the Force"** path (`PR_OPPOSE_FORCE`) NEVER forces Dark Side shifts, NEVER drags `good_evil` toward `0` or `50`, and NEVER locks a Light, Dark, or Undivided character out of questioning or rejecting the Force's authority over sentient life.
2. **Mandatory Combat -- NEVER Speech-Skip Bosses:** Dismantling a Sith Lord's belief system NEVER bypasses the boss fight. Philosophy breaks conviction, guard, and illusions across combat phases and at the broken-blade reckoning; the Exile must still defeat every adversary with lightsaber, unarmed martial craft, or Force mastery.
3. **Universal Earned Redemption OR Extermination:** Every major ideological adversary (**Atris, Nihilus, Sion, Traya**, plus dialectical resolution with the **Sith Emperor**) may be **redeemed** (if the Exile survives combat AND breaks their creed with a forged belief system) OR **exterminated** (if the Exile chooses destruction or fails to shatter their dogma). Every redemption is hard-won, grounded, and bittersweet -- zero cartoon conversions, zero sentimental speeches.

### 2.2 The Four Forged Creed Axes

| Forged Creed Axis | Primary Persistent State (`8a76a52` + Entry #85) | Core Moral & Philosophical Thesis | Signature Weapon Against Sith Lords |
|---|---|---|---|
| **1. Light Stewardship (`BeliefCreed::LightConviction`)** | `good_evil >= 66`, `PR_PHIL_TIER`, `PR_REP_*` coalition building | Compassion chosen with open eyes -- not Jedi detachment or cowardice, but taking responsibility for the living without needing the Force's permission. | Exposes Atris's pride as cowardice; starves Nihilus's nihilism with willful presence; confronts Sion's self-pity with chosen endurance. |
| **2. Brutal / Judgmental Dark Sovereignty (`BeliefCreed::DarkDominion`)** | `good_evil <= 34`, `PR_ALIGN_CHOICE_M` (`204tel` ruthless pro-Ithorian + `231tel`/`233tel` sentences), `PR_THREADS_CUT` | Cold, unsentimental accountability and strength -- despising both Jedi hypocrisy and Czerka/Sith parasites alike. Rejects cartoon villainy in favor of razor-edged judgment. | Tears away Atris's martyrdom; matches Nihilus's lethality without surrendering will to hunger; mocks Sion as a slave to his own wounds. |
| **3. Undivided Balance (`BeliefCreed::UndividedBalance`)** | `good_evil` near center `50` (`undivided.rs` `BALANCE_ZONE_MIN..=MAX`), `PR_UNDIVIDED_PTS`, `PR_ALIGN_CHOICE_M` bit 0 (`711kor/kreia_vs`) | Refusing ownership by either Light dogma or Dark appetite; standing centered in clear-eyed measure (`"You are too dangerous to be left alive"`). | Dismantles false binaries: Atris's purity vs. fall, Nihilus's feast vs. starvation, Sion's pain vs. weakness, Emperor's repeating Cycle. |
| **4. Oppose / Reject the Force (`BeliefCreed::OpposeTheForce`, *Alignment-Independent*)** | **`PR_OPPOSE_FORCE`** (`15` B, `u8` bitmask in `Image::extended`, `0` vanilla slots; owned by `80bf724f` `oppose_force.rs`, read-only in Lane B!) | **Orthogonal to Light / Dark / Undivided:** The Force is not a benevolent guide or a crown worth chasing -- its "will" feeds wars and robs sentients of authorship. Can be held by a compassionate Light healer, a ruthless Dark pragmatist, OR an Undivided realist! | Directly challenges the Force's determinism before the Council (`650dan`), reframes the Wound against Nihilus, strips Sion's claim that the Force keeps him alive, and rejects the Emperor's Force-fed Cycle. |

### 2.3 `PR_OPPOSE_FORCE` Contract (Read-Only Spec Aligned with Entry #85 & Entry #106)

- **Key:** `PR_OPPOSE_FORCE` (`15` ASCII bytes `<= 21` B limit; `PR_*` routed automatically through `Image::extended` with **0 vanilla `KIND_NUMBER` slots consumed**).
- **Writer Ownership:** `engine/sim/src/oppose_force.rs` (owned by Executive Swarm `80bf724f` per Entry #106). Lane B modules (`torment_philosophy.rs`, `telos_palindrome.rs`, `cycles_echoes.rs`) read `PR_OPPOSE_FORCE` strictly via read-only lookup (`globals::find` / `read_raw_u8`) and NEVER conflict with `80bf724f`'s bit writes.
- **Canonical Seed (Entry #85):** First seeded on **Peragus (`101per`)** via the iconic Exile reply **`"I don't want this. Not again, never again."`** -- firing cleanly with ZERO Dark Side penalty and ZERO Light/Purple pull.
- **Canonical Bit Progression (`u8`, strictly committed via Escape-safe NWScript reply action scripts):**

| Bit | Hex | Campaign Stage | Milestone Semantics | Alignment Impact |
|---:|---|---|---|---|
| 0 | `0x01` | `A` Peragus (`101per`) | **Seed -- Refusal at the Morgue:** `"I don't want this. Not again, never again."` Refuses the returning Force bond on principle. | `0` (strictly orthogonal) |
| 1 | `0x02` | `B` Telos / Polar (`204tel` / `262tel`) | **Force-Skepticism Under Judgment:** Rejects Atris's claim that the Force confers moral authority or justifies exile. | `0` |
| 2 | `0x04` | `C` Four Worlds (`301nar` / `401dxn` / `605dan` / `711kor`) | **Autonomy Across the Cycle:** Attributes galactic ruin to Force-driven zealotry (Jedi & Sith alike) rather than mortal weakness. | `0` |
| 3 | `0x08` | `D` Enclave Fulcrum (`650dan/650jedi`) | **Crystallized Refusal Before the Masters:** Declares directly to the Council that severing the Force at Malachor was a valid act of human survival, not a disease to cure. | `0` |
| 4 | `0x10` | `B'` Atris & *Ravager* (`262tel` / `852nih`) | **Inward Creed Strike I:** Turns Force-rejection against Atris's holocron obsession and Nihilus's parasitic hunger. | `0` |
| 5 | `0x20` | `A'` Malachor V (`903mal` / `904mal`) | **Inward Creed Strike II:** Confronts Sion's Force-sustained agony and Traya's war on the Force (distinguishing personal refusal from Traya's mass non-consensual slaughter). | `0` |
| 6 | `0x40` | Outer Frame (`pr_emp_meet`) | **Refusal of Force Determinism:** Confronts the Sith Emperor by denying that the Force owns the future of either Republic or Empire. | `0` |
| 7 | `0x80` | Reserved | Reserved for `80bf724f` `oppose_force.rs` mastery / epilogue flag. | `0` |

> **Compatibility Rule for Lane B Read-Only Consumers (`telos_palindrome.rs`, `torment_philosophy.rs`, `cycles_echoes.rs`):** Check `oppose_force_val > 0` (any seed present) or `oppose_force_val.count_ones() >= 2` (deepened creed) rather than hardcoding internal `80bf724f` bit numbers if `oppose_force.rs` refines tier encoding before merge. Once `80bf724f` merges `oppose_force.rs` onto `main`, bind directly to its exported constants.

### 2.4 Forged Belief State Transition Graph

```mermaid
stateDiagram-v2
    [*] --> Unforged: Wake on Peragus (A)

    state "Outward Echo: Forging Belief (A -> B -> C)" as Outward {
        Unforged --> Seeded: Peragus/Telos Choices (good_evil, PR_UNDIVIDED_PTS, PR_OPPOSE_FORCE bit 0)
        Seeded --> Tested: Four Worlds Friction (PR_PHIL_EPIPH/WIS_M, PR_CYCLE_MASK_A, PR_ALIGN_CHOICE_M, PR_REP_*)
    }

    Tested --> Crystallized: Dantooine Enclave Fulcrum (D - 650dan)

    state "Inward Echo: Mandatory Combat + Creed Dialectic (C' -> B' -> A')" as Inward {
        Crystallized --> BossDuel: Phase 1 Steel & Creed Clash (NO speech-skip!)
        BossDuel --> ConvictionFracture: Phase 2 Mid-Duel Belief Attack (Combat Continues)
        ConvictionFracture --> BrokenBlade: Phase 3 Post-Combat Victory Gate
        BrokenBlade --> Redeemed: Combat Won + Creed Shattered + Mercy/Truth Chosen
        BrokenBlade --> Exterminated: Creed Intact OR Execution Chosen
    }

    Redeemed --> EmperorThreshold: All Optional Mastery + WIS 18 + INT 18 + Force Sight
    Exterminated --> EmperorThreshold: All Optional Mastery + WIS 18 + INT 18 + Force Sight
    EmperorThreshold --> [*]: PR_EMP_OUTCOME (1..=4)
```

---

## 3. Sith Lord & Triumvirate Redemption Architecture (Entries #90-#91)

### 3.1 Universal 3-Phase Boss Dialectical Combat Contract

Every major confrontation in the Inward Echo (`B' -> A'`) follows one strict three-phase invariant:

| Phase | Engine Surface | Non-Negotiable Law |
|---|---|---|
| **Phase 1: Steel & Creed Clash** | Pre-combat `.dlg` (`atrend2`, `852nih`, `903sion`, `904kreia`) | The Exile names the contradiction inside the boss's philosophy using their Forged Creed (`WIS`/`INT` + Alignment + `PR_OPPOSE_FORCE`). **Combat ALWAYS triggers afterward -- zero dialogue bypasses.** |
| **Phase 2: Mid-Duel Conviction Fracture** | Combat AI / health-threshold or round scripts (`redeemed_playtest.rs`, `k_nihilus_ud`, `k_sion_ud`, `a_erode_sion`) | The philosophical strike manifests **inside the fight itself** (Nihilus's wordless Crucible escalation; Sion's progressive will-erosion across combat rounds; Traya's floating blades). Combat intensity never drops into a free win; for Nihilus, redemption makes the duel **harder**. |
| **Phase 3: Broken-Blade Reckoning** | Post-combat `.dlg` (`atrend3`, `852end`, `903sion` final beat, `904kreia` end `[HOLD]`) | Only after defeating the boss in live combat does the Exile choose **Redemption** (earned, bittersweet, grounded in the broken creed) or **Extermination** (clean lethal end). All commits execute strictly on Escape-safe reply action scripts. |

---

### 3.2 Fallen Atris (`B'` `262tel` -- `atrend2.dlg` / `atrend3.dlg`)

- **Belief Architecture Attacked:** Self-righteous denial. Atris hoards Sith holocrons behind walls of ice while insisting she alone kept the Jedi flame pure; her hatred of the Exile is terror that the Exile proved her dogma hollow.
- **Forged Creed Strikes (Live in `telos_palindrome.rs` + Wave 6 Rule 12/13 Pass):**
  - `PR_DISTURB_261TEL == 3` (White Silence), `PR_TEL_GOLEM_FSIGHT != 0` (Early Force Sight), `INT 16 / WIS 15` (`atrend2` `STRREF_ATREND2_E09 = 107094`), plus read-only `PR_OPPOSE_FORCE > 0` strike pointing out that Atris worshipped the Force's purity until it rotted her from inside.
- **Mandatory Combat:** Duel against Atris inside the Polar Chamber (`atrend2` always closes into live combat).
- **Broken-Blade Reckoning (`atrend3` `STRREF_ATREND3_E02 = 107134` & `STRREF_ATREND3_E31 = 107365`):**
  - **Redemption (Light `PAL_BIT_ATRIS_REDEEMED` or Undivided `PAL_BIT_ATRIS_UNDIV`):** Atris is denied easy martyrdom and left alive in the quiet hall stripped of every holocron excuse, forced to confront what her pride cost the Order.
  - **Extermination (Dark `PAL_BIT_ATRIS_SLAIN` -> retail `262TEL_Atris_Dead`):** Cold execution sentence condemning hypocrisy without melodrama.
- **Rule 12/13 Polish Target for `@tsf-dispatch`:** Remove `"Do you see the symmetry now, Atris?"` (`telos_palindrome.rs:1983`); replace with a terse 1-2 sentence callback to the council chamber where she stole the Exile's blade.

---

### 3.3 Darth Nihilus (`B'` `852nih` *Ravager* Bridge -- Silent "Final Crucible" Redemption)

> **Entry #91 Canonical Lock:** Darth Nihilus has nowhere left to go and cannot surrender in words. If the Exile redeems Nihilus, he makes a **completely wordless decision -- with ZERO UI prompt and ZERO spoken exposition -- to fight HARDER** as a final crucible to temper the Exile for Sion and Traya.

#### A. Psychological & Lore Grounding (100% 3951 BBY Canon)
- Nihilus is no longer a man who can lay down his saber, apologize, or walk off a dying dreadnought. His body is gone; only appetite and the echo of Malachor bind his robes together.
- When Nihilus attempts to feed on the Exile on the *Ravager* bridge (`852nih.dlg`), he hits another Wound -- an empty mirror that cannot be eaten -- and reels backward in shock.
- **If unredeemed (Extermination Path):** Nihilus reacts like a starving beast whose prey fought back. His attacks grow frantic and ragged as his binding unravels until the Exile and Visas cut him down (`852end.dlg`, `852NIH_Nihilus_Dead = 1`).
- **If redeemed (Silent "Final Crucible" Path):** When the Exile stands before him with a Forged Belief System (plus Visas's severed bond / clear sight from `852visas.dlg` / `852sacri.dlg`), Nihilus confronts for one silent second the only thing in the galaxy that survived Malachor without surrendering to endless consumption. He cannot turn back into a living man -- **so the only mercy and honor left in his broken echo is to refuse to die easy.** Without a single word, subtitle, or UI prompt, he stops fighting like a frantic predator and shifts into a **relentless, razor-disciplined Final Crucible**, testing every parry, weave, and Force defense the Exile possesses so they survive the two Lords still waiting on Malachor V.

#### B. Trigger Preconditions & State Contract (Lane B Sim <-> Lane A Combat AI)
- **Qualifying Redemption Conditions (evaluated silently at the failed-drain recoil beat in `852nih.dlg` / `k_nihilus_ud`):**
  1. Dantooine Enclave Fulcrum resolved (`650DAN_Rebuilt != 0` or `650DAN_Revelation != 0`).
  2. Forged Belief active: `PR_PHIL_TIER >= 2` OR `PR_OPPOSE_FORCE > 0` OR `PR_UNDIVIDED_PTS >= 2` OR strong committed alignment (`good_evil >= 70 || good_evil <= 30`).
  3. Visas's Wound/Force-Sight reckoning acknowledged (`PAL_BIT_VISAS_ACK` in `PR_TEL_PALINDROME`, or Visas present with bond broken cleanly in `852nih`/`852sacri`, without killing Visas selfishly).
  4. Exile passes the terse pre-recoil conviction line in `852nih.dlg` refusing to feed his hunger with either terror or rage (committed via Escape-safe reply script).
- **Proposed Sim State Signal & Wave 6 Evaluator (`telos_palindrome.rs`, 0 New Globals in Wave 6):**
  - Wave 6 Lane B (`@tsf-dispatch`) exposes the pure-data evaluator **`NihilusCruciblePlan`** in `telos_palindrome.rs` derived from `ForgedBeliefProfile` + live `852nih` / `PR_TEL_PALINDROME` state with hard compile-checked invariants: mandatory combat (`skip_combat = false`), wordless harder escalation, **`show_ui_prompt = false`**, and **`spoken_exposition = false`** (zero new globals required in Wave 6!).
  - If cross-save persistence for Trayus Core Oracle reactivity is later desired post-Wave 7.5, register a dedicated `Image::extended` key (e.g., `PR_NIH_CRUCIBLE`, `15` B `<= 21` B, `0 = Standard/Extermination`, `1 = Final Crucible Active`, `2 = Final Crucible Cleared`) in `COORDINATION.md` Sec 3.5.
  - Exported to Lane A's combat AI (`engine/render/src/redeemed_playtest.rs` / `creature_ai.rs`, matching `n_darthnihilu001`) via a single pure-data flag on the sim-to-render hostile snapshot (`nihilus_final_crucible: bool`), honoring Entry #107's generic-core vs. KOTOR II adapter boundary.

#### C. Hard Silence & Diegetic Escalation Contract (ZERO UI Leaks!)

| Dimension | STRICT PROHIBITION (Auto `REJECT`) | REQUIRED SILENT "FINAL CRUCIBLE" BEHAVIOR |
|---|---|---|
| **UI / HUD / Text** | **ZERO** toast, **ZERO** banner, **ZERO** boss-phase popup, **ZERO** dialogue subtitle explaining "Nihilus decides to test you," **ZERO** quest log spoiler mid-fight. | Total text silence. The player discovers what happened purely by **feeling the fight change in their hands**. |
| **Saber Form & Cadence (`n_darthnihilu001`)** | No unfair one-shot damage multipliers, no cheap unreactable teleports, no HP-sponge stall. | **Tighter combat cadence:** Shorter recovery windows between strings, cleaner chain transitions, deliberate forward pressure forcing active parries, angled dodges, and spacing discipline. |
| **Force Pressure** | No scripted cutscene drain lock. | Layered Force Drain / Force Push / Force Wave pressure sequences that punish passive turtling and reward timed Force Breach, Force Immunity, and counter-rushes. |
| **Posture & Poise** | No stunlock cheese loop. | Higher stagger resistance after the recoil beat; Nihilus holds his ground rather than flailing back, forcing earned guard breaks. |
| **Diegetic Audio / Visual Feel** | Zero floating phase-text icons or glowing cartoon text rings. | Subtle, purely diegetic shift: deeper ragged mask-hum, sharper violet-black blade resonance, tighter upright guard silhouette between strings. |
| **Post-Battle Parity (`852end.dlg`)** | Never softlock `852end.dlg`, Visas's mask inspection, or `851NIH_Bomb_Ravager` escape. | When defeated, `852NIH_Nihilus_Dead = 1` sets identically to retail; `PR_NIH_CRUCIBLE = 2` silently records the Crucible victory for downstream Malachor / Trayus Oracle reactivity (`904mal`) and `PR_CYCLE_MASK_B` convergence. |

---

### 3.4 Darth Sion (`A'` `903mal` Malachor V -- Eroding-Will Parity with Vanilla + TSLRCM)

> **Entry #91 Canonical Lock:** Darth Sion **dies the instant he is redeemed**, because hatred and agony are the only mortar holding his shattered body together. Speech checks across mandatory combat rounds erode his will, **strictly preserving all vanilla and TSLRCM outcomes**.

- **Verified Retail Surfaces (`903mal_s.rim`, `903MAL_dlg.erf`):**
  - Creature templates: `n_darthsion001`, `n_darthsion002`.
  - Scripts: `a_erode_sion`, `a_sion`, `k_sion_ud`, `k_def_spawn01_si`, `a_903kreia`.
  - Dialogues: `903sion.dlg` (primary multi-round confrontation), `903kreia.dlg`, `attsion.dlg` (TSLRCM Atton vs. Sion branch -- strictly preserved untouched!).
  - Combat sync: `redeemed_playtest.rs:4392` already adopts script-driven multi-phase boss heals for Darth Sion's 4-phase loop.
- **Wave 6 Pure-Data Evaluator (`telos_palindrome.rs`, 0 New Globals):** **`SionErosionPlan`** evaluates the Exile's `ForgedBeliefProfile` (`torment_philosophy.rs::evaluate_forged_belief`) against Sion's pain-addiction while asserting mandatory multi-round combat, immediate death upon redemption, and 100% Vanilla + TSLRCM outcome preservation.
- **Additive Forged Belief Hooks (Zero Override of Vanilla / TSLRCM Logic):**
  - Each mandatory combat wave still runs to HP threshold and triggers Sion's scripted heal & mid-duel dialogue beat in `903sion.dlg` (**zero speech-skip**).
  - At Sion's mid-duel will-erosion hubs in `903sion.dlg`, inject additive Forged Belief replies (matched by immutable `dialog.tlk` StrRef for 100% Vanilla + TSLRCM compatibility!) that invoke retail `a_erode_sion` cleanly alongside vanilla Persuade/Wisdom checks:
    - **`PR_OPPOSE_FORCE > 0` Strike:** Strips Sion's claim that the Force keeps him alive -- calling out that he is chained to a habit of agony he mistakes for strength.
    - **Undivided / High-WIS Strike:** Names the truth Kreia hid from him -- she kept him only as a blunt lesson, never as an heir.
    - **Dark Sovereignty Strike:** Contemptuous dismissal of a lord who cannot even die on his own terms (eroding pride rather than appealing to pity!).
    - **Light Stewardship Strike:** Quiet recognition that laying down pain is the only free choice left to him.
- **Outcomes (100% Vanilla + TSLRCM Parity):**
  - **Redemption:** Once Sion's will breaks after winning the combat rounds, he chooses to release his hatred and dies on the spot, finally free of Kreia's leash -- preserving vanilla/TSLRCM post-Sion transitions (`903kreia`, `904mal` bridge).
  - **Extermination:** If the Exile rejects persuasion or fails to crack his creed, Sion dies purely by repeated martial slaughter across all combat waves.

---

### 3.5 Darth Traya / Kreia (`A'` `904mal` / `907mal` Trayus Core -- `[JACK SIGN-OFF REQUIRED -- ENTRY #91 HOLD]`)

> [!CAUTION]
> **`[JACK SIGN-OFF REQUIRED -- ENTRY #91 HOLD]`**
> Jack is still designing the exact shape of Kreia's Trayus Core redemption scene.
> **HARD RULE:** Do **NOT** draft, commit, or lock final Trayus Core Kreia redemption dialogue in `telos_palindrome.rs`, `cycles_echoes.rs`, `904kreia.dlg`, `904end.dlg`, `kreiaend.dlg`, or any VO manifest until Jack gives explicit written sign-off!

#### Locked Non-Negotiable Invariants (Approved in Entry #91)
1. **Preserve the Canonical Oracle Prophecy (`904kreia.dlg` / `904end.dlg`):**
   - Kreia's closing prophecies over the companions, worlds, and future of the Republic MUST remain intact -- and dynamically read Project Redemption's live campaign state once unlocked:
     - 12-faction galaxy web (`PR_REP_*`, `PR_PAL_SIEGE_A/B`, `PR_TEL_COURT_RULING`).
     - Dual companions (`PR_HAND_JOINED`, `PR_MIKAL_JOINED`, `PR_MIKAL_TEACH`) and companion Cycles (`PR_COMP_CYC_M`).
     - Inward Echo verdicts (`PR_TEL_PALINDROME` Atris verdict, silent Nihilus Crucible `PR_NIH_CRUCIBLE`, Sion's release, `PR_THREADS_CUT` autonomy).
     - Cycles & Force-opposition state (`PR_CYCLE_MASK_A/B`, `PR_OPPOSE_FORCE`).
2. **Locked Core Redemption Theme -- Abandoning Lies for Truth:**
   - Whatever final shape Jack approves for Traya's redemption, its thematic spine is locked: **Kreia laying down manipulation, half-truths, and hidden strings in favor of unvarnished truth** -- unsentimental, sharp, and unmistakable in her own voice.
3. **Mandatory Full Combat (`a_kreia_fight`, `904MAL_Kreia_Battle`):**
   - Both Traya's personal duel AND the three floating lightsabers (`c_lightsaber001..003`) remain 100% mandatory combat -- zero speech-skip!
4. **Clean Handoff to Postgame Threshold (`cycles_echoes.rs` & `phase_c.rs`):**
   - `cycles_echoes.rs::try_intercept_malachor_endgame` (`a_end_game`, `POS_904MAL_EMP_GATE = [-4.20, -2.50, 1.9477]`, `POS_904MAL_ARCHIVE = [4.20, -2.50, 1.9477]`, `pending_emperor_dlg`) runs strictly after Kreia's closing scene ends, never conflicting with `phase_c`'s `PR_DISTURB_ALL` Void-Throne climax.

#### Open Creative Questions Held Explicitly for Jack's Sign-Off
- Exact dialogue beats where Kreia drops her final mask and abandons deception for truth at the broken-blade reckoning.
- Whether `PR_OPPOSE_FORCE` earns a distinct recognition beat from Traya (contrasting the Exile's personal refusal of the Force against Traya's attempt to kill it by mass death).
- Exact survival vs. peaceful-death framing after her final Oracle Prophecy (strictly preserving retail `904mal` / `907mal` movie & endgame hooks).
- **Safe Interim Scope for `@tsf-dispatch` (Wave 6):** Keep existing `telos_palindrome.rs::patch_904_kreia` pre-combat callbacks (`STRREF_904KREIA_E02 = 101463`, `STRREF_904KREIA_E15 = 101476`) strictly scoped to Rule 12/13 cleanup (scrubbing `"palindrome"` meta-talk, tightening chunk length) and do **NOT** touch post-combat Traya redemption nodes!

---

### 3.6 Postgame Sith Emperor (`pr_emp_meet` / `cycles_echoes.rs` -- Outer Frame)

- **Role in the Ring:** The Outer Frame enclosing `A..A'`. While the Triumvirate represents the internal scars of Malachor V, the Sith Emperor represents the external weight turning historical tragedy into a **clangorous rapture of echoes** across centuries.
- **Locked Anti-Cheese Gate (Preserved Unchanged):** `PR_EMP_UNLOCK == 1` still strictly requires `PR_CYCLE_MASK_B == 0x3F` (all 6 optional/endgame verification gates), `PR_CYCLE_TIER == 4`, Force Sight active, and `WIS 18 + INT 18` synthesis at `pr_cyc_arch`.
- **Forged Belief Integration (`PR_EMP_OUTCOME` `1..=4` + Read-Only `PR_OPPOSE_FORCE`):**
  - `1` (`RefutedTheCycle` -- Undivided / Purple): Rejects both Republic complacency and Imperial echo-harvesting; denies the Force's cycle its next chord.
  - `2` (`DefiedTheSilence` -- Light Stewardship): Answers centuries of calculated terror with deliberate, stubborn protection of living worlds.
  - `3` (`ClaimedTheEcho` -- Brutal Dark Sovereignty): Turns the Emperor's own weapon back on Unknown Space -- claiming the echo on the Exile's terms, not his.
  - `4` (`MarkedForTheUnknown` -- `WIS 18 + INT 18` Dialectical Stalemate): Forces the Emperor to acknowledge an adversary who mapped the whole board; if `PR_OPPOSE_FORCE > 0`, adds a terse recognition line noting the Exile's refusal to let the Force write either empire's script.
- **Rule 10 Spoken Asset Preservation (`cycles_echoes.rs`):** All git-tracked spoken Emperor lines (`pack/override/pr_emp_vo_01..12.{wav,lip}`) MUST keep exact spoken-text parity with their synthesized audio files during Rule 12/13 passes -- only silent custom nodes (`sound = ""`) may be tightened or reworded without re-recording VO!
- **Strict Canon Boundary:** 100% lore-pure **3951 BBY KOTOR II** mystery (Revan's True Sith Empire waiting in Unknown Space). Never name-drop anachronistic later-era novel names, Vitiate/Valkorion retcons, or prequel terminology.

---

## 4. Rule 12 & Rule 13 Writing & Dialogue Chunking Style Sheet

Every writer, sim builder, and QA critic across all swarms (`80bf724f`, `60e76963`, `03cec081`, `7b4daae5`) MUST enforce this rubric. Any dialogue diff violating Rule 12 or Rule 13 is an **automatic QA `REJECT`**.

### 4.1 Rule 12 -- Anti-"AI-Slop" Banned Pattern Checklist

| Category | Banned Pattern / Symptom (Auto `REJECT`) | Authentic KOTOR II / Avellone Replacement Standard |
|---|---|---|
| **LLM Aphorism Formula** | `"<Noun> does not ask permission before it <verb>..."` (e.g., *"An echo does not ask permission before it calls back the stone that cast it"*, *"Ghosts do not ask permission..."*) | Cut the fortune-cookie epigram. State the concrete stakes, motive, or tactical fact in plain, clipped English. |
| **Fake Poetic Foreboding** | `"Remember how this stillness feels..."`, `"The moon listens back"`, `"Every war is the same chord struck in a new key"`, `"a closed feedback loop"`, `"pushing the pendulum"`, `"tapestry"`, `"symphony"`, `"delve"`, `"crucible of fate"` | Ground observations in physical reality: dead miners, locked bulkheads, missing credits, burned crops, silent comms, tired soldiers. |
| **Unearned Mentor Intimacy** | On Peragus (`101per`), Kreia acting like an all-knowing guru delivering cosmic lectures to a stranger who just climbed off a kolto tank | **Mutual investigation between two wary strangers on a dead station.** Kreia probes, tests, and holds cards close; she earns authority slowly across Telos and the *Ebon Hawk*. |
| **Announcing Narrative Structure** | Characters saying `"chiasmus"`, `"palindrome"`, `"look at the symmetry"`, `"our story comes full circle"` | Show the mirror through staging, concrete facts, and 1-sentence callbacks to what the player actually did. Never name the literary device! |
| **Wrong Faction Loyalty** | Kreia lecturing the Exile about serving `"the Republic"` on Citadel Station when her true test is personal loyalty and leverage | Kreia cares about **the Exile** (and her own hold over `"me"` vs. institutional crutches), never civic patriotism for the Republic. |
| **Stiff / Corporate NPC Pitch** | Working-class brokers (e.g., Daro Talin in Module 074) reciting clean technical manuals like a sterile wiki | Match class and occupation: Daro Talin talks like a **fast-talking Outer Rim used-speeder salesman** hustling battered hulls on tight margins. |
| **Stage Narration Inside VO** | `[She sighs softly and looks away...]` or 3rd-person novelist prose embedded inside spoken NPC dialogue strings | Keep spoken dialogue 100% speakable dialogue. Reserve `[...]` strictly for silent terminal readouts, skill tags (`[Intelligence 14]`), or short non-VO action cues. |
| **Real-World / Canon Slips** | `"God help me"`, `"damn right"`, Earth idioms, prequel Jedi terms (`"midichlorians"`, `"Order 66"`), SWTOR novel retcons (`"Vitiate"`, `"Zakuul"`), or early spoilers (mentioning Peragus miners before meeting Atton; naming the HK Factory on Telos) | Strict **3951 BBY Star Wars** diction (`"stars help me"`, `"by the Core"`, `"credits"`, `"spacers"`, `"the Mandalorian Wars"`). Respect exact knowledge state at every module. |

### 4.2 Concrete Before / After Rewrite Benchmarks (Live Playtest Grounded)

| Scene & File | AI-Slop / Violating Draft (`REJECT`) | Authentic KOTOR II / Avellone Standard (`PASS`) |
|---|---|---|
| **1. Peragus Morgue Kreia** (`101per/101kreia` -- Ref Entry #87; `80bf724f` lock) | *"Perhaps. An echo does not ask permission before it calls back the stone that cast it. Remember how this stillness feels when we leave this place -- you will hear it again across the Outer Rim."* *(Unearned lecture + banned LLM aphorism + future spoiler)* | *"Then do not waste time guessing in a morgue. Whatever killed the crew here is still on this deck -- find a terminal, and see who locked the doors."* *(Strangers investigating together; terse, grounded, zero cosmic slop)* |
| **2. Peragus Atton `[INT 12]`** (`101per/101atton` -- Ref Entry #98; `80bf724f` lock) | *"Whoa, slow down. You think somebody staged an entire mining disaster just to herd one groggy Jedi down a hallway? That is a lot of dead miners for a welcome mat."* *(Misses Atton's defining bias)* | *"Look, if someone rigged the doors and turned the mining rigs hostile, start with that shiny protocol droid out front. Droids never miss a chance to lock organics in a box."* *(Dry, snappy, instantly blames HK-50 because Atton hates droids!)* |
| **3. Citadel Kreia Telepathy** (`PR_KREIA_TELE_A` -- Ref Entry #88; `80bf724f` lock) | *"By binding yourself to Chodo Habat, you shackle your strength to the Republic's failing restoration bureaucracy."* *(Wrong focus -- Kreia does not care about the Republic)* | *"Careful how freely you spend your debt on the Ithorian. Aid him if he is useful -- not because he asked, and never at the cost of what you owe me."* *(Possessive, razor-sharp, personal leverage)* |
| **4. Module 074 Daro Talin** (`citadel_hangar_shop.rs` -- Ref Entry #88; `80bf724f` lock) | *"Welcome to the Module 074 Outer Trade Concourse Vehicle Yard. All five orbital chassis comply with Republic atmospheric safety certifications."* *(Wiki brochure)* | *"Step right up -- ignore the scorch marks on bay two, that hull outran two Exchange cutters last week! Tell me what you fly and I'll cut you a deal before TSF audits the lot."* *(Used-speeder salesman hustle!)* |
| **5. Fallen Atris Return** (`telos_palindrome.rs` `atrend3` -- `@tsf-dispatch` scope) | *"[Intelligence 17] Do you see the symmetry now, Atris? You exiled me to preserve an illusion of purity, and in doing so you trapped yourself in the very same silence I walked away from at Malachor."* *(Announces `"symmetry"` + long compound sentence)* | *"[Intelligence 17] You took my saber in the Council chamber to keep the Order clean. Look around this vault -- you locked yourself in the exact silence you condemned me for."* *(Concrete callback, 2 crisp sentences, zero meta-label)* |
| **6. Trayus Core Opening** (`telos_palindrome.rs` `904kreia` -- `@tsf-dispatch` scope, pre-combat only!) | *"[Intelligence 17] Look at the palindrome you tried to write, Kreia: Peragus's silence, Telos's fracture, Atris's tomb of pride, and now Malachor's core. You claim to hate the Force for robbing sentients of choice, yet you engineered an entire war to strip the galaxy of the Force without asking a single soul."* *(Announces `"palindrome"` + bloated 53-word wall)* | *"[Intelligence 17] You built a war to break the Force's hold on the galaxy, Kreia -- and never once asked a single living soul if they wanted your cure. That is not freedom. That is just another leash."* *(Terse, cutting, 100% Avellone, Rule 13 compliant)* |
| **7. Planetary Kreia Whisper** (`planetary_whispers.rs` -- `80bf724f` lock) | *"Feel how thick the air grows in this sector. Touch the thoughts behind those rusted bulkheads: families who fled the Mandalorian Wars praying for rescue, and Serocco veterans who survived those same fires only to prey upon the weak beside them. Despair does not end a war -- it repeats it in smaller cages."* *(4 sentences, 57 words, aphorism closer)* | *"Listen behind those bulkheads. The same refugees who begged for rescue after Malachor now sharpen knives on each other -- war never ends for people who only know how to be victims."* *(2 tight sentences, cold, concrete)* |

### 4.3 Canonical & Original Character Voice Cards

| Character | Cadence & Rhythm | Diction & Core Bias | Forbidden Ticks | Rule 10 VO Policy |
|---|---|---|---|---|
| **Kreia / Traya** | Clipped, interrogative, turning every answer into a sharper question. Dry wit, zero warmth wasted. | Utility, leverage, echoes, will, contempt for unexamined charity AND mindless cruelty alike. Obsessed with the Exile's autonomy and her own control. | Never poetic filler, never cosmic platitudes on Peragus, never praising Republic institutions, never naming `"chiasmus"`/`"palindrome"`. | **Canonical -- NO voice cloning** (`sound = ""` until Jack approves policy / non-cloned handling). |
| **Atton Rand** | Fast, sarcastic, deflective, conversational contractions (`"don't"`, `"ain't"`, `"yeah"`). | Hates droids first, distrusts Jedi/Sith mysticism, thinks like a pilot/smuggler hiding an assassin's reflexes. | Never academic vocabulary, never sentimental speeches, never ignoring an obvious droid suspect. | **Canonical -- NO voice cloning.** |
| **Bao-Dur** | Soft, measured, economical, weighed down by Malachor guilt. Calls Exile `"General"`. | Engineering terms, structural stress, quiet loyalty, restrained anger at Czerka and pointless cruelty. | Never loud boasts, never florid metaphors, never forgetting what the Mass Shadow Generator cost. | **Canonical -- NO voice cloning.** |
| **Mikal (Disciple)** | Earnest, structured, analytical, slightly formal Republic scholar. | Historical patterns, primary sources, political stability, genuine concern without smugness. | Never cynical swagger, never condescending jargon-walls (keep to 1-2 crisp sentences!). | **Canonical -- NO voice cloning.** |
| **Brianna (Handmaiden)** | Direct, disciplined, physically grounded, Echani economy of speech. | Stance, honesty through combat, oath-keeping, quiet defiance of Atris's hypocrisy. | Never chatty slang, never flowery mysticism. | **Canonical -- NO voice cloning.** |
| **Visas Marr** | Quiet, solemn, sensory without being overwrought. | Sight, presence, hunger, fracture, calm acceptance after Katarr. | Never melodramatic shrieking, never long lecturing paragraphs. | **Canonical -- NO voice cloning.** |
| **Mandalore (Canderous)** | Gravelly, blunt, pragmatic war-veteran. Zero wasted syllables. | Clans, armor, survival, respect for hard fights, disdain for soft politicians and cowardly ambushes. | Never philosophical essays; expresses the Cycle through war stories and readiness. | **Canonical -- NO voice cloning.** |
| **HK-47** | Formal, gleeful, clinical. Mandatory prefix tag (`"Observation:"`, `"Query:"`, `"Statement:"`, `"Mockery:"`). | `"Meatbags"`, ballistic precision, contempt for sloppy assassinations, twisted pride in efficiency. | Never casual slang, NEVER bind banned `hk47_*` AI clips (Rule 10d BLOCKER!). | **Canonical -- NO voice cloning (BANNED `hk47_*` BLOCKER).** |
| **G0-T0** | Smooth, bureaucratic, softly menacing, accounting metaphors. | Margins, stability, Republic solvency, acceptable losses, leverage. | Never heated shouting, never overt Sith mysticism. | **Canonical -- NO voice cloning.** |
| **Daro Talin *(Original)*** | Brisk, hustling, salesman patter; talks one beat faster than his customer thinks. | Used hulls, salvage titles, shaved manifolds, quick credits, dodging TSF inspectors. | Never sterile brochure prose or solemn philosophy. | **Original NPC -- Bespoke Orpheus-3B WAV + `LIP V1.0` REQUIRED!** |
| **Frontier / Civic NPCs *(Original -- Rixx, Mei-Lin Korr, Exchange Dockmasters, Khoonda Settlers, UFC Announcer)*** | Grounded to job and stress level: tired cops, loud arena showmen, bitter dockhands, shrewd settlers. | Practical local stakes: docking fees, shift rosters, credit purses, bad weather, hungry kids. | Never sounding like Force philosophers or narrating plot themes. | **Original NPCs -- Bespoke Orpheus-3B WAV + `LIP V1.0` REQUIRED with stakes-matched acting notes!** |

### 4.4 Rule 13 -- Dialogue Chunking & Rule 10 VO Pipeline Standard

1. **1-2 Sentence Hard Ceiling per Dialogue Node:**
   - Every NPC entry and every player reply targets **1-2 punchy sentences** (hard target: `<= 220` ASCII chars for player replies; `<= 260` ASCII chars for NPC spoken entries; max `320` chars ONLY for dense silent computer readouts).
   - **One Topic / Vehicle / Fact per Chunk:** Never cram three ships, two historical wars, and a moral lesson into a single node. Split multi-point topics across crisp `Entry -> Reply -> Entry` exchanges so the conversation breathes like classic Obsidian writing.
2. **Rule 9 System Briefing Brevity:**
   - Auto-triggered `[SYSTEM BRIEFING]` / `[CITADEL INTELLIGENCE BRIEFING]` / `pr_rep_intro` popups stay strictly **1 entry, `<= 180` ASCII chars** (enforced as a hard BLOCKER by `tools/qa/audit_rule8_9_10.py`).
3. **Escape-Safe Commit Discipline (Rule 8):**
   - Opening hubs (`Entry 0`) and Beat-1 counters NEVER mutate globals, award XP, shift alignment, or unlock quests. Every commit action runs inside a real `<= 16`-byte lowercase ASCII NWScript action script attached strictly to a player **commit reply** node (and re-verifies all preconditions inside the script).
4. **Rule 10 Bespoke Stakes-Matched AI VO + `LIP V1.0` Discipline:**
   - Every newly authored custom spoken line in Rust sets `sound: [0; 16]`, `no_vo: 1`, `sound_exists: 0` as a staging placeholder (**ZERO mismatched retail speech reuse** -- automatic Rule 10a BLOCKER!).
   - Every original NPC custom spoken line MUST be queued in the active wave's VO manifest (e.g., `tools/assets/wave6_laneb_vo_manifest.json` + `docs/VO_MANIFEST_WAVE6_LANEB.md`) with:
     - `resref` (`<= 16` lowercase ASCII bytes, unique 1:1 per distinct subtitle line -- Rule 10c!).
     - `dramatic_stakes`: one of `routine` | `tense` | `high_stakes` | `climactic`.
     - `acting_direction`: explicit per-line vocal guidance matching true dramatic stakes (naturally grounded on `routine` lines; controlled edge on `tense`; urgent/impassioned on `high_stakes`/`climactic` -- rejecting BOTH robotic flatness AND routine melodrama).
     - `canonical_no_clone`: `true` for all canonical KOTOR II party members / Kreia / Atris / Sion / Nihilus (never cloned via AI VO), `false` for all original Project Redemption NPCs queued for Lane C Orpheus-3B + SNAC + `LIP V1.0` synthesis.

---

## 5. Cross-Swarm Implementation Handoff & Verification Gates

### 5.1 Zero-Overlap Implementation Ownership Matrix

| Deliverable | Owner Swarm / Agent | Exact Owned Surfaces | Boundary & Prerequisite Notes |
|---|---|---|---|
| **Master Chiasmic Spec & Style Sheet** | Lane B `@alignment-torment` (`feat/w6-chiasmic-blueprint`) | `docs/CHIASMIC_NARRATIVE_BLUEPRINT.md` ONLY | Pure 7-bit ASCII, zero Rust/pack edits; respects Entry #91 HOLD. |
| **Chiasmic Alignment & Rule 12/13 Pass (`B' / C / Outer Frame`)** | Lane B `@tsf-dispatch` (`feat/w6-chiasmic-alignment`) | `engine/sim/src/{telos_palindrome.rs, torment_philosophy.rs, cycles_echoes.rs}` | 0 new globals; read-only `PR_OPPOSE_FORCE`; implement `ChiasmicRingArc`, `BeliefCreed`, `ForgedBeliefProfile`, `evaluate_forged_belief`, `NihilusCruciblePlan`, `SionErosionPlan`; scrub `"palindrome"`/`"symmetry"`/`"symphony"`/`"pendulum"` slop & enforce Rule 13 on silent nodes while preserving `pack/override/pr_emp_vo_01..12.{wav,lip}` spoken parity; **STRICTLY DO NOT finalize Trayus Core Kreia redemption dialogue (Entry #91 HOLD)!** |
| **`PR_OPPOSE_FORCE` Engine + Peragus/Citadel Rule 12/13 Scrub** | Executive `80bf724f` (`peragus-narrative` + `whisper-scrub`) | `engine/sim/src/{oppose_force.rs, early_wisint_checks.rs, planetary_whispers.rs, kreia_telepathy.rs, citadel_hangar_shop.rs}` | Owns `PR_OPPOSE_FORCE` bit writes, Peragus `"I don't want this. Not again, never again."` seed, Entry #98 Atton HK-50 beat, Daro Talin salesman pass. |
| **Nihilus Silent "Final Crucible" Combat AI Escalation** | Lane A `@60e76963` (post-Wave 7 `peragus-atmo-t3` / Wave 7.5 split) | `engine/render/src/creature_ai.rs` + `redeemed_playtest` boss AI module | Reads `nihilus_final_crucible: bool` from sim snapshot; escalates Form cadence, spacing, poise, and Force pressure with **ZERO UI prompt and ZERO text leak**. |
| **Wave 6 Original NPC VO Queue** | Lane B `@vo-director` -> Lane C `7b4daae5` | `tools/assets/wave6_laneb_vo_manifest.json`, `docs/VO_MANIFEST_WAVE6_LANEB.md` -> `pack/override/pr_*_vo_*.{wav,lip}` | Every new original NPC spoken line queued with stakes-matched direction; canonical NPCs flagged `canonical_no_clone: true`. |

### 5.2 Entry #107 Portability & Wave 7.5 Monolith Freeze Alignment

Per Entry #107, do **NOT** split monolith files (`redeemed_playtest.rs`, `space_combat.rs`, `play_ui.rs`, `window.rs`, `playsim.rs`, `redeemed_classes.rs`) during Waves 6-7. Structure all new Chiasmic Belief & Boss Crucible code so Wave 7.5 can extract generic engine crates cleanly:

- **Generic Narrative / Combat Core (Zero KOTOR II ResRefs):** Pure Rust ring/belief types in `torment_philosophy.rs` (**`ChiasmicRingArc`** `A..D..A'`, **`BeliefCreed`** `Unforged | LightConviction | DarkDominion | UndividedBalance | OpposeTheForce`, **`ForgedBeliefProfile`**, **`evaluate_forged_belief`**) and Triumvirate plan structs in `telos_palindrome.rs` (**`NihilusCruciblePlan`** with `show_ui_prompt = false`, `spoken_exposition = false`; **`SionErosionPlan`**).
- **KOTOR II Adapter Layer:** Thin `&Server` / `&Runner` adapters mapping `PR_OPPOSE_FORCE` (read-only), `PR_TEL_PALINDROME`, `PR_CYCLE_MASK_A/B`, `852nih`, `903mal`, `904mal`, and `n_darthnihilu001` onto the generic core.

### 5.3 Mandatory QA Verification Gates (For Every Downstream Chiasmic PR)

Before any branch implementing parts of this blueprint clears `@qa-critic-2` / `@scout-verify` / Lane A Chief QA, it MUST pass all six gates:

1. **Automated Rule 5/8/9/10 Gate:** `python tools/qa/audit_rule8_9_10.py --base 8a76a52 --delta --strict` exits `0` with `0` blockers (`0` non-ASCII bytes, `0` UTF-8 BOMs, `0` overlong `PR_*` globals `> 21` B, `0` dead speaker tags, `0` `#[allow(dead_code)]`, `0` mismatched retail speech).
2. **Rule 12 Anti-Slop Audit:** Zero instances of banned LLM aphorism formulas, zero announced `"chiasmus"` / `"palindrome"` / `"symmetry"` dialogue strings, zero unearned Peragus mentor lectures, zero modern idioms or anachronistic canon references.
3. **Rule 13 Chunking Audit:** Spoken dialogue entries and replies adhere to the 1-2 sentence chunk budget; multi-point topics split into natural interactive exchanges; zero giant walls of text.
4. **Entry #90 Mandatory Combat Audit:** Unit tests prove that EVERY boss pre-combat dialogue (`atrend2`, `852nih`, `903sion`, `904kreia`) still transitions into live combat -- zero dialogue path skips a boss fight.
5. **Entry #91 Triumvirate & HOLD Audit:**
   - Nihilus Crucible path emits **ZERO** UI toasts, banners, or explanatory barks.
   - Sion `903sion` hooks strictly preserve `a_erode_sion`, `k_sion_ud`, `attsion`, and death-on-redemption vanilla + TSLRCM parity.
   - **Trayus Core Kreia (`904mal` / `907mal`) redemption dialogue remains UNFINALIZED pending Jack's explicit sign-off!**
6. **Rule 11 Hygiene:** Zero per-worktree `engine/target` directories, zero edits outside the branch's declared file locks, and zero touches to root `C:\Users\Jack\project-redemption`, running `redemption.exe`, or `%LOCALAPPDATA%\ProjectRedemption\saves`.
