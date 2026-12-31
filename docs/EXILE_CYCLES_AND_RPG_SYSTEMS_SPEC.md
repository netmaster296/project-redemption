# Project Redemption -- Exile Cycles, Dual Companions & RPG Systems Specification

> **Canonical Engineering & Narrative Contract (`80bf724f` Executive Command)**
> **Baseline:** `main` @ `e051557` (Unified Multi-Swarm Baseline + Unlimited `Image::extended` `PR_*` Store)
> **Cross-Swarm Bus:** [`COORDINATION.md`](../COORDINATION.md) (Sections 3.5, 4.4, and 6)
> **Companion Docs:** [`NARRATIVE_FACTIONS_RESONANCE_ROADMAP.md`](NARRATIVE_FACTIONS_RESONANCE_ROADMAP.md) | [`GLOBAL_FACTION_REPUTATION_MATRIX.md`](GLOBAL_FACTION_REPUTATION_MATRIX.md) | [`PROLOGUE_TO_CREDITS_REMASTER_AUDIT.md`](PROLOGUE_TO_CREDITS_REMASTER_AUDIT.md)

---

## 1. Purpose, Creative Thesis & Non-Negotiable Engine Invariants

### 1.1 Creative Thesis

Project Redemption frames **the Exile's journey** as a parallel narrative to **The Nameless One** (*Planescape: Torment*) and **The Courier** (*Fallout: New Vegas*), differentiated by what is uniquely *Knights of the Old Republic II*: **the will of the Force, conflict, echoes, and CYCLES**.

Historical traumas across the galaxy do not vanish; they recur in an amplifying **Cycle** (Great Hyperspace War -> Exar Kun -> Mandalorian Wars -> Malachor V -> Jedi Civil War -> First Jedi Purge). Every repetition projects a louder wound-echo beyond the Outer Rim into Unknown Space, where the **True Sith Empire** has built a **clangorous rapture of echoes** through centuries of focused intent. When the Exile explores all optional content and reasons through these Cycles and Echoes via rigorous **Wisdom and Intelligence checks**, they unlock a **Postgame Encounter with the Sith Emperor** -- a Socratic reckoning across the Unknown Regions threshold.

### 1.2 Mandatory Engine Invariants

| Invariant | Hard Limit / Rule | Enforcement |
|---|---|---|
| Retail Game Files | **0 bytes modified on disk** | All dialogues registered/patched in-memory; all custom geometry via clean-room GLBs and stitched walkmeshes |
| `GLOBALVARS.res` Keys | **`<= 21` ASCII bytes**, `PR_*` prefix | Compile-time `const _: () = assert!(KEY.len() <= 21);`; routed through `Image::extended` (`1dc585f`, **0 vanilla `KIND_NUMBER` slots consumed**) |
| Custom ResRefs / DLGs / Scripts / Tags | **`<= 16` lowercase ASCII bytes** | Compile-time length + lowercase ASCII assertions |
| Player-Visible Prose | **Strict 7-bit ASCII only** (`0x20..=0x7E`, `\n`) | Use `--`, `'`, `"`; zero smart quotes, em-dashes, or UTF-8 BOMs (`assert!(s.is_ascii())`) |
| Dialogue Anti-Exploit (Rule 8) | **Real NWScript action scripts on commit reply nodes** | NEVER grant feats, recruitment flags, or unlock states blindly on dialog close (Escape-key safe, strictly idempotent) |
| Spatial Grounding (Rule 8) | **Live `.wok` walkmesh verification** | Every spawned NPC/placeable tested against retail module `.wok` geometry with zero overlap against existing entities |
| Live Playtest & Save Guard (Rule 4) | **NEVER kill `redemption.exe` or touch `%LOCALAPPDATA%\ProjectRedemption\saves`** | Automated tests run solely on in-memory `Server`/`Runner` fixtures |
| System Briefing Brevity (Rule 9) | **1-sentence crisp notices; zero action recaps** | Onboarding popups like `pr_rep_intro` fire on time with zero multi-paragraph summary bloat |
| Bespoke Stakes-Matched AI VO + LIP Mandate (Rule 10) | **100% bespoke AI VO for ALL custom lines; match true dramatic stakes (impassioned when high-stakes, naturally grounded when routine -- zero melodrama, zero robotic flatness); ZERO mismatched retail speech** | GPU full-throttle Orpheus-3B WAV + `LIP V1.0` (`<= 16` lowercase ASCII in `pack/override/*.{wav,lip}`); per-line emotional acting direction required in all VO manifests; `sound = ""` strictly temporary staging placeholder until Lane C synthesizes; ZERO canonical voice cloning |

### 1.3 Locked Contract Summary (`80bf724f`, Zero Collision on `main` @ `e051557`)

| Identifier | Type / Value | Bytes | Storage / Scope | Owner Worktree |
|---|---|---:|---|---|
| `FEAT_TACTICAL_INSIGHT` | `u16 = 0x10f` (`271`) | -- | `tsl-rules` / `tsl-world` / `tsl-render` (strictly after `FEAT_CANTINA_BRAWLER = 0x10e`) | `swarm-rpg-rules-90343cbd` |
| `STRREF_TACTICAL_INSIGHT_NAME` | `u32 = 0x00F0_0110` | -- | Custom talk-table lookup -> `"Tactical Precognition"` (no `dialog.tlk` mutation) | `swarm-rpg-rules-90343cbd` |
| `STRREF_TACTICAL_INSIGHT_DESC` | `u32 = 0x00F0_0111` | -- | Custom talk-table lookup -> Pure ASCII description (strictly after `0x00F0_010E..010F`) | `swarm-rpg-rules-90343cbd` |
| `PR_MIKAL_JOINED` | `KIND_NUMBER` (`0/1`) | 15 | `Image::extended` (0 vanilla slots) | `swarm-dual-companions-ffab61da` |
| `PR_HAND_JOINED` | `KIND_NUMBER` (`0/1`) | 14 | `Image::extended` (0 vanilla slots) | `swarm-dual-companions-ffab61da` |
| `PR_MIKAL_TEACH` | `KIND_NUMBER` (`0/1`) | 14 | `Image::extended` (0 vanilla slots) | `swarm-dual-companions-ffab61da` |
| `PR_CYCLE_MASK_A` | `KIND_NUMBER` (`u8` bitmask) | 15 | `Image::extended` (0 vanilla slots) | `swarm-cycles-narrative-83fee849` |
| `PR_CYCLE_MASK_B` | `KIND_NUMBER` (`u8` bitmask) | 15 | `Image::extended` (0 vanilla slots) | `swarm-cycles-narrative-83fee849` |
| `PR_CYCLE_TIER` | `KIND_NUMBER` (`0..=4`) | 13 | `Image::extended` (0 vanilla slots) | `swarm-cycles-narrative-83fee849` |
| `PR_EMP_UNLOCK` | `KIND_NUMBER` (`0/1`) | 13 | `Image::extended` (0 vanilla slots) | `swarm-cycles-narrative-83fee849` |
| `PR_EMP_OUTCOME` | `KIND_NUMBER` (`0..=4`) | 14 | `Image::extended` (0 vanilla slots) | `swarm-cycles-narrative-83fee849` |
| `PR_KREIA_TELE_A` | `KIND_NUMBER` (`u8` bitmask) | 15 | `Image::extended` (0 vanilla slots) | `swarm-kreia-whisper-bed6c8ed` |
| `PR_KREIA_TELE_B` | `KIND_NUMBER` (`u8` bitmask) | 15 | `Image::extended` (0 vanilla slots) | `swarm-kreia-whisper-bed6c8ed` |

---

## 2. Pillar A -- Intelligence -> Critical Hit Rate (`engine/rules` + `engine/render`)

### 2.1 Design Goals & Bounded-Accuracy Constraints

1. **Make Intelligence directly rewarding in combat** from Level 1 onward, reinforcing the Exile's identity as an analytical tactician who reads openings, armor seams, and combat tempo.
2. **Preserve 100% Vanilla Parity at `INT <= 11` (`int_mod <= 0`):** Existing `tsl-rules` parity fixtures using default `INT 10` (`int_mod = 0`) MUST produce bit-identical critical threat rolls (`bonus == 0`).
3. **Prevent 100%-Crit Exploits:** The INT bonus MUST be applied **additively AFTER** weapon `PROPERTY_KEEN` doubling and special-attack Critical Strike multipliers (`8|31` 2x, `19|20` 3x, `77|81` 4x), NEVER multiplied by Keen or Critical Strike.
4. **Natural-1 Miss Floor:** Final Classic d20 threat roll is clamped so `critical_threat >= 2` (a natural `1` on d20 ALWAYS misses).

### 2.2 Classic d20 Math Contract (`engine/rules/src/combat.rs`)

Canonical pure helper exported by `tsl_rules::combat`:

```rust
/// Additive critical threat range bonus from positive Intelligence modifier.
/// - INT <= 11 (int_mod <= 0): +0 (100% vanilla parity)
/// - Positive INT modifier: +1 threat range per 2 INT modifier points (ceiling/floor per verified fixture parity),
///   strictly capped at +4 (+20% d20 threat range).
/// Applied AFTER weapon Keen and Critical Strike multipliers; final threat roll clamped >= 2.
pub const fn int_critical_threat_bonus(int_mod: i32) -> i32
```

Exact bounded scaling table (hard-capped at `+4` threat steps = `+20%` crit chance):

| Effective INT | `int_mod` | Classic d20 Threat Bonus (`+steps`) | 20-20 Weapon (No Keen) | 19-20 Weapon (No Keen) | 19-20 + Keen (17-20 base) | Redeemed Crit Chance Delta (`+5% / step`) |
|---|---:|---:|---|---|---|---:|
| `<= 11` | `<= 0` | `+0` | `20` (5%) | `19-20` (10%) | `17-20` (20%) | `+0.0%` |
| `12 - 15` | `+1 .. +2` | `+1` | `19-20` (10%) | `18-20` (15%) | `16-20` (25%) | `+5.0%` |
| `16 - 19` | `+3 .. +4` | `+2` | `18-20` (15%) | `17-20` (20%) | `15-20` (30%) | `+10.0%` |
| `20 - 23` | `+5 .. +6` | `+3` | `17-20` (20%) | `16-20` (25%) | `14-20` (35%) | `+15.0%` |
| `>= 24` | `>= +7` | `+4` (cap) | `16-20` (25%) | `15-20` (30%) | `13-20` (40%) | `+20.0%` |

*Implementation ordering in `engine/rules/src/combat.rs::critical_threat`:*
1. Resolve weapon (or `SLOT_CREATURE_WEAPON`, else unarmed `threat = 1`).
2. Compute vanilla `range = threat + keen_bonus + special_attack_mult`.
3. Add `int_critical_threat_bonus(w.ability_modifier(s, Ability::Int) as i32)`.
4. Return `(21 - range).max(2)` (natural `1` can never threaten or hit).

### 2.3 Redeemed Action Combat & UI Readout Parity (`engine/render`)

| Surface | File | Required Behavior |
|---|---|---|
| **Redeemed Crit Probability** | `engine/render/src/redeemed_classes.rs` & `engine/render/src/redeemed_playtest.rs` | Wire `int_critical_threat_bonus(int_mod) as f32 * 0.05` (`+0%` to `+20%`) additively into BOTH melee and ranged critical chance evaluation (preserving the strict `0.02..=0.95` clamp and complementing existing `int_weakpoint_crit_mult_bonus` `+2.5%/mod` on Head/Flank crits). |
| **Equipment / Character Readout** | `engine/render/src/equip_damage.rs` | Reflect the Exile's / companion's effective INT threat expansion cleanly wherever critical threat range is computed or displayed for weapons. |
| **Intelligence Tooltip** | `engine/render/src/abilities_text.rs` | Append a concise, pure-ASCII note to the Intelligence attribute description informing the player that positive Intelligence expands Critical Threat Range in combat. |

### 2.4 Required Verification Tests (`rpg-rules`)

- `INT <= 11` (`int_mod <= 0`, including negative `INT 6 / -2`) adds exactly `0` in both Classic d20 and Redeemed combat.
- `INT 12..=30` monotonically increases threat range up to the hard `+4` (`+20%`) cap.
- `19-20` Keen + Master Critical Strike (`4x`) + `INT 26` clamps threat roll strictly `>= 2` (never `<= 1`).
- Unarmed attacks (`weapon == None`) receive the additive INT threat bonus cleanly.
- Redeemed Action Combat melee and ranged hit resolution both reflect the exact INT crit rate bonus.

---

## 3. Pillar B -- Universal Dual Recruitment: Handmaiden (Brianna) + Disciple (Mikal)

### 3.1 Problem Statement (Retail KOTOR II Gender Locks & Slot Collision)

In retail KOTOR II, two constraints prevent recruiting both Brianna and Mikal on the same playthrough:
1. **Mutually Exclusive Gender Script Gates:**
   - **Handmaiden (`NPC_HANDMAIDEN = 4`, tag `"handmaiden"`):** Retail `262tel` -> `003ebo` scripts gate her boarding on `GetGender(GetFirstPC()) == GENDER_MALE`.
   - **Disciple / Mikal (`NPC_DISCIPLE = 11`, tag `"disciple"`):** Retail `605dan` / `650dan` scripts gate his recruitment on `GetGender(GetFirstPC()) == GENDER_FEMALE`.
2. **Shared Party Selection GUI Slot:**
   - `engine/render/src/gui_party.rs:27` hardcodes `const PAIRS: [(usize, usize); 2] = [(10, 7), (11, 4)];`, hiding Handmaiden (`4`) whenever Disciple (`11`) is available because vanilla `partyselect_p.gui` exposes 10 portrait buttons (`BTN_NPC0..BTN_NPC9`).

### 3.2 Locked Recruitment State Globals (`Image::extended`, 0 Vanilla Slots)

| Global Key | Bytes | Values / Semantics |
|---|---:|---|
| `PR_HAND_JOINED` | 14 | `0` = not yet recruited via universal hook; `1` = Handmaiden (`4`) universally recruited (male or female Exile) |
| `PR_MIKAL_JOINED` | 15 | `0` = not yet recruited via universal hook; `1` = Mikal (`11`) universally recruited (female or male Exile) |
| `PR_MIKAL_TEACH` | 14 | `0` = not yet taught; `1` = Mikal has taught Exile `FEAT_TACTICAL_INSIGHT` (`0x10f`) via commit script |

### 3.3 Module Triggers, Retail Parity & Retroactive Save Recovery (`engine/sim/src/dual_companions.rs`)

| Companion | Retail `NPC_*` ID & Tag | Vanilla Path (Preserved 100%) | Universal Cross-Gender Hook (In-Memory Only) | Retroactive Save Recovery |
|---|---|---|---|---|
| **Handmaiden (Brianna)** | `4` (`"handmaiden"`) | Male Exile leaving `262tel` -> `003ebo` runs vanilla retail sequence unmodified | Female Exile once `262TEL_Escape_Telos > 0` (on `262tel` departure or `003ebo` entry): runs `AddAvailableNPCByTemplate(4, <verified retail .utc>)`, sets `PR_HAND_JOINED = 1`, and presents a pure-ASCII in-memory stowaway/welcome dialogue beat | Existing Female Exile saves already past `262tel` (`262TEL_Escape_Telos > 0` and NPC `4` unavailable) cleanly trigger recruitment on `003ebo` entry without breaking quest globals |
| **Disciple (Mikal)** | `11` (`"disciple"`) | Female Exile meeting Mikal in `605dan` runs vanilla retail sequence unmodified | Male Exile meeting Mikal in `605dan` (or via `605dan` Enclave resolution): runs `AddAvailableNPCByTemplate(11, <verified retail .utc>)`, sets `PR_MIKAL_JOINED = 1`, and patches/provides pure-ASCII recruitment dialogue honoring Mikal's Republic historian mission | Existing Male Exile saves already past `605dan` (`605DAN_Enclave_Open` / Enclave cleared and NPC `11` unavailable) cleanly offer Mikal's recruitment on `605dan` revisit or `003ebo` docking comms without breaking quest state |

*Retail `.utc` Verification Requirement:* Before calling `AddAvailableNPCByTemplate`, `@dual-companions` MUST verify the exact retail `.utc` ResRefs inside `chitin.key` / module ERFs (e.g., `p_handmaiden`, `p_disciple`) via unit/data test -- zero guesswork.

### 3.4 `003ebo` Ebon Hawk Cabin Separation Contract (Walkmesh-Verified)

Both companions MUST coexist simultaneously aboard the Ebon Hawk (`003ebo`) with zero overlapping spawn coordinates, zero blocked doorways, and zero cut-scene clobbering:

| Companion | Designated `003ebo` Cabin | Walkmesh & Separation Invariant |
|---|---|---|
| **Handmaiden (Brianna)** | Starboard Cargo Hold (canonical Ebon Hawk sparring bay) | Verified walkable inside `003ebo.wok`; never displaced by Mikal |
| **Disciple (Mikal)** | Medical Bay / Research Station (canonical Ebon Hawk medbay) | Verified walkable inside `003ebo.wok`; minimum horizontal separation `>= 6.0 m` from Handmaiden and clear of T3-M4, Kreia, `pr_tact_holo`, `pr_goto_net`, and `pr_cyc_arch` |

### 3.5 Simultaneous Party Selection UI Contract (`engine/render/src/gui_party.rs`)

When **BOTH** Handmaiden (`4`) AND Disciple (`11`) are simultaneously available in `PARTYTABLE.res`, `gui_party.rs` MUST eliminate the `PAIRS` lockout (`(11, 4)`) while keeping `partyselect_p.gui` pixel-clean:

1. **Zero Hidden Companion:** Neither Brianna (`4`) nor Mikal (`11`) may ever become unselectable or permanently masked when both are recruited.
2. **Simultaneous Active Squad Legal:** The player MUST be able to select **both Brianna AND Mikal together** as their 2 active party companions (`picked() == [4, 11]`) and inspect each individually in `LBL_3D`, `LBL_NPC_NAME`, and `LBL_NPC_LEVEL`.
3. **Zero Clipping & Full Input Parity:** Whichever layout mechanism is chosen in `gui_party.rs` (clean slot recycling when Mira/Hanharr's paired slot is vacant, dedicated swap/page toggle control, or cleanly bounded portrait mapping), it MUST have zero overlapping button rects, work identically under **mouse click AND gamepad navigation**, and preserve forced-NPC scripted party screens (`forced_mode`).
4. **Space Boarding Parity:** `selected_boarding_pair_from_npcs` and any helper assuming `4` and `11` are mutually exclusive MUST support both being available and/or selected simultaneously.

---

## 4. Pillar C -- Mikal's Teachable Feat: `Tactical Precognition` (`0x10f` / `271`)

### 4.1 Design Parallel with Handmaiden's `Battle Precognition` (`0xf9`)

| Aspect | Handmaiden (Brianna) | Disciple (Mikal) |
|---|---|---|
| **Feat Constant & ID** | `BATTLE_PRECOGNITION = 0xf9` (`249`, retail) | `FEAT_TACTICAL_INSIGHT = 0x10f` (`271`, Project Redemption) |
| **Display Name** | `"Battle Precognition"` | `"Tactical Precognition"` (`STRREF_TACTICAL_INSIGHT_NAME = 0x00F0_0110`) |
| **Core Stat & Combat Effect** | Positive **WIS** modifier -> **Defense (AC)** (when unarmored) | Positive **INT** modifier -> **Melee & Ranged Attack Bonus** |
| **How Earned** | Ebon Hawk Echani sparring & philosophical dialogue | Ebon Hawk Socratic WIS/INT/Influence dialogue on **Cycles** & tactical pattern recognition (`PR_MIKAL_TEACH`) |
| **Level-Up Menu Availability** | **NOT** freely pickable on level-up (companion-taught only) | **NOT** freely pickable on level-up (companion-taught only; visible on Character Feats once granted) |
| **Armor Restriction** | Unarmored (robes/clothing) | **No armor restriction** -- pure analytical strike timing & trajectory prediction works in robes or armor |

### 4.2 Exact Math & Engine Integration Contract

Pure helper in `engine/rules/src/combat.rs`:

```rust
pub const FEAT_TACTICAL_INSIGHT: u16 = 0x10f;
pub const STRREF_TACTICAL_INSIGHT_NAME: u32 = 0x00F0_0110;
pub const STRREF_TACTICAL_INSIGHT_DESC: u32 = 0x00F0_0111;

#[inline]
pub const fn tactical_insight_attack_bonus(has_feat: bool, int_mod: i32) -> i32 {
    if has_feat && int_mod > 0 { int_mod } else { 0 }
}
```

| Engine Layer | Exact Integration Point | Contract |
|---|---|---|
| **Classic d20 Melee Attack** | `engine/rules/src/combat.rs::melee_attack_bonus` | When `with_base == true`, add `tactical_insight_attack_bonus(has_feat(w, s, FEAT_TACTICAL_INSIGHT), w.ability_modifier(s, Ability::Int) as i32)`. |
| **Classic d20 Ranged Attack** | `engine/rules/src/combat.rs::ranged_attack_bonus` | When `with_base == true`, add `tactical_insight_attack_bonus(has_feat(w, s, FEAT_TACTICAL_INSIGHT), w.ability_modifier(s, Ability::Int) as i32)`. |
| **Redeemed Action Combat** | `engine/render/src/redeemed_classes.rs` & `redeemed_playtest.rs` | Mirror `has_tactical_insight: bool` (matching `has_battle_precognition` & `has_cantina_brawler`) and apply `+max(0, INT_mod)` to Redeemed melee & ranged attack/hit resolution. |
| **Feat Registration & Level-Up Guard** | `engine/world/src/{tables.rs, rules_load.rs, chargen.rs}` | Register `0x10f` in `load_feats` with custom StrRefs `0x00F0_0110`/`0x00F0_0111` (and safe fallback icon ResRef verified on disk). Mark class grants/availability so it NEVER appears as a random pickable level-up feat, while rendering cleanly on the Character Feats screen once `add_feat(exile, 0x10f)` is executed. Keep `debug_menus/tests.rs` in sync. |
| **Character Sheet Attack Readout** | `engine/render/src/equip_damage.rs` & `abilities_text.rs` | Immediately reflects the `+INT_mod` Attack jump once Mikal teaches the feat, and resolves StrRefs `0x00F0_0110`/`0x00F0_0111` cleanly in pure ASCII. |
| **Coexistence with `PR_INT_COMBAT`** | `engine/sim/src/phase_c.rs` (`Tactical Savant`) | `PR_INT_COMBAT` (`pr_tact_holo`) is a separate Phase C Mandalorian Wars holoprojector plot buff (`Redeemed` combat precision/AC); `FEAT_TACTICAL_INSIGHT` (`0x10f`) is a permanent d20+Redeemed character feat taught by Mikal. They have disjoint globals, disjoint StrRefs, and zero symbol collisions. |

### 4.3 Mikal's Ebon Hawk Teaching Dialogue Contract (`engine/sim/src/dual_companions.rs`)

- **Trigger Surface:** In-memory patch on `disciple.dlg` + clean fallback dialogue `pr_mikal_teach` (pure ASCII, Avellone/KOTOR II register).
- **Thematic Content:** Mikal connects his Republic historical research on **recurring galactic Cycles** (from ancient Sith conflicts through the Mandalorian Wars to the Jedi Civil War) with combat kinematics -- reading an opponent's stance as a miniature Cycle of cause and echo.
- **Earned Checks:** Features genuine **Wisdom** (perceiving the Force-echo behind an adversary's intent) and **Intelligence** (synthesizing historical tactical patterns) dialogue gates plus Mikal Influence awareness.
- **Escape-Safe Commit Gate (Rule 8):** Granting `0x10f` via `add_feat` and setting `PR_MIKAL_TEACH = 1` MUST execute strictly inside a dedicated NWScript action script (`<= 16` lowercase ASCII) bound to the final commit reply node -- NEVER on dialog close/Escape, and strictly idempotent (cannot double-grant or re-fire).

---

## 5. Pillar D -- Cycles, Clangorous Rapture of Echoes, WIS/INT Check Ladder & Postgame Sith Emperor Encounter

### 5.1 Comparative Narrative Architecture

| Narrative Pillar | *Planescape: Torment* (The Nameless One) | *Fallout: New Vegas* (The Courier) | *KOTOR II: Project Redemption* (The Exile) |
|---|---|---|---|
| **Central Guiding Question** | *"What can change the nature of a man?"* | *"Can the future escape the ghosts of the Old World?"* | *"What breaks an echo that the Force itself repeats?"* |
| **Driving Metaphysical Force** | Belief & Memory shaping the Planes | History & Ideological Gravity across the Mojave | **The Will of the Force, Conflict, Echoes & Recurring Cycles** |
| **Mental Stat Expression** | High WIS/INT unlocking suppressed truth & peaceful/dialectical victory | Skill/INT/Speech cross-examination of Caesar, House, Ulysses, Lanius | **WIS** (reading Force echoes, motive, hidden scars) + **INT** (synthesizing repeating Cycles & dismantling Kreia/Atris/Emperor sophistry) |
| **Hidden Climax Payoff** | Reconciling mortality with The Transcendent One | Confronting the mirror of history at the Divide | **Postgame Encounter with the Sith Emperor** across the Unknown Space Threshold after completing optional content & reasoning through the Cycle |

### 5.2 Locked `cycles_echoes.rs` Global Schema (`Image::extended`, 0 Vanilla Slots)

#### A. `PR_CYCLE_MASK_A` (15 B, `u8` bitmask -- 8 Prologue-to-Midgame Cycle & Echo Discoveries)

| Bit | Hex | Module / Arc | Cycle / Echo Discovery | Primary Mental Checks |
|---:|---|---|---|---|
| 0 | `0x01` | `101per..154har` (Peragus / *Harbinger*) | **Wound Echo:** First tremor of how death at Malachor echoes across empty stations and dead ships | `WIS 12` (sense echo) / `INT 12` (trace casualty cascade) |
| 1 | `0x02` | `232tel` (Telos Military Base) | **Cycle of Conflict (Awakened Tank Golem):** Even an artificial mind cursed with Force-sensitivity discovers conflict sharpens what survives | `INT 16` (Early Force Sight) / `WIS 14` (honor in conflict) |
| 2 | `0x04` | `262tel` (Polar Academy -- Atris Archive) | **Repeating Crusades:** Holocron records reveal every Jedi-Sith schism repeats the same exile, purge, and return | `INT 15` (archival synthesis) / `WIS 14` (expose Atris's fear) |
| 3 | `0x08` | `301nar..352nar` (Nar Shaddaa) | **Echo of Mass Suffering:** Refugee Quad & Goto's yacht prove galactic despair acts as a resonance amplifier | `WIS 14` (hear the Sector's wound) / `INT 15` (economic feedback loop) |
| 4 | `0x10` | `401dxn..512ond` (Dxun / Onderon) | **Mandalorian War Cycle:** War scars outlive empires; Vaklu/Talia and Clan Ordo replay the same border fracture | `INT 15` (geopolitical recurrence) / `WIS 15` (Canderous's oath) |
| 5 | `0x20` | `605dan` / `003ebo` (Dantooine Enclave & Mikal) | **Mikal's Historical Thesis:** Republic collapse patterns repeat on an external cadence -- something outside known space is pushing the pendulum | `INT 16` (historical cadence proof) / `WIS 15` (read Mikal's dread) |
| 6 | `0x40` | `701kor..711kor` (Korriban Secret Tomb) | **Revan's Necessary Shadow:** Revan's war was an inoculation against an older, colder darkness waiting beyond the Rim | `WIS 16` (pierce tomb illusions) / `INT 16` (deduce Revan's strategy) |
| 7 | `0x80` | `003ebo` (G0-T0 / Resonance Network) | **Macro-Echo Synthesis:** Correlating galactic Force Sight resonance nodes proves echoes do not dissipate -- they converge outward | `INT 16` (resonance vector analysis) / `WIS 16` (Force Sight macro-focus) |

#### B. `PR_CYCLE_MASK_B` (15 B, `u8` bitmask -- 6 Optional-Content & Endgame Verification Gates)

| Bit | Hex | Required Campaign Milestone (Cross-System Read) | Verification Source |
|---:|---|---|---|
| 0 | `0x01` | **Telos Surface Politics & Land Court Resolved** | `PR_TEL_DISPUTE_Q1..Q3 != 0` & `PR_TEL_COURT_RULING != 0` (`telos_surface_politics.rs`) |
| 1 | `0x02` | **Torment High-INT Philosophy Spine Mastered** | `PR_PHIL_TIER >= 3` (`torment_philosophy.rs`) |
| 2 | `0x04` | **Dual Companions Bond Complete (Brianna + Mikal)** | `PR_HAND_JOINED != 0` (or NPC 4 recruited), `PR_MIKAL_JOINED != 0` (or NPC 11 recruited), and `PR_MIKAL_TEACH != 0` (`dual_companions.rs`) |
| 3 | `0x08` | **Telos Palindrome & *Ravager* Siege Convergence Complete** | `PR_TEL_PALINDROME` siege/convergence bits (`telos_palindrome.rs`) |
| 4 | `0x10` | **Malachor V Trayus Core Echo Reasoned Through** | Trayus Core / Kreia climax reasoned through (`904mal` / `PR_KREIA_DEFEATED` / `PR_TEL_PALINDROME` bit 7) |
| 5 | `0x20` | **Clangorous Rapture Perceived Beyond the Rim** | Force Sight (`PR_FORCE_SIGHT != 0`) + High **WIS (`>= 16`) & INT (`>= 16`)** synthesis at `pr_cyc_arch` recognizing the True Sith Empire's *clangorous rapture of echoes* |

#### C. `PR_CYCLE_TIER` (13 B), `PR_EMP_UNLOCK` (13 B), and `PR_EMP_OUTCOME` (14 B)

| Global Key | Values | Semantics & Unlock Rules |
|---|---|---|
| `PR_CYCLE_TIER` | `0` = Unawakened, `1` = Echoes Perceived, `2` = Patterns of Conflict, `3` = The Repeating Cycle, `4` = The Clangorous Rapture Beyond | Escalates through interactive synthesis at `003ebo` `pr_cyc_arch` as `PR_CYCLE_MASK_A` bits accumulate and **WIS/INT (`14 -> 16 -> 18`)** deductions succeed. |
| `PR_EMP_UNLOCK` | `0` = Locked, `1` = Postgame Sith Emperor Threshold Unlocked | **Strict Anti-Cheese Gate:** Requires ALL optional-content & endgame verification milestones (`PR_CYCLE_MASK_B` complete), high Cycle discovery coverage (`PR_CYCLE_MASK_A` & `PR_CYCLE_TIER == 4`), AND passing the final **WIS + INT** reasoning proof. Players who skip optional content or fail to reason through the Cycle CANNOT unlock `PR_EMP_UNLOCK = 1`. |
| `PR_EMP_OUTCOME` | `0` = Pending, `1` = `RefutedTheCycle` (Undivided/Purple), `2` = `DefiedTheSilence` (Light), `3` = `ClaimedTheEcho` (Dark), `4` = `MarkedForTheUnknown` (High WIS+INT Dialectical Stalemate) | Committed ONLY via Escape-safe NWScript action script inside `pr_emp_meet`; records permanent postgame alignment/Undivided/codex closure. |

### 5.3 Interactive Runtime Surfaces & Boundary with `phase_c.rs`

1. **Ebon Hawk Meditative Archive Console (`003ebo`, tag/DLG `pr_cyc_arch`):**
   - Walkmesh-verified against `003ebo.wok` and spatially clear of existing `003ebo` props (`pr_tact_holo` in `phase_c.rs`, `pr_goto_net` in `resonance_cascades.rs`, and both Brianna & Mikal cabins).
   - Lets the Exile synthesize discovered `PR_CYCLE_MASK_A` clues with escalating **WIS (`14 / 16 / 18`)** and **INT (`14 / 16 / 18`)** checks to advance `PR_CYCLE_TIER` (`0 -> 4`) and surface what optional milestones remain in `PR_CYCLE_MASK_B` (diegetically, without fourth-wall UI jargon).
2. **Postgame Sith Emperor Threshold (`904mal` / `907mal` post-Trayus Core / `003ebo` Epilogue Bridge, tag `pr_emp_gate`, DLG `pr_emp_meet`):**
   - Spawns ONLY when `PR_EMP_UNLOCK == 1` (strictly walkmesh-verified on target module `.wok`).
   - Launches `pr_emp_meet`: a towering, Planescape: Torment-caliber Socratic confrontation across the void with the **Sith Emperor**, featuring layered **WIS** (sensing the unnatural hunger and focused choir of anguish behind the Emperor's calm) and **INT** (proving how the True Sith Empire weaponized galactic Cycles into a *clangorous rapture of echoes*, dissecting Revan's crossing of the Rim, and exposing the fatal paradox inside the Emperor's immortality).
   - All 4 resolutions commit `PR_EMP_OUTCOME` via real `<= 16`-byte lowercase ASCII NWScript action scripts (zero blind on-close commits).
3. **Zero-Collision Boundary with `engine/sim/src/phase_c.rs` (`PR_EMPEROR_STATE`):**
   - `phase_c.rs` owns the 5-Disturbances-gated Voice of the Emperor combat encounter (`PR_DISTURB_ALL`, `PR_EMPEROR_STATE`, `pr_emp_throne`, `pr_emp_boss`).
   - `cycles_echoes.rs` owns the optional-content + Cycles/WIS+INT Postgame Socratic Encounter (`PR_CYCLE_MASK_A/B`, `PR_CYCLE_TIER`, `PR_EMP_UNLOCK`, `PR_EMP_OUTCOME`, `pr_cyc_arch`, `pr_emp_gate`, `pr_emp_meet`).
   - Zero shared globals, zero shared tags/DLGs/scripts, and zero conflicting `a_end_game` intercepts.

---

## 6. Pillar E -- Kreia Force-Bond Telepathy & System Briefing Brevity (`kreia-whisper`)

### 6.1 System Briefing Brevity Fix (`pr_rep_intro` in `engine/sim/src/faction_bridge.rs` -- Rule 9)

Live playtest feedback identified two defects in the initial `pr_rep_intro` ("Citadel Intelligence Briefing") popup: it dumped a verbose recap of actions the player had just performed, and it waited until after the entire Citadel droid-rescue arc (`203TEL_DroidInt_1 >= 4`) to appear.

- **Exact Pure-ASCII Text Contract:**
  - Entry text: `"[Your actions will influence your reputation with the various factions in the galaxy.]"`
  - Single reply: `"Continue."` (zero multi-paragraph exposition, zero player-action recap).
- **Timing & Safety Contract:**
  - **100% Peragus & Harbinger Immunity:** ZERO reputation shifts or popups on `001ebo`, `101per..107per`, or `151har..154har`.
  - **Early Citadel Political Activation:** Fires cleanly on the Exile's first active political step on Citadel Station post-custody (strictly after TSF impound/house-arrest cutscenes and never interrupting forced module transitions), while remaining safely retroactive for late saves via `PR_REP_INTRO_DONE`.

### 6.2 Kreia Force-Bond Telepathy Engine (`engine/sim/src/kreia_telepathy.rs`)

Kreia's signature presence in KOTOR II is that she is **constantly inside the Exile's thoughts**, probing the minds of everyone nearby to extract their unspoken fears and dark secrets and using them to bend the Exile's judgment -- **even when Kreia is not in the active party** (via the Force Bond!).

- **Off-Party Telepathic Conduit Architecture:**
  - Uses Kreia directly if present in the active party, or spawns a clean invisible telepathic voice conduit placeable (`p.appearance = 0`, entry `speaker = ""` so `GetSpeaker` never aborts) when Kreia is back aboard the Ebon Hawk.
  - Triggers strictly during calm exploration (`gui_state == 0`, `!in_combat`, post-Force-Bond, never during `001ebo` or locked cutscenes).
  - **Rule 10 VO Compliance:** Zero mismatched retail speech clips bound! Leave `sound = ""` until Lane C (`7b4daae5`) synthesizes bespoke Orpheus-3B telepathic echo WAV + `LIP V1.0` clips (`pack/override/*.{wav,lip}`).
  - **Escape-Safe Commit Scripts (Rule 8):** Every WIS/INT pushback and Light/Dark/Undivided/Kreia-Influence consequence runs strictly through a real `<= 16`-byte lowercase ASCII NWScript action script on the player's reply node -- NEVER on blind dialog close.

#### Locked `PR_KREIA_TELE_A` (15 B, `u8` bitmask -- Wave 1 Core Telepathic Beats)

| Bit | Hex | Module / Trigger Context | Mind-Read Secret & Manipulation Hook | WIS / INT Pushback |
|---:|---|---|---|---|
| 0 | `0x01` | `204tel` / Citadel -- Chodo Habat alliance (`203TEL_DroidInt_1 == 4 \|\| 203TEL_Habat >= 4`) | Kreia disapproves of giving your strength to the Ithorians; probes Habat's mind to expose his quiet dread that the Republic will abandon Telos anyway, warning gratitude is a softer leash | `WIS 14` (sense Kreia's fear of genuine healing) / `INT 14` (argue strategic leverage over Citadel's restoration grid) |
| 1 | `0x02` | `209tel` / Citadel -- Jana Lorso alliance (`203TEL_DroidInt_1 == 5`) | Probes Lorso's petty corporate terror of failure; sneers that if you use parasites, ensure YOU hold the blade | `WIS 14` / `INT 14` |
| 2 | `0x04` | `202tel`/`207tel` -- Samhan or Luxa/Slusk resolved (`PR_REP_APPLIED_A` bits `3..6`) | Plucks Exchange minds' terror of G0-T0's unseen eye watching Citadel from Nar Shaddaa | `WIS 14` / `INT 14` |
| 3 | `0x08` | `231tel`/`232tel` -- Telos Surface once Bao-Dur joins | Touches Bao-Dur's suppressed Malachor guilt and Atton's pazaak-walled mind, whispering how easily grief becomes a weapon | `WIS 15` (catch Kreia probing your companions' minds!) |
| 4 | `0x10` | `262tel`/`003ebo` -- Leaving Polar Academy (`262TEL_Escape_Telos > 0`) | Dissects Atris's quiet hoarding of Sith holocrons and Brianna's fractured loyalty | `WIS 15` / `INT 15` |
| 5 | `0x20` | `301nar`/`302nar` -- Nar Shaddaa Refugee Sector | Opens the Exile's mind to the suffocating chorus of desperate minds, linking suffering to repeating **Cycles** | `WIS 15` / `INT 15` |
| 6 | `0x40` | `605dan`/`650dan` -- Meeting Mikal (Disciple) | Probes Mikal's mind to reveal his quiet reports to Admiral Onasi and the Republic, while noting the utility of his **Cycles** research | `WIS 15` / `INT 16` |
| 7 | `0x80` | `502ond`/`401dxn` -- Onderon/Dxun civil fracture | Exposes Vaklu's Sith-fed ambition and Talia's fear of losing Onderon's soul, tying civil war into the repeating **Cycle** | `WIS 15` / `INT 16` |

- **`PR_KREIA_TELE_B` (15 B, `u8` bitmask -- Wave 5 Lane B Expansion Reserve):** Reserved for `03cec081` (Lane B) to add 8 deeper planetary and endgame telepathic interjections across Korriban, late Dantooine/Onderon/Nar Shaddaa, Telos Return, and Malachor V, paired with Lane C (`7b4daae5`) bespoke Orpheus-3B telepathic echo VO+LIP!

---

## 7. Pillar F -- Undivided (Purple) Alignment Center-Pull, Atton Subtle Violet & Tiered Balance Buff (`undivided-balance`)

*(Zero new `GLOBALVARS.res` keys required; builds cleanly atop locked `PR_UNDIVIDED_PTS`, `G_PC_Light_Total`, `G_PC_Dark_Total`, and creature `good_evil` `0..=100`.)*

### 7.1 Purple Points Draw Alignment Toward Center (`50`)

- Pure helper `pub fn pull_alignment_toward_center(good_evil: u16, amount: u8) -> u16` in `engine/sim/src/undivided.rs`, called whenever Undivided (Purple) points are awarded (`disturbances.rs::award_undivided_alignment` and `undivided.rs` `S_UND_KRE_PTS`/`S_VIS_UND_END`):
  - Pull magnitude: `pull = (amount as u16).saturating_mul(4).max(3)`.
  - If `good_evil > 50`: moves downward toward `50` (`good_evil.saturating_sub(pull).max(50)`).
  - If `good_evil < 50`: moves upward toward `50` (`good_evil.saturating_add(pull).min(50)`).
  - If `good_evil == 50`: remains `50`.
  - **Hard Invariant:** NEVER overshoots center `50` from either side (`68 + 2 purple -> 60`, `26 + 2 purple -> 34`, `52 + 2 purple -> 50`, `50 + 2 purple -> 50`).

### 7.2 Atton Subtle Twilight-Violet Undertone in Force Sight

- In `engine/sim/src/undivided.rs::force_sight_override_colour(server, creature_id)`:
  - When `tag.eq_ignore_ascii_case(b"atton")` (non-droid) and Atton's `good_evil` sits in the morally grey/conflicted band **`30..=70`**:
    - Returns a **subtle muted twilight-violet undertone** (`[0.54, 0.42, 0.66, alpha]`, with `alpha` strictly capped low at **`0.06..=0.22`**), visibly fainter and less saturated than a balanced Exile's royal amethyst aura.
  - **`undivided_tier(server, atton_id)` STRICTLY stays `0`:** Atton is NOT in full Undivided Balance and does NOT receive Undivided Balance Mastery (`+1/+3 CHA`) buffs.
  - If Atton is pushed cleanly Light (`> 70`) or Dark (`< 30`), returns `None` (vanilla Light blue / Dark red Force Sight).

### 7.3 Tiered Undivided Balance Buff (Strictly `+1 CHA` Baseline / `+3 CHA` Base Mastery)

Because maintaining exact `50` in an RPG with constant moral choices is punishing, Project Redemption's Undivided Balance Buff uses generous bands centered on `50` (stabilized by Section 7.1's Purple center-pull) while maintaining exact **1:1 parity** with vanilla Base Jedi Light Side and Dark Side Mastery (`+3` in `effect_small.rs:555-583`). In KOTOR II's native d20 rules, **Charisma ALREADY naturally offsets opposite-alignment Force power cost penalties** and strengthens Persuade and Force Bonds -- so the buff grants **Charisma ONLY** (ZERO `+Saves`, ZERO `+Defense`, ZERO `+WIS/+INT`, ZERO `+25 Max FP`, and ZERO custom Force-cost override):

| Tier | Enum State | Alignment Band | Activation Gate | Live Mechanical Benefit (ONLY) |
|---|---|---|---|---|
| **Tier 1** | `BalanceBuffTier::Baseline` (**Baseline Equilibrium**) | **`30..=70`** (41-point generous band) | `undivided_tier >= 1` **OR** `G_PC_Light_Total + G_PC_Dark_Total >= 6` (available early from Peragus/Citadel choices!) | **`+1 CHA`** (Charisma only; zero other stat, save, AC, or FP bonuses) |
| **Tier 2** | `BalanceBuffTier::Mastery` (**Base Jedi Undivided Mastery**) | **`35..=65`** (31-point comfortable band) | **`undivided_tier >= 2`** | **`+3 CHA` total** (replaces `+1 CHA`, does **NOT** stack to `+4 CHA`; exact 1:1 parity with vanilla Base Jedi `+3` Mastery; zero other stat, save, AC, or FP bonuses) |

*QA Gate (`@qa-critic`):* Any Base Undivided balance buff granting anything beyond **`+1 CHA` (Baseline)** or **`+3 CHA` total (Base Mastery)** is an automatic **REJECT**.

### 7.4 Finalized Undivided (Purple) Prestige Classes & 1:1 Fair Masteries (Wave 5 Lane B `03cec081` + Lane A `60e76963`)

- **Kreia Level 15 Unlock (`engine/rules/src/levelup.rs:564-576`, `engine/sim/src/undivided_prestige.rs`, `PR_UND_PRESTIGE` 15 B):**
  - Removes the `41..=59` alignment hard-lock so an Undivided Exile (`undivided_tier >= 1`, `30..=70`) can select **ANY of the 3 Undivided Prestige specializations OR any of the 6 classic Jedi/Sith prestige classes (`0xb..=0x10`)** via an in-memory pure-ASCII `kreia.dlg` patch (Rule 10 `sound == ""`).
- **The 3 Undivided Prestige Specializations:**

| Archetype | Prestige Class | Chassis (HP / FP / BAB / Saves / Skills) | Signature Feats & Core Class Mechanics | Prestige Mastery (Stacks w/ Base `+3 CHA`) |
|---|---|---|---|---|
| **Body** | **`Echo Duelist`** | `10 HP / 6 FP / 1.0x BAB / Good Fort, Med Ref, Med Will` | `Superior WF: Saber I-III`, `Superior TWF I-III`, `Inner Strength I-II`, `Increase Melee Dmg I-II`, Juyo `Vaapad`, **Echo Stagger on Crits** (Save-gated stagger + Custom Echo Stagger Anim + `+8 FP` on crit/parry) | **`+3 INT`** (`+6` total w/ Base `+3 CHA`: feeds INT Crit -> Echo Stagger + Mikal INT-to-Attack) |
| **Mind** | **`Echo Historian`** | `8 HP / 6 FP / 0.75x BAB / All Good Saves / 4+INT skills` | `Force Camouflage I-III`, `Sneak Attack I-VII` (`+7d6`), **Passive Force-Veil** (permanently hides Force presence -- passively stealthed out of combat / blurred in the Force in combat, granting scaled Defense/AC + Saving Throw bonuses without breaking enemy AI once engaged) | **`+3 WIS`** (`+6` total w/ Base `+3 CHA`: feeds Saves + Handmaiden WIS-to-Defense + Cycles WIS checks) |
| **Force** | **`Echo Manipulator`** | `6 HP / 10 FP / 0.75x BAB / Med Fort, Med Ref, Good Will` | `Regenerate Force Points`, **Polarity Cadence** (`+2 DC` alternating Light `<->` Dark; **Neutral/Universal powers count as BOTH Light AND Dark** for triggering & consuming Polarity Cadence), **`Manipulate Others I-V`** (always-on passive Battle Meditation aura that **STACKS with active Battle Meditation**) | **`+3 CHA`** (`+6 CHA` total w/ Base `+3 CHA`: Force DC, Persuade, Manipulate Others, natural cross-alignment Force cost mitigation) |

- **1:1 Mastery Parity vs. Vanilla Extreme Alignment (`effect_small.rs:545-593`, `redeemed_classes.rs:1825-1885`):**
  - Vanilla Light Side / Dark Side extreme-alignment Mastery awards `+3` (Base) + `+3` (Prestige) = **`+6` total stat value**.
  - Undivided Mastery awards **`+3 CHA`** (Base Jedi Guardian/Consular/Sentinel, `35..=65`, `undivided_tier >= 2`; Baseline `30..=70` = `+1 CHA`) + **`+3 INT` / `+3 WIS` / `+3 CHA`** (Prestige) = **`+6` total stat value** -- exact 1:1 parity with vanilla Light Side and Dark Side with zero power creep!
  - **Sequencing Rule:** Lane B (`03cec081`) queues `effect_small.rs` & `redeemed_classes.rs` Mastery edits strictly **after** `80bf724f` `rpg-rules` & `undivided-balance` land on `main` (zero merge conflicts).

### 7.5 Configurable `RB` Radial / Weapon / Force Wheel Hold Delay (`80bf724f` `@wheel-hold`)

- **Default Threshold:** Raises `RB` (`RightShoulder`) radial/wheel arming delay from `0.12 s` to **`0.30 s` (`300 ms`)** across `engine/render/src/{force_wheel.rs, play_input.rs}`.
- **Persistent Options Setting (`engine/render/src/{client_options.rs, gui_optscreens.rs}`):** Exposes a live configurable hold-delay setting persisted via `ClientOptions` / `swkotor2.ini` (immediate runtime effect without restart).
- **Zero Quick-Tap Leaks:** Any `RB` press shorter than the configured threshold (e.g., `0.29 s` at default `0.30 s`) MUST NOT flash the wheel, engage slow-mo, or fire Open/Close SFX.

### 7.6 Enemy-Staggers-Party Skill Expression & Custom Echo Stagger Animation (Lane A `60e76963` + Lane C `7b4daae5`)

- **Custom Echo Stagger Animation (`@60e76963` Lane A):** Author a distinct, crisp **Echo Stagger** animation clip in `pack/s_redeemed_combat.mdl` shared cleanly by `Echo Duelist`'s save-gated crit stagger AND incoming heavy combat staggers.
- **Save-Gated Enemy Stagger Against Party (`@60e76963` Lane A, post-`80bf724f` `rpg-rules` merge):** Wire enemy heavy hits, critical hits, grenades, and swoop/charge impacts in `engine/render/src/redeemed_playtest.rs` to stagger the Exile or party companions **UNLESS their Fortitude, Will, or Reflex saving throw beats the attack's DC** -- turning Saves, Defense, and Dodge/Parry timing into tangible real-time skill expression.
- **Telos Surface First Combat Skill-Expression Test (`@7b4daae5` Lane C):** Tune Telos Surface (`231tel`/`233tel`/`232tel` -- `telos_merc_ai.rs` / `swoop_driveby.rs`) so Telos Surface serves as the player's **first real combat skill-expression test** with readable, fair, telegraphed stagger threats.

### 7.7 Post-Polar Telos Takeoff TSF Holocall Cutscene (`pr_tsf_hail`, Officer Mei-Lin Korr -- Lane B + Lane C)

- **Trigger & Sync Contract (Zero New Globals):** Fires cleanly aboard the *Ebon Hawk* (`003ebo`) right after lifting off from Atris's Polar Academy **before breaking out of Telos orbit**, synchronized strictly via **`PR_TSF_HAIL_DONE == 0 && 262TEL_Escape_Telos > 0`**.
- **Lane B (`03cec081` -- `feat/w5-citadel-polish`, `engine/sim/src/telos_tsf_dispatch.rs`):** Upgrades `pr_tsf_hail` from an invisible audio-only hail into an actual **cockpit/dock-computer Holocall Cutscene** -- spawns Officer Mei-Lin Korr (`pr_npc_meilin_korr`) as a glowing cyan hologram at the *Ebon Hawk* cockpit/dock comm console (walkmesh-verified on `003ebo.wok`, hologram VFX/tint flag), activates the mid-orbit Telos ascent skybox for the scene duration, frames the dialogue camera onto the holocall with Telos IV visible through the cockpit viewport, and cleanly tears down the hologram & restores the standard orbital skybox on dialogue close.
- **Lane C (`7b4daae5` -- 3D Skybox & Hologram Visuals):** Builds the dedicated **mid-planet / low-orbit Telos IV skybox** visible through `003ebo`'s cockpit viewport (curved Telos IV horizon below contrasting scarred ochre Chaos Wastes against emerald Restoration Zones, pale-blue upper atmosphere fading into starfield, Citadel Station's orbital ring overhead) PLUS the cyan hologram visual pass/projector emitter for `pr_npc_meilin_korr.glb`, reusing her verified bespoke `pr_tel_vo_kor01..06` WAV+LIP!

---

## 8. Cross-Swarm Execution & Rule 8/9/10 QA Signoff Matrix

| Component | Owner | Dependent Sibling Lanes (Wave 5) | Mandatory Rule 8/9/10 QA Proof |
|---|---|---|---|
| **2-Line `build_epiphany_dlg` Speaker Fix (`pr_231_array`/`pr_232_logs` -> `""`)** | `80bf724f` (`@rpg-rules`) | Lane A `60e76963` release deploy | Live `AIActionUseObject` -> `pr_tel_epi1`/`pr_tel_epi2` test PASS; 0 non-ASCII |
| **INT -> Critical Hit Rate (`combat.rs` + `redeemed_playtest.rs` + `abilities_text.rs`)** | `80bf724f` (`@rpg-rules`) | Lane A `60e76963` combat parity; Lane D `efbe5371` showcase | `INT <= 11` vanilla parity, `+4` cap, `threat >= 2` natural-1 floor, Redeemed melee+ranged crit tests PASS |
| **`FEAT_TACTICAL_INSIGHT` (`0x10f`)** | `80bf724f` (`@rpg-rules`) | `80bf724f` (`@dual-companions`) grants `0x10f`; Lane C `7b4daae5` `pr_feat_tact_prec` icon | Non-level-up guard, Character Feats display once granted, Classic + Redeemed Attack Jump verified |
| **Universal Dual Recruitment (`dual_companions.rs` + `gui_party.rs`)** | `80bf724f` (`@dual-companions`) | Lane C `7b4daae5` Brianna & Mikal PBR + bespoke VO; Lane B `03cec081` companion cross-commentary | Male & Female Exile tests for BOTH Brianna & Mikal, `003ebo.wok` separation test, `gui_party.rs` simultaneous `[4, 11]` mouse+gamepad test, Escape-safe `PR_MIKAL_TEACH` test, Rule 10 zero wrong-words VO |
| **Cycles & Postgame Sith Emperor (`cycles_echoes.rs` + `PROLOGUE_TO_CREDITS_REMASTER_AUDIT.md`)** | `80bf724f` (`@cycles-narrative`) | Lane B `03cec081` weaves planetary WIS/INT + Cycles clues across Nar Shaddaa/Dantooine/Onderon/Dxun/Korriban; Lane C `7b4daae5` builds Postgame Sith Throne chamber & Orpheus-3B VO+LIP; Lane D `efbe5371` captures 1440p60 showcase reels | Live `003ebo.wok` & `904mal`/`907mal` grounding tests, strict anti-cheese `PR_EMP_UNLOCK` tests, Escape-safe `PR_EMP_OUTCOME` tests, `0` non-ASCII, `0` vanilla `KIND_NUMBER` slots used, Rule 10 zero wrong-words VO |
| **System Briefing Brevity (`pr_rep_intro`) & Kreia Force-Bond Telepathy (`kreia_telepathy.rs`)** | `80bf724f` (`@kreia-whisper`) | Lane B `03cec081` ongoing planetary Kreia whispers (`PR_KREIA_TELE_B`); Lane C `7b4daae5` telepathic echo Orpheus-3B VO/DSP | Exact 1-sentence `pr_rep_intro` + 0 Peragus impact; off-party invisible conduit test (`speaker == ""`); all 8 `PR_KREIA_TELE_A` Escape-safe commit script tests; Rule 10 zero mismatched retail VO |
| **Undivided Center-Pull, Atton Subtle Violet & `+1/+3 CHA` Balance Buff (`undivided.rs`, `disturbances.rs`, `stats.rs`/`gui_character.rs`)** | `80bf724f` (`@undivided-balance`) | Lane A `60e76963` QA gate & deploy; Lane B `03cec081` Prestige Mastery follow-up; Lane D `efbe5371` Force Sight showcase | Center-pull overshoot tests (`68->60`, `26->34`, `52->50`, `50->50`); Atton subtle violet `<` Exile balanced violet with `undivided_tier == 0`; live Baseline (`30..=70`, `+1 CHA` ONLY) & Base Mastery (`35..=65`, `+3 CHA` total ONLY, never `+4`) + Character Sheet UI tests PASS |
| **Configurable `0.30 s` RB Wheel Hold (`force_wheel.rs`, `client_options.rs`, `gui_optscreens.rs`, `play_input.rs`)** | `80bf724f` (`@wheel-hold`) | Lane A `60e76963` QA gate & deploy | Default `0.30 s` verified; `0.29 s` hold produces 0 flash/slow-mo/SFX; `0.30 s+` opens cleanly; custom option persistence round-trips live |
| **Finalized Undivided Prestige Classes (`Echo Duelist` / `Echo Historian` / `Echo Manipulator` + Classic Unlock)** | Lane B `03cec081` (`feat/w5-undivided-prestige`) | Coordinated with Lane A `60e76963` (Echo Stagger anim/combat); sequenced after `80bf724f` `rpg-rules` & `undivided-balance` for `effect_small.rs`/`redeemed_classes.rs` | Level 15 Undivided (`30..=70`, `undivided_tier >= 1`) unlocks all 3 Undivided OR 6 classic prestige classes; Polarity Cadence Neutral=Both; Passive Force-Veil AI-safe; Manipulate Others stacks w/ Battle Meditation; `+3 INT / +3 WIS / +3 CHA` Prestige Masteries (`+6` total w/ Base `+3 CHA` = exact 1:1 LS/DS parity); Rule 10 `sound == ""` |
| **Custom Echo Stagger Anim & Save-Gated Enemy Stagger + Telos Surface Skill-Expression Tuning** | Lane A `60e76963` + Lane C `7b4daae5` | Sequenced on `redeemed_playtest.rs` post-`80bf724f` `rpg-rules` merge | Custom Echo Stagger clip passes `meshscope` + combat parity; heavy hits/crits/grenades/swoop impacts test Fort/Ref/Will save vs DC; Telos Surface `231tel`/`233tel`/`232tel` readable telegraphing verified |
| **Rule 10 Stakes-Matched AI VO Pipeline (GPU Full Throttle: `onderon_diplomat.rs` 22 + `phase_{b,c,d}.rs` 31 -> `kreia_telepathy.rs` 56 + `cycles_echoes.rs` `pr_emp_vo_01..10` + `dual_companions.rs` + Lane B quests/prestige/whispers; `phase_a.rs` 5 HELD)** | Lane C `7b4daae5` (Priority #1) | Per-line emotional acting direction supplied by `80bf724f` & Lane B `03cec081`; Lane A `60e76963` QA gate & deploy; `phase_a.rs` unlocked post-merge | Zero mismatched retail/wrong-words speech; match true dramatic stakes (impassioned when high-stakes, naturally grounded when routine -- zero melodrama, zero robotic flatness); canonical Mandalore/G0-T0 muted `""` (zero cloning); ear-checked Orpheus-3B 48 kHz mono PCM16 WAV + valid `LIP V1.0` (`<= 16` lowercase ASCII) git-tracked in `pack/override/` |
| **Post-Polar Telos Takeoff TSF Holocall Cutscene (`pr_tsf_hail`, Officer Mei-Lin Korr)** | Lane B `03cec081` (`telos_tsf_dispatch.rs`) + Lane C `7b4daae5` (Mid-Orbit Telos Skybox & Holo Shader) | Synced cleanly on `PR_TSF_HAIL_DONE == 0 && 262TEL_Escape_Telos > 0` (0 new globals); reuses `pr_npc_meilin_korr.glb` + `pr_tel_vo_kor01..06` | Walkmesh-verified `003ebo` comm holocall spawn & clean teardown on dialog close (incl. Escape); viewport renders low-orbit Telos IV skybox (Chaos Wastes/Restoration Zones + Citadel ring) & restores orbital skybox cleanly after hail |
