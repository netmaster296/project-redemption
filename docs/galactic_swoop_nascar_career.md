# Galactic Swoop & Podracer NASCAR Career Mode — Design Spec

> **Status:** Planned Opt-In Expansion (alongside classic KOTOR II swoop racing in `engine/minigame/`)
> **Core Concept:** *Star Wars Episode I: Racer* mechanics fused with a full **NASCAR Championship Career Mode** spanning every racing world from **KOTOR I and KOTOR II**, culminating in the premier **Tatooine Grand Championship** with **Jawa paddock & black-market parts interactions**.

---

## 1. Career Mode Loop & Season Calendar (KOTOR I + KOTOR II Tracks)

Players compete in a multi-tier Galactic Circuit Championship (Rookie → Pro-Am → Outer Rim Cup → **Tatooine Galactic Championship**), earning credits, championship points, sponsor bonuses, and reputation across iconic circuits from both KOTOR I and KOTOR II:

| Stop | Planet / Era | Track Archetype | Signature Hazard / Feature |
|---|---|---|---|
| 1 | **Taris** *(KOTOR I)* | Undercity High-Banked Oval / Industrial Alley | Tight concrete walls, turbo pad chains, pack-drafting straightaways |
| 2 | **Telos (Citadel Station)** *(KOTOR II)* | Orbital Hangar Ring Superspeedway | Fast drafting tri-oval, zero-friction magnetic lanes, narrow pit-lane entry |
| 3 | **Onderon (Iziz)** *(KOTOR II)* | Skyway High-Speed Circuit | Elevated sweeping banks, crosswind gusts, split upper/lower passing lines |
| 4 | **Manaan (Ahto City)** *(KOTOR I)* | Oceanic Causeway Road Course | Spray-slick chicanes, high-grip dry apexes, water-cooling mist zones |
| 5 | **Nar Shaddaa** *(KOTOR II)* | Vertical Neon Canyon Night Race | Multi-tier banking, boost jumps, ruthless bump-and-run outlaw rivals |
| 6 | **Tatooine (Grand Finale)** *(KOTOR I & II Premier Championship Stop)* | **Boonta / Dune Sea Championship Superspeedway & Canyon Loop** | Premier championship finale only — **Jawa Paddock & Scrap-Dealer hub**, desert heat management, sandstorm visibility sectors, double championship points |

### Tatooine Premier Championship & Jawa Interaction
- Tatooine serves **exclusively** as the premier stop for the **Ultimate Swoop Championship** (paddock, Jawa scrap-traders, qualifying, and the Championship Finale — focused 100% on the racing climax).
- **Jawa Paddock Interaction (Pre-Race & Pit Row):**
  - Walkable / menu-accessible Jawa trade stalls in the Tatooine paddock before qualifying and the main event.
  - Haggle with Jawas (using credits, Repair/Persuade flavor checks, or salvaged race parts) for rare one-off black-market turbines, over-clocked cooling coils, prototype repulsor stabilizers, and high-risk experimental injectors.
  - Jawas inspect your current bike/pod and react dynamically to damaged components, championship rank, or rival bounties.

---

## 2. NASCAR Pack-Racing + Episode I Podracer Physics

1. **Multi-Racer Grid (12–20 Racers, Multi-Lap Races):**
   - Full standing or rolling start with qualifying time-trial grid positions.
   - Live NASCAR-style lap counter, position tower (`P1 / 16`), interval gaps (`+0.14s`), and championship points ticker.
2. **Slipstream Drafting & Slingshot Passing:**
   - Tucking behind a rival reduces drag, builds slingshot boost charge, and cools intake drag cleanly — enabling authentic NASCAR bump-drafting and last-lap slingshot passes.
3. **Episode I Racer Heat, Boost & In-Flight Repair:**
   - Dedicated **Afterburner Boost** builds engine temperature; pushing past redline risks engine flameout unless you throttle off or trigger **mid-race cooling/repair vents** (brief speed trade-off to drop core heat & fix damaged thrusters).
   - Independent left/right banking & airbrakes for carving high-banked corners and squeezing through three-wide packs.
4. **Pit Lane & Race Strategy:**
   - Multi-lap championship races feature an active **Pit Lane** for rapid thruster cooling, hull/stabilizer repair, and fresh booster cells — pitting under caution or gambling on worn parts on the final lap.
5. **Spotter Radio & Rival AI:**
   - Real-time spotter callouts (*"Three wide, hold your line!"*, *"Clear high!"*, *"Engine temp critical!"*).
   - Named AI rivals with distinct driving styles (clean drafters, aggressive blockers, late-braking dive-bombers) tracked across the season standings.

---

## 3. Bike & Podracer Dealership (Buyable Chassis)

Players start with an entry-level yard swoop and spend race purses / championship payouts to buy and collect distinct chassis in their garage:

- **Starter Yard Swoop** — Cheap, forgiving handling, low top speed, easy repairs.
- **Corellian Drafting Interceptor** — Strong slipstream efficiency and aero stability for pack ovals.
- **Mandalorian Heavy Bruiser** — High hull armor and bump-resistance; shrugs off wall scrapes and aggressive blocking.
- **Iridonian Twin-Turbine Racer** — Blistering top speed and high boost ceiling; demands disciplined heat management.
- **Twin-Pod Outlaw Championship Rig** — *Episode I*-inspired twin-engine powerhouse unlocked for the Pro / Tatooine Championship tier; extreme acceleration, razor banking, maximum upgrade ceiling.

---

## 4. 7-Part Upgrade Garage & Component Wear

Inspired directly by *Star Wars Episode I: Racer* (Watto's Junkyard / Pit Shop), every bike supports 7 swappable upgrade slots (Tiers 1–5 + rare Tatooine Jawa Black-Market parts):

1. **Traction / Repulsorlift Pads** — Cornering grip & bank-holding stability.
2. **Turning / Aero Vanes** — Yaw responsiveness & airbrake bite.
3. **Acceleration / Fuel Injectors** — Launch off the line & corner-exit punch.
4. **Top Speed / Main Thrusters** — Straightaway terminal velocity.
5. **Air Brake / Decel Thrusters** — Late-braking dive control without losing momentum.
6. **Cooling / Heat Exchangers** — Maximum boost window & passive heat dissipation.
7. **Repair / Pit-Droid Stabilizers** — Hull durability & mid-race auto-repair speed.

Parts experience **race wear** and can be repaired by pit droids between heats or replaced/upgraded in the garage (or traded with Jawas on Tatooine).

---

## 5. Architecture & Toggle Integration

- **Clean-Room Opt-In:** Lives alongside classic `engine/minigame/` swoop racing with zero impact on classic KOTOR II minigame fidelity.
- **Settings Toggle:** Toggleable under `Options -> Mods` (`Galactic Swoop NASCAR Career`), plus direct launch flag (`--swoop-career`) for instant testing.
- **Persistent Career Save:** Stored outside the game install in `%LOCALAPPDATA%\ProjectRedemption\swoop_career.toml` (garage, owned bikes, installed upgrades, credits, season standings, Tatooine Jawa inventory).
