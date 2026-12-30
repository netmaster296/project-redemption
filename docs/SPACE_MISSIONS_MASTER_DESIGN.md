# Project Redemption — Space Missions Master Design & Integration Specification (3951 BBY)

> **Status:** Authoritative Design & Interface Contract for ALL 9 `StarfighterMission` Sorties, the Custom Pirate Cargo Freighter Boarding Interior, the Flexible Cockpit-Attached Boarding Umbilical, and the Post-Mission Questgiver / Galactic Economy System.
> **Clean-Room & Legal Compliance (`LEGAL.md` / `PR-SCL v1.0`):** 100% original 3951 BBY writing, original mechanics, and procedural Cycles-baked 3D assets. Zero retail KOTOR II dialogue text, scripts, textures, or models are copied into repository source or asset folders. Canonical KOTOR II planet names and module codes (e.g., `202TEL`, `301NAR`, `403DXN`, `003EBO`) are used solely for read-in-place engine compatibility.
> **Engine Scope Note:** All new Rust modules and hooks live strictly inside `tsl-render` (`engine/render/src/`), interoperating cleanly with existing `tsl-sim` types (`StarfighterMission`, `SpaceLoadout`, `GalacticEconomy`, `AmbushResolution`) and persistent `GLOBALVARS.res` globals (`<= 21` ASCII bytes) without modifying `engine/sim/`.

---

## 1. Executive Master Table — All 9 Space Missions

Every single mission has a **distinct space-combat mechanic** (zero generic wave-clear duplicates), an **exact KOTOR II discovery planet/module/questgiver**, clear **Flexible Boarding Umbilical** integration where applicable, and a **playable post-mission boarding interior or branching questgiver ending dialogue** tied to **Galactic Faction Economic Superiority** and **G0-T0's Republic Stabilization Calculus**.

| # | `StarfighterMission` Variant | Tier / Pacing | Unique Space Objective & Signature Mechanic | Exact Discovery Location, Module & NPC Questgiver | Umbilical / Boarding? | Post-Mission Scene / Ending Dialogue | Primary Economy & G0-T0 Impact |
| :-: | :--- | :--- | :--- | :--- | :---: | :--- | :--- |
| **1** | `TelosExchangeAmbush` | Required Story (`1` wave + Scuttle Wing, ~2 min) | **Disarm Armed Supply Frigates + Flexible Umbilical Cockpit Breach**: Strip turrets/launchers on *Iron Ledger* & *Velvet Tariff*, clear *Kraal Vex* + Scuttle Wing, then either clamp **Flexible Boarding Umbilical** onto *Iron Ledger*'s cockpit, escort to TSF, let flee, or plunder. | **Telos IV — Citadel Station, Entertainment 081** (`202TEL`, TSF Sector) — **TSF Inspector Varek** (`pr_pir_varek`) | **GRANTS UMBILICAL (`PR_SPC_UMBILICAL=1`) + FLAGSHIP BOARDING** | **Custom Pirate Cargo Freighter Interior** (`space_boarding.rs`: Umbilical Breach -> Party Select -> Cockpit -> Cargo Bay -> Capt. Skarrk Vess [Trandoshan] & 5-Crew Force Sight Lineup) -> **Varek Debrief** | `REP +18`, `EXC -18`, `STAB +16..+20` (or `STAB -8` on Plunder) |
| **2** | `OnderonBlockade` | Required Story (`1` wave, ~2 min) | **Orbital Civil War Crossfire + Dxun Atmospheric Escape Corridor**: Survive Vaklu's separatist interceptors & *Capt. Tarkan Vex* as Royalist/civilian IFF fractures; either sprint into the **Dxun Escape Vector** (`421DXN`) or break the blockade (`505OND`). | **Onderon/Dxun Orbit** (Story Trigger `421DXN` / `505OND`); contract replay via **Capt. Riiken** (`501OND` Iziz Spaceport) / **Merchant Quarter** (`502OND`) | No (Blockade Break / Atmospheric Dive) | **Context-Aware Ending**: Dxun Canopy Descent Debrief (Atton & Kreia, `003EBO`) OR **Capt. Riiken Royalist Debrief** (`501OND`) | `REP +16`, `MND +4..+12`, `STAB +14` |
| **3** | `PeragusDebris` | Optional (`3` waves, ~5 min) | **Chain-Reaction Peragian Fuel Pockets + Salvage Barge Coupling**: Lure Exchange/Czerka scavengers near **6 Volatile Fuel Pockets** for `185 m` chain-blast wipes without incinerating **3 Republic Fuel Barges**, then close-lock Jump Beacons (`<= 115 m`) before tugs steal them! | **Telos IV — Citadel Station, Dock Module 126** (`201TEL`) — **Chief Fuel Engineer Daro Vekk** (cross-linked via `202TEL` / `003EBO` HoloNet) | No (Magnetic Salvage Tow Beacons) | **Chief Engineer Daro Vekk Debrief** (`201TEL`) with **Jana Lorso (Czerka)** black-market hijack branch | `REP +14`, `EXC -6`, `STAB +10..+12` (or Czerka `EXC +12`, `STAB -8`) |
| **4** | `RepublicConvoyEscort` | Big Fleet (`5` waves, ~8 min) | **Gravity-Well Interdictor Breakout + Anti-Capital Torpedo Intercept**: Destroy **3 Interdictor Gravity-Well Pylons** pinning the *Swiftsure* battleship *RNS Resolute* & 3 relief freighters so its **Hyperspace Jump Charge** reaches `100%`, while shooting down mid-flight red **Heavy Torpedoes** fired by Sith/raider bombers! | **Telos IV — Citadel Station, Dock Module 126** (`201TEL`, Republic Navy Dispatch) — **Cmdr. Harlan Corvus** (Admiral Onasi's liaison) | No (Fleet Escort & Jump Breakout) | **Cmdr. Harlan Corvus & *RNS Resolute* Hololink Debrief** (`201TEL` / `003EBO`), scaling with surviving transports | `REP +24`, `EXC -8`, `STAB +18..+20` (Major G0-T0 surge!) |
| **5** | `DxunMandalorianRaid` | Optional (`3` waves, ~5 min) | **Basilisk Atmospheric Drop-Floor Intercept + *Kandosii* Ventral Trench Run**: Intercept diving **Basilisk War Droids** above Dxun's orange **Atmospheric Drop Floor** (`Y = -260 m`) for **Honor Score**, defeat *Mandalore's Vanguard*, then fly a close-range **Ventral Trench Run** (`<= 140 m`) under the *Kandosii* dreadnought to tag 3 Beskar-shielded **Heat Vent Capacitors**! | **Dxun — Mandalorian Camp** (`403DXN`, Command Circle) — **Mandalore (Canderous Ordo)** & **Kelborn** | No (Live-Fire Neo-Crusader War Trial) | **Mandalore & Kelborn Command Circle Debrief** (`403DXN`) — shapes Clan Ordo frontier patrol doctrine | `MND +24..+28`, `REP +10`, `STAB +12..+14` |
| **6** | `NarShaddaaConvoy` | Optional (`3` waves, ~5 min) | **Stealth Transponder ID-Scanning + Shell Freighter Interdiction**: Fly close (`<= 150 m`, Stealth Baffles recommended) to **Scan** disguised yellow freighters in crowded orbital traffic to unmask hidden **IGBC/Exchange Shell Runners** without harming neutral refugee haulers; disable lead carrier drives & seize the **Encrypted IGBC Ledger**! | **Nar Shaddaa — Docks** (`303NAR`, Pylon 3) — **Auditor Nerris Sol** (alternate Umbilical mod via **Tienn Tubb** in `301NAR` Refugee Landing Pad for `750 CR`) | **ALT UMBILICAL SELLER (`301NAR`) + OPTIONAL BREACH** | **Optional Shell Freighter Boarding** (Capt. Vorko Drell [Aqualish]) OR **Auditor Nerris Sol Debrief** (`303NAR`) | `REP +16`, `EXC -16`, `STAB +14..+16` |
| **7** | `NalHuttaYachtHeist` | Optional (`3` waves, ~5 min) | **Sensor-Buoy Stealth Grid + Precision Vault-Clamp Sniping + Hot Extraction**: Neutralize/evade **4 Sweeping Hutt Sensor Buoys**, snipe **3 Belly Vault Clamps** off the gilded *Minstrel* pleasure yacht to jettison & scoop **Telos Fuel Bearer-Bond Pods**, beat *Vogga's Enforcer*, then sprint through the **Gold Hyperspace Extraction Ring**! | **Nar Shaddaa — Docks, Vogga's Warehouse** (`303NAR`) — **Vogga the Hutt** (via Majordomo **Domo**) | **OPTIONAL BREACH** (Hutt Fuel Tender *Gilded Tithe*) | **Optional Fuel Tender Boarding** (Capt. Sssk-Mor [Trandoshan]) -> **Vogga & Domo Chamber Debrief** (`303NAR`) | `HUT -20`, `REP +12`, `EXC +10`, `STAB +12..+16` |
| **8** | `ExchangeShadowFleet` | Big Fleet (`5` waves, ~8 min) | **Cloaking Stealth Yacht Hunter + EMP De-Cloak Relays + Stasis Web Mines**: G0-T0's hijacked *Vision*-class stealth flagship phases into **Stygium Cloak** every `22 s`; blast **3 Cloak Relay Satellites** to trigger `450 m` **EMP De-Cloak Bursts** (`1.5x` crit window) while dodging/purging **Stasis Web Mines** & *Twin Suns Prime*! | **Ebon Hawk — Main Hold** (`003EBO`, after `351NAR`) — **G0-T0** (fallback: **Bao-Dur Subspace Intercept** in `301NAR` / `306NAR`) | No (Stealth Flagship De-Cloak Hunt) | **G0-T0 Strategic Economic Debrief** (`003EBO`) + **Live G0-T0 Republic Stabilization Dividend Check** (`55%/75%/90%`) | `REP +22`, `EXC -24`, `STAB +14..+16` |
| **9** | `UnknownRegionsVanguard` | Big Boss (`8` waves / `4` phases, ~15 min) | **4-Phase True Sith *Centurion* Dreadnought Siege**: (P1) Smash **3 Dark-Side Resonance Obelisks** to break Battle-Meditation Phase Lock -> (P2) Evade sweeping crimson **Axial Proton Beams** & strip batteries -> (P3) Kill **Repair Drones** + *Lord Malakor* -> (P4) Breach cracked ventral trench to shatter exposed **Hypermatter Reactor Core** + *Darth Kaelen*! | **Ebon Hawk — Navicomputer** (`003EBO`, unlocked via **Dantooine `602DAN`/`605DAN`** or **Korriban `701KOR`** Revan fragment) — **T3-M4 & Kreia** | No (Deep-Space Dreadnought Super-Boss) | **Ebon Hawk War-Council Scene** (`003EBO`: Kreia, T3-M4, Atton & G0-T0) on Revan's True Sith warning | `REP +22`, `MND +12..+20`, `STAB +18..+22` |

---

## 2. Flexible Boarding Umbilical Modification & Galaxy Map Progression

### 2.1 Lore & Engineering Basis (3951 BBY)
Just as the **Peragus Mining Facility** docked to the Republic *Hammerhead*-class cruiser *Harbinger* via an accordion-ribbed flexible emergency transfer umbilical, **TSF Inspector Varek** (`202TEL`) and **Tienn Tubb** (`301NAR`) provide a combat-adapted **Flexible Magnetic Boarding Umbilical** mounted onto the *Ebon Hawk*'s port dorsal/side airlock collar:
- **Purpose:** Extends a reinforced, pressure-sealed, articulated bellows tube straight onto a disabled freighter's **reinforced cockpit airlock hatch** (`cockpit hatch breach`), bypassing heavily fortified cargo doors and placing the Exile's boarding team immediately inside the hostile crew's **2–4 seat soot-stained cockpit** before advancing aft into the cargo hold.
- **Persistent Global:** `PR_SPC_UMBILICAL` (`u8` in `GLOBALVARS.res`: `0` = Not Installed, `1` = Installed & Pressurized).
- **How Acquired in RPG Campaign:**
  1. **Primary Path (`202TEL` Citadel Station):** Accepting **TSF Inspector Varek**'s Telos Asteroid Belt Ambush warrant grants a free TSF Impound Bay requisition; Bao-Dur mounts the flexible umbilical on the *Ebon Hawk* (`PR_SPC_UMBILICAL = 1`).
  2. **Alternate Path (`301NAR` Nar Shaddaa):** Players who visit Nar Shaddaa before completing Telos's TSF warrant can commission **Tienn Tubb** (Refugee Landing Pad transponder/hull mechanic) to weld a salvaged Corellian flexible boarding umbilical for `750 CR` (`PR_SPC_UMBILICAL = 1`).
  3. **Standalone Arcade / Playtest Mode:** Launching `--starfighter telos`, `--space-board`, or any boarding-eligible mission directly from CLI defaults `umbilical_installed = true` so the full boarding workflow is immediately playable.

### 2.2 Galaxy Map Display (`gui_galaxy.rs`)
When viewing any discovered space contract on the Ebon Hawk Galaxy Map (`galaxymap_p.gui`):
- **Header & Origin Line:** Shows exact `[ORIGIN: <Planet> (<Module>) - <Questgiver>]` (e.g., `ORIGIN: TELOS CITADEL (202TEL) - TSF INSPECTOR VAREK`).
- **Unique Objective Line:** Shows `[OBJECTIVE: <Unique Space Objective Title>]` so every mission communicates its distinct gameplay loop before launch.
- **Umbilical Readiness Badge** (shown on top telemetry strip and on boarding-eligible mission briefs):
  - Installed: `[UMBILICAL: ARMED - COCKPIT BREACH READY]` (cyan-violet `#9A6CFF`)
  - Not Installed: `[UMBILICAL: UNINSTALLED - SEE VAREK 202TEL OR TIENN 301NAR]` (amber `#F5B841`)
- **G0-T0 Economy & Stability Status:** Preserves and enhances the existing top telemetry strip (`REP STABILITY %`, `DOMINANT FACTION`, `G0-T0 ACTIVE PERK`, and `CONTRACTS: X/9` — note: update count display from `/8` to `/9` so all 9 missions are accurately reflected!).

---

## 3. Deep Design Specification — All 9 Missions

> **HUD Font Rule:** All in-flight HUD strings, radio callouts, and dialogue text MUST use clean 7-bit ASCII (use `--`, `->`, `'`, `"`, no curly quotes or em-dashes in runtime strings) so the bitmap arcade HUD renders every glyph crisply.

### Mission 1: `TelosExchangeAmbush` — *TELOS BELT: TSF EXCHANGE AMBUSH*
- **Discovery:** Telos IV, Citadel Station Entertainment Module 081 (`202TEL`, TSF Liaison Corridor) — **TSF Inspector Varek** (`pr_pir_varek`). Unlocks `TelosExchangeAmbush` on Galaxy Map AND installs the **Flexible Boarding Umbilical** (`PR_SPC_UMBILICAL = 1`).
- **Space Objective & Mechanics (`space_combat.rs`):**
  1. Engage Exchange smuggling convoy: 2 armed Supply Frigates (*Iron Ledger* [KT-400] and *Velvet Tariff* [Lethisk], 4 hardpoints each: Dorsal/Ventral Turrets + Port/Starboard Missile Launchers) + 8 escort fighters including Ace **Kraal Vex**.
  2. Strip all hardpoints without vaporizing *Iron Ledger*'s hull, then eliminate the 3-fighter **Exchange Scuttle Wing** reinforcement wave.
  3. **Upgraded Flexible Boarding Umbilical Docking Cue:**
     - Once at least 1 intact frigate (*Iron Ledger*) is disarmed AND all escort + Scuttle Wing fighters are eliminated (or waved off), a pulsing **Amethyst-Cyan Cockpit Docking Cone** projects `34 m` ahead of *Iron Ledger*'s bow cockpit viewport (`cockpit_dock_pos = lead.pos + lead.orient * Vec3::new(0.0, 4.0, -34.0)`).
     - HUD objective banner updates to: **`EXTEND FLEXIBLE BOARDING UMBILICAL -> IRON LEDGER COCKPIT [K / START+LB / FLY INTO CONE]`**.
     - Flying inside `125 m` of `cockpit_dock_pos` (or pressing `[K]` / `Start+LB` once within `350 m` and clear of fighters) fills `boarding_lock_progress` `0% -> 100%`, rendering a **3D ribbed flexible umbilical tether mesh** snapping from the *Ebon Hawk* to *Iron Ledger*'s cockpit airlock!
     - Atton radio: `"COCKPIT HATCH LOCKED! FLEXIBLE UMBILICAL PRESSURIZED -- PICK YOUR TEAM AND BREACH IRON LEDGER!"`
     - `post_sortie_handoff()` returns `PostSortieHandoff::BoardingModule { mission: TelosExchangeAmbush, frigate_name: "IRON LEDGER" }`.
  4. **Alternative Space Resolutions Retained:**
     - *Standard TSF Escort*: Escort disarmed frigates into Telos Arrest Corridor without boarding -> `QuestgiverEnding` (Varek Commendation).
     - *Dark Side Plunder*: Vaporize frigate hulls & scoop floating Contraband Pods -> `QuestgiverEnding` (Varek Fury / Black-Market Fence).
     - *Light Side Mercy*: Press `[J]` once morale breaks to let fleeing crews escape -> `QuestgiverEnding` (Varek Grudging Mercy).
- **Post-Mission Scene:** Transitions straight into the **Custom Pirate Cargo Freighter Interior (`space_boarding.rs`)** detailed in **Section 4**, followed by **TSF Inspector Varek's Debrief (`space_quests.rs`)**!

---

### Mission 2: `OnderonBlockade` — *ONDERON ORBITAL BLOCKADE*
- **Discovery:** Mandatory Story Intercept on first approach to Onderon (`421DXN`) and during the Iziz Civil War return (`505OND`). Also unlocked as an orbital patrol contract via **Captain Riiken** (`501OND`, Iziz Spaceport Gate) after landing in Iziz.
- **Space Objective & Mechanics (`space_combat.rs`):**
  1. Preserve existing iconic orbital chaos: Vaklu separatist starfighters, Onderon gunships, **Capt. Tarkan Vex [ACE]**, and Royalist *Hammerhead* cruiser *Talia's Bulwark* initially Blue then shifting into chaotic crossfire as Vaklu's jamming scrambles orbital IFF.
  2. Dual objective clarity in HUD:
     - On `421DXN` (or standalone): **`BREAK VAKLU BLOCKADE OR REACH DXUN ESCAPE CORRIDOR`**.
     - On `505OND`: **`SHATTER VAKLU INTERCEPTOR SCREEN TO CLEAR IZIZ APPROACH`** (Dxun escape suppressed).
  3. **Polish Mechanic — Orbital IFF Jammer Beacon:** Destroying *Capt. Tarkan Vex* clears Vaklu's orbital jamming, restoring friendly Royalist *Hammerhead* fire support for the cleanup pass.
- **Post-Mission Ending Dialogue (`space_quests.rs`):**
  - **Branch 1 (`escaped_to_dxun == true`):** **Atton & Kreia Emergency Descent Debrief** (`003EBO` cockpit):
    - *Choice 1 [Light]*: "Lock onto the clearest landing ridge and keep power to shields -- nobody dies on this descent." (`+6 LS`, `+600 CR` salvage, `STAB +8`).
    - *Choice 2 [Neutral]*: "Set us down deep under the jungle canopy. Let Vaklu think we burned up in atmosphere." (`+800 CR`, `MND +6`, `STAB +10`).
    - *Choice 3 [Dark]*: "Dump auxiliary power to the cannons and rake their pursuit picket on the way down." (`+6 DS`, `+1,000 CR`, `MND +4`, `STAB +4`).
  - **Branch 2 (`!escaped_to_dxun`):** **Captain Riiken Royalist Debrief** (`501OND` Iziz Spaceport hololink):
    - *Choice 1 [Light — Royalist Charter]*: Turn over Vaklu's orbital flight logs to Queen Talia without fee (`+12 LS`, `+1,800 CR`, `REP +16`, `EXC -4`, `STAB +14`, perk: `ROYALIST SHIELD PATCH`).
    - *Choice 2 [Neutral — Dxun Pact]*: Share Vaklu's patrol vectors with both Talia and Mandalore's jungle scouts (`+1,800 CR`, `REP +10`, `MND +12`, `STAB +12`).
    - *Choice 3 [Dark — Blockade Toll]*: Charge Iziz merchant houses an emergency "orbital clearance tariff" (`+12 DS`, `+2,900 CR`, `REP -6`, `HUT +10`, `STAB -6`).

---

### Mission 3: `PeragusDebris` — *PERAGUS DRIFT: VOLATILE FUEL BARGE SALVAGE*
- **Discovery:** Telos IV — Citadel Station, Dock Module 126 (`201TEL`, Republic Fuel Authority Desk) — **Chief Fuel Engineer Daro Vekk** (also flagged via Citadel HoloNet newsflash after Peragus destruction).
- **Space Objective & Mechanics (`space_combat.rs`):**
  - **Unique Mechanic 1 — 6 Volatile Peragian Fuel Pockets (`FuelPocket`):**
    - Glowing unstable amber-green mineral/vapor clusters suspended across the shattered Peragus asteroid field (`hp: 35.0`, `blast_radius: 185.0`, `blast_damage: 420.0`).
    - Shooting a pocket ignites a massive amber-emerald shockwave ring (`ShockRingFx`) that instantly obliterates scavenger fighters within `185 m` and tears `420` damage off the *Exchange Fuel Salvage Cruiser*!
    - **Hazard Tension:** Any **Republic Fuel Barge** within `140 m` of a detonated pocket takes `65%` hull damage (or explodes if already damaged). Players lure scavengers *away* from barges and *into* pockets!
  - **Unique Mechanic 2 — 3 Drifting Republic Fuel Barges (`SalvageBarge`):**
    - *Barge Aurek-1*, *Barge Besh-2*, *Barge Cresh-3* (`hull: 320.0`, rendered via `SpaceModelId::TibannaTanker` / `ClassViHauler`).
    - Scavenger waves attempt to tow/destroy them. Flying within `115 m` of a barge for `3.5 s` locks a **Telos Jump Beacon** (`tagged = true`), firing cyan beacon strobes and auto-jumping the barge safely to Citadel Station!
  - **HUD Objective Readout:**
    - `FUEL BARGES TAGGED: X/3 (ALIVE: Y/3)`
    - `VOLATILE FUEL POCKETS: N ACTIVE [SHOOT TO CHAIN-BLAST]`
    - `SCAVENGER CRUISER + CMDR. KESTREL [ACE]`
  - **Win Condition:** Eliminate the *Exchange Fuel Salvage Cruiser* & scavenger waves (Waves 1–3) OR tag all 3 Fuel Barges and clear *Cmdr. Kestrel [ACE]*. Bonus `+400 CR` per surviving tagged barge!
- **Post-Mission Ending Dialogue (`space_quests.rs`):**
  - **Speaker:** **Chief Fuel Engineer Daro Vekk** (`201TEL`) — interrupted mid-transmission by **Czerka Officer Jana Lorso** offering a private salvage buyout!
  - *Choice 1 [Light — Citadel & Ithorian Reserve]*: Route all tagged barges directly to Telos Restoration hydro-plants (`+12 LS`, `+1,000 CR` + `400*barges`, `REP +14`, `EXC -6`, `STAB +12`, perk: `PERAGIAN COOLANT BAFFLES`).
  - *Choice 2 [Neutral — Open Republic Customs]*: Auction surplus reserves through Citadel customs under G0-T0's price-stability guidelines (`+1,500 CR` + `300*barges`, `REP +10`, `EXC -2`, `STAB +10`).
  - *Choice 3 [Dark — Czerka Black-Market Divert]*: Sell the jump codes to Jana Lorso and let Citadel rationing spike (`+12 DS`, `+2,500 CR` + `350*barges`, `REP -10`, `EXC +12`, `STAB -8`).

---

### Mission 4: `RepublicConvoyEscort` — *CORELLIAN TRADE SPINE: SWIFTSURE INTERDICTOR BREAKOUT*
- **Discovery:** Telos IV — Citadel Station, Dock Module 126 (`201TEL`, Republic Naval Dispatch) — **Commander Harlan Corvus** (Admiral Carth Onasi's Outer Rim Logistics Liaison; also referenced by TSF Inspector Varek in `202TEL`).
- **Space Objective & Mechanics (`space_combat.rs`):**
  - **Unique Mechanic 1 — 3 Interdictor Gravity-Well Pylons (`GravityWellNode`) & Hyperspace Charge:**
    - Friendly ***Swiftsure*-class Republic Battleship (*RNS Resolute*)** + **3 Corellian Relief Transports** (`DynamicMerchant` / `ClassViHauler`) are trapped inside a shimmering violet-blue **Gravity-Well Interdiction Dome**.
    - Three armored **Interdictor Pylon Buoys** (`hp: 260.0`, `shield: 140.0`, placed around the convoy perimeter at `700–1,100 m`) suppress the battleship's hyperdrive.
    - Hyperspace Charge Rate: `0%/s` with 3 pylons alive -> `1.2%/s` with 2 alive -> `2.6%/s` with 1 alive -> `5.5%/s` with 0 pylons alive (reaches `100%` cleanly once pylons + **Darth Vexis [ACE]** are cleared!).
  - **Unique Mechanic 2 — Shootable Anti-Capital Heavy Torpedoes (`CapitalTorpedo`):**
    - Heavy Sith/raider gunships in Waves 1–5 fire slow-moving (`110 m/s`), brightly glowing crimson-orange **Anti-Capital Heavy Torpedoes** straight toward *RNS Resolute* and the 3 Relief Transports.
    - Each torpedo is targetable and shootable (`hp: 24.0`, generous `22 m` intercept hitbox) — shooting one triggers **`TORPEDO INTERCEPTED! (+250 PTS)`** and prevents `180` shield/hull damage to the flagship!
  - **HUD Objective Readout:**
    - `GRAVITY-WELL PYLONS: X/3 LEFT`
    - `RNS RESOLUTE JUMP CHARGE: NN% | TRANSPORTS ALIVE: Y/3`
    - `INCOMING CAPITAL TORPEDOES: K [INTERCEPT!]` (flashes red when `K > 0`)
  - **Win Condition:** Destroy all 3 Gravity-Well Pylons, defeat *Darth Vexis [ACE]*, and hold until *RNS Resolute* Jump Charge reaches `100%` (while *RNS Resolute* remains intact!).
- **Post-Mission Ending Dialogue (`space_quests.rs`):**
  - **Speaker:** **Commander Harlan Corvus** (`201TEL`) & **Captain Merrin of *RNS Resolute*** (hololink):
  - *Choice 1 [Light — Unconditional Relief]*: Waive privateer hazard fees so every credit buys Restoration shields (`+14 LS`, `+2,200 CR` + `300*transports`, `REP +24`, `EXC -8`, `HUT -6`, `STAB +20`, perk: `REPUBLIC NAVAL SHIELD CAPACITOR`).
  - *Choice 2 [Neutral — Privateer Commission]*: Claim standard Republic Naval commission and share raider transit telemetry (`+2,600 CR` + `250*transports`, `REP +22`, `EXC -6`, `STAB +18`, triggers G0-T0 Stabilization milestone check!).
  - *Choice 3 [Dark — Salvage Extortion]*: Tractor a damaged relief freighter's sealed military arms crate before jump (`+12 DS`, `+3,900 CR`, `REP -8`, `EXC +10`, `STAB -6`).

---

### Mission 5: `DxunMandalorianRaid` — *DXUN ORBIT: MANDALORE'S BASILISK GAUNTLET & KANDOSII TRIAL*
- **Discovery:** Dxun — Mandalorian Camp (`403DXN`, Command Circle) — **Mandalore (Canderous Ordo)** & **Kelborn** (unlocked once the Exile earns standing in the Mandalorian Camp).
- **Space Objective & Mechanics (`space_combat.rs`):**
  - **Unique Mechanic 1 — Atmospheric Drop-Floor Basilisk Intercept (`drop_floor_y = -260.0`):**
    - Waves 1–2 launch **Basilisk War Droids** diving aggressively toward Dxun's glowing orange **Atmospheric Drop Floor** (`Y = -260 m`) to simulate an orbital planetary assault!
    - Intercepting each Basilisk *above* the Drop Floor awards **`+150 HONOR`** and increments `basilisks_intercepted`; any Basilisk crossing `Y < -260 m` breaks through to the canopy (`basilisks_landed += 1`, reducing Honor rank).
  - **Unique Mechanic 2 — *Kandosii* Ventral Trench Run (`KandosiiVentNode` x 3):**
    - In Wave 3, Mandalore's flagship ***Kandosii*-class Dreadnought (*Iron Fist*)** locks its Beskar-laced dorsal plating (`dorsal_armored = true` — long-range standoff fire does only `15%` chip damage) and opens **3 Ventral Reactor Heat Vents** along its recessed belly trench!
    - Player must dive **underneath the *Kandosii* within `165 m`**, threading defensive flak bursts to tag all 3 glowing orange **Heat Vent Capacitors** with non-lethal live-fire ion telemetry hits (while dueling **Mandalore's Vanguard [ACE]**!).
  - **HUD Objective Readout:**
    - `MANDALORIAN HONOR: NNN PTS (BASILISKS INTERCEPTED: X/Y)`
    - `ATMO DROP FLOOR: -260M | KANDOSII VENTRAL VENTS TAGGED: Z/3`
  - **Win Condition:** Tag all 3 *Kandosii* Ventral Heat Vents and defeat *Mandalore's Vanguard [ACE]* (scoring **Beskar Distinction** if `basilisks_landed <= 1`).
- **Post-Mission Ending Dialogue (`space_quests.rs`):**
  - **Speaker:** **Mandalore (Canderous Ordo)** & **Kelborn** (`403DXN` Command Circle):
  - *Choice 1 [Light — Frontier Protectorate]*: Urge Mandalore to guard Republic Outer Rim trade lanes against Sith & Exchange raiders (`+10 LS`, `+2,400 CR`, `MND +24`, `REP +10`, `STAB +14`, perk: `BESKAR HULL WEAVE`).
  - *Choice 2 [Neutral — Warrior's Trial]*: Accept Clan Ordo's salute and their custom thruster/seeker calibration without political strings (`+2,400 CR` + `400` Honor Bonus, `MND +26`, `STAB +12`).
  - *Choice 3 [Dark — Neo-Crusader Tribute]*: Encourage the clans to levy protection tribute from weak Republic border worlds (`+12 DS`, `+3,500 CR`, `MND +28`, `REP -12`, `STAB -8`).

---

### Mission 6: `NarShaddaaConvoy` — *NAR SHADDAA ORBIT: IGBC SHELL CONVOY & TRANSPONDER HEIST*
- **Discovery:** Nar Shaddaa — Docks (`303NAR`, Pylon 3) — **Auditor Nerris Sol** (whistleblowing InterGalactic Banking Clan clerk hiding from Exchange enforcers). **Alternate Umbilical Vendor:** **Tienn Tubb** (`301NAR` Refugee Landing Pad) offers to install the **Flexible Boarding Umbilical** (`PR_SPC_UMBILICAL = 1`) for `750 CR` if not yet obtained from TSF Inspector Varek!
- **Space Objective & Mechanics (`space_combat.rs`):**
  - **Unique Mechanic 1 — Close-Range Transponder ID-Scanning (`ShellFreighterScan`):**
    - 5 orbital cargo haulers cruise through Nar Shaddaa's busy docking lanes marked initially as Yellow **`UNKNOWN FREIGHTER`**: **3 are armed IGBC/Exchange Shell Runners** (*Ledger-1*, *Ledger-2*, *Ledger-3*) and **2 are innocent Refugee Relief Transports**!
    - Flying within `155 m` of any `UNKNOWN FREIGHTER` automatically runs a **2.5-second Transponder Slicer Scan** (progress ring + cyan scanner beam!). Engaging **Stealth Baffles (`[R]`)** lets you scan silently before escorts scramble!
    - Scan resolves freighter to either **RED `IGBC SHELL RUNNER` (Hostile)** or **BLUE `REFUGEE HAULER` (Friendly)**. Firing on an unscanned/innocent Refugee Hauler incurs `-500 PTS` & `+8 Dark Side`.
  - **Unique Mechanic 2 — Disable Shell Carrier & Optional Umbilical Breach:**
    - Neutralize the 3 exposed Shell Runners, defeat **Red Krayt [ACE]**, and cripple the *Exchange Heavy Carrier*'s Ion Engines to release the **Encrypted IGBC Ledger Pod** (tractor pickup within `105 m`) — OR if `umbilical_installed == true`, clamp onto the disabled shell freighter *Ledger-1* for an **Optional Boarding Breach** (Capt. Vorko Drell [Aqualish] variant in `space_boarding.rs`)!
  - **HUD Objective Readout:**
    - `FREIGHTERS SCANNED: S/5 | SHELL RUNNERS EXPOSED: E/3`
    - `IGBC LEDGER VAULT: LOCKED / EXTRACTED | REFUGEES SAFE: R/2`
- **Post-Mission Ending Dialogue (`space_quests.rs`):**
  - **Speaker:** **Auditor Nerris Sol** (`303NAR` Docks):
  - *Choice 1 [Light — HoloNet Whistleblower]*: Publish the decrypted IGBC shell ledgers publicly, breaking Exchange rent monopolies in Nar Shaddaa's Refugee Sector (`+14 LS`, `+1,500 CR`, `REP +16`, `EXC -16`, `STAB +14`, perk: `SULLUSTAN TRANSPONDER SCRAMBLER`).
  - *Choice 2 [Neutral — Republic Treasury Transfer]*: Quietly route seized escrow accounts to Republic Citadel bonds & G0-T0's stability audit (`+2,000 CR`, `REP +14`, `EXC -8`, `STAB +16`).
  - *Choice 3 [Dark — Banking Clan Blackmail]*: Use the shell codes to extort the Banking Clan directors for personal hush-money (`+14 DS`, `+3,500 CR`, `EXC +14`, `HUT +6`, `STAB -8`).

---

### Mission 7: `NalHuttaYachtHeist` — *HUTT SPACE: GILDED YACHT VAULT BREACH*
- **Discovery:** Nar Shaddaa — Docks, Vogga's Warehouse (`303NAR`) — **Vogga the Hutt** (via Majordomo **Domo**). Vogga discloses his Nal Hutta rival (**Grakkus the Gilded**) is hoarding Telos fuel bearer-bonds aboard a luxury yacht convoy and agrees to secure Telos fuel contracts if you break Grakkus's monopoly.
- **Space Objective & Mechanics (`space_combat.rs`):**
  - **Unique Mechanic 1 — 4 Sweeping Hutt Customs Sensor Buoys (`SensorBuoy`):**
    - Four golden orbital sensor satellites sweep `280 m` radar cones around the convoy. Sniping them early (or slipping through in **Stealth Baffles `[R]`**) prevents Grakkus's *Chelandion* Heavy Cruiser from calling in an extra Cartel Bounty Wing!
  - **Unique Mechanic 2 — 3 Belly Vault Clamps on the Gilded Yacht (`VaultClamp`):**
    - Instead of blindly annihilating the escorted gilded *Minstrel* pleasure yacht (*Sovereign's Greed*), target its **3 Glowing Gold Belly Vault Clamps** (`hp: 115.0` each). Each severed clamp ejects a shimmering **Telos Fuel Bearer-Bond Pod** (`+600 CR` each, tractor-scooped within `105 m`)!
    - Destroying the yacht hull directly still counts, but burns 2 of the 3 bearer-bond pods (`-1,200 CR` salvage).
  - **Unique Mechanic 3 — Hot Hyperspace Extraction Ring (`ExtractionGate`):**
    - Once all 3 Vault Clamps are popped (or the *Chelandion* cruiser + **Vogga's Enforcer [ACE]** fall), a glowing golden **Hyperspace Extraction Ring** opens `850 m` starboard! Fly through the ring at high speed (or optionally clamp on with the Flexible Umbilical to board Grakkus's fuel tender *Gilded Tithe*!) to complete the heist!
  - **HUD Objective Readout:**
    - `SENSOR BUOYS SILENCED: B/4 | VAULT CLAMPS POPPED: C/3`
    - `FUEL BEARER-BONDS SCOOPED: P/3 | EXTRACTION RING: LOCKED / OPEN (XXX M)`
- **Post-Mission Ending Dialogue (`space_quests.rs`):**
  - **Speaker:** **Domo & Vogga the Hutt** (`303NAR` Vogga's Chamber):
  - *Choice 1 [Light — Telos Ironclad Fuel Charter]*: Bind Vogga to a fixed-tariff Republic fuel contract for Telos Citadel using the seized bearer-bonds as leverage (`+12 LS`, `+2,600 CR`, `REP +12`, `HUT -20`, `EXC +4`, `STAB +16`).
  - *Choice 2 [Neutral — Smuggler's Split]*: Trade Grakkus's ledger to Vogga for permanent Telos deliveries and a gilded thruster core (`+3,000 CR`, `HUT -14`, `EXC +10`, `STAB +12`, perk: `HUTT GILDED AFTERBURNER COIL`).
  - *Choice 3 [Dark — Cartel Shakedown]*: Pocket the bearer-bonds and threaten to hand Vogga's own warehouse manifests to TSF unless he pays double (`+14 DS`, `+4,400 CR`, `HUT -24`, `EXC +16`, `STAB -4`).

---

### Mission 8: `ExchangeShadowFleet` — *NAR SHADDAA HIGH ORBIT: G0-T0'S VISION — CLOAKED HUNTER-KILLER*
- **Discovery:** Ebon Hawk Main Hold (`003EBO`, after escaping `351NAR` G0-T0's Yacht) — **G0-T0** (revealing that a rogue Exchange splinter syndicate seized a *Vision*-class stealth hull and is sabotaging Republic customs relays over Nar Shaddaa). Fallback discovery if G0-T0 is not yet aboard: **Bao-Dur Subspace Intercept** on Nar Shaddaa (`301NAR` / `306NAR`).
- **Space Objective & Mechanics (`space_combat.rs`):**
  - **Unique Mechanic 1 — Active Stygium Cloaking Flagship + 3 EMP De-Cloak Relay Satellites (`CloakRelay`):**
    - The *Vision*-class stealth command yacht alternates between **VISIBLE** and **STYGIUM CLOAKED** (every `22 s` while any Cloak Relay survives). While cloaked, its hull shimmers translucent cyan-ghost, missile seekers lose lock, and it repositions to flank the *Ebon Hawk*!
    - Three orbiting **Exchange Cloak Relay Satellites** (`hp: 190.0`, `shield: 90.0`) anchor the field. Destroying a relay (or hitting it with **Ion Pulse**) unleashes a `450 m` **EMP De-Cloak Burst** that rips *Vision* out of cloak for `30 s` and applies a **`1.5x EXPOSED CORE`** damage multiplier! Once all 3 relays are destroyed, *Vision* can NEVER re-cloak!
  - **Unique Mechanic 2 — Stasis Web Mines (`StasisMine`):**
    - **Twin Suns Prime [ACE]** and stealth corvettes scatter glowing emerald **Stasis Web Mines** (`trigger_radius: 75 m`). Clipping one triggers a `3.5 s` tractor-drag (`speed * 0.45`) that can be broken instantly by popping **Chaff Flares `[C]`** or **Force Reflex `[F]`**, or avoided by shooting the mines!
  - **HUD Objective Readout:**
    - `VISION STEALTH STATUS: [CLOAKED - BREAK RELAYS!] / [EXPOSED 1.5X DMG: XXs]`
    - `CLOAK RELAYS: R/3 | STASIS MINES ACTIVE: M | TWIN SUNS PRIME [ACE]`
  - **Win Condition:** Destroy all 3 Cloak Relays, defeat *Twin Suns Prime [ACE]*, and shatter *Vision*'s subsystems & hull across Waves 1–5.
- **Post-Mission Ending Dialogue (`space_quests.rs`):**
  - **Speaker:** **G0-T0** (`003EBO` Main Hold) — explicitly reads current `GalacticEconomy` (`republic_stability`, `dominant_faction`) and announces Republic stabilization status + dividend tier!
  - *Choice 1 [Light — Republic Naval Customs]*: Surrender the captured Stygium cloak-relay schematics to Admiral Onasi's Republic Fleet (`+14 LS`, `+2,800 CR`, `REP +22`, `EXC -24`, `STAB +16`).
  - *Choice 2 [Neutral — G0-T0 Stabilization Calculus]*: Fold the rogue splinter's treasury into G0-T0's Republic Stabilization Reserve (`+3,200 CR`, `REP +18`, `EXC -12`, `STAB +14`, perk: `STYGIUM STEALTH BAFFLES +30% COOLING`, +G0-T0 Influence!).
  - *Choice 3 [Dark — Syndicate Takeover]*: Siphon the splinter faction's bounty escrow into your own coffers and mount their cloak capacitors (`+14 DS`, `+4,600 CR`, `EXC -18`, `HUT +10`, `STAB -6`).

---

### Mission 9: `UnknownRegionsVanguard` — *UNKNOWN REGIONS RIM: TRUE SITH CENTURION DREADNOUGHT (4-PHASE SUPER-BOSS)*
- **Discovery:** Ebon Hawk Cockpit / Navicomputer (`003EBO`) — **T3-M4 & Kreia**, unlocked after uncovering Revan's encrypted Outer Rim astrogation fragment on **Dantooine (`602DAN` / `605DAN`)** or **Korriban (`701KOR`)** (or via HoloNet deep-space distress pulse once 3+ space sorties are cleared).
- **Space Objective & Mechanics (`space_combat.rs`):**
  - Upgrades the existing `4`-phase / `8`-wave boss battle with **4 bespoke boss mechanics**, one per phase:
    - **Phase 1 (Waves 1–2) — Sith Battle-Meditation Phase Lock (`ResonanceObelisk` x 3):** The *Centurion* Dreadnought's hull is shielded by an ancient crimson-violet barrier projected by **3 Orbiting Dark-Side Resonance Obelisks** (`hp: 240.0` each). Shatter all 3 Obelisks + clear outer picket fighters to drop Phase Lock!
    - **Phase 2 (Waves 3–4) — Telegraphed Axial Proton Beam Sweeps (`BeamSweep`):** Every `18 s`, the Dreadnought charges a `3.0 s` crimson targeting laser along its forward bow (`WARNING: AXIAL PROTON BEAM CHARGING -- BREAK VECTOR!`), then fires a `4.0 s` devastating beam lance (`65 dmg/s` if inside the `38 m` beam cylinder — dodge with High-G turn or duck into a nebula cloud!). Strip Shield Generator & Port/Starboard Turbolasers.
    - **Phase 3 (Waves 5–6) — Hangar Repair Drones + *Lord Malakor [ACE]*:** Hangar bays open, launching **Lord Malakor [ACE]** AND **4 Sith Hull Repair Drones** orbiting the Dreadnought (regenerating `+22 hull/s` each until destroyed!). Clear the Repair Drones and bring down Lord Malakor.
    - **Phase 4 (Waves 7–8) — Exposed Hypermatter Reactor Core + *Darth Kaelen [ROYAL ACE]*:** Reactor Overdrive cracks open the ventral hull trench, exposing the pulsing **Hypermatter Reactor Core** (`boss_core_exposed = true`, `2.0x` damage from Proton Torpedoes & Ion Pulse!) while *Darth Kaelen* leads a desperate final wing. Shattering the core triggers a multi-stage capital chain-explosion!
  - **HUD Objective Readout:**
    - `BOSS PHASE X/4: <PHASE OBJECTIVE TAG>`
    - `OBELISKS: O/3` (P1) | `BEAM SWEEP: CHARGING/ACTIVE!` (P2) | `REPAIR DRONES: D/4` (P3) | `VENTRAL REACTOR CORE EXPOSED!` (P4)
- **Post-Mission Ending Scene (`space_quests.rs`):**
  - **Playable Ebon Hawk War-Council Dialogue (`003EBO`)** featuring **Kreia, T3-M4, Atton, and G0-T0**:
  - *Choice 1 [Light — Warn the Republic]*: Transmit the True Sith vanguard logs and hyperlane charts to Admiral Carth Onasi and the Republic Senate Defense Committee (`+18 LS`, `+3,000 CR`, `REP +22`, `MND +12`, `STAB +22`, perk: `REVAN MASTERWORK FLIGHT TUNERS`).
  - *Choice 2 [Undivided — Silent Vigilance]*: Seal the True Sith charts inside T3-M4's core and share them only with Mandalore and trusted allies so panic does not shatter the fragile Republic (`+3,200 CR`, `+1 Undivided Point`, `REP +14`, `MND +20`, `STAB +18`, perk: `TRUE SITH REACTOR OVERCLOCK`).
  - *Choice 3 [Dark — Claim the Dreadnought's Power]*: Strip the Centurion's dark-side resonance crystal and weapon schematics for your own dominion (`+18 DS`, `+4,800 CR`, `EXC +14`, `MND +10`, `STAB +8`, perk: `SITH PROTON OVERDRIVE`).

---

## 4. Custom Pirate Cargo Freighter Boarding Module Script & Scene Spec

This section governs BOTH **`@freighter-artist`** (`assets/space_interiors/`) and **`@boarding-module`** (`engine/render/src/space_boarding.rs`).

### 4.1 3D Interior Architecture & Spatial Flow (`assets/space_interiors/`)
Inspired by classic KOTOR I/II ship interiors (*Harbinger*, *Endar Spire*, *G0-T0's Yacht*, *Ravager*), reimagined as a **gritty, oxidized, discolored, soot-stained, unkempt pirate cargo freighter**:
- **Coordinate System:** Right-handed **Y-up** (`glTF 2.0` / `wgpu` standard, matching `build_ebon_hawk_cockpit.py`), `-Z` forward toward bow cockpit viewports, `+Z` aft toward the cargo bay, `+X` starboard, `+Y` up.
- **Files Produced by `@freighter-artist`:**
  - `assets/space_interiors/pirate_freighter_interior.glb`
  - `assets/space_interiors/layout_manifest.json`
- **Four Connected Spatial Zones:**
  1. **Flexible Boarding Umbilical (`Z = -17.0 .. -10.5`, clamped directly onto the Cockpit Forward/Port Airlock Collar):** Ribbed accordion bellows rings, glowing amber/violet pressure seals, scuff-marked deck grating, magnetic locking jaws gripping the freighter's scarred cockpit bulkhead.
  2. **2–4 Crew Soot-Stained Cockpit (`Z = -10.5 .. -3.5`, width `~7.0 m`):** Cramped bridge with 2–4 mismatched patched flight chairs, cracked glowing amber/green CRT consoles, overhead dangling conduits, soot streaks radiating from a scorched breaker panel, reinforced scarred viewports looking out into deep space/asteroids, and a heavy pressurized **Aft Blast Bulkhead Door** (`cockpit_door_pos`).
  3. **Short Grime-Streaked Pressure Corridor (`Z = -3.5 .. +0.5`):** Flickering crimson hazard strobe, oil puddles, corroded bulkhead ribs leading straight into the main cargo hold.
  4. **Unkempt Oxidized Cargo Bay (`Z = +0.5 .. +16.5`, width `~14.0 m`, height `~6.0 m`):** Rusted curved structural hull ribs, discolored mustard/rust hull plates, oil stains, soot-blackened exhaust vents, mismatched Exchange/smuggler crates, jury-rigged overhead cargo crane & catwalk, blinking amber hazard beacons, and an unobstructed **Central Lineup Deck** (`Z = +7.5 .. +12.5`) where the alien pirate captain and 5 crew members stand cleanly separated for inspection, Force Sight aura reading, dialogue, or combat!

### 4.2 Exact JSON Manifest Schema (`assets/space_interiors/layout_manifest.json`)
```json
{
  "version": 1,
  "coord_system": "right_handed_y_up_gltf",
  "glb_file": "pirate_freighter_interior.glb",
  "umbilical_entry_pos": [0.0, 0.0, -14.5],
  "player_spawn_pos": [0.0, 0.0, -12.0],
  "party_spawn_positions": [
    [-1.4, 0.0, -13.2],
    [1.4, 0.0, -13.2]
  ],
  "cockpit_bounds": { "min": [-3.5, 0.0, -10.5], "max": [3.5, 3.6, -3.5] },
  "cockpit_door_pos": [0.0, 0.0, -3.5],
  "cargo_bay_bounds": { "min": [-7.0, 0.0, 0.5], "max": [7.0, 6.2, 16.5] },
  "leader_pos": [0.0, 0.0, 9.2],
  "crew_lineup_positions": [
    [-4.4, 0.0, 11.4],
    [-2.2, 0.0, 11.4],
    [0.0, 0.0, 11.8],
    [2.2, 0.0, 11.4],
    [4.4, 0.0, 11.4]
  ],
  "walkable_aabbs": [
    { "name": "umbilical_tube", "min": [-1.8, 0.0, -16.0], "max": [1.8, 2.8, -10.2] },
    { "name": "cockpit_deck", "min": [-3.2, 0.0, -10.2], "max": [3.2, 3.4, -3.2] },
    { "name": "aft_corridor", "min": [-1.8, 0.0, -3.2], "max": [1.8, 3.0, 0.8] },
    { "name": "cargo_bay_deck", "min": [-6.4, 0.0, 0.8], "max": [6.4, 6.0, 15.8] }
  ],
  "camera_presets": {
    "umbilical_breach": { "pos": [0.0, 1.8, -15.6], "target": [0.0, 1.4, -8.0], "fov_deg": 62.0 },
    "cockpit_overview": { "pos": [-2.6, 2.3, -4.4], "target": [0.0, 1.2, -9.8], "fov_deg": 60.0 },
    "cargo_bay_wide": { "pos": [0.0, 3.2, 2.2], "target": [0.0, 1.5, 11.0], "fov_deg": 58.0 },
    "leader_closeup": { "pos": [1.3, 1.75, 6.4], "target": [0.0, 1.55, 9.2], "fov_deg": 42.0 },
    "force_sight_lineup": { "pos": [0.0, 2.4, 4.8], "target": [0.0, 1.4, 11.4], "fov_deg": 64.0 }
  }
}
```
> **Sync Rule:** `@boarding-module` MUST load coordinates dynamically from `assets/space_interiors/layout_manifest.json` at runtime, using the exact schema above as its fallback struct defaults if the JSON is not present on disk!

### 4.3 Interactive Boarding Sequence (`BoardingPhase`)
1. **`UmbilicalBreachIntro`** (`~2.2 s` or press `Space`/`Enter`/`A` to advance): Camera peers down the glowing ribbed **Flexible Boarding Umbilical** clamped straight into the soot-streaked pirate cockpit airlock hatch; steam hisses as magnetic clamps seal (`CLAMPS LOCKED -- PRESSURE EQUALIZED -- COCKPIT HATCH UNSEALED`).
2. **`PartySelect`** (KOTOR II-style Umbilical Breach Party Picker):
   - Player chooses **2 Companions** (up/down + toggle, `Enter`/`A` to confirm) from:
     - **Atton Rand** — *Scoundrel Instinct*: Spots hidden holdout weapons (flags Gorrak's concealed disruptor!) + snarky smuggler dialogue.
     - **Kreia** — *Master of Echoes*: Amplifies Persuade/Force Persuade checks + philosophical commentary on justice vs mercy.
     - **Bao-Dur** — *Tech Specialist*: Overrides jammed cockpit bulkhead fast + recovers `+350 CR` ship salvage from the cargo crane.
     - **T3-M4** — *Slicer Utility*: Decrypts *Iron Ledger*'s flight recorder in the cockpit for `+500 CR` + hard proof of Skarrk Vess's crimes!
     - **HK-47** — *Assassination Protocols*: `+25%` boarding combat accuracy/crit + enthusiastic commentary if you execute guilty meatbags.
     - **Visas Marr** — *Miraluka Sight*: Deepens **Force Sight** clarity (reveals hidden motive text on EVERY crew member immediately!).
     - **Handmaiden / Disciple** — *Tactical Discipline*: Grants `+20%` defense in skirmishes + strengthens TSF Arrest intimidation.
     - **Mandalore** — *Shock Trooper*: Intimidates pirate crew into dropping rifles without a fight (`+20%` boarding skirmish firepower).
     - **G0-T0** — *Syndicate Auditor*: Identifies high-value Exchange bearer-crates (`+450 CR`) and evaluates Republic economic fallout live.
3. **`CockpitWalk`** (Walkable 3D Cockpit Exploration):
   - Player + 2 selected companions step out of the umbilical into the **2–4 seat soot-stained cockpit**.
   - Optional quick interactive console (**Scorched Flight Recorder** — inspect for crime manifest evidence; T3-M4 or Bao-Dur extracts full TSF logs automatically!).
   - Walk aft (`W/A/S/D` or left stick) to the **Aft Cargo Blast Door** (`cockpit_door_pos`) and press `[E]`/`[Enter]`/`[A]` to breach into the Cargo Bay!
4. **`CargoBayConfrontation`** (Alien Pirate Leader KOTOR II Dialogue):
   - Camera transitions to `cargo_bay_wide` -> `leader_closeup` as **Captain Skarrk Vess** (*Trandoshan*, flagship Telos mission) lowers his scatter-blaster with a rasping hiss while his 5 crew stand arrayed behind him on the rusted lineup deck.
5. **`ForceSightLineup`** (Signature Force Sight Inspection & Selective Execution Mode):
   - Toggled via dialogue choice `[Force Sight] Line up the entire crew. Let the Force show me who spilled blood.` (or `[F]` key!).
   - Visual shader/overlay switches to deep violet-indigo **Force Sight Vision**, rendering vivid **3D Alignment Aura Shells + Floating Inspection Tags** around all 6 pirates (Captain + 5 crew):
     - **Burning Crimson Aura (`CrewAura::CrimsonGuilty`)**: Dishonest murderers & lethal saboteurs.
     - **Muted Pale-Grey Aura (`CrewAura::GreyAccomplice`)**: Complicit non-violent smugglers / forgers.
     - **Radiant Pale-Blue Aura (`CrewAura::BlueInnocent`)**: Coerced / press-ganged innocent deckhands & captives.
   - Player cycles through all 6 individuals (`Left/Right` or `1..6` or click), reads their spoken plea vs. **Force Sight Truth Read** (+ companion interjection!), and assigns an individual verdict: **`[EXECUTE]`**, **`[DETAIN FOR TSF]`**, or **`[RELEASE / SPARE]`**, then triggers **`[CARRY OUT JUDGMENT]`**.
6. **`BoardingSkirmish`** (Optional Short Tactical Resolution):
   - Triggered if the player picks **Kill All & Loot** (or if Skarrk Vess refuses arrest without Persuade/Mandalore intimidation) — crisp interactive tactical confrontation with your 2 selected companions before looting the cargo vault!
7. **`ResolutionSummary`**:
   - Displays full KOTOR II Boarding Verdict Report (verdicts per crew member, alignment shift, credits, XP, item/ship perk, Galactic Economy & G0-T0 Stability delta) and hands off cleanly to the questgiver debrief or back to the *Ebon Hawk*!

### 4.4 Flagship Cast & Force Sight Culpability Lineup (`TelosExchangeAmbush` — *Iron Ledger*)

| Slot | Name & Title | Species | Force Sight Aura | True Culpability & Spoken Alibi | Optimal Lawgiver Verdict |
| :-: | :--- | :--- | :---: | :--- | :---: |
| **Leader** (`leader_pos`) | **Captain Skarrk Vess** (Pirate Captain) | **Trandoshan** (Male) | **CRIMSON** (`good_evil: 10`) | **GUILTY (Capital Murder & Piracy).** Claims he is "just a contracted freight runner hauling ore." Force Sight reveals cold predatory glee -- he ordered a TSF customs cutter vented into vacuum and shot two Restoration med-techs himself. | **`EXECUTE`** (or `DETAIN`) |
| **Crew 0** (`lineup[0]`) | **Gorrak "Tusk" Bral** (Chief Gunner) | **Aqualish** (Male) | **CRIMSON** (`good_evil: 12`) | **GUILTY (Mass Murder).** Growls that he "only followed turret telemetry." Force Sight burns scarlet -- he deliberately fired concussion salvos into a civilian Telos shuttle and is palming a concealed holdout disruptor (Atton calls it out!). | **`EXECUTE`** (or `DETAIN`) |
| **Crew 1** (`lineup[1]`) | **Vexla Ryn** (Quartermaster / Chemist) | **Twi'lek** (Female) | **CRIMSON** (`good_evil: 18`) | **GUILTY (Lethal Sabotage).** Insists she is merely the ship's medic tending wounded hands. Force Sight reveals venomous malice -- she laced Telos Restoration kolto crates with lethal nerve-spice analogs to bleed Citadel clinics dry. | **`EXECUTE`** (or `DETAIN`) |
| **Crew 2** (`lineup[2]`) | **Tarnis Krell** (Astrogator / Slicer) | **Duros** (Male) | **GREY** (`good_evil: 48`) | **NON-VIOLENT ACCOMPLICE.** Admits openly he forged Exchange transponder keys for a 12% cut, but never killed anyone and secretly copied the Exchange shell accounts to bargain with TSF. Force Sight confirms anxious honesty -- greedy, not murderous. | **`DETAIN FOR TSF`** |
| **Crew 3** (`lineup[3]`) | **Jekka Noll** (Press-Ganged Mechanic) | **Human** (Female) | **BLUE** (`good_evil: 82`) | **INNOCENT (Coerced Debt-Laborer).** Taken off Nar Shaddaa's Refugee Quad to work off her brother's medical debt. Force Sight shines clear pale-blue -- she secretly cracked *Iron Ledger*'s port turret coolant line during the dogfight to help you disable the guns! | **`RELEASE / SPARE`** |
| **Crew 4** (`lineup[4]`) | **Boro-Lin** (Captive Hydroponics Loader) | **Ithorian** (Male) | **BLUE** (`good_evil: 90`) | **INNOCENT (Abducted Witness).** Seized from an Ithorian Restoration barge after witnessing Skarrk Vess execute the TSF customs inspector; carries the dead inspector's shattered badge hidden in his boot. Force Sight radiates calm, fearful innocence. | **`RELEASE / SPARE`** |

#### Optional Boarding Variants for Secondary Umbilical Missions
When boarding via the Flexible Umbilical in **`NarShaddaaConvoy`** (*Ledger-1*) or **`NalHuttaYachtHeist`** (*Gilded Tithe*), `space_boarding.rs` swaps the cast table cleanly onto the exact same `leader_pos` + `crew_lineup_positions[5]` deck:
- **`NarShaddaaConvoy` (*Ledger-1*):** Leader **Captain Vorko Drell** (*Aqualish*, Crimson) + 2 Crimson Exchange enforcers, 1 Grey IGBC accountant, 2 Blue press-ganged Nar Shaddaa refugee loaders.
- **`NalHuttaYachtHeist` (*Gilded Tithe*):** Leader **Captain Sssk-Mor** (*Trandoshan*, Crimson) + 2 Crimson Cartel heavy gunners, 1 Grey Hutt fuel broker, 2 Blue indentured deckhands.

### 4.5 Complete Branching Dialogue Tree (`TelosExchangeAmbush` — Cargo Bay Confrontation)

All text below is 100% original 3951 BBY writing (`LEGAL.md` compliant) and ASCII-clean:

- **Node `N0_ENTRY` — Captain Skarrk Vess (Trandoshan):**
  > *(Skarrk Vess racks his heavy scatter-blaster with a dry reptilian rasp, scales catching the flickering amber cargo strobe as soot drifts down from the scorched overhead vents.)*
  > "Hsssk... A flexible umbilical straight through my cockpit airlock. Bold boarding work, Jedi -- or mercenary. My guns are slag and my drives are cold. Name your price, take two crates of ore, and unclamp before the Exchange notices we are late."
  - **Companion Interjection (if present):**
    - *Atton:* "Watch the Aqualish on the left -- his thumb is hovering over a holdout disruptor under his belt."
    - *T3-M4:* "Dwooo-bweep! *(Cockpit logs decrypted: three Republic hulls logged as 'terminated' on this ship's flight recorder.)*"
    - *Kreia:* "Look past the lizard's bargain. Fear and blood-guilt do not smell the same on every soul in this hold."
    - *HK-47:* "Query: Master, may I begin by perforating the scaly organic? His tone suggests severe disrespect toward our boarding etiquette."
  - **Player Replies:**
    1. **`[Force Sight]` "Line your crew up across the deck. Every one of you. The Force will tell me who spilled blood."** -> Enters **`BoardingPhase::ForceSightLineup`** (`N2_LINEUP_INTRO`).
    2. **`[Light Side / TSF Warrant]` "Drop your weapons, Skarrk. You and your crew are under arrest under Telos Security Force authority."** -> Goes to **`N1_ARREST_CHECK`**.
    3. **`[Dark Side]` "I do not take prisoners, and I am not leaving with just two crates. Kill them all and strip the hold."** -> Goes to **`N3_SLAUGHTER_CONF`**.
    4. **`[Investigate]` "Before I decide anything -- explain the TSF customs transponder ping coming from your own cockpit log."** -> Goes to **`N0B_CONFRONT_LIE`** (Skarrk snarls & shifts blame to his crew, unlocking `[Persuade]` bonus on arrest or immediate transition to `ForceSightLineup`).

- **Node `N1_ARREST_CHECK` — Captain Skarrk Vess:**
  > "Arrest? In a TSF brig? Hsssk -- the Exchange pays better for dead witnesses than jailed ones, Jedi. Why should I hand my claws over to Citadel cuffs?"
  - **Player Replies:**
    1. **`[Persuade / Force Persuade / Mandalore / Handmaiden]` "Your escorts are ash, your hull is ours, and half your crew will not die for you. Stand down and live to see trial."** -> Skarrk drops weapon -> **`BoardingOutcome::ArrestedAllForTsf`** (`+16 LS`, `+2,400 CR`, `REP +18`, `EXC -18`, `STAB +16`).
    2. **`[Force Sight]` "Then step aside and let me separate the killers from the hostages myself."** -> Enters **`BoardingPhase::ForceSightLineup`**.
    3. **`[Combat]` "Fine. We disarm you the hard way -- stun settings, take the survivors alive."** -> Brief non-lethal **`BoardingSkirmish`** -> **`BoardingOutcome::ArrestedAllForTsf`**.

- **Node `N2_LINEUP_INTRO` — Force Sight Tribunal Active (`VIDEO_EFFECT_FORCESIGHT` style overlay):**
  > *(The rusted cargo bay dims into stark astral indigo. Six distinct auras flare along the central deck: three burning jagged CRIMSON -- Captain Skarrk Vess, the Aqualish gunner Gorrak Bral, and the Twi'lek chemist Vexla Ryn; one muted smoke-GREY around the Duros astrogator Tarnis Krell; and two clear pale-BLUE flames shivering around the mechanic Jekka Noll and the Ithorian captive Boro-Lin.)*
  - **Visas Marr (if in party):** "I see them clearly, my friend. Three drown in cold violence; one trades in greed alone; two are bound here against their will."
  - **Interactive Lineup Controls:**
    - Inspect any of the 6 crew (`1..6` / `Left/Right`) to read their spoken plea AND Force Sight Aura Revelation.
    - Toggle each person's verdict: `EXECUTE` | `DETAIN FOR TSF` | `RELEASE / SPARE`.
    - Quick Presets available for fast playtesting OR deliberate per-person judgment:
      - `[EXECUTE ONLY THE CULPABLE (3 RED), DETAIN GREY, FREE INNOCENTS (2 BLUE)]` -> **`BoardingOutcome::ForceSightLawgiver`**!
      - `[DETAIN ALL FOR TSF, FREE INNOCENTS]` -> **`BoardingOutcome::ForceSightMerciful`**.
      - `[CONFIRM CUSTOM VERDICTS]` -> Evaluates exact `kills_guilty` & `kills_innocent`:
        - `kills_guilty == 3 && kills_innocent == 0` -> **`ForceSightLawgiver`** (`+2,900 CR`, `+1,500 XP`, `+1 Undivided Point`, `REP +20`, `EXC -22`, `STAB +20`, item: *Telos Magistrate's Focusing Lens*).
        - `kills_guilty == 0 && kills_innocent == 0` -> **`ForceSightMerciful`** (`+14 LS`, `+2,400 CR`, `+1,200 XP`, `REP +18`, `EXC -18`, `STAB +16`).
        - `kills_innocent > 0` -> **`ForceSightFlawed`** (`+12 DS`, `+1,800 CR`, `+800 XP`, `REP +4`, `EXC -10`, `STAB +4`, warning from Visas/Bao-Dur).

- **Node `N3_SLAUGHTER_CONF` — Captain Skarrk Vess:**
  > "Hsssk! A Jedi with a butcher's eyes! Gun decks are dead, boys -- grab the scatter-blasters and bleed them on the crates!"
  - Transitions into **`BoardingSkirmish`** (hostile lethal combat) -> **`BoardingOutcome::KilledAllAndLooted`** (`+20 DS`, `+3,800 CR`, `+1,100 XP`, `REP -8`, `EXC -10`, `HUT +8`, `STAB -8`, item: *Exchange Disruptor Carbine* + *Smuggler's Ion Capacitor*).

---

## 5. Crisp Rust Interface Contract (Zero-Conflict Swarm Architecture)

All modules below reside in crate `tsl-render` (`engine/render/src/`). Authors MUST honor these exact names, types, and module boundaries so every file compiles cleanly on first integration.

### 5.1 Module Ownership Map
| Module File | Owner | Consumes | Exposes |
| :--- | :--- | :--- | :--- |
| `engine/render/src/space_combat.rs` | `@space-mechanics` | `tsl_sim::phase_d::*`, `tsl_sim::telos_ambush::AmbushResolution` | `StarfighterState`, `MissionObjectiveKind`, `MissionObjectiveState`, `PostSortieHandoff`, `SortieOutcomeSummary` |
| `engine/render/src/space_boarding.rs` | `@boarding-module` | `tsl_sim::phase_d::StarfighterMission`, `assets/space_interiors/*`, `crate::phase_d_arcade::Hud2D` | `BoardingState`, `BoardingPhase`, `BoardingOutcome`, `BoardingResult`, `BoardingLayoutManifest`, `CompanionId`, `CrewAura`, `CrewVerdict`, `PirateCrewMember` |
| `engine/render/src/space_quests.rs` | `@boarding-module` | `tsl_sim::phase_d::*`, `tsl_sim::script::Runner`, `crate::space_combat::SortieOutcomeSummary`, `crate::space_boarding::BoardingResult` | `MissionQuestSpec`, `SpaceQuestEndingState`, `EndingDialogueOutcome`, `mission_quest_spec`, `all_mission_quest_specs`, `ending_dialogue_for`, `has_umbilical_installed`, `install_umbilical`, `discover_for_module_and_npc`, `apply_ending_outcome`, `GLOBAL_SPC_UMBILICAL` |
| `engine/render/src/phase_d_arcade.rs` | `@space-mechanics` | `space_combat`, `space_boarding`, `space_quests` | Arcade run loop wiring (`Starfighter -> Boarding -> EndingDialogue -> Debrief`), `run_space_boarding_standalone`, `run_space_quest_ending_standalone` |
| `engine/render/src/lib.rs`, `main.rs`, `gui_galaxy.rs`, `gui_dialog.rs`, `playsim.rs` | `@rpg-integrator` | `space_boarding`, `space_quests`, `phase_d_arcade` | Module declarations in `lib.rs`, CLI flags (`--space-board [mission]`, `--space-quest <mission>`), Galaxy Map metadata/umbilical badges, RPG world questgiver hooks & persistence |

### 5.2 Shared Types in `space_combat.rs` (`@space-mechanics`)
```rust
/// Identifies the bespoke gameplay mechanic active for each of the 9 missions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissionObjectiveKind {
    TelosUmbilicalAmbush,       // Disarm frigates + flexible cockpit umbilical dock / arrest / flee / plunder
    OnderonBlockadeBreak,       // Civil war IFF crossfire + Dxun atmospheric escape corridor
    PeragusFuelChainSalvage,    // 6 Volatile Peragian fuel pockets + 3 Republic salvage barges
    RepublicInterdictorBreak,   // 3 Gravity-well pylons + RNS Resolute jump charge + torpedo intercepts
    DxunBasiliskTrenchTrial,    // Basilisk atmospheric drop-floor honor + Kandosii ventral trench run
    NarShaddaaTransponderScan,  // Close-range freighter ID-scan + IGBC shell runner ledger heist
    NalHuttaVaultHeist,         // 4 Hutt sensor buoys + 3 yacht belly vault clamps + extraction ring
    ExchangeStealthCloakHunt,   // Cloaking Vision flagship + 3 EMP de-cloak relays + stasis web mines
    UnknownRegionsBossSiege,    // 4-phase Centurion: obelisks -> beam sweep -> repair drones -> exposed core
}

/// Compact deterministic summary emitted when a space sortie concludes, consumed by
/// `space_boarding.rs`, `space_quests.rs`, `phase_d_arcade.rs`, and `playsim.rs`.
#[derive(Clone, Debug)]
pub struct SortieOutcomeSummary {
    pub mission: StarfighterMission,
    pub won: bool,
    pub score: u32,
    pub bounty_credits: u32,
    pub loot_credits: u32,
    pub dark_side_points: u16,
    pub ace_killed: bool,
    pub escaped_to_dxun: bool,
    pub ambush_resolution: tsl_sim::telos_ambush::AmbushResolution,
    pub umbilical_docked: bool,
    /// Mission-specific primary counter (e.g. barges tagged, transports saved, honor score,
    /// freighters scanned, vault pods collected, relays shattered, boss phase reached).
    pub objective_metric: u32,
    pub objective_metric_max: u32,
    pub objective_grade_note: String,
}

/// Tells `phase_d_arcade.rs` and `playsim.rs` what interactive scene follows space combat.
#[derive(Clone, Debug)]
pub enum PostSortieHandoff {
    /// Player defeated or aborted; show standard debrief/retry.
    DebriefOnly,
    /// Flexible Boarding Umbilical locked onto hostile cockpit -> launch `space_boarding.rs`!
    BoardingModule {
        mission: StarfighterMission,
        frigate_name: &'static str,
        sortie: SortieOutcomeSummary,
    },
    /// Mission resolved in space -> launch questgiver ending dialogue / aftermath scene in `space_quests.rs`!
    QuestgiverEnding {
        mission: StarfighterMission,
        sortie: SortieOutcomeSummary,
    },
}
```
Required methods on `StarfighterState`:
- `pub fn objective_kind(&self) -> MissionObjectiveKind`
- `pub fn set_umbilical_installed(&mut self, installed: bool)`
- `pub fn umbilical_installed(&self) -> bool`
- `pub fn sortie_outcome_summary(&self) -> SortieOutcomeSummary`
- `pub fn post_sortie_handoff(&self) -> PostSortieHandoff`

### 5.3 Shared Types in `space_boarding.rs` (`@boarding-module`)
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardingPhase {
    UmbilicalBreachIntro,
    PartySelect,
    CockpitWalk,
    CargoBayConfrontation,
    ForceSightLineup,
    BoardingSkirmish,
    ResolutionSummary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CompanionId {
    Atton,
    Kreia,
    BaoDur,
    T3M4,
    Hk47,
    Visas,
    Handmaiden,
    Disciple,
    Mandalore,
    G0T0,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrewAura {
    CrimsonGuilty,
    GreyAccomplice,
    BlueInnocent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrewVerdict {
    Undecided,
    Execute,
    DetainForTsf,
    ReleaseInnocent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardingOutcome {
    KilledAllAndLooted,
    ArrestedAllForTsf,
    ForceSightLawgiver,
    ForceSightMerciful,
    ForceSightFlawed,
}

#[derive(Clone, Debug)]
pub struct BoardingResult {
    pub mission: StarfighterMission,
    pub outcome: BoardingOutcome,
    pub selected_party: [CompanionId; 2],
    pub credits_delta: i32,
    pub xp_delta: i32,
    pub light_delta: i32,
    pub dark_delta: i32,
    pub undivided_points: u8,
    /// `(d_rep_stability, d_republic, d_exchange, d_hutt, d_mandalorian)`
    pub econ_shift: (i16, i16, i16, i16, i16),
    pub bonus_item: Option<&'static str>,
    pub kills_guilty: u8,
    pub kills_innocent: u8,
    pub detained_count: u8,
    pub released_count: u8,
    pub summary_headline: String,
    pub summary_lines: Vec<String>,
}
```
Required API on `BoardingState`:
- `pub fn new(mission: StarfighterMission, has_force_sight: bool) -> Self`
- `pub fn load_manifest_or_default() -> BoardingLayoutManifest`
- `pub fn toggle_companion(&mut self, id: CompanionId) -> bool`
- `pub fn confirm_party(&mut self) -> bool`
- `pub fn toggle_force_sight(&mut self)`
- `pub fn set_crew_verdict(&mut self, slot: usize, verdict: CrewVerdict)`
- `pub fn apply_lawgiver_preset(&mut self)`
- `pub fn commit_lineup_judgment(&mut self) -> Option<BoardingOutcome>`
- `pub fn choose_dialogue_reply(&mut self, index: usize)`
- `pub fn step(&mut self, dt: f32, keys: &std::collections::HashSet<winit::keyboard::KeyCode>)`
- `pub fn handle_key_pressed(&mut self, key: winit::keyboard::KeyCode)`
- `pub fn is_finished(&self) -> bool`
- `pub fn result(&self) -> Option<&BoardingResult>`
- `pub fn render_2d_overlay(&self, hud: &mut crate::phase_d_arcade::Hud2D, width: f32, height: f32)`
- `pub fn active_camera_pose(&self) -> (glam::Vec3, glam::Vec3, f32)`

### 5.4 Shared Types in `space_quests.rs` (`@boarding-module`)
```rust
/// Persistent `GLOBALVARS.res` number global (`0` = none, `1` = Flexible Boarding Umbilical installed).
pub const GLOBAL_SPC_UMBILICAL: &str = "PR_SPC_UMBILICAL";
/// Per-mission ending resolution globals (`PR_SPC_END_0` .. `PR_SPC_END_8`, all <= 12 ASCII bytes).
pub const GLOBAL_SPC_END: [&str; 9] = [
    "PR_SPC_END_0", "PR_SPC_END_1", "PR_SPC_END_2",
    "PR_SPC_END_3", "PR_SPC_END_4", "PR_SPC_END_5",
    "PR_SPC_END_6", "PR_SPC_END_7", "PR_SPC_END_8",
];

#[derive(Clone, Debug)]
pub struct MissionQuestSpec {
    pub mission: StarfighterMission,
    pub index: usize,
    pub planet_name: &'static str,
    pub module_code: &'static str,
    pub location_detail: &'static str,
    pub questgiver_name: &'static str,
    pub questgiver_tag: &'static str,
    pub discovery_rule: &'static str,
    pub grants_umbilical: bool,
    pub supports_boarding: bool,
    pub unique_objective_title: &'static str,
    pub unique_objective_summary: &'static str,
    pub ending_scene_title: &'static str,
    pub econ_preview: &'static str,
}

#[derive(Clone, Debug)]
pub struct EndingDialogueChoice {
    pub label: String,
    pub alignment_tag: &'static str, // "[LIGHT]", "[NEUTRAL]", "[UNDIVIDED]", "[DARK]"
    pub outcome: EndingDialogueOutcome,
}

#[derive(Clone, Debug)]
pub struct EndingDialogueOutcome {
    pub resolution_code: u8,         // 1=Light, 2=Neutral/Undivided, 3=Dark, 4=Lawgiver
    pub credits_delta: i32,
    pub xp_delta: i32,
    pub light_delta: i32,
    pub dark_delta: i32,
    pub undivided_delta: u8,
    pub econ_shift: (i16, i16, i16, i16, i16),
    pub upgrade_perk: Option<&'static str>,
    pub goto_comment: &'static str,
    pub epilogue_text: String,
}
```
Required free functions & `SpaceQuestEndingState` API:
- `pub fn mission_quest_spec(mission: StarfighterMission) -> &'static MissionQuestSpec`
- `pub fn all_mission_quest_specs() -> &'static [MissionQuestSpec; 9]`
- `pub fn mission_index(mission: StarfighterMission) -> usize`
- `pub fn has_umbilical_installed(runner: &tsl_sim::script::Runner) -> bool`
- `pub fn install_umbilical(runner: &mut tsl_sim::script::Runner)`
- `pub fn discover_for_module_and_npc(runner: &mut tsl_sim::script::Runner, module: &str, npc_tag: Option<&str>) -> Vec<StarfighterMission>`
- `pub fn ending_dialogue_for(mission: StarfighterMission, sortie: &crate::space_combat::SortieOutcomeSummary, boarding: Option<&crate::space_boarding::BoardingResult>) -> SpaceQuestEndingState`
- `pub fn apply_ending_outcome(runner: &mut tsl_sim::script::Runner, mission: StarfighterMission, outcome: &EndingDialogueOutcome)`
- `SpaceQuestEndingState`: `handle_key_pressed`, `select_choice(idx)`, `is_finished()`, `chosen_outcome() -> Option<&EndingDialogueOutcome>`, `render_2d_overlay(&self, hud: &mut crate::phase_d_arcade::Hud2D, width: f32, height: f32)`

### 5.5 CLI & Playtest Entry Points (`main.rs` & `playtest_all_space.ps1`)
- `redemption --starfighter <mission>` — Flies the mission with its unique objective; on victory automatically transitions into **Pirate Cargo Freighter Boarding (`space_boarding.rs`)** when docked via Flexible Umbilical, or straight into the **Questgiver Ending Dialogue (`space_quests.rs`)**!
- `redemption --space-board [mission]` — Jumps straight into the playable **Pirate Cargo Freighter Boarding Module** (default: `telos`; supports `telos`, `nar`, `hutt`) for instant boarding + Force Sight lineup testing & screenshot verification!
- `redemption --space-quest <mission>` — Jumps straight into any mission's **Post-Mission Questgiver Ending Dialogue / War-Council Scene** (supports all 9 mission names) for instant branching choice & G0-T0 economy testing!
- `playtest_all_space.ps1` — Updated menu offering direct jumps to all 9 unique sorties, the Pirate Cargo Freighter boarding module (`--space-board telos`), and any mission's ending dialogue (`--space-quest <name>`).

---

## 6. Verification Checklist (For `@verifier`)
1. **Spec Coverage:** Every one of the 9 `StarfighterMission` variants has a unique `MissionObjectiveKind`, deterministic space-combat unit test, exact discovery planet/module/NPC in `space_quests.rs`, and a branching post-mission boarding scene or questgiver ending dialogue.
2. **Pirate Freighter Interior:** `assets/space_interiors/pirate_freighter_interior.glb` and `layout_manifest.json` load cleanly with flexible cockpit-attached umbilical, 2–4 seat soot-stained cockpit, discolored rusted cargo bay, and 1 leader + 5 crew lineup positions with zero clipping.
3. **Force Sight Lineup Accuracy:** Toggling Force Sight clearly separates the 3 Crimson guilty pirates (Skarrk Vess, Gorrak Bral, Vexla Ryn), 1 Grey accomplice (Tarnis Krell), and 2 Blue innocents (Jekka Noll, Boro-Lin); executing only the 3 guilty yields `BoardingOutcome::ForceSightLawgiver`.
4. **Galaxy Map & Persistence:** `gui_galaxy.rs` shows `CONTRACTS: X/9`, origin questgiver, unique objective, G0-T0 Republic Stabilization, and `UMBILICAL: ARMED / UNINSTALLED` badge; `PR_SPC_UMBILICAL` and `PR_SPC_END_0..8` persist cleanly without breaking existing `tsl-render` tests.
5. **Clean-Room Check:** Zero copied retail KOTOR II strings, meshes, or textures anywhere in `docs/`, `assets/space_interiors/`, or `engine/render/src/`.
