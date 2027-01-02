# Project Redemption -- Global Campaign Faction Reputation Matrix

> **Scope:** Exhaustive, ground-truth campaign reputation specification covering **all 120 retail KOTOR II `global.jrl` plots** AND **all Project Redemption custom simulation modules (Waves 1-8)** across the **12 locked galactic factions (`PR_REP_*`)**, the **White/Black Flag Reputation Popup HUD**, the **strict Post-Citadel-Droid-Rescue Activation Gate (ZERO Peragus impact, including Wave 8 `105per` Cafeteria Hardened Mining Droids)**, **Entry #77 "Cutting the Threads of the Force" & TSF Docking Embargo (`063`/`118`/`099`)**, **Entry #181 Tier 3 Openly Releasable Mod Segregation**, **Entries #184-#185 Thought Cabinet (`PR_THOUGHT_CAB`) orthogonality**, and cross-swarm ledger collision immunity (`80bf724f` + `60e76963` + `03cec081` + `7b4daae5`).
>
> **Verification Baseline:** Binary-audited directly against retail KOTOR II `global.jrl` (120 categories), `globalcat.2da`, `201tel..209tel` `.dlg`/`.ncs` scripts, unified **`main` @ `1830846`** (Wave 5 `d80d91c` -> `8a76a52`, Wave 6 `c4b2bde`, Wave 7 `ec826cf`, Entry #132/#155 Jedi Support Default AI `e97fb99`, Wave 7A/7B/7C `66b85b5`/`fd6b9c5`/`10bce7a`, Wave 7.5 Blueprint `99e88c2`, and Wave 8 Lane B `1830846`: `20/20` live `207tel` Fight Dojo VO+LIPs + live monikers, `105per` Cafeteria Hardened Mining Droids `pr_105_hdroid1..3`, `97` W5 + `20` W6 verified on-disk clips, and `<= 190c` Rule 13 + Entry #138 Hardened Rule 12; `Image::extended` unlimited `PR_*` store = 0 vanilla `KIND_NUMBER` slots consumed on both Vanilla and 897-row TSLRCM), [`EXILE_CYCLES_AND_RPG_SYSTEMS_SPEC.md`](EXILE_CYCLES_AND_RPG_SYSTEMS_SPEC.md), [`VO_MANIFEST_WAVE5_LANEB.md`](VO_MANIFEST_WAVE5_LANEB.md), [`VO_MANIFEST_WAVE6_LANEB.md`](VO_MANIFEST_WAVE6_LANEB.md), [`CHIASMIC_NARRATIVE_BLUEPRINT.md`](CHIASMIC_NARRATIVE_BLUEPRINT.md), [`WAVE75_REFACTOR_AND_3TIER_LICENSE_BLUEPRINT.md`](WAVE75_REFACTOR_AND_3TIER_LICENSE_BLUEPRINT.md), and [`COORDINATION.md`](../COORDINATION.md) (Rules 9-13; Entries #69-#186).

---

## 1. Core Architecture, Flag Popups & Non-Negotiable Rules

### 1.1 Locked 12-Faction Schema (`GLOBALVARS.res`, Signed `i8` `0x00 == 0 Neutral`, `-100..=+100`)

| Idx | `FactionId` | Global Key (`<= 21 B`) | Short Code | Primary Theater & Special Rules |
|---:|---|---|---|---|
| 0 | `Tsf` | `PR_REP_TSF` | `TSF` | Citadel bounties, Samhan sting, TSF orbital interdiction patrols |
| 1 | `Exchange` | `PR_REP_EXCH` | `EXCH` | Samhan smuggling, Luxa/Slusk, Module 099 contraband, Nar Shaddaa syndicate |
| 2 | `Ithorians` | `PR_REP_ITHOR` | `ITHOR` | Citadel restoration, Module 118, Telos Surface Q1-Q3 & Land Court |
| 3 | `Czerka` | `PR_REP_CZERKA` | `CZRK` | Jana Lorso, Batono, Module 063, Telos Surface Q1-Q3 & Land Court |
| 4 | `Republic` | `PR_REP_REPUB` | `REP` | Citadel Trade Hub (`PR_CIT_PROSP`), Iziz Charter, Khoonda defense, Admiral Onasi |
| 5 | `OnderonRoyalists` | `PR_REP_OND_ROY` | `ROY` | Queen Talia, Iziz Ecological Charter, Onderon loyalist fleet |
| 6 | `OnderonSeparatists` | `PR_REP_OND_SEP` | `SEP` | General Vaklu, Iziz sabotage, Onderon coup irregulars |
| 7 | `Mandalorians` | `PR_REP_MAND` | `MAND` | Clan Ordo, Dxun trials, Freedon Nadd, *Ravager* boarding wings |
| 8 | `NarShaddaaRefugees` | `PR_REP_NS_REF` | `REF` | Refugee Quad survival, underground broker -> Citadel evacuation & militia levy |
| 9 | `Serroco` | `PR_REP_SERROCO` | `SERR` | Veteran Mandalorian-Wars mercs -> Citadel defense shock levy |
| 10 | `Hutts` | `PR_REP_HUTTS` | `HUTT` | Vogga the Hutt fuel lifeline (`200TEL_Fuel`) & blockade-breaker freighters |
| 11 | `GotoShadowNetwork` | `PR_REP_GOTO` | `GOTO` | **Strictly Locked & Hidden** until G0-T0 joins (`NPC_G0T0 = 3` / `351NAR_Ebon_Released > 0`); banks latent leverage silently while locked |

### 1.2 Balanced Standing Tiers (Zero 100%-Completion Grind Required)

| Signed `i8` Score | Tier | Gameplay Meaning |
|---:|---|---|
| `-100 ..= -60` | **Hated** | Severe embargoes, hostile checkpoints, Ravager Siege sabotage complications |
| `-59 ..= -25` | **Hostile** | Active retaliation hit squads (e.g., killing both Luxa & Slusk hits `-25` immediately!) |
| `-24 ..= -10` | **Wary** | Cold reactivity, surcharges, restricted vendor/intel access |
| `-9 ..= +9` | **Neutral** | Starting baseline (`0`) |
| `+10 ..= +24` | **Favored** | **Tier 1 Content Unlock at `+15`** -- midgame contacts, side leads, starter faction perks |
| `+25 ..= +49` | **Trusted** | **Tier 2 Content Unlock at `+30`** -- fleet/garrison backing, faction orbital craft (`Aegis-IV`, `Viper-K`, `Verdant-7`), midgame summits |
| `+50 ..= +100` | **Revered** | **Tier 3 Content Unlock at `+50`** -- apex faction champion assets in the **Telos Palindrome / Ravager Siege** |

*(G0-T0 Shadow Network: `Locked` pre-recruitment; `Active` `< +35`; `Ascendant` `>= +35` unlocking `ShadowHandOverTelos`.)*

### 1.3 White Flag / Black Flag Reputation Popup HUD (`statussummary_p`)

- **Stylized White Flag (`pack/ui/pr_rep_flag_pos.{png,tga}`, 256x256 RGBA):** Emitted via `event::REP_GAINED = 13` (carrying faction index `0..=11`) with pure-white `[1.0, 1.0, 1.0]` border tint and banner text **`"<Faction Name>: Rep Gained"`** (e.g., `"Ithorians: Rep Gained"`, `"Telos Security Force: Rep Gained"`).
- **Stylized Black Flag (`pack/ui/pr_rep_flag_neg.{png,tga}`, 256x256 RGBA):** Emitted via `event::REP_LOST = 14` (carrying faction index `0..=11`) with pure-white `[1.0, 1.0, 1.0]` border tint and banner text **`"<Faction Name>: Rep Lost"`** (high-contrast obsidian banner with gunmetal/muted-crimson trim so it reads unmistakably on dark translucent `statussummary_p` at 32 px).
- **Multi-Faction Stacking:** When a single quest shifts multiple factions (e.g., `restdroid` delivery to Chodo Habat -> `+8 Ithorians, -6 Czerka`), each active delta queues its own flag popup cleanly without clobbering alignment or companion influence rows.
- **Routing Rule (HARD INVARIANT):** EVERY Rust module that modifies `PR_REP_*` MUST route through `faction_bridge::adjust_rep_with_notice(...)` (never raw `set_global`), guaranteeing both **strict post-droid-rescue gating** and **automatic White/Black Flag popup emission**.

---

## 2. Strict Post-Droid-Rescue Activation Gate (ZERO Peragus Impact)

### 2.1 Binary-Verified Retail Unlock Quest (`[084] restdroid` / `203TEL_DroidInt_1`)

Binary inspection of `global.jrl`, `201tel`, `204tel`, and `209tel` confirms the exact first Citadel Station faction quest is **`[084] restdroid` -- "Replacement Restoration Droid"** (`PlanetID = 9`), driven by `KIND_NUMBER` global **`203TEL_DroidInt_1`** (`a_setm1status.ncs` / `a_thugs_enter.ncs`):

| `203TEL_DroidInt_1` | Exact Retail Game State | Reputation Gate State |
|---:|---|---|
| `0` | Prologue (`001ebo`), Peragus (`101per..107per`), Harbinger (`151har..154har`), Citadel house arrest, TSF impound, Moza/B-4D4 invitations | **LOCKED (ZERO impact, ZERO popups)** |
| `1` | Quest accepted from Chodo Habat (`204habat.dlg:R180`, `restdroid = 10`) | **LOCKED** |
| `2` | Quest accepted from Jana Lorso (`203lorso.dlg:E108`, `restdroid = 15`) | **LOCKED** |
| `3` | Droid rescued in Docking Bay 2 (`201TEL_Thugs == 6` -> `201ithd2.dlg:E007` drops black-market blaster setting `200TEL_Smuggling = 1`, `200TEL_Sting = 1` -> `a_thugs_enter.ncs` sets `203TEL_DroidInt_1 = 3` and **immediately auto-transitions** to `204tel` or `209tel` turn-in cutscene) | **HOLDING** (avoids interrupting Bay-2 -> `204tel`/`209tel` auto-cutscene!) |
| **`4`** | **Delivered droid to Chodo Habat** (`204habat.dlg:E185` -> `a_setm1status(4)`, `202TEL_Spawn_Killers = 3`, `restdroid = 30` End=1) | **UNLOCKS `PR_REP_UNLOCKED = 1` -> Emits FIRST White/Black Flags (`+8 ITHOR`, `-6 CZRK`)!** |
| **`5`** | **Delivered droid to Jana Lorso** (`203lorso.dlg:E110` -> `a_setm1status(5)`, `202TEL_Spawn_Killers = 3`, `restdroid = 35` End=1) | **UNLOCKS `PR_REP_UNLOCKED = 1` -> Emits FIRST White/Black Flags (`+8 CZRK`, `-8 ITHOR`)!** |

### 2.2 Exact Gate Predicate (`faction_bridge::is_reputation_active(runner)`)

1. **Hard Prologue / Peragus / Harbinger Block:** Unconditionally returns `false` whenever the active module starts with `001ebo`, `101per`..`107per`, or `151har`..`154har`. Peragus actions are **NEVER** retroactively scored later.
2. **Exact Activation Condition:** Returns `true` ONLY if:
   - `PR_REP_UNLOCKED > 0` (latched `u8` global, 15 B), **OR**
   - **`203TEL_DroidInt_1 >= 4`** (exact droid delivery to Habat `4` or Lorso `5`), **OR**
   - **Post-Peragus Hub Crime Latch (`cut_the_threads.rs::ensure_hub_crime_reputation_unlocked`, Entry #77):** Unprovoked civilian or plot-keyholder murder inside a civilized hub (`TelosCitadel`, `DantooineKhoonda`, `OnderonIziz`, `NarShaddaa`) strictly *after* Peragus/Harbinger (`!is_pre_telos_locked_module`) immediately sets `PR_REP_UNLOCKED = 1` so massacring Citadel citizens prior to droid turn-in can never evade faction penalties or TSF security response, **OR**
   - Late-save / post-Citadel fallbacks: `203TEL_Habat >= 4 || 200TEL_Control > 0 || 262TEL_Escape_Telos > 0 || 351NAR_Ebon_Released > 0 || 401DXN_Visited > 0 || 501OND_Iziz_Visited > 0 || 605DAN_Enclave_Open > 0`.
3. **One-Shot Reputation Onboarding Notice (`PR_REP_INTRO_DONE`, 17 B -- Rule 9 Brevity & Rule 10 VO Compliance):**
   - Per Executive Command `80bf724f` **Rule 9** (System Briefing Brevity, merged on `main` @ `d80d91c` -> `1830846`; see [`EXILE_CYCLES_AND_RPG_SYSTEMS_SPEC.md`](EXILE_CYCLES_AND_RPG_SYSTEMS_SPEC.md) Sec 6.1), `pr_rep_intro` is strictly a crisp 1-sentence pure-ASCII notice (`"[Your actions will influence your reputation with the various factions in the galaxy.]"` -> `"Continue."`) with **zero multi-paragraph action recaps** and **zero mismatched retail VO (`sound == ""`, Rule 10)**, firing cleanly post-custody on Citadel Station while keeping Peragus/Harbinger 100% immune.

### 2.3 Four Pre-Droid-Rescue / Flag-Bypass Leaks Closed in Wave 3

1. `citadel_orbital.rs::adjust_rep_i8` -> rerouted through `faction_bridge::adjust_rep_with_notice` (gated + emits White/Black Flags).
2. `telos_tsf_dispatch.rs::signed_rep_add` -> rerouted through `faction_bridge::adjust_rep_with_notice` (gated + emits White/Black Flags).
3. `citadel_hangar_shop.rs` early `201tel`/`202tel` Daro Talin / Trade Hub rep calls -> gated behind `is_reputation_active(runner)`.
4. `faction_bridge::poll_and_sync` (`phase_b.rs` `PR_203_THGD_DS`, `onderon_diplomat.rs` `PR_OND_DIP_END`, retail ledgers) -> hard-gated on `is_reputation_active(runner)` so zero rep shifts or popups can fire before `203TEL_DroidInt_1 >= 4`.

---

## 3. Critical Retail Global Bug Fixes & Zero-Collision Ledger Architecture

### 3.1 Three Binary-Verified Retail Bugs Caught & Fixed

| # | Bug Location | Broken Logic | Binary-Verified Fix |
|---:|---|---|---|
| 1 | **`7b4daae5` `faction_reputation.rs:1086-1126` (CRITICAL BLOCKER!)** | Checks `if 203TEL_Czerka_Attack > 0` -> awards **`LEDGER_B_CITADEL_CZERKA` (`+15 CZRK, -15 ITHOR`)**! In retail KOTOR II (`204tel/k_mercl_death`, `ithorian_attack.rs:41`), `203TEL_Czerka_Attack == 1` fires on the **ITHORIAN** path when Czerka mercs raid Chodo Habat! Every pro-Ithorian player was falsely flipped to Czerka! | **Ithorian Victory (`LEDGER_B` bit 0, `+15 ITHOR, -10 CZRK`):** `200TEL_Control == 1 \|\| 204TEL_Mercs_Dead >= 3 \|\| 203TEL_Czerka_Attack >= 2 \|\| 203TEL_Habat >= 11`.<br>**Czerka Victory (`LEDGER_B` bit 1, `+15 CZRK, -15 ITHOR`):** `200TEL_Control == 2 \|\| 200TEL_CzerkaM_Exch >= 23`. |
| 2 | **`7b4daae5` `Batono` Check (`LEDGER_A` bits 1/2)** | `209tel/203lorso.dlg:R061` sets `202TEL_Batono = 14` on Jana Lorso's betrayal branch; checking `202TEL_Batono >= 10` without excluding `14` miscredits TSF! | **TSF Return (`A:1`, `+10 TSF, +4 ITHOR`):** `202TEL_Batono_Grenn != 0 \|\| ((10..=13).contains(&batono) && !batono_lorso)`.<br>**Czerka Betrayal (`A:2`, `+8 CZRK, -8 TSF, -4 ITHOR`):** `batono_lorso \|\| batono == 14`. |
| 3 | **`7b4daae5` `Samhan Dobo` Check (`LEDGER_A` bits 3/4)** | `202tel/samhan.dlg:E085` sets `200TEL_Smuggling = 11` when surviving the TSF dock raid with Samhan (missed by `9..=10`), and misses incremental thefts `M1/M2/M3`. | **Help Samhan (`A:4`, `+14 EXCH, -10 TSF`):** `!samhan_gone && !(8..=15).contains(&sting) && ((9..=11).contains(&smuggling) \|\| sting == 20)`.<br>**TSF Bust (`A:3`, `+12 TSF, -15 EXCH`):** `samhan_gone \|\| (9..=15).contains(&sting)` (reconciling prior `A:4` if double-crossed).<br>**Incremental Thefts (`PR_REP_CIT_EX`, ONLY when `200TEL_Sting != 8` Grenn fakes!):** `M1 == 3` (`-5 ITHOR, +3 EXCH`), `M2 == 3` (`-5 ITHOR, +3 EXCH`), `M3 == 3` (`-4 TSF, +3 EXCH`). |

### 3.2 Zero-Collision Idempotency Ledgers (All `<= 21` ASCII Bytes)

| Global Key | Bytes | Owner / Scope | Collision Rule |
|---|---:|---|---|
| `PR_REP_APPLIED_A` | 16 | Shared parity (`7b4daae5` + `03cec081` `faction_bridge.rs`): Killers, Batono, Samhan, Luxa/Slusk, Fuel (`bits 0..7`) | Exact 1:1 bit parity -- whichever evaluator runs first sets the bit; **zero double-grants** |
| `PR_REP_APPLIED_B` | 16 | Shared parity: Citadel Ithor/Czerka (bug-fixed!), Surface Q1-Q3, Land Court, G0-T0 unlock, Atris (`bits 0..7`) | Exact 1:1 bit parity -- **zero double-grants** |
| `PR_REP_APPLIED_C` | 16 | Shared parity: Nar Shaddaa Refugees/Serroco/Exchange/Hutts, Onderon Civil War, Dxun, Khoonda, G0-T0 Stab (`bits 0..7`) | Exact 1:1 bit parity -- **zero double-grants** |
| `PR_REP_UNLOCKED` | 15 | `03cec081` Wave 3: Post-droid-rescue activation latch (`0/1`) | Strict Peragus/pre-rescue firewall |
| `PR_REP_INTRO_DONE` | 17 | `03cec081` Wave 3: One-shot post-droid-rescue Reputation Explanation flag (`0/1`) | Fires once on `gui_state == 0` after unlock |
| `PR_REP_BRG_MASK` | 15 | `03cec081` Wave 1: `PR_TSF_AMBUSH`, `PR_OND_DIP_END`, `PR_203_THGD_DS` (`bits 0..7`) | Dedicated `03cec081` ledger |
| `PR_REP_CIT_EX` | 13 | `03cec081` Wave 3: New retail Citadel hooks (`restdroid`, `czerkamain`, `falt`, `merc_attack`, `SmugglingM1..3`, `baturem`) | Never mutates unrelated `APPLIED_A/B` bits |
| `PR_REP_MID_EX` | 13 | `03cec081` Wave 3: High-priority unhooked retail midgame plots (`battle_circle`, `missingm`, `matter_leader`, `ssensor`, `lostshad`, `TradeWar`, `30001`, `30006`) | Never mutates `APPLIED_C` bits |
| `PR_REP_CUST_A` | 13 | `03cec081` Wave 3: Custom quests (`PR_PIR_STAGE`, `PR_GH_STATE`, `PR_NAR_PICKPOCK`, `PR_OND_MUS`, UFC belts, Swoop Cup) | Dedicated custom-content ledger A |
| `PR_REP_CUST_B` | 13 | `03cec081` Wave 3: 8 non-ambush `phase_d.rs` Space Sortie first-clears (`bits 0..7`) | Dedicated custom-content ledger B |

---

## 4. Complete 120-Plot Retail KOTOR II `global.jrl` Campaign Matrix

### 4.1 Prologue (`001ebo`) & Peragus / Harbinger (`101per..107per`, `151har..154har`) -- **STRICT ZERO IMPACT (12 Plots)**

*Every plot below is hard-blocked by `is_reputation_active(runner) == false`. Zero deltas, zero retroactive triggers, zero popups.*

- **Ebon Hawk Prologue (4):** `tutorial_garage`, `tutorial_heal_pc`, `tutorial_3CFD`, `tutorial_fix_ebo`
- **Peragus & Harbinger (8):** `MedBayMur`, `OrbitalDriftCharts`, `RecentHistory`, `RecoverEbonHawk`, `RescuePC`, `RescueT3`, `TurboliftLockdown`, `VoiceprintProtocol`

### 4.2 Universal / Companion / Rules (`PlanetID = -1` / `2`) -- **ZERO FACTION IMPACT (9 Plots)**

- `PcForce`, `ForceChain`, `LightsaberQuest`, `GalacticHistory`, `pazaak_rules`, `pazaak_rules2`, `RebuildHK47`, `LostJedi` *(planetary Jedi Master outcomes award faction rep via their planet plots below)*, `hkfactory` *(leads into `telosfactory` below)*.

### 4.3 Citadel Station & Telos (`201tel..209tel`, `231tel..262tel`, `220tel..222tel`, `851nih..852nih`) -- **28 Plots**

| # | `global.jrl` Tag | Plot Name | Retail Globals & Values | Ledger / Status | Signed-`i8` Reputation Impact |
|---:|---|---|---|---|---|
| 1 | `arrested` | Arrested! | `200TEL_Citadel` | Pre-droid gate | **ZERO** |
| 2 | `ehind` | Ebon Hawk's I&D | `202TEL_Ebon_Missing` | Pre-droid gate | **ZERO** |
| 3 | `caller` | The Caller (Moza) | `200TEL_Moza` | Pre-droid gate | **ZERO** |
| 4 | `czerkacall` | Czerka Calling | `203TEL_Czerka_Call` | Pre-droid gate | **ZERO** |
| 5 | **`restdroid`** | **Replacement Restoration Droid** | **`203TEL_DroidInt_1 == 4` (Habat) vs `5` (Lorso)** | **`PR_REP_UNLOCKED` + `PR_REP_CIT_EX:0` (UNLOCK TRIGGER!)** | **Habat (`4`):** `ITHOR +8, CZRK -6` / **Lorso (`5`):** `CZRK +8, ITHOR -8` *(opens Reputation System + emits first White/Black Flags + triggers `PR_REP_INTRO_DONE`)* |
| 6 | **`czerkamain`** | **Czerka Mainframe (B-4D4 / T1-N1)** | `200TEL_B4D4_T1N1 >= 1`, `203TEL_Mainframe_Seal` | **`PR_REP_CIT_EX:1` (NEW Wave 3)** | Deliver Czerka files to Habat: `ITHOR +8, CZRK -8, TSF +4` |
| 7 | **`falt`** | **Corrun Falt** | `200TEL_Falt_Arrest == 5` | **`PR_REP_CIT_EX:2` (NEW Wave 3)** | Record & hand Falt to Lorso: `CZRK +6, ITHOR -4` |
| 8 | **`merc_attack`** | **Czerka Under Attack** | `203TEL_Merc_Attack >= 3` | **`PR_REP_CIT_EX:3` (NEW Wave 3)** | Defend Czerka HQ from mercs: `CZRK +8, ITHOR -4` |
| 9 | **`smuggling` / `smuggling_tsf` / `blackmarket`** | **Samhan Dobo Smuggling & TSF Sting** | `200TEL_Sting`, `200TEL_Smuggling (9..11)`, `202TEL_Samhan_Gone`, `200TEL_SmugglingM1..3` | **`PR_REP_APPLIED_A:3,4` (fixed `==11`) + `PR_REP_CIT_EX:4..6` (NEW M1..M3)** | **TSF Bust (`Sting 9..15` or `Samhan_Gone`):** `TSF +12, EXCH -15` *(reconciles if previously helped)*<br>**Help Samhan (`Smuggling 9..11` or `Sting == 20`):** `EXCH +14, TSF -10`<br>**Incremental Thefts (ONLY if `Sting != 8` Grenn fakes!):** Bachaani `M1==3`: `ITHOR -5, EXCH +3`; Prototype Shield `M2==3`: `ITHOR -5, EXCH +3`; Med Supplies `M3==3`: `TSF -4, EXCH +3` |
| 10 | `killers` | TSF Bounty: Escaped Criminals | `202TEL_Bounty_Killers >= 6`, `200TEL_Killers_Dead >= 2` | `PR_REP_APPLIED_A:0` | Kill/capture + report: `TSF +12, REP +4` *(optional Czerka escape `== 4`: `CZRK +4, TSF -4`)* |
| 11 | `batono` | TSF Bounty: Batono Has Vanished | `202TEL_Batono (10..14)`, `202TEL_Batono_Grenn`, `203TEL_Batono_Lorso` | `PR_REP_APPLIED_A:1,2` *(fixed `==14`!)* | Return to TSF (`Batono_Grenn` or `10..13 && !Batono_Lorso`): `TSF +10, ITHOR +4`<br>Betray to Lorso (`Batono_Lorso` or `== 14`): `CZRK +8, TSF -8, ITHOR -4` |
| 12 | `luxa` / `exchange` / `ithdip` | Luxa, Loppak Slusk & Ithorian Diplomacy | `203TEL_Slusk_Dead`, `207TEL_Destroy_Luxa`, `203TEL_ExchangeChoice` | `PR_REP_APPLIED_A:5,6` | Side w/ Luxa or Slusk: `EXCH +15` (`A:5`)<br>Kill BOTH Luxa & Slusk: `EXCH -25, TSF +6` (`A:6`, auto-reverses `A:5`!)<br>Inform Habat (`ithdip=40`): `ITHOR +6` |
| 13 | **`baturem`** | **False Batu (TSF Lead)** | `202TEL_BatuRem >= 4` | **`PR_REP_CIT_EX:7` (NEW Wave 3)** | Report Nar Shaddaa Bay 3 lead to Grenn (post-droid): `TSF +5, EXCH -3` |
| 14 | `exch_meeting` | Arms Dealing (Luxa) | `200TEL_CzerkaM_Exch` (`40` vs `45`) | Phase 4 polish | Give 500 cr to Luxa: `EXCH +4` / Keep 500 cr: `EXCH -4` |
| 15 | `opo_chano` | Opo Chano Debt | `203TEL_Chano`, `203TEL_Chano_Destroy` | Phase 4 polish | Collect/kill for Luxa: `EXCH +4, CZRK -4` / Smuggle Chano off-station: `EXCH -5, TSF +3` |
| 16 | `high_stakes` | High Stakes (Ramana / Doton Het) | `203TEL_Harra`, `203TEL_Ramana`, `207TEL_Ramana_Bought` | Phase 4 polish | Luxa's Gamorreans (`Harra==5`): `EXCH +4` / Free Ramana: `TSF +2` / Enslave (`Harra==7`): `TSF -3, EXCH +3` |
| 17 | **`czerka_attack`** | **Ithorians Under Attack! / Citadel Control** | **ITHOR:** `200TEL_Control == 1 \|\| 204TEL_Mercs_Dead >= 3 \|\| 203TEL_Czerka_Attack >= 2 \|\| 203TEL_Habat >= 11` / **CZRK:** `200TEL_Control == 2 \|\| 200TEL_CzerkaM_Exch >= 23` | **`PR_REP_APPLIED_B:0,1` (CRITICAL BUG FIXED!)** | Defend Habat: `ITHOR +15, CZRK -10` (`B:0`)<br>Back Czerka takeover: `CZRK +15, ITHOR -15` (`B:1`) |
| 18 | `fuel` | New Fuel Source (Vogga) | `200TEL_Fuel >= 4`, `351NAR_Fuel_Shipment > 0` | `PR_REP_APPLIED_A:7` | Secure Sleyheron fuel route: `HUTT +10, TSF +10, REP +10` |
| 19 | `Yima` | Yima's Suspicion (Atallo) | `201TEL_Q_Yima` | Cut/TSLRCM optional | Expose Atallo: `TSF +6, CZRK -4` / Blackmail: `TSF -4, EXCH +4` |
| 20 | `ehstolen` | Ebon Hawk: Stolen! | `201TEL_Shuttle_Ready`, `262TEL_Escape_Telos` | Milestone | Handled via Ithorian/Czerka arcs, Polar Atris (`B:7`), & Post-Polar TSF Hail |
| 21 | `EscapeMiningFacility` | Telos Surface Mining Shaft (cut) | -- | Cut/unused | **ZERO** |
| 22 | `JediRelics` | Polar Academy Handmaiden Relics | `262TEL_Hand_Relic_OK` | Companion only | **ZERO** |
| 23 | `fuel_sith` | Fuel Sabotage (Ravager Siege) | `220TEL_Battle_Over`, `221TEL_Sith_Dead` | Phase 6 Siege | Save Citadel fuel line w/ Onderon troops: `TSF +8, REP +6, ROY +5` |
| 24 | `DestroyRavager` / `DefeatDarthNihilus` | Ravager Endgame (`851nih`/`852nih`) | `851NIH_Bomb_Ravager`, `852NIH_Nihilus_Dead` | Endgame climax | `REP +15, TSF +15, MAND +10` |
| 25 | `telosfactory` / `generation51` | HK Factory (`M4-78`/TSLRCM) | `000_HK_Droid_Function` | TSLRCM optional | Shut down HK-50/51: `REP +6, TSF +4` / Activate HK-51 army: `GOTO +8` |

### 4.4 Nar Shaddaa (`301nar..352nar`) -- **22 Plots**

| # | `global.jrl` Tag | Plot Name | Retail Globals | Ledger / Status | Signed-`i8` Reputation Impact |
|---:|---|---|---|---|---|
| 1 | `30004` | Refugee Woes | `302NAR_Refugee_Favor`, `302NAR_RefugeeDespair` | `PR_REP_APPLIED_C:0` | Protect refugees: `REF +20, EXCH -8` / Crush: `REF -20, EXCH +10` |
| 2 | `30003` | Serroco Thugs | `302NAR_Serroco` (`2` ally/truce, `>= 3` shattered) | `PR_REP_APPLIED_C:1` | Truce/ally: `SERR +18` / Shatter: `SERR -20, REF +8` |
| 3 | `30001` | Sold to the Hutts (Adana/Nadaa) | `302NAR_Saquesh`, `302NAR_Refugee_Favor` | `PR_REP_MID_EX:0` | Rescue Adana & kill Saquesh: `REF +10, EXCH -10, HUTT -4` / Negotiate: `REF +6, EXCH +4` / Sell Nadaa: `REF -15, EXCH +8, HUTT +6` |
| 4 | `30002` | Seeking Passage (Kahranna) | `300NAR_Exchange_Favor` | Midgame side | Transport to Telos: `REF +8, ITHOR +3` / Cheat family: `REF -8` |
| 5 | `30005` | Plague Carrier (Geriel) | `300NAR_Plague` | Midgame side | Cure Geriel: `REF +8` (+ leverage Saquesh `REF +4, EXCH -4`) / Kill: `REF -12, EXCH +5` |
| 6 | `InterGRU` | Intergalactic Reunification (Lootra/Aaida) | `303NAR_Know_Lootra`, `302NAR_Know_Aaida` | Midgame side | Reunite Aaida & Lootra: `REF +8, EXCH -6` / Kill/betray: `REF -10, EXCH +5` |
| 7 | `TradeWar` | Trade War (Oondar vs Geeda) | `301NAR_Trade_War` | `PR_REP_MID_EX:1` | Back Geeda: `REF +8, EXCH -6` / Drive Geeda out for Oondar: `EXCH +8, REF -8` |
| 8 | `NewTradeRoutes` | New Trade Routes (Geeda) | `301NAR_New_Markets`, `301NAR_Geeda_Dan`, `301NAR_Geeda_Dxn` | Midgame side | Open Dantooine: `REP +5, REF +4` / Open Onderon/Dxun: `MAND +5, REF +4` |
| 9 | `30006` | Overtaxed Ithorian (Lasavvou) | `303NAR_Vogga_Rumor` | `PR_REP_MID_EX:2` | Clear Lasavvou's debt: `ITHOR +8, HUTT +3` / Extort/kill: `ITHOR -10, EXCH +4` |
| 10 | `30007` / `30010` | Power Shortage & Fassa's Freighters | `303NAR_PylonPower`, `303NAR_PylonAccess` | Midgame side | Fix pylons & route freighters for Fassa: `HUTT +8, REP +4` |
| 11 | `30008` | Will Work for Fuel (Odis) | `300NAR_ODIS_EMPLOYEED` | Midgame side | Hire Odis w/ Vogga/Fassa: `HUTT +5, REF +4` / Lunar Shadow: `REF +5` |
| 12 | `30011` | Wayward Captain (Lunar Shadow) | `303NAR_LUN` | Midgame side | Return/replace captain: `REF +4, HUTT +3` / Kill crew: `HUTT -6, EXCH +4` |
| 13 | `30012` | Naming of the Gand (Ossluk) | -- | Minor flavor | Keep secret: `EXCH +2` / Leak: `EXCH -2` |
| 14 | `LandingRights` | Landing Rights (Red Eclipse) | `301NAR_Red_Eclipse_At`, `301NAR_Tribute_Level` | Midgame side | Wipe Red Eclipse: `REF +6, EXCH -6` / Extort tribute: `EXCH +8, REF -6` |
| 15 | `DroidRetrieval` / `EbonHawkIDSignature` / `droid_warehouse` / `DroidWarehousePuzzle` / `DroidEspionage` | Tienn Tubb, Kodin & Vogga's Warehouse | `301NAR_Droid_Quest`, `301NAR_ID_Quest`, `303NAR_Got_Codes`, `303NAR_Goto_Ware` | Midgame side | Threaten/kill Kodin: `EXCH -6` / Buy cleanly: `REF +3` / Expose transponder hijack: `HUTT +6, GOTO -5` |
| 16 | `VoggatheHutt` / `dancer` / `VoggaHorde` | Vogga the Hutt & Vault | `303NAR_Dancer`, `303NAR_Vogga_Asleep`, `000_Goto_Hutts` | `PR_REP_APPLIED_C:3` | Accord: `HUTT +12, GOTO +8` / Raid Vault (`Vogga_Asleep`): `HUTT -12` / Dancer: `HUTT +5` |
| 17 | `lupoadv` / `PaPass` / `PDdahn` / `PDsv` / `PDs4c8` / `PDchamp` | Nar Shaddaa Swoop & Pazaak Den | `301NAR_Goto_Swoop`, `306NAR_Goto_Pazaak`, `301NAR_Swoop_Champ` | G0-T0 hooks | Sabotage Lupo / Pazaak Den Champ: `GOTO +5` (when unlocked), `EXCH +4` |
| 18 | `bithstd` | Experiment in Delivery (Bith) | `303NAR_Goto_Bith` | G0-T0 hook | Investigate signal: `GOTO +4` (when unlocked) |
| 19 | *(Visquis & G0-T0's Yacht)* | Nar Shaddaa Climax (`351nar`) | `300NAR_Exchange_Favor`, `351NAR_Ebon_Released`, `000_Goto_Paid` | `PR_REP_APPLIED_B:6`, `C:2`, `C:7` | Unlocks `PR_GOTO_UNLOCKED = 1` + Exchange Favor (`+16 / -18`) + G0-T0 Stabilization (`+18 GOTO`) |

### 4.5 Dxun (`401dxn..411dxn`) -- **8 Plots**

| # | `global.jrl` Tag | Plot Name | Retail Globals | Ledger / Status | Signed-`i8` Reputation Impact |
|---:|---|---|---|---|---|
| 1 | `foutpost` / `altroute` / `pricepassage` | Find Outpost & Price of Passage | `403DXN_Price_Passage`, `411DXN_Complete` | `PR_REP_APPLIED_C:5` | Complete Dxun Mandalorian trials / Freedon Nadd: `MAND +28` (`C:5`) |
| 2 | `battle_circle` | Battle Circle (Davrel -> Bralor) | `403DXN_Battle_Circle` | `PR_REP_MID_EX:3` | Defeat Bralor (`ID=90`): `MAND +12` (disqualified `ID=91`: `MAND -6`) |
| 3 | `explosivesit` | An Explosive Situation (Cache B-13) | `403DXN_ES_Quest` | Midgame side | Complete demo work: `MAND +5` |
| 4 | `missingm` | Missing Mandalorian (Kumus) | `403DXN_Missing_Mand`, `402DXN_Kumus_Reward` | `PR_REP_MID_EX:4` | Rescue Kumus (`ID=70`): `MAND +6` / Kill Kumus (`ID=60/65`): `MAND -10` |
| 5 | `scouthunt` | Scout Hunt (Kelborn) | `402DXN_ScoutHunt`, `402DXN_Scouts_Dead` | Midgame side | Report Tobin's scouts (`ID=99`): `MAND +6, SEP -4` |
| 6 | `tsupport` / `tcannoks` | Tech Assistance & Cannoks (Zuka) | `403DXN_TechSupport`, `403DXN_CannokTrouble` | Midgame side | Fix relay (`+4`) + phase-pulse converter (`+5`): `MAND +9` total |
| 7 | `zchallenge` | Zakkeg Challenge | `403DXN_Zakkeg_Ch` | Midgame side | Bring Zakkeg ear (`ID=99`): `MAND +6` |
| 8 | *(Freedon Nadd Tomb)* | Tomb of Freedon Nadd (`411dxn`) | `411DXN_Complete` | Folded w/ `C:5` | Break Sith ritual on Dxun: `ROY +6, REP +6` (on top of `C:5` `MAND +28`) |

### 4.6 Onderon (`501ond..512ond`) -- **6 Plots**

| # | `global.jrl` Tag | Plot Name | Retail Globals | Ledger / Status | Signed-`i8` Reputation Impact |
|---:|---|---|---|---|---|
| 1 | `docalibi` / `cantinarats` | A Doctor's Alibi & Cantina Rats | `502OND_Dhagon_Free`, `503OND_Cap_Murder` | Midgame side | Clear Dhagon Ghent & recover disks: `ROY +6, MAND +4` |
| 2 | `matter_leader` | A Matter of Leadership (Anda) | `502OND_Captain_Killer`, `500OND_DarkSide_Iziz` | `PR_REP_MID_EX:5` | Remove 3 Royalist captains for Anda: `SEP +12, ROY -12, REP -5` |
| 3 | `starportvisa` | Starport Visas (2 Open Visas) | `502OND_First_Visa` | Midgame side | Xaart (Republic): `REP +8, ROY +4, SEP -4` / Terlyn: `ROY +4, REF +3` / Sakarie: `EXCH +5, ROY -4` / Tolas: `EXCH +3` |
| 4 | `escape_merchant` | Escape from Merchant Quarter | `502OND_End_First`, `503OND_Tobin_Battle` | Transition | Handled in `master_palace` / `deadline` |
| 5 | `master_palace` / `deadline` | Onderon Civil War (Queen Talia vs General Vaklu) | `500OND_Civil_War`, `506OND_End`, `500OND_DarkSide_Iziz` | `PR_REP_APPLIED_C:4` | Save Talia & Kavar: `ROY +35, SEP -40, REP +15`<br>Back Vaklu: `SEP +35, ROY -40, REP -15` |

### 4.7 Dantooine (`601dan..650dan`) -- **15 Plots**

| # | `global.jrl` Tag | Plot Name | Retail Globals | Ledger / Status | Signed-`i8` Reputation Impact |
|---:|---|---|---|---|---|
| 1 | `khoondad` / `redemption` | Defense of Khoonda & Redemption | `601DAN_Side`, `602DAN_End`, `602DAN_Redeem_Bad` | `PR_REP_APPLIED_C:6` | Defend Khoonda: `REP +18` / Aid Azkul: `REP -12, EXCH +10` |
| 2 | `khoonda_{droids,guns,medic,morale,doors,traps}` | Khoonda Battle Preparations (6 Subquests) | `601DAN_Khoonda_*`, `601DAN_Mines_*` | Midgame prep | Each pro-Khoonda prep: `REP +2` (max `+12`) / pro-Azkul sabotage: `EXCH +2, REP -2` |
| 3 | `ssensor` | Sensor Search (Saedhe's Intel) | `601DAN_Saedhe` | `PR_REP_MID_EX:6` | Return surveillance proof to Saedhe/Adare: `REP +8, EXCH -6` / Hand to Azkul: `EXCH +8, REP -8` |
| 4 | `chguard` | Changing of the Guard (Zherron vs Berun) | `602DAN_Changing_Guard` | Midgame side | Resolve militia leadership: `REP +4` |
| 5 | `cavecrawl` | Cave Crawling (Kinrath Matriarch) | `604DAN_Has_SweatGland` | Midgame side | Clear kinrath cave for Zherron: `REP +5` |
| 6 | `akkere_hydro` | Akkere's Hydrospanner | `601DAN_Akkere`, `601DAN_WrenchFound` | Midgame side | Recruit Akkere to militia: `REP +4` |
| 7 | `danthief` | Farm Equipment (Suulru vs Jorran) | `602DAN_Suulru`, `610DAN_Jorran_*` | Midgame side | Return vaporator honestly to Suulru: `REP +5` |
| 8 | `ghostrest` | Ghosts to Rest (Salvager Bodies/Will) | `605DAN_Daraala_Ghosts` | Midgame side | Honest return: `REP +4` / Forge will to steal salvage: `REP -4, EXCH +3` |
| 9 | `lostshad` / `relicpast` | Master Vrook & Enclave Sublevel | `604DAN_Vrook_Status`, `605DAN_Enclave_Open` | `PR_REP_MID_EX:7` | Rescue Vrook (`ID=90`): `REP +8, EXCH -6` / Ship Vrook to Exchange (`ID=70`): `EXCH +12, REP -10` |

### 4.8 Korriban (`701kor..711kor`) & Malachor V (`901mal..904mal`) -- **ZERO Retail Secular Faction Impact (5 Retail Plots)**

- Retail plots `traces`, `Trapped`, `hidden_power`, `jedi_tomb`, `MassShadowGenerator`: **ZERO secular faction deltas** (pure Force/Alignment/Philosophy trials in `torment_philosophy.rs` & epilogue mirror in `telos_palindrome.rs`).
- *(Note: Wave 5B custom module `korriban_echoes.rs` adds an optional Czerka Salvage vs. Force-Sensitive Scavenger Archive dispute on `701kor`/`702kor` tracked in Section 5.4 below.)*

---

## 5. Complete Project Redemption Custom Content Reputation Matrix (All 20 Sim Modules)

### 5.1 Already Covered & Live-Wired (10 Modules -- All Routed Through `faction_bridge` + Gated on `PR_REP_UNLOCKED`)

| # | Module (`engine/sim/src/`) | Custom Journals / Globals | Signed-`i8` Faction Impacts & Status |
|---:|---|---|---|
| 1 | `telos_surface_politics.rs` | `pr_tel_disp`, `pr_tel_court` (`PR_TEL_DISPUTE_Q1..3`, `PR_TEL_COURT_RULING`, `PR_REP_APPLIED_B:2..5`) | Q1-Q3: Ithorian (`+8/-6`, Q3 `+9/-7`), Czerka (`+8/-6`, Q3 `+9/-7`), Balanced (`+4/+4/+4 Rep`, etc.). Land Court: Ithor (`+20/-30`), Czerka (`+20/-30`), Third-Way (`-10 Ith, -10 Cz, +10 Rep, +10 GOTO`). |
| 2 | `telos_ambush.rs` | `PR_TSF_AMBUSH` (`PR_REP_BRG_MASK:0`) | Standard Escort (`+12 TSF, +6 REP, -10 EXCH`), Lawgiver (`+15 TSF, +10 REP, -12 EXCH`), Dark Plunder (`-18 TSF, -14 EXCH`), Boarding/LightFlee/Flawed proportional deltas. |
| 3 | `onderon_diplomat.rs` | `pr_ond_dip`, `PR_OND_DIP_END` (`PR_REP_BRG_MASK:1`) | LS Charter (`+12 ROY, +8 REP, -8 CZRK`), Neutral (`+6 ROY, +5 REP`), DS Sabotage (`+12 SEP, +8 CZRK, -12 ROY`). |
| 4 | `phase_b.rs` (`203_thugd1..4`) | `PR_203_THGD_DS` (`PR_REP_BRG_MASK:4..7`) | `-3 EXCH` per Exchange door guard slaughtered (`-12` max; gated post-droid-rescue!). |
| 5 | `telos_tsf_dispatch.rs` | `PR_TSF_HAIL_DONE`, `PR_TSF_PATROL_Q` | Post-Polar hail, Ops Comp 10, Patrol Warrants #1 (`+12 TSF, +6 REP, -8 EXCH`) & #2 (`+15 TSF, +8 REP, -10 EXCH`, gated behind `PR_CIT_TSF_OPS >= 1/2`). *Wave 3 reroutes `signed_rep_add` -> `faction_bridge::adjust_rep_with_notice`.* |
| 6 | `citadel_orbital.rs` | `PR_CIT_PROSP`, `PR_CIT_INV_*`, `PR_CIT_*_OPS` | Republic Trade Hub invest (`+6 REP, +3 TSF`), Exchange invest (`+7 EXCH, -3 TSF`), TSF/Exchange/Trade Escort orbital sorties. *Wave 3 reroutes `adjust_rep_i8` -> `faction_bridge::adjust_rep_with_notice`.* |
| 7 | `citadel_hangar_shop.rs` | `PR_CIT_SHOP_F` | Daro Talin `+3 REP` + faction loyalty discounts & hull standing gates (`Aegis-IV`, `Viper-K`, `Verdant-7`). *Gated post-droid-rescue.* |
| 8 | `midgame_factions.rs` | `pr_mf_nar`, `pr_mf_ond`, `pr_mf_dan` (`PR_MID_FAC_A/B`) | 6 midgame hubs / 9 NPCs across Nar Shaddaa (`EXCH`, `REF`, `SERR`, `HUTT`), Onderon/Dxun (`ROY`, `SEP`, `MAND`), Dantooine (`REP`). |
| 9 | `resonance_cascades.rs` | `PR_G0T0_DIR_MASK`, `PR_RES_EXEC_A/B` | All 6 G0-T0 Shadow Directives steering all 12 factions + `PR_CIT_PROSP` + `PR_REP_STAB` (strictly locked pre-G0-T0). |
| 10 | `telos_palindrome.rs` | `PR_TEL_PALINDROME`, `PR_PAL_SIEGE_A/B` | Reads all 12 factions + Orbital Grid for Battle of Citadel Station, *Ravager* Clan Ordo vanguard (`MAND >= +30`), & Trayus mirror. |

### 5.2 Intentionally ZERO Faction Impact (Pure Force / Mythic / Peragus -- Keep at `0`)

- `disturbances.rs` (`106per` Disturbance I + `154har` Malachor Echo -- Peragus/Harbinger!)
- `peragus_cafeteria.rs` (`105per` Cafeteria Hardened Mining Droids `pr_105_hdroid1..3` + Miner Barricade Case `pr_105_caf_log` / `pr_105_caf_dlg`, persisted in `PR_PERAGUS_EX` bits `3..=6`, merged Wave 8 `1830846` -- Peragus strictly `0` faction rep!)
- `polar_vision.rs` (`261tel` White Silence Force Disturbance)
- `phase_c.rs` (Tactical Savant Holoprojector, Disturbances II-V `605dan/301nar/401dxn/701kor`, True Sith Emperor `904mal`)
- `undivided.rs` (Kreia / party / Visas Ravager meditation)
- `torment_philosophy.rs` (High-INT Socratic epiphanies; `204tel` ruthless DS/Purple already preserves vanilla `a_set204habat`)
- `ithorian_attack.rs` (spawns the `204tel` raid driving retail `204TEL_Mercs_Dead == 3` -> `LEDGER_B:0`)
- `phase_a.rs` HoloNet kiosks (`PR_HN_VISITED`, except the IGBC leak below)

### 5.3 Seven Custom Quest & Minigame Reputation Hooks Added (`PR_REP_CUST_A` & `PR_REP_CUST_B`)

| # | Custom Quest / System | Source Module & Global | Ledger Bit | Signed-`i8` Reputation Impact |
|---:|---|---|---|---|
| 1 | **Space Piracy / IGBC Shell Account 47** (`202tel`/`303nar`/`502ond`) | `phase_b.rs` (`PR_PIR_STAGE`) | `CUST_A:0` | **Light (TSF Inspector Varek -> Senate indictment):** `TSF +10, REP +8, EXCH -8`<br>**Dark (Exchange Broker Zorla -> IGBC blackmail):** `EXCH +10, TSF -8, REP -6`<br>**Undivided (Anonymous HoloNet leak):** `REP +6, TSF +5, EXCH -6, GOTO +6` |
| 2 | **GenoHaradan Batu Rem Clone** (`303nar`) | `phase_b.rs` (`PR_GH_STATE`) | `CUST_A:1` | **Light (defeat Rhan, free clone):** `TSF +6, REF +5, REP +4`<br>**Dark (execute clone for Guild):** `EXCH +6, TSF -5, GOTO +5`<br>**Undivided (seize pod core, bloodless):** `TSF +5, GOTO +8` |
| 3 | **Nar Shaddaa Bazaar Pickpocket *Pikk*** (`301nar`) | `phase_a.rs` (`PR_NAR_PICKPOCK`) | `CUST_A:2` | **Light (Persuade off streets):** `REF +6`<br>**Dark (Force Choke / kill):** `REF -8, EXCH +4`<br>**Undivided (reclaim + lawful surrender):** `REF +4, REP +3` |
| 4 | **Onderon Bith Musician *Nilo Fizz*** (`503ond`) | `phase_b.rs` (`PR_OND_MUS`) | `CUST_A:3` | **Light:** `ROY +3, REF +3` / **Dark (overdose):** `ROY -4, EXCH +3` / **Undivided (60% escrow):** `ROY +3, REP +3` |
| 5 | **Galactic Unarmed Fighting Circuit** (one-time belt wins) | `phase_a.rs` (`PR_UFC_TEL/DAN/OND/NAR`) | `CUST_A:4..7` | Telos Ring (`== 4`): `EXCH +4, TSF +3` \| Dantooine (`== 1`): `REP +4` \| Onderon (`== 1`): `MAND +4` \| Nar Shaddaa Champ (`== 2`): `HUTT +6, EXCH +6, MAND +6` |
| 6 | **Galactic Swoop Racing Circuit** (one-time track & Cup wins) | `phase_d.rs` (`PR_SWOOP_WINS`, `PR_SWOOP_CUP`) | Direct `first_win` | Telos: `TSF +3` \| Dantooine: `REP +3` \| Onderon: `ROY +3` \| Nar Shaddaa: `HUTT +5` \| Grand Prix Cup (`== 1`): `HUTT +6, EXCH +5` |
| 7 | **8 Non-Ambush Space Sorties** (`first_clear == true` only; `TelosExchangeAmbush` already on `PR_TSF_AMBUSH`!) | `phase_d.rs` (`PR_SPACE_MISSIONS`, `PR_SPC_MISS2`, `record_space_mission_result`) | `CUST_B:0..7` | `PeragusDebris` *(post-Telos)*: `TSF +6, REP +5, EXCH -4, CZRK -4`<br>`RepublicConvoyEscort`: `REP +10, TSF +6, EXCH -6`<br>`OnderonBlockade`: `ROY +10, REP +6, SEP -10`<br>`DxunMandalorianRaid`: `MAND +12`<br>`NarShaddaaConvoy`: `REP +8, EXCH -8, REF +4`<br>`NalHuttaYachtHeist`: `HUTT -12, EXCH +8, REP +5`<br>`ExchangeShadowFleet` (*Vision*): `EXCH -12, REP +8, GOTO +6`<br>`UnknownRegionsVanguard`: `REP +10, MAND +8, GOTO +6`<br>*(Shooting neutral ships penalty: `REP -5, TSF -4`)* |

### 5.4 Wave 5A+5B Lane B Planetary & Prestige Expansion Modules (MERGED ON `main` @ `d80d91c` -> `1830846`)

*(All `PR_*` globals live in `Image::extended` [0 vanilla slots]; all faction shifts route strictly through `faction_bridge::apply_faction_delta` / `adjust_rep_with_notice` gated on `PR_REP_UNLOCKED`; all custom spoken lines enforce Rule 10 staging with Entry #42 stakes-matched acting direction and `97` verified on-disk clips in [`VO_MANIFEST_WAVE5_LANEB.md`](VO_MANIFEST_WAVE5_LANEB.md), synced in Wave 8 `1830846`.)*

| # | Module (`engine/sim/src/`) | Status & Globals | Signed-`i8` Faction Impacts & Cycles Integration |
|---:|---|---|---|
| 1 | `korriban_echoes.rs` (`701kor`/`702kor`) | **MERGED ON `main`** (`PR_KOR_ECHO_M` 13 B) | Czerka Salvage Expedition vs. Force-Sensitive Scavenger Archive dispute shifting `PR_REP_CZERKA`, `PR_REP_REPUB`, `PR_REP_GOTO` (with brutal/judgmental DS & fierce Purple options) + paired `WIS 16 / INT 16` Cycles setting `PR_CYCLE_MASK_A` bit `6` (`0x40`). |
| 2 | `dantooine_politics.rs` (`601dan`/`605dan`) | **MERGED ON `main`** (`PR_DAN_POL_M` 12 B) | Khoonda Land-Trust vs. Salvager Syndicate & Enclave Ruin Arbitration shifting `PR_REP_REPUB`, `PR_REP_EXCH`, `PR_REP_CZERKA`, `PR_REP_GOTO` (clear of Lt. Maris Tane & Mikal; Battle-of-Khoonda guard active) + paired `WIS 15 / INT 16` Cycles setting `PR_CYCLE_MASK_A` bit `5` (`0x20`). |
| 3 | `onderon_politics.rs` (`502ond`/`401dxn`) | **MERGED ON `main`** (`PR_OND_POL_M` 12 B) | Iziz Merchant Guild Blockade (`pr_ond_sadek`, skipped if `502OND_Riot == 1`) & Dxun Arms Embargo (`pr_dxn_vesh`) shifting `PR_REP_OND_ROY`, `PR_REP_OND_SEP`, `PR_REP_MAND`, `PR_REP_REPUB`, `PR_REP_GOTO` + paired `WIS 15 / INT 16` Cycles setting `PR_CYCLE_MASK_A` bit `4` (`0x10`) -- zero overlap with Lane C `onderon_diplomat.rs`. |
| 4 | `planetary_whispers.rs`, `companion_cycles.rs`, `undivided_prestige.rs` | **MERGED ON `main`** (`PR_KREIA_TELE_B`, `PR_COMP_CYC_M` 13 B, `PR_UND_PRESTIGE` 15 B) | **ZERO direct secular faction deltas** -- pure Force-Bond Kreia telepathic interjections, calm `003ebo` companion Cycles & Faction-Resonance cross-commentary (read-only reads on `PR_REP_*`; expanded in Wave 7 with `PR_OPPOSE_FORCE` reactions), and Level 15 Undivided Prestige selection (`Echo Duelist` / `Echo Historian` / `Echo Manipulator` + 6 Classic Unlock). |

### 5.5 Waves 6, 7 & 8 Systems Reputation, Embargo, Anti-Farm & Tier 3 Matrix (MERGED ON `main` @ `c4b2bde` -> `ec826cf` -> `1830846`)

#### A. Entry #77 -- "Cutting the Threads of the Force" (`cut_the_threads.rs`, MERGED `c4b2bde`)

All penalties route strictly through `faction_bridge::adjust_rep_with_notice`, emitting Black Flag HUD popups and escalating `PR_TSF_HEAT` (`0..=100`). Vanilla hostile bosses (`npc_azkul`, `203_slusk`, `207_luxa`/`203_luxa`, `overseer`) are strictly excluded from severed-thread penalties.

| `PR_THREADS_CUT` Bit | Severed Plot Thread / Crime Class | Lootable Override Datapad | Signed-`i8` Faction Penalties | Kill-XP Policy (`kill_xp.rs`) |
|---:|---|---|---|---|
| `0 (0x01)` | `CitadelIthorian` (Ithorian Citadel Stewardship) | `pr_ctt_dp_ith` | `ITHOR -40, TSF -20` | Unarmed = **`0 XP`** / Armed = Normal XP |
| `1 (0x02)` | `CitadelCzerka` (Czerka Citadel Executive) | `pr_ctt_dp_czk` | `CZRK -40, TSF -15` | Unarmed = **`0 XP`** / Armed = Normal XP |
| `2 (0x04)` | `CitadelTsfCommand` (TSF Citadel Command) | `pr_ctt_dp_tsf` | `TSF -35, REP -15` | Unarmed = **`0 XP`** / Armed = Normal XP |
| `3 (0x08)` | `CitadelExchange` (Citadel Exchange Command) | `pr_ctt_dp_exc` | `EXCH -25` | Unarmed = **`0 XP`** / Armed = Normal XP |
| `4 (0x10)` | `NarShaddaaRefugeeBoss` (Refugee Quad Overseer) | `pr_ctt_dp_nar` | `EXCH -15` | Unarmed = **`0 XP`** / Armed = Normal XP |
| `5 (0x20)` | `OnderonPortAuthority` (Iziz Starport Authority) | `pr_ctt_dp_ond` | `ROY -25, REP -10` | Unarmed = **`0 XP`** / Armed = Normal XP |
| `6 (0x40)` | `DantooineKhoonda` (Khoonda Administration) | `pr_ctt_dp_dan` | `REP -30` | Unarmed = **`0 XP`** / Armed = Normal XP |
| `7 (0x80)` | `CitadelCivilianMassacre` & Unarmed Hub Civilians | *(none -- pure crime)* | Citadel: `TSF -15` \| Dantooine: `REP -12` \| Onderon: `ROY -12, SEP -6` \| Nar Shaddaa: `REF -12, EXCH -5` | **STRICTLY `0 XP`** (`SuppressInnocentZeroXp`) |

#### B. Anti-Farm `0 XP` vs. Real-XP Escalating Hub Security Squad Matrix (`PR_TSF_HEAT`, `cut_the_threads.rs`)

| `PR_TSF_HEAT` Band | `SecurityResponseTier` | Squad Size (Cap `4` Active) | CR / Base HP / AC | Hub Responder Identity (`pr_ctt_sec_*`) | Kill-XP Policy |
|---|---|---:|---|---|---|
| `0` | `Calm` | `0` | -- | None | -- |
| `1..=2` | `PatrolAlert` | `2` | `CR 4.0` / `72 HP` / `AC 4` | Citadel: TSF Patrol Troopers \| Dantooine: Khoonda Militia \| Onderon: Iziz Garrison \| Nar Shaddaa: Sector Enforcers | **REAL Combat XP** (`NormalCombatXp`) |
| `3..=5` | `HeavyRiot` | `3` | `CR 7.0` / `118 HP` / `AC 7` | Citadel: TSF Heavy Riot Squad \| Planetary heavy garrison/enforcer squads | **REAL Combat XP** (`NormalCombatXp`) |
| `6..=100` | `TacticalHunter` | `3` | `CR 11.0` / `170 HP` / `AC 10` | Citadel: TSF Tactical Strike Officers \| Apex hub hunter squads | **REAL Combat XP** (`NormalCombatXp`) |

#### C. "All Roads Lead to Telos" -- TSF Docking Embargo Port Routing (`PR_TEL_DOCK_PORT`, `presentation.rs`)

Triggered live on `StartNewModule("201TEL")` whenever `is_reputation_active(runner) && PR_REP_TSF <= -25` (`TSF_EMBARGO_THRESHOLD == TIER_HOSTILE_MAX`):

| `PR_TEL_DOCK_PORT` | Telos Citadel Port | Standing Requirement | Docking Fee | Softlock Guarantee |
|---:|---|---|---|---|
| `0` | **Docking Module 126** (TSF Starport) | `PR_REP_TSF > -25` (Sealed when `<= -25`!) | `0 cr` | Standard vanilla arrival when not embargoed |
| `1` | **Module 063** (Czerka Corporate Port -- Auditor Veyra Sol) | `PR_REP_CZERKA >= 0` (Neutral+) | `0 cr` | Full Citadel access under Czerka transponder cover |
| `2` | **Module 118** (Ithorian Restoration Port -- Moomo Rel) | `PR_REP_ITHOR >= 0` (Neutral+) | `0 cr` | Full Citadel access via nadir restoration beacon |
| `3` | **Module 099** (Exchange Undercity Slip -- Kess Vorn) | `PR_REP_EXCH >= -9` (Neutral+); Emergency fallback if all 3 ports below threshold | **`250 cr`** if Neutral (`-9..=+9`); **`0 cr`** if Favored+ (`>= +10`); **`500 cr`** emergency unlogged clamp (tabbed if broke) | **100% Zero-Softlock Guarantee** -- an embargoed Exile can ALWAYS dock on Telos |

#### D. Waves 6-8 Systems, Entry #181 Tier 3 Segregation & Thought Cabinet Orthogonality

| System / Module | Status & Globals | Faction & Alignment Interaction |
|---|---|---|
| **Living Swoop Leaderboards (`phase_d.rs` / `phase_d_arcade.rs`, Entry #69)** | **MERGED `c4b2bde`** (`43` `PR_SWP_*` keys) | Retains existing one-time Track/Cup faction awards (`Sec 5.3 #6`); dynamic comeback rival bounties (`1,000 / 1,750 / 2,500 cr`, max `3` tiers/track, `SwoopLeague::Standard` only) grant **0 repeatable faction rep** (zero rep farm). |
| **`207tel` Fight Dojo, Party Relay & `20/20` Live VO (`phase_a.rs`, Entries #70-#71, #178)** | **MERGED `c4b2bde` + `1830846`** (`PR_UFC_RLY_MASK`, `PR_UFC_DOJO_IDX`) | Retains one-time belt faction awards (`CUST_A:4..7`); Party Relay matches and all-3-KO `1 HP` lounge recovery grant **0 repeatable faction rep**. Wave 8 (`1830846`) live-wired `20/20` WAV+LIP clips (`pr_ufc_ann_01..12`/`pr_ufc_ftr_01..08`), gated ambient/bout cues, and synced live spoken monikers (`Iron-Jaw Torv`, `Switchblade Vexx`, `Tala the Viper`, `Crusher Korr`). |
| **`105per` Cafeteria Hardened Mining Droids (`peragus_cafeteria.rs`, Entry #124 #2)** | **MERGED `1830846`** (`PR_PERAGUS_EX` bits `3..=6`, `0` new globals) | `pr_105_hdroid1..3` + `pr_105_caf_log`/`pr_105_caf_dlg` (`[INT 13 / Comp 5]`, `125` + `150` one-shot XP, `MiningDroidHivemind`-linked): **STRICTLY ZERO Peragus faction rep & ZERO popups** (hard-blocked by `is_reputation_active(runner) == false` on `105per`). |
| **Chiasmic Blueprint & Triumvirate Alignment (`telos_palindrome.rs` / `torment_philosophy.rs` / `cycles_echoes.rs`, Entries #89-#91)** | **MERGED `c4b2bde`** (`0` new globals) | Reads live 12-faction `PR_REP_*` matrix for Citadel Siege (`PR_PAL_SIEGE_A/B`) and Trayus Core Oracle Prophecy invariants (`[JACK SIGN-OFF REQUIRED -- ENTRY #91 HOLD]` preserved strictly intact). |
| **Wave 7 Executive (`oppose_force.rs`, `early_wisint_checks.rs`, `citadel_hangar_shop.rs`, Entry #117)** | **MERGED ON `main`** (`PR_OPPOSE_FORCE`, `PR_PERAGUS_EX`, `PR_DARO_HAGGLE`) | `PR_OPPOSE_FORCE` & `PR_PERAGUS_EX` have **STRICTLY ZERO secular faction impact & ZERO LS/DS/Purple drift** (Peragus remains 100% locked!). `PR_DARO_HAGGLE` (`5%/10%/15%` Persuade discounts at Module 074) never bypasses `Aegis-IV` / `Viper-K` / `Verdant-7` faction standing gates. |
| **Wave 7 Lane B Cascades, Companions, Echo Map & Jedi Support AI (`resonance_cascades.rs`, `companion_cycles.rs`, `echo_map.rs`, Entries #119, #132, #141, #155)** | **MERGED `ec826cf` + `e97fb99`** (`0` new faction globals) | Read-only consumers of `PR_THREADS_CUT`, `PR_TSF_HEAT`, `PR_TEL_DOCK_PORT`, `PR_OPPOSE_FORCE`, and `PR_REP_*` -- surfacing galactic resonance ripples, Echo Map flashpoint cards, & alignment-orthogonal companion reactions with zero unintended faction or alignment drift. |
| **Wave 8 Hardened Rule 12 / `<= 190c` Rule 13 Sweep & Active Wave 8B Polish (Entries #138, #178, #186)** | **MERGED `1830846`** + active `feat/w8b-*` (`0` new globals) | Extracted live-wired portable `pub mod core` (`0` test-only prod exports) and enforced `<= 190c` Rule 13 on non-frozen prose across 11 sim modules (5 remaining in Wave 8B), preserving all 12 faction standing formulas and all `117` verified on-disk clips (`97` W5 + `20` W6) verbatim. |
| **Entry #181 Tier 3 Open Mod Boundary & Entries #184-#185 Thought Cabinet (`pr-thought-cabinet`, Post-Wave 7.5)** | Tier 2 Crate #8 (`80bf724f`, private) + Tier 3 campaign wiring (`03cec081`, post-W7.5; **`PR_THOUGHT_CAB`** `14 B` `Image::extended` `KIND_STRING`) | Under **Entry #181**, the 12-faction matrix, `faction_bridge.rs`, and KOTOR II campaign sim belong to **Tier 3 (Openly Releasable KOTOR II Modded Experience)** cleanly decoupled from private **Tier 2** reusable engine crates (`pr-thought-cabinet`). `PR_THOUGHT_CAB` (Journal `Convictions` sub-view, Entry #185) is alignment/faction-orthogonal with **0 Peragus rep**; any future post-Wave-7.5 `[Conviction: ...]` faction deltas MUST route strictly through `faction_bridge::adjust_rep_with_notice` gated on `PR_REP_UNLOCKED` (Entry #91 Kreia HOLD intact). |

---

## 6. Balanced Progression Pacing Audit (No 100%-Completion Grind)

- **Reasonable Pro-Exchange Exile Leaving Telos:** Help Samhan (`+14`) + 2 incremental thefts (`+6`) + pick Luxa or Slusk (`+15`) = **`+35 EXCH`** (`Trusted` -> immediately unlocks Nar Shaddaa Exchange Power-Vacuum Summit & Module 099 *Viper-K*!).
- **Reasonable Pro-TSF Lawman Leaving Telos:** Escaped Killers (`+12`) + Batono (`+10`) + Bust Samhan (`+12`) + Batu Rem lead (`+5`) = **`+39 TSF`** (`Trusted` -> immediately unlocks *Aegis-IV* Patrol Cutter, `RES_TSF_INTEL`, & Citadel Defense Grid -- and killing BOTH Luxa & Slusk drops Exchange to **`-40`** `Hostile`, triggering Nar Shaddaa Citadel-Revenge Hit Squad!).
- **Reasonable Pro-Ithorian Exile Leaving Telos:** Deliver `restdroid` (`+8`) + B-4D4 mainframe (`+8`) + Defend `204tel` (`+15`) = **`+31 ITHOR`** (`Trusted` on Citadel alone -> `Revered +50+` with Telos Surface Q1-Q3 & Land Court!).
- **Reasonable Pro-Czerka Exile Leaving Telos:** Deliver `restdroid` (`+8`) + Corrun Falt (`+6`) + Defend Czerka (`+8`) + Takeover (`+15`) = **`+37 CZRK`** (`Trusted` on Citadel alone -> `Revered +50+` with Surface Q1-Q3 & Land Court!).
- **Brutal / Embargoed Exile (Entry #77):** Attacking TSF command (`-35 TSF`) or massacring Citadel civilians (`-15 TSF` each, `0 XP`) drops `PR_REP_TSF <= -25`, immediately sealing Docking Module `126` on future Telos arrivals (`pr_ctt_embargo`) while keeping Telos 100% reachable via Czerka Mod `063`, Ithorian Mod `118`, or Exchange Mod `099` (`250 cr` / `0 cr` / `500 cr` emergency clamp) with escalating real-XP TSF security squads responding in-hub.
- **Peragus & Early Citadel (Pre-Droid Rescue, Non-Murder, Including Wave 8 `105per` Cafeteria Hardened Mining Droids):** **Strictly `0` across all 12 factions, `0` popups!**
