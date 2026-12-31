# Galaxy-Wide 12-Faction Reputation & Force Sight x G0-T0 Resonance Specification
## **The Telos Palindrome**

> **Canonical Implementation:** [`engine/render/src/faction_reputation.rs`](../../engine/render/src/faction_reputation.rs)  
> **Persistence Layer:** `GLOBALVARS.res` (`tsl_nwscript::commands::globals::Image`, all keys strictly `<= 21` ASCII bytes)  
> **Integration Dependencies (Read-Only Contracts):** `tsl_sim::disturbances::{GLOBAL_FORCE_SIGHT, has_force_sight}`, `PARTYTABLE.res` (`NPC_G0T0 = 3`), `echo_map.rs`, `redeemed_hud.rs`, `gui_journal.rs`

---

## 1. Core Creative Vision -- The Telos Palindrome

Project Redemption transforms KOTOR II's planetary quests from isolated silos into a **living galactic web** that begins on Telos Citadel Station (`201tel`-`209tel`) and closes its loop back over Telos when Darth Nihilus's *Ravager* assaults Citadel Station:

1. **Act 1 (Peragus -> Telos):** The Exile's earliest choices -- solving TSF bounties, helping or busting Samhan Dobo, choosing Luxa vs. Loppak Slusk (or wiping both out), siding with Chodo Habat vs. Jana Lorso, and adjudicating the Telos Surface 3-Quest Dispute & Land Court Mediation -- immediately build or burn standing with Telos and galactic factions.
2. **Act 2 (Midgame Planetary Echoes -- Nar Shaddaa, Onderon/Dxun, Dantooine):** Early reputation unlocks concrete midgame branches (Exchange back-channel handlers vs. blood-feud retaliation, TSF fleet intel, Refugee/Serroco veteran levies, Hutt fuel corridors).
3. **Force Sight x G0-T0's Shadow Network:**
   - **Force Sight** (`PR_FORCE_SIGHT` or `@golem-narrative`'s `PR_TEL_GOLEM_FSIGHT`, acquired either early via the Awakened Tank Golem INT 16 path on Telos or later via Visas Marr / Kreia) lets the Exile *perceive* cross-planetary **Resonance Nodes** linking early seeds to midgame events.
   - **G0-T0's Shadow Network** (`FactionId::GotoShadowNetwork`, strictly **Locked** until G0-T0 joins the party in `PARTYTABLE.res` slot `3`) becomes the Exile's covert galactic hand -- converting perceived Force Sight resonances into tangible fleet, militia, syndicate, and sabotage leverage.
4. **Act 3 -- The Telos Palindrome (Atris -> *Ravager* Siege -> Malachor V):** Just as the Exile left Peragus for Telos, so too does the Exile contend with **Atris** at the Polar Academy, survive the converging **Battle of Telos** against the *Ravager*, and depart Telos for **Malachor V**. Every faction standing, fuel deal, Land Court ruling, and Force Sight x G0-T0 resonance comes to a head inside `RavagerSiegeConvergence`.

---

## 2. All 12 Canonical Factions & `GLOBALVARS.res` Schema

Every score is stored as a signed `i8` (`-100..=+100`, where raw byte `0x00 == 0` Neutral) inside a `KIND_NUMBER` slot of `GLOBALVARS.res`. Every key is verified `<= 21` ASCII bytes (`ENTRY_WORD = 0x16` minus NUL terminator).

| # | `FactionId` | Display Name | Home Theater | `GLOBALVARS.res` Key | Key Len | Special Rules |
|---|-------------|--------------|--------------|----------------------|---------|---------------|
| 0 | `Tsf` | Telos Security Force | Telos IV | `PR_REP_TSF` | 10 | Citadel bounties, Batono, Samhan, Vogga fuel |
| 1 | `Exchange` | The Exchange | Galaxy-Wide | `PR_REP_EXCH` | 11 | Samhan, Luxa/Slusk, Nar Shaddaa favors & vendettas |
| 2 | `Ithorians` | Ithorian Restoration Project | Telos IV | `PR_REP_ITHOR` | 12 | Citadel compound, Surface Q1-Q3, Land Court |
| 3 | `Czerka` | Czerka Corporation | Telos IV | `PR_REP_CZERKA` | 13 | Jana Lorso, Batono, Surface Q1-Q3, Land Court |
| 4 | `Republic` | Galactic Republic | Galaxy-Wide | `PR_REP_REPUB` | 12 | Telos stability, Fuel, Compromise, Onderon, Khoonda |
| 5 | `OnderonRoyalists` | Onderon Royalists (Queen Talia) | Onderon / Dxun | `PR_REP_OND_ROY` | 14 | Iziz civil war loyalist cruisers |
| 6 | `OnderonSeparatists` | Onderon Separatists (General Vaklu) | Onderon / Dxun | `PR_REP_OND_SEP` | 14 | Iziz coup; secession fleet drain unless G0-T0 Ascendant |
| 7 | `Mandalorians` | Mandalorians (Clan Ordo) | Onderon / Dxun | `PR_REP_MAND` | 11 | Dxun trials & Sith tomb -> *Ravager* boarding wings |
| 8 | `NarShaddaaRefugees` | Nar Shaddaa Refugees | Nar Shaddaa | `PR_REP_NS_REF` | 13 | Refugee Quad survival -> G0-T0 Citadel militia levy |
| 9 | `Serroco` | The Serroco | Nar Shaddaa | `PR_REP_SERROCO` | 14 | Mandalorian-War veterans -> G0-T0 Citadel militia levy |
| 10 | `Hutts` | The Hutts / Cartels | Nar Shaddaa | `PR_REP_HUTTS` | 12 | Vogga fuel lifeline & blockade-breaker freighters |
| 11 | `GotoShadowNetwork` | G0-T0's Shadow Network | Galaxy-Wide | `PR_REP_GOTO` | 11 | **Locked** until G0-T0 recruited (`NPC_G0T0 = 3`); banks latent leverage |

### Persistence Ledger & Quest Globals (`<= 21` ASCII bytes)

| Global Key | Bytes | Kind | Purpose |
|------------|-------|------|---------|
| `PR_REP_APPLIED_A` | 16 | `KIND_NUMBER` (`u8` bitmask) | Idempotent Telos Citadel + Fuel event bits (`0..7`) |
| `PR_REP_APPLIED_B` | 16 | `KIND_NUMBER` (`u8` bitmask) | Idempotent Citadel Ithorian/Czerka, Surface Q1-Q3, Land Court, G0-T0 unlock, Atris bits (`0..7`) |
| `PR_REP_APPLIED_C` | 16 | `KIND_NUMBER` (`u8` bitmask) | Idempotent midgame Nar Shaddaa, Onderon, Dxun, Dantooine, G0-T0 stabilization bits (`0..7`) |
| `PR_RESONANCE_A` | 14 | `KIND_NUMBER` (`u8` bitmask) | Persisted triggered Resonance Nodes `0..7` |
| `PR_RESONANCE_B` | 14 | `KIND_NUMBER` (`u8` bitmask) | Persisted triggered Resonance Nodes `8..11` |
| `PR_GOTO_UNLOCKED` | 16 | `KIND_NUMBER` (`0`/`1`) | Cached G0-T0 Shadow Network unlock state |
| `PR_TEL_DISPUTE_Q1` | 17 | `KIND_NUMBER` (`0..3`) | Telos Surface Dispute Quest 1 (Restoration Shield Aquifer Diversion) |
| `PR_TEL_DISPUTE_Q2` | 17 | `KIND_NUMBER` (`0..3`) | Telos Surface Dispute Quest 2 (Canyon Salvage & Eco-Zone Markers) |
| `PR_TEL_DISPUTE_Q3` | 17 | `KIND_NUMBER` (`0..3`) | Telos Surface Dispute Quest 3 (Military Sublevel Reclamation Charter) |
| `PR_TEL_COURT_RULING` | 19 | `KIND_NUMBER` (`0..3`) | Telos Land Court Mediation Verdict |

---

## 3. Standing Tiers & Balanced Pacing Curve

Pacing is explicitly tuned so a player completing a **reasonable** amount of faction work -- *not* 100% obsessive min-maxing -- reaches meaningful midgame content unlocks:

### Standard Standing Tiers (`-100..=+100`)

| Score Range | Standing Tier | Gameplay Meaning |
|-------------|---------------|------------------|
| `-100 ..= -60` | **Hated** | Severe retaliation, embargoes, hostile siege complications |
| `-59 ..= -25` | **Hostile** | Retaliation encounters unlocked (e.g., killing both Luxa & Slusk hits `-25` immediately!) |
| `-24 ..= -10` | **Wary** | Cold reception, restricted vendor/intel access |
| `-9 ..= +9` | **Neutral** | Default baseline (`0`) |
| `+10 ..= +24` | **Favored** | **Tier 1 Content Unlock at `+15`** -- midgame contacts, side branches, intel |
| `+25 ..= +49` | **Trusted** | **Tier 2 Content Unlock at `+30`** -- fleet/garrison backing, syndicate requisitions |
| `+50 ..= +100` | **Revered** | **Tier 3 Content Unlock at `+50`** -- faction champion assets in the Telos Palindrome |

### G0-T0 Shadow Network Tiers (`FactionId::GotoShadowNetwork`)

| State / Score | Standing Tier | Behavior |
|---------------|---------------|----------|
| G0-T0 not recruited | **Locked** | Latent leverage (e.g. `+10` from Telos Land Court Compromise) safely banks in `PR_REP_GOTO`, but covert Resonances remain `Sensed` (cannot activate) and `goto_sabotage_factor == 0`. |
| Unlocked, `< +35` | **Active** | `+10` base operational footing granted on unlock; covert midgame Resonances unlock across Nar Shaddaa, Onderon, Dantooine, and Telos. |
| Unlocked, `>= +35` | **Ascendant** | Unlocks the apex Palindrome node `ShadowHandOverTelos` (with 3+ active resonances) and can even bribe Vaklu's Separatist raiders onto Sith flanks! |

### Pacing Sanity Checks (Real Playthrough Math)
- **Reasonable Exchange Exile on Telos:** Help Samhan (`+14`) + back Luxa or Slusk (`+15`) = **`+29 Exchange`** (`Trusted` -- clears Tier 1 `+15` after just 1 quest, and sits 1 point below Tier 2 `+30` heading into Nar Shaddaa!).
- **Anti-Exchange Lawman on Telos:** Turn Samhan in (`-15`) + kill BOTH Luxa & Slusk (`-25`) = **`-40 Exchange`** (`Hostile`, triggering `ExchangeBloodFeud` on Nar Shaddaa) and **`+34 TSF`** (with Criminals `+12` + Batono `+10` + Samhan `+12` = `Trusted`, clearing `TsfIntelCorridor` on Telos alone!).
- **Reasonable Ithorian Ally:** Defend Citadel (`+15`) + 2 of 3 Surface Quests (`+16`) = **`+31 Ithorians`** (`Trusted`), or **`+51`-`+60` (`Revered`)** after a favorable Land Court Ruling!

---

## 4. Verified Retail KOTOR II Global Mappings (`globalcat.2da` Ground Truth)

`read_global_any` inspects each global's slot kind (`KIND_BOOLEAN` vs `KIND_NUMBER`) so mixed retail types never read as false zeros.

### Telos Citadel & Fuel (`sync_from_telos_globals`)

| Quest / Event | Verified Retail Globals (Exact `globalcat.2da` Type) | Trigger Condition | Reputation Delta | Ledger Bit |
|---------------|------------------------------------------------------|-------------------|------------------|------------|
| **TSF Bounty: Escaped Criminals** | `202TEL_Bounty_Killers` (`Number`), `200TEL_Killers_Dead` (`Number`) | `202TEL_Bounty_Killers >= 6` OR `200TEL_Killers_Dead >= 2` | `+12 TSF`, `+4 Republic` | `A:0` |
| **Batono -- TSF Path** | `202TEL_Batono` (`Number`), `202TEL_Batono_Grenn` (`Boolean`), `203TEL_Batono_Lorso` (`Boolean`) | `202TEL_Batono_Grenn == true` OR (`202TEL_Batono in 10..=13` AND `!203TEL_Batono_Lorso`) | `+10 TSF` | `A:1` |
| **Batono -- Jana Lorso Path** | `203TEL_Batono_Lorso` (`Boolean`), `202TEL_Batono` (`Number`) | `203TEL_Batono_Lorso == true` OR `202TEL_Batono == 14` | `+8 Czerka`, `-8 TSF` | `A:2` |
| **Turn Samhan In (TSF Bust)** | `202TEL_Samhan_Gone` (`Boolean`), `200TEL_Sting` (`Number`) | `202TEL_Samhan_Gone == true` OR `200TEL_Sting in 9..=15` *(not `8`, which is Grenn's fake-item handoff)* | `+12 TSF`, `-15 Exchange` *(reconciles if previously helped)* | `A:3` |
| **Help Samhan (Exchange Run)** | `200TEL_Smuggling` (`Number`), `200TEL_Sting` (`Number`) | `!202TEL_Samhan_Gone` AND `!(8..=15).contains(&200TEL_Sting)` AND (`200TEL_Smuggling in 9..=11` OR `200TEL_Sting == 20`) | `+14 Exchange`, `-10 TSF` | `A:4` |
| **Exchange -- Pick Luxa or Slusk** | `203TEL_ExchangeChoice` (`Number`), `203TEL_Slusk_Dead` (`Boolean`), `207TEL_Destroy_Luxa` (`Boolean`) | Exactly one dead OR `203TEL_ExchangeChoice != 0` | `+15 Exchange` | `A:5` |
| **Exchange -- Kill BOTH Luxa & Slusk** | `203TEL_Slusk_Dead` (`Boolean`), `207TEL_Destroy_Luxa` (`Boolean`) | `203TEL_Slusk_Dead && 207TEL_Destroy_Luxa` | **`-25 Exchange`, `+6 TSF`** *(reconciles `-40` in BOTH Slusk -> Luxa and Luxa -> Slusk sequential kill orders!)* | `A:6` |
| **Fuel Crisis (Vogga's Fuel)** | `200TEL_Fuel` (`Number`), `351NAR_Fuel_Shipment` (`Number`) | `200TEL_Fuel >= 4` OR `351NAR_Fuel_Shipment > 0` | `+10 Hutts`, `+10 TSF`, `+10 Republic` | `A:7` |
| **Citadel -- Ithorian Victory** | `200TEL_Control` (`Number`), `204TEL_Mercs_Dead` (`Number`), `203TEL_Czerka_Attack` (`Number`), `203TEL_Habat` (`Number`) | `200TEL_Control == 1` OR `204TEL_Mercs_Dead >= 3` OR `203TEL_Czerka_Attack >= 2` OR `203TEL_Habat >= 11` *(`203TEL_Czerka_Attack == 1` is Ithorian defense in progress, NOT Czerka victory!)* | `+15 Ithorians`, `-10 Czerka` | `B:0` |
| **Citadel -- Czerka Victory** | `200TEL_Control` (`Number`), `200TEL_CzerkaM_Exch` (`Number`) | `200TEL_Control == 2` OR `200TEL_CzerkaM_Exch >= 23` | `+15 Czerka`, `-15 Ithorians` | `B:1` |

### Midgame Galactic Retail Sync (`sync_from_galactic_globals`)

| Planet / Event | Verified Retail Globals | Reputation Delta | Ledger Bit |
|----------------|-------------------------|------------------|------------|
| **Nar Shaddaa Refugees** | `302NAR_Refugee_Favor` / `302NAR_RefugeeDespair` | Protect: `+20 Refugees`, `-8 Exchange`; Crush: `-20 Refugees`, `+10 Exchange` | `C:0` |
| **The Serroco** | `302NAR_Serroco` | Ally (`2`): `+18 Serroco`; Shatter (`>= 3`): `-20 Serroco`, `+8 Refugees` | `C:1` |
| **Nar Shaddaa Exchange** | `300NAR_Exchange_Favor` | `>= 3`: `+16 Exchange`; `<= -3`: `-18 Exchange` | `C:2` |
| **Hutts / Vogga Vault** | `000_Goto_Hutts` / `303NAR_Vogga_Asleep` (`Boolean`) | Accord: `+12 Hutts`, `+8 G0-T0`; Vault Raid: `-12 Hutts` | `C:3` |
| **Onderon Civil War** | `500OND_Civil_War`, `500OND_DarkSide_Iziz` | Queen Talia: `+35 Royalists`, `-40 Separatists`, `+15 Republic`; Vaklu: `+35 Separatists`, `-40 Royalists`, `-15 Republic` | `C:4` |
| **Dxun Mandalorians** | `411DXN_Complete` | `+28 Mandalorians` | `C:5` |
| **Dantooine Khoonda** | `602DAN_End`, `602DAN_Redeem_Bad` | Defend: `+18 Republic`; Azkul: `-12 Republic`, `+10 Exchange` | `C:6` |
| **G0-T0 Stabilization** | `000_Goto_Paid` + `_Dan` + `_Ond` (`>= 2`) | `+18 GotoShadowNetwork` | `C:7` |

---

## 5. Telos Surface 3-Quest Ithorian vs. Czerka Dispute & Land Court Mediation

Designed for future Telos Surface (`231tel`-`233tel`) and Citadel Tribunal quest integration:

### Surface Dispute Quests (`PR_TEL_DISPUTE_Q1..Q3`)

1. **`PR_TEL_DISPUTE_Q1` -- Restoration Shield Aquifer Diversion (`231tel`):**
   - `1` (Ithorian): Route shield pylon cooling flow to the Ithorian aquifer (`+8 Ithorians`, `-6 Czerka`).
   - `2` (Czerka): Tap pylon conduits for Czerka's salvage rig (`+8 Czerka`, `-6 Ithorians`).
   - `3` (Balanced): Engineer a metered load-split bypass (`+4 Ithorians`, `+4 Czerka`, `+4 Republic`).
2. **`PR_TEL_DISPUTE_Q2` -- Canyon Salvage & Eco-Zone Boundary Markers (`233tel`):**
   - `1` (Ithorian): Dismantle illegal Czerka boundary transponders (`+8 Ithorians`, `-6 Czerka`).
   - `2` (Czerka): Lock salvage claim beacons across the ridge (`+8 Czerka`, `-6 Ithorians`).
   - `3` (Balanced): File an independent TSF/Republic survey audit (`+5 TSF`, `+4 Republic`, `+3 Ithorians`, `+3 Czerka`).
3. **`PR_TEL_DISPUTE_Q3` -- Military Sublevel Reclamation Charter (`232tel`):**
   - `1` (Ithorian): Hand sublevel geo-stabilizer telemetry to Ithorian engineers (`+9 Ithorians`, `-7 Czerka`).
   - `2` (Czerka): Assign military base salvage rights to Czerka (`+9 Czerka`, `-7 Ithorians`).
   - `3` (Balanced): Seal the armory logs under TSF/Republic custody with a shadow copy (`+6 Republic`, `+5 TSF`, `+4 GotoShadowNetwork`).

### Climactic Telos Land Court Mediation (`PR_TEL_COURT_RULING`)

| Verdict Code | Outcome | Reputation Impact | *Ravager* Siege Consequence |
|--------------|---------|-------------------|-----------------------------|
| `1` | **Ruled for Ithorians** | **`+20 Ithorians`, `-30 Czerka`** | Full-power Ithorian Surface Shield Pylons (`+14 Defense`, `+10 Fuel`), but Czerka strips dock cranes (`-8 Defense` if `Czerka <= -30`). |
| `2` | **Ruled for Czerka** | **`+20 Czerka`, `-30 Ithorians`** | Czerka Automated Dock Turrets (`+10 Defense`), but Restoration Shield Grid collapses (`-10 Defense`, `-8 Fuel` if `Ithorians <= -30`). |
| `3` | **High-INT (16+) / Persuade Third-Way Compromise** | **`-10 Ithorians`, `-10 Czerka`, `+10 Republic`, `+10 GotoShadowNetwork`** | Both factions resent losing total monopoly, yet **both** shield pylons and dock turrets fire under Republic arbitration (`+16 Defense`, `+12 Fuel`) AND `+10` banks directly into G0-T0's Shadow Network! |

---

## 6. Force Sight x G0-T0 Resonance Tree (`ResonanceCatalog`)

Each node moves through `Dormant` -> `Sensed` (seed met + **Force Sight** active, awaiting G0-T0 unlock or deeper cascade) -> `Active` (midgame content unlocked and persisted in `PR_RESONANCE_A/B`).

| ID | Code | Origin -> Target | Gate | Seed Conditions | Unlocked Content & Palindrome Payoff |
|----|------|-----------------|------|-----------------|--------------------------------------|
| 0 | `RES_EXCH_CONDUIT` | Telos -> Nar Shaddaa | Force Sight | `Exchange >= +15` | Opens Exchange Back-Channel Handler on Nar Shaddaa (covert contracts, Visquis intel). |
| 1 | `RES_EXCH_FEUD` | Telos -> Nar Shaddaa | Force Sight | `Exchange <= -25` | Exchange Retaliation Hunters + TSF/Refugee counter-ambush intel on Nar Shaddaa. |
| 2 | `RES_TSF_INTEL` | Telos -> Onderon | Force Sight | `Tsf >= +25` | Grenn's encrypted fleet ledger revealing Vaklu/Czerka arms + `+6` Citadel defense. |
| 3 | `RES_COURT_WAVE` | Telos -> Galaxy | Force Sight | `PR_TEL_COURT_RULING != 0` | Locks planetary surface defense architecture for the *Ravager* siege. |
| 4 | `RES_FUEL_LINE` | Nar Shaddaa -> Telos | Force Sight | `fuel_secured` OR (`Hutts >= +10 && Tsf >= +10`) | Stabilizes Citadel reserve reactors (`+45` orbital fuel readiness). |
| 5 | `RES_REF_LEVY` | Nar Shaddaa -> Telos | Force Sight + **G0-T0** | `Refugees >= +15` OR `Serroco >= +15` | G0-T0 relocates Nar Shaddaa veterans as hardened Citadel militia (`+10` defense). |
| 6 | `RES_GOTO_EXCH` | Nar Shaddaa -> Telos | Force Sight + **G0-T0** | `Exchange >= +30` | G0-T0 requisitions Exchange proton mines & privateers for Citadel defense (`+14` defense). |
| 7 | `RES_HUTT_FLAK` | Nar Shaddaa -> Telos | Force Sight + **G0-T0** | `Hutts >= +20` | Armed Hutt freighters screen Citadel lanes (`+20` fuel, `+6` defense). |
| 8 | `RES_OND_FLEET` | Onderon -> Telos | Force Sight + **G0-T0** | `Royalists >= +25` OR `Separatists >= +25` | Royalist cruiser wing (`+12` defense) OR G0-T0 Ascendant redirected Vaklu raiders (`+8`). |
| 9 | `RES_MAND_PACT` | Dxun -> Telos | Force Sight | `Mandalorians >= +20` | Clan Ordo veteran breacher squads on the *Ravager* (`+12` defense). |
| 10 | `RES_REP_BAST` | Dantooine -> Telos | Force Sight + **G0-T0** | `Republic >= +30` | Synchronizes Admiral Onasi's jump vector (`+16` defense). |
| 11 | `RES_PALINDROME` | Galaxy -> Telos | Force Sight + **G0-T0 Ascendant (`>= +35`)** | **3+ other active resonances** | **Shadow Hand Over Telos:** G0-T0 transponder/fuel traps sabotage the *Ravager*'s dorsal batteries (`+25` sabotage factor)! |

---

## 7. The Telos Palindrome -- `RavagerSiegeConvergence`

`evaluate_ravager_convergence` produces a deterministic climax state before the Exile crosses from Telos to Malachor V:

- **`citadel_defense_rating` (`0..=100`):** Aggregated from TSF standing, Ithorian/Czerka Land Court defense architecture, Republic & Onderon warships, Clan Ordo boarding wings, Refugee/Serroco militia, and hostile complications.
- **`orbital_fuel_readiness` (`0..=100`):** Driven by Vogga's fuel contract (`+45`), Hutt Blockade-Breakers (`+20`), and Surface Shield power (`+10..+12`).
- **`goto_sabotage_factor` (`0..=100`):** Strictly `0` if G0-T0 is locked; scales from `15` up to `100` with `GotoShadowNetwork` score, active Shadow Resonances, and `ShadowHandOverTelos`.
- **`atris_polar_morale_shift` (`-25..=+25`):** Contending with Atris right before the *Ravager* strikes yields `+15` (`Redeemed`), `+12` (`UndividedJudgment`), `-12` (`Slain`), or `0` (`Unresolved`).
- **`palindrome_tier`:**
  - `>= 78` -- **Triumphant Palindrome Convergence**
  - `54..=77` -- **Hard-Fought Defense**
  - `30..=53` -- **Battered Survival**
  - `< 30` -- **Catastrophic Siege**

---

## 8. Integration Guide for Future Planet Swarms & UI Hooks

1. **Expose module in `engine/render/src/lib.rs`:**
   ```rust
   pub mod faction_reputation;
   ```
2. **Sync on save load / area transition / dialogue exit (`play_ui.rs` / `playsim.rs`):**
   ```rust
   let report = tsl_render::faction_reputation::sync_runner_galactic_globals(&mut runner);
   for toast in report.toasts {
       // Route `toast.summary_line` + `toast.accent_rgb` to `redeemed_hud.rs` toast queue!
   }
   ```
3. **Echo Map & Journal Integration (`echo_map.rs` / `gui_journal.rs`):**
   ```rust
   let (snap, resonances, convergence) =
       tsl_render::faction_reputation::evaluate_runner_palindrome(&runner);
   let rows = snap.overview_rows(&resonances);
   // Render `rows` in Journal Factions tab, `Sensed`/`Active` resonances on Force Sight Echo Map,
   // and `convergence.briefing_summary` during Act 3 Telos Ravager briefing!
   ```
4. **Adding New Planet Events:** Claim an unused bit in `PR_REP_APPLIED_C` (or add `PR_REP_APPLIED_D`), read verified `globalcat.2da` keys via `read_global_any`, call `push_adjust`, and add unit tests confirming reload idempotency.
