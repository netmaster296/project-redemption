#!/usr/bin/env python3
"""
Project Redemption -- Wave 7 Track 7 (Rule 10 Bespoke Orpheus-3B VO Pack B).

Synthesizes, character-DSP masters, lip-syncs, and verifies all 52 bespoke non-canonical NPC
and terminal lines across:
  1. engine/sim/src/onderon_politics.rs (28 lines):
     - Guild Factor Orin Sadek (pr_op_sad01..14, dan, bazaar_merchant)
     - Clan Ordo Armorer Vesh Kal (pr_op_vsh01..14, tara, trooper_helmet)
  2. engine/sim/src/midgame_factions.rs (17 lines):
     - Vossk Dal (pr_w5_mid01..02, dan, bazaar_merchant)
     - Krel Varro (pr_w5_mid03, dan, pit_fighter)
     - Sera-Lin (pr_w5_mid04..05, leah, bazaar_merchant)
     - Brenn Tor (pr_w5_mid06..07, dan, pit_fighter)
     - Grakk Voss (pr_w5_mid08..09, leo, bazaar_merchant)
     - Captain Taren Hal (pr_w5_mid10..11, dan, bridge_officer)
     - Major Korv Vex (pr_w5_mid12..13, leo, pit_fighter)
     - Marshal Keldar Ordo (pr_w5_mid14..15, dan, trooper_helmet)
     - Lt. Maris Tane (pr_w5_mid16..17, tara, bridge_officer)
  3. engine/sim/src/telos_surface_politics.rs (7 lines):
     - Hydro-Surveyor Maelo (pr_w5_tsp01..02, dan, bazaar_merchant)
     - Drev Korin (pr_w5_tsp03..04, zac, bazaar_merchant)
     - Telos Military Sublevel Charter Terminal (pr_w5_tsp05, tara, tactical_computer)
     - Magistrate Vaelen Rusk (pr_w5_tsp06..07, dan, bridge_officer)

Strictly observes Rules 5, 8, 10, 11, 12, 13:
  - Reads tools/assets/wave5_laneb_vo_manifest.json read-only (never edits it).
  - Unhyphenated Star Wars phonetic respellings for smooth Orpheus-3B prosody.
  - Zero destructive FX (no pitch-shift, no ring-mod, no hard-clip).
  - 48 kHz 16-bit mono PCM WAV (-17.5 dBFS active RMS, <= -1.56 dBFS peak, 0 clips) + LIP V1.0.
  - Builds 3 labeled 160 kbps MP3 review reels:
      reel_onderon_dxun.mp3 (28 lines)
      reel_midgame_factions.mp3 (17 lines)
      reel_telos_surface.mp3 (7 lines)
"""

from __future__ import annotations

import argparse
import json
import math
import re
import struct
import subprocess
import sys
import time
import wave
from pathlib import Path
from typing import Any

import numpy as np

SCRIPT_PATH = Path(__file__).resolve()
REPO_ROOT = SCRIPT_PATH.parent.parent.parent
FACTORY_DIR = REPO_ROOT / "tools" / "voice_factory"
if str(FACTORY_DIR) not in sys.path:
    sys.path.insert(0, str(FACTORY_DIR))

import voice_factory as vf  # noqa: E402

MANIFEST_SRC = REPO_ROOT / "tools" / "assets" / "wave5_laneb_vo_manifest.json"
DEFAULT_OUT_DIR = REPO_ROOT / "pack" / "override"
SR_SNAC = vf.SR_SNAC
SR_OUT = vf.SR_OUT
TARGET_ACTIVE_RMS_DB = -17.5
PEAK_CEILING_LINEAR = 0.835  # <= -1.56 dBFS

TARGET_SOURCE_FILES = (
    "engine/sim/src/onderon_politics.rs",
    "engine/sim/src/midgame_factions.rs",
    "engine/sim/src/telos_surface_politics.rs",
)

# Explicit stakes-calibrated performance overrides with UNHYPHENATED Star Wars phonetics
# and natural sentence-boundary chunking for long lines (> ~45 words).
LINE_DIRECTION: dict[str, dict[str, Any]] = {
    # =========================================================================
    # MIDGAME FACTIONS (17 lines: pr_w5_mid01..17)
    # =========================================================================
    "pr_w5_mid01": {
        "temperature": 0.59,
        "seed": 9501,
        "chunks": [
            (
                "You hear it too, then. Every freighter docking from the Rim brings "
                "more terrified faces, and our Overseers double the squeeze because they feel "
                "something cold closing in behind the refugees."
            ),
        ],
    },
    "pr_w5_mid02": {
        "temperature": 0.59,
        "seed": 9502,
        "chunks": [
            (
                "Every war fills this moon with desperate labor, our tariffs strip them bare, "
                "and the collapse they leave behind buys us another war ten years later. Keep "
                "an eye that sharp, Exile... you just red the Exchange's real balance sheet."
            ),
        ],
    },
    "pr_w5_mid03": {
        "temperature": 0.64,
        "seed": 9103,
        "chunks": [
            (
                "You talk like a ghost from Malakore. Dead men pay no bounties, and this "
                "whole moon already smells like a grave. Walk past me before I remember why "
                "I took the writ."
            ),
        ],
    },
    "pr_w5_mid04": {
        "temperature": 0.63,
        "seed": 9104,
        "chunks": [
            (
                "Sometimes at night the quad goes dead quiet, and you can feel the weight of "
                "fifty dead worlds pressing against the bulkheads. I thought it was only "
                "exhaustion. If someone out in the dark is listening to that misery, we need "
                "a way out before it answers back."
            ),
        ],
    },
    "pr_w5_mid05": {
        "temperature": 0.61,
        "seed": 9105,
        "chunks": [
            (
                "My mother kept transit tallies from Exar Koon's war, and the dock stamps "
                "match mine almost to the month. Bombardment, flight, debt, collapse, repeat. "
                "We are not living through an aftermath, Exile... we are standing inside "
                "the gears."
            ),
        ],
    },
    "pr_w5_mid06": {
        "temperature": 0.63,
        "seed": 9106,
        "chunks": [
            (
                "Half my squad still sleeps in boots waiting for the sky to light up. I knew "
                "you were a veteran the moment you walked up. Only someone carrying Malakore "
                "could read that echo off us so cleanly."
            ),
        ],
    },
    "pr_w5_mid07": {
        "temperature": 0.63,
        "seed": 9107,
        "chunks": [
            (
                "Mandalorians glassed Serocco, the Senate forgot our serial numbers, and "
                "Nar Shaddah handed us blasters to guard a slum. Every war leaves just enough "
                "broken soldiers behind to ignite the next one. At least someone still sees "
                "the blueprint."
            ),
        ],
    },
    "pr_w5_mid08": {
        "temperature": 0.61,
        "seed": 9108,
        "chunks": [
            (
                "Keep your voice down near the slips. Yes, our scouts beyond the Rim have "
                "stopped reporting, and the old Hutt houses feel a chill no pirate fleet ever "
                "caused. Vogga hoards fuel because he senses a winter coming that credits "
                "alone will not buy off."
            ),
        ],
    },
    "pr_w5_mid09": {
        "temperature": 0.60,
        "seed": 9109,
        "chunks": [
            (
                "Peragus burns, Telos starves, and the Cartel buys the shortage. The exact "
                "spiral that gutted the Rim after Exar Koon and the Mandalorian Wars. You are "
                "right about one thing, Exile. A cartel cannot collect tariffs from dead "
                "trade lanes."
            ),
        ],
    },
    "pr_w5_mid10": {
        "temperature": 0.60,
        "seed": 9110,
        "chunks": [
            (
                "Every family inside these walls still remembers Mandalorian drop-pods tearing "
                "through the sky, or dark lords whispering from the palace crypts. You read "
                "the city better than our own intelligence officers. Fear of being abandoned "
                "again is the sharpest blade Vakloo swings."
            ),
        ],
    },
    "pr_w5_mid11": {
        "temperature": 0.62,
        "seed": 9511,
        "chunks": [
            (
                "Freedon Nadd, Exar Koon, the Neo-Crusaders, and now civil war. Each time "
                "the Republic weakens on the Rim, the exact same fracture splits Izziz open. "
                "If an unseen shadow is leaning on that fault line again, Queen Talia needs "
                "to hear it."
            ),
        ],
    },
    "pr_w5_mid12": {
        "temperature": 0.64,
        "seed": 9112,
        "chunks": [
            (
                "Careful with that tongue, Jedi! Even officers who bleed for Vakloo have "
                "noticed the masked advisors who never give names and leave rooms colder "
                "than they found them. Pride opens the gate, does it not?"
            ),
        ],
    },
    "pr_w5_mid13": {
        "temperature": 0.56,
        "seed": 10013,
        "chunks": [
            (
                "Every time Onderon tore up its core treeties, mid-crisis, a darker banner "
                "moved into the vacuum before our own ships could refuel. If we break free "
                "this time, we had better keep our own guns pointed outward, not at each "
                "other."
            ),
        ],
    },
    "pr_w5_mid14": {
        "temperature": 0.62,
        "seed": 9114,
        "chunks": [
            (
                "You heard what Mandalore never says aloud around the campfires. Our crusade "
                "was not the storm... it was only the warning tremor. He rebuilds the clans "
                "because something far colder than the Republic is waiting past the Outer Rim."
            ),
        ],
    },
    "pr_w5_mid15": {
        "temperature": 0.64,
        "seed": 9115,
        "chunks": [
            (
                "Pointed at the Republic, shattered at Malakore, while the victors bled "
                "themselves dry fighting us, and neither banner won the war! Only an enemy "
                "standing outside the board profits when both warriors break their blades "
                "on each other."
            ),
        ],
    },
    "pr_w5_mid16": {
        "temperature": 0.60,
        "seed": 9116,
        "chunks": [
            (
                "You felt it too. Half the colonists here talk like the Republic is already "
                "a ghost, as if the Jedi Enclave's ruin left a hollow echo across the plains "
                "that drains the fight out of people before a shot is fired."
            ),
        ],
    },
    "pr_w5_mid17": {
        "temperature": 0.60,
        "seed": 9917,
        "chunks": [
            (
                "Great Hyperspace, Exar Koon, the Mandalorians, Malak's orbital strike, and "
                "now Koon'dda... the gap between crises is shrinking on a clean curve. One of "
                "the Republic historians inside the ruins hinted at the exact same cadence. "
                "Someone beyond known space is pushing the pendulum."
            ),
        ],
    },
    # =========================================================================
    # TELOS SURFACE POLITICS (7 lines: pr_w5_tsp01..07)
    # =========================================================================
    "pr_w5_tsp01": {
        "temperature": 0.61,
        "seed": 9201,
        "chunks": [
            (
                "You listen deeper than any Republic auditor who has walked this ridge. "
                "Yes, we plant roots knowing another fleet could glass this coast before "
                "our children see shade. Yet if fear stops the planting, the bombardment "
                "never really ended."
            ),
        ],
    },
    "pr_w5_tsp02": {
        "temperature": 0.59,
        "seed": 9202,
        "chunks": [
            (
                "You see the whole loop in one breath. Citadel Station starves without a "
                "living crust, and the crust cannot mend without orbital shields. Break "
                "either half and Telos stays locked inside a repeating Cycle of ruin "
                "and triage."
            ),
        ],
    },
    "pr_w5_tsp03": {
        "temperature": 0.57,
        "seed": 10003,
        "chunks": [
            (
                "Off the record? Half our board on Corisont already wrote off the Outer "
                "Rim for the next war. They strip Telos on ninety-day quarters because "
                "nobody in a Core tower believes peace lasts fifty years anymore."
            ),
        ],
    },
    "pr_w5_tsp04": {
        "temperature": 0.59,
        "seed": 9904,
        "chunks": [
            (
                "Saul Karath made the scrap, Zurka sells the recovery, and if the "
                "crust buckles, we bill the Senate for emergency evacuations. You have an "
                "auditor's eye, Exile. Wreck and salvage really are two halves of the "
                "same Cycle."
            ),
        ],
    },
    "pr_w5_tsp05": {
        "temperature": 0.55,
        "seed": 9505,
        "chunks": [
            (
                "Pre-bombardment archive correlation. Geo-stabilizer logs predate Saul "
                "Karath's raid by forty years. The Republic built this coastal shield during "
                "the Mandalorian Wars to survive orbital fire, then leased its maintenance "
                "to competing contractors the moment peace returned. Crisis, extraction, and "
                "fragile reconstruction repeat across the exact same bedrock."
            ),
        ],
    },
    "pr_w5_tsp06": {
        "temperature": 0.60,
        "seed": 9506,
        "chunks": [
            (
                "You see straight through the statutes, Exile. Neither petitioner "
                "came here trusting the Republic to protect Telos; both came trying to seize "
                "enough leverage to outlive the next storm. When fear writes the charter, "
                "law merely postpones the next rupture."
            ),
        ],
    },
    "pr_w5_tsp07": {
        "temperature": 0.60,
        "seed": 9507,
        "chunks": [
            (
                "Great Hyperspace, Exar Koon, Malakore. Every frontier recovery outsourced "
                "to rival monopolies fractured long before an enemy fleet arrived. Your "
                "constitutional warning is now part of Teloses permanent docket."
            ),
        ],
    },
    # =========================================================================
    # ONDERON / DXUN POLITICS (28 lines: pr_op_sad01..14 + pr_op_vsh01..14)
    # =========================================================================
    "pr_op_sad01": {
        "temperature": 0.58,
        "seed": 10001,
        "chunks": [
            (
                "Keep your cloak clear of the customs drones, traveler. Orin Sadek, Izziz "
                "Merchant Guild factor. Queen Talia's blockade tariffs have thirty grain and "
                "med-barges rotting above the Sky Ramp to pay Corisont's levies."
            ),
            (
                "And now General Vakloo's covert arms runners are forging my shipping seals "
                "to smuggle heavy off-manifest ordnance right through our docks. One wrong "
                "inspection and Izziz burns."
            ),
        ],
        "chunk_gap_s": 0.22,
    },
    "pr_op_sad02": {
        "temperature": 0.58,
        "seed": 9302,
        "chunks": [
            (
                "The first six grain and medical barges cleared the Sky Ramp this morning "
                "under clean Royalist inspection seals, and Clan Ordo's ordnance is off our "
                "docks. For the first time in months, the quarter is eating instead of "
                "sharpening vibroblades."
            ),
        ],
    },
    "pr_op_sad03": {
        "temperature": 0.63,
        "seed": 9303,
        "chunks": [
            (
                "Vakloo's runners hauled every crate out before dawn and stuck my consortium "
                "with insurgent escort fees just to keep the lifts moving. Queen Talia "
                "locked down two outer gates in retaliation. You broke the blockade, all "
                "right... right across the merchant quarter's back."
            ),
        ],
    },
    "pr_op_sad04": {
        "temperature": 0.58,
        "seed": 9804,
        "chunks": [
            (
                "The war-indemnity transfers cleared into the shadow accounts on the hour, "
                "just as you ordered. Vakloo's smuggling crew vanished the moment Clan "
                "Ordo's hunters hit the docks, and Queen Talia's tariff officers stopped "
                "asking questions. Nobody in Izziz dares breathe out of turn, now."
            ),
        ],
    },
    "pr_op_sad05": {
        "temperature": 0.58,
        "seed": 9305,
        "chunks": [
            (
                "I never thought I would see Royalist inspectors and Mandalorian auditors "
                "sign the same berth manifest, yet here we are. Talia's punitive surcharges "
                "are off the food barges, Vakloo's gun-runners lost their cover, and nobody "
                "wants to test what happens if they break your deterrence charter."
            ),
        ],
    },
    "pr_op_sad06": {
        "temperature": 0.64,
        "seed": 9306,
        "chunks": [
            (
                "You have the matched seals and the Beskar warhead logs in hand. Both the "
                "Palace customs office and Vakloo's quartermasters know the freight window "
                "closes tonight. Tell me what settlement you are forcing on this blockade "
                "before someone lights a breaching charge inside a food bay!"
            ),
        ],
    },
    "pr_op_sad07": {
        "temperature": 0.58,
        "seed": 9307,
        "chunks": [
            (
                "Any luck tracing where those off-manifest munitions came from? My manifests "
                "only carry forged Royalist clearance tags. Whatever military vault lost "
                "twenty tons of heavy alloy, it was not a local militia armory. Ducksun's "
                "perimeter clans or a deep cipher audit might give us the match."
            ),
        ],
    },
    "pr_op_sad08": {
        "temperature": 0.60,
        "seed": 9308,
        "chunks": [
            (
                "Take the encrypted customs ledger. Every flagged barge tonnage and seal "
                "timestamp from the last three cycles. Match those serials against whoever "
                "lost heavy ordnance out on Ducksun, or break the seal forgery right here "
                "if you have the eye for it. Just keep my name off the Republic wire."
            ),
        ],
    },
    "pr_op_sad09": {
        "temperature": 0.65,
        "seed": 9309,
        "chunks": [
            (
                "By the stars... Beskar-alloy breaching warheads packed straight beneath "
                "civilian grain sacks, stamped with duplicated Royalist seals!"
            ),
            (
                "Vakloo's runners were never just dodging tariffs. They wanted a Palace "
                "inspection squad to crack one open and trigger open street war. You hold "
                "every lever now. How do we end this?"
            ),
        ],
        "chunk_gap_s": 0.24,
    },
    "pr_op_sad10": {
        "temperature": 0.59,
        "seed": 9610,
        "chunks": [
            (
                "It is done. My runners are transmitting the new berth orders across the "
                "Merchant Quarter right now. Half of Izziz will curse your name before "
                "sunrise, and the other half will pretend they always knew which way the "
                "wind blew."
            ),
        ],
    },
    "pr_op_sad11": {
        "temperature": 0.60,
        "seed": 9911,
        "chunks": [
            (
                "Tariffs? You think I do not hear it every time a patrol shuttle drops too "
                "low over the walls? Half the older factors here watched Mandalorian "
                "basilisks crack the sky above Izziz ten years ago. Every blockade, every "
                "ration slip brings that dread right back into the street... and Vakloo and "
                "the Palace both feed on it."
            ),
        ],
    },
    "pr_op_sad12": {
        "temperature": 0.61,
        "seed": 9612,
        "chunks": [
            (
                "An echo... yes. That is what it feels like in this square when night "
                "falls, like the Mandalorian Wars never left the stone, just waited for "
                "Onderon to split itself open again. If something out past the Rim is "
                "listening for that sound, then we are handing it a chorus."
            ),
        ],
    },
    "pr_op_sad13": {
        "temperature": 0.56,
        "seed": 9913,
        "chunks": [
            (
                "Wait, hold still and let me pull the quarter-end tariff dates. Corrusahnt's "
                "Telos restoration levy hit six months ago, Vakloo's covert arms buys, "
                "spiked forty days later, and the Palace clamped the Sky Ramp shut three "
                "weeks after that. That is the exact sequence that bled the border sectors "
                "dry before the Mandalorian invasion."
            ),
        ],
    },
    "pr_op_sad14": {
        "temperature": 0.63,
        "seed": 9314,
        "chunks": [
            (
                "A repeating Cycle... stripped of autonomy, squeezed by distant bureaucrats, "
                "armed by opportunists until the frontier tears itself in half on schedule. "
                "I thought I was fighting local politics, traveler. I was only balancing "
                "the books for the same old war."
            ),
        ],
    },
    "pr_op_vsh01": {
        "temperature": 0.60,
        "seed": 9701,
        "chunks": [
            (
                "Step clear of the munitions rack, outsider. Vesh Kal, Clan Ordo armorer. "
                "Twelve crate-lots of Beskar-alloy breaching warheads vanished off our "
                "perimeter drop three rotations ago, and their salvage transponders pinged "
                "once along Eeziz's orbital freight lanes before cutting dead. Mandalorian "
                "siege steel does not belong in Onderon's street brawl."
            ),
        ],
    },
    "pr_op_vsh02": {
        "temperature": 0.58,
        "seed": 9402,
        "chunks": [
            (
                "All twelve lots are back under Clan Ordo's lock, seals unbroken, and "
                "Eeziz's food barges are running clean without Mandalorian charges strapped "
                "under the deckplates. You fought that mess with honor, Jedi. The clan "
                "remembers."
            ),
        ],
    },
    "pr_op_vsh03": {
        "temperature": 0.59,
        "seed": 9903,
        "chunks": [
            (
                "You buried our transponder codes and left Clan Ordo's breaching steel in "
                "the hands of Vakloo's street agitators. When Onderon's politics bleed back "
                "onto Ducksun, do not expect my forge to spare a single bolt for your banner."
            ),
        ],
    },
    "pr_op_vsh04": {
        "temperature": 0.63,
        "seed": 9404,
        "chunks": [
            (
                "Our retrieval hunters ran down Vakloo's smuggling crew before midnight and "
                "dragged the warheads home under martial forfeit. Cold work. You broke both "
                "Eeziz factions without firing a shot of your own. Clan Ordo respects iron, "
                "even when it cuts deep."
            ),
        ],
    },
    "pr_op_vsh05": {
        "temperature": 0.58,
        "seed": 9405,
        "chunks": [
            (
                "Every Beskar warhead is logged back under Mandalore's audit seal, and the "
                "mutual deterrence charter keeps both Talia's customs hawks and Vakloo's "
                "smugglers off the civilian freight lanes. Clean steel, clean lines. That "
                "is how borders stay quiet."
            ),
        ],
    },
    "pr_op_vsh06": {
        "temperature": 0.63,
        "seed": 9406,
        "chunks": [
            (
                "The trace is airtight. Vakloo's runners packed our Beskar warheads inside "
                "Eeziz Merchant Guild grain barges using forged Royalist customs tags. My "
                "retrieval team is geared and waiting on the ridge. Give the verdict before "
                "we drop on the Sky Ramp ourselves!"
            ),
        ],
    },
    "pr_op_vsh07": {
        "temperature": 0.58,
        "seed": 9407,
        "chunks": [
            (
                "Have you matched our missing warhead lot serials against Eeziz's dock "
                "manifests yet? The Merchant Quarter factors see every ton passing the Sky "
                "Ramp... or if you can read encrypted burst drift, pull the bounce vector "
                "straight off my transponder slate."
            ),
        ],
    },
    "pr_op_vsh08": {
        "temperature": 0.59,
        "seed": 9708,
        "chunks": [
            (
                "Here are the Beskar lot serials and the final transponder ping window over "
                "Eeziz. Cross-reference them with a Merchant Quarter dock factor, or crack "
                "the doppler signature here if you have the skill. Bring me the name behind "
                "the theft before those warheads level a city block."
            ),
        ],
    },
    "pr_op_vsh09": {
        "temperature": 0.64,
        "seed": 9409,
        "chunks": [
            (
                "Hiding Mandalorian breaching warheads under civilian grain sacks... that "
                "is coward's work, meant to drag Clan Ordo and the Republic into Eeziz's "
                "civil war in one blast."
            ),
            (
                "You have both halves of the chain in your hand, Jedi. Speak your terms "
                "and I will hold or loose the retrieval squad on your word."
            ),
        ],
        "chunk_gap_s": 0.24,
    },
    "pr_op_vsh10": {
        "temperature": 0.60,
        "seed": 9410,
        "chunks": [
            (
                "The order is on the burst channel. Whether Eeziz learns anything from this "
                "embargo or bleeds itself dry anyway, Clan Ordo knows exactly where you stand."
            ),
        ],
    },
    "pr_op_vsh11": {
        "temperature": 0.60,
        "seed": 9711,
        "chunks": [
            (
                "Watch your tongue, Jedi! Do not lecture an armorer about old wars. I pulled "
                "shattered plates off brothers in the Onderon mud and watched what was left "
                "of our clans burn above Malakore. When I hear Eeziz rattling weapons across "
                "the canopy, it feels like the dead never finished dying."
            ),
        ],
    },
    "pr_op_vsh12": {
        "temperature": 0.59,
        "seed": 9912,
        "chunks": [
            (
                "A Cycle... warriors and merchants answering old scars with fresh blood "
                "until the echo rolls right past the Outer Rim. Mandalore himself talks in "
                "quiet hours about a shadow out beyond the dark. If our warheads feed that "
                "echo again, we are digging our own graves twice."
            ),
        ],
    },
    "pr_op_vsh13": {
        "temperature": 0.63,
        "seed": 9413,
        "chunks": [
            (
                "Wait, check the ballistic yield table on my slate. Beskar breaching warheads "
                "crack cruiser bulkheads and planetary shield pylons, not street barricades. "
                "Nobody inside Eeziz needs twelve lots of anti-capital ordnance unless they "
                "want a Republic sector fleet pinned right here over Onderon."
            ),
        ],
    },
    "pr_op_vsh14": {
        "temperature": 0.63,
        "seed": 9414,
        "chunks": [
            (
                "The exact same diversion we marched into ten years ago... bleed the Republic "
                "on a border flashpoint while an older enemy watches from beyond the Rim. "
                "Different banners in Eeziz, same wheel turning underneath. I will pass that "
                "analysis straight to Mandalore's war-table."
            ),
        ],
    },
}


def load_pack_b_specs() -> list[dict[str, Any]]:
    """Read all 52 target rows from wave5_laneb_vo_manifest.json (strictly read-only)."""
    raw = json.loads(MANIFEST_SRC.read_text(encoding="utf-8"))
    rows = [r for r in raw["entries"] if r["source_file"] in TARGET_SOURCE_FILES]
    if len(rows) != 52:
        raise RuntimeError(f"Expected 52 Pack B rows in manifest, found {len(rows)}")
    specs: list[dict[str, Any]] = []
    seen: set[str] = set()
    for r in rows:
        if r.get("canonical_no_clone"):
            raise RuntimeError(f"Refusing canonical voice clone: {r}")
        resref = r["proposed_vo_resref"]
        if not vf.VALID_RESREF_RE.match(resref):
            raise ValueError(f"Invalid Odyssey resref: {resref!r}")
        if resref in seen:
            raise ValueError(f"Duplicate resref: {resref!r}")
        seen.add(resref)
        if resref not in LINE_DIRECTION:
            raise KeyError(f"Missing LINE_DIRECTION override for {resref!r}")
        ov = LINE_DIRECTION[resref]
        specs.append(
            {
                "resref": resref,
                "source_file": r["source_file"],
                "module": r["module"],
                "dlg_resref": r["dlg_resref"],
                "node_id": r["node_id"],
                "speaker_name": r["speaker_name"],
                "dramatic_stakes": r["dramatic_stakes"],
                "acting_direction": r["acting_direction"],
                "voice": r["orpheus_voice"],
                "dsp": r["dsp_preset"],
                "text": r["text"],
                "spoken_text": r["spoken_text"],
                "temperature": float(ov["temperature"]),
                "seed": int(ov["seed"]),
                "directed_chunks": list(ov["chunks"]),
                "chunk_gap_s": float(ov.get("chunk_gap_s", 0.25)),
            }
        )
    if set(LINE_DIRECTION.keys()) != seen:
        extra = set(LINE_DIRECTION.keys()) - seen
        raise RuntimeError(f"Unused LINE_DIRECTION keys: {extra}")
    return specs


def _normalize_and_master(x: np.ndarray, sr: int = SR_OUT) -> np.ndarray:
    """Master active speech to -17.5 dBFS RMS, peak <= -1.56 dBFS, 8 ms fades."""
    peak_raw = float(np.max(np.abs(x))) if x.size else 0.0
    active = np.abs(x) > (peak_raw * 0.03 + 1e-6)
    rms = (
        float(np.sqrt(np.mean(x[active] ** 2)))
        if np.any(active)
        else float(np.sqrt(np.mean(x ** 2)) + 1e-9)
    )
    target_rms = 10.0 ** (TARGET_ACTIVE_RMS_DB / 20.0)
    if rms > 1e-6:
        x = x * (target_rms / rms)

    peak = float(np.max(np.abs(x))) if x.size else 0.0
    if peak > PEAK_CEILING_LINEAR:
        x = x * (PEAK_CEILING_LINEAR / peak)

    fade_n = min(int(sr * 0.008), x.size // 4)
    if fade_n > 1:
        ramp = 0.5 * (1.0 - np.cos(np.linspace(0.0, math.pi, fade_n, dtype=np.float32)))
        x[:fade_n] *= ramp
        x[-fade_n:] *= ramp[::-1]

    return x.astype(np.float32)


def republic_terminal_chirp(sr: int = SR_OUT) -> np.ndarray:
    """Clean dual-tone Republic archive terminal chirp (1180 -> 1560 Hz, -21 dBFS, 70 ms)."""
    n1 = int(sr * 0.035)
    n2 = int(sr * 0.035)
    t1 = np.arange(n1, dtype=np.float64) / sr
    t2 = np.arange(n2, dtype=np.float64) / sr
    w1 = np.sin(2.0 * math.pi * 1180.0 * t1) * np.minimum(1.0, t1 / 0.004) * np.minimum(1.0, (0.035 - t1) / 0.004)
    w2 = np.sin(2.0 * math.pi * 1560.0 * t2) * np.minimum(1.0, t2 / 0.004) * np.minimum(1.0, (0.035 - t2) / 0.006)
    amp = 10.0 ** (-21.0 / 20.0)
    gap = np.zeros(int(sr * 0.070), dtype=np.float32)
    return np.concatenate([(w1 * amp).astype(np.float32), (w2 * amp).astype(np.float32), gap])


def apply_pack_b_character_dsp(audio_24k: np.ndarray, preset: str) -> np.ndarray:
    """
    Resample 24 kHz SNAC audio cleanly to 48 kHz and apply subtle zero-robotic character DSP.
    ZERO pitch-shifting, ZERO ring-modulation, ZERO hard-clipping.
    """
    from scipy import signal

    x = signal.resample_poly(audio_24k.astype(np.float64), 2, 1).astype(np.float32)
    sr = SR_OUT

    if preset == "bazaar_merchant":
        # Open market/arcade warmth with subtle stone courtyard early reflections.
        x = vf.butter_filter(x, sr, "highpass", 82.0, order=3)
        x = vf.add_early_reflections(x, sr, [(13.5, 0.055), (27.0, 0.032), (44.0, 0.018)])
        return _normalize_and_master(x, sr)

    if preset == "pit_fighter":
        # Gritty close-mic veteran warmth and slight chest presence.
        x = vf.butter_filter(x, sr, "highpass", 75.0, order=3)
        warmth = vf.butter_filter(x, sr, "bandpass", (120.0, 260.0), order=2)
        x = x + 0.14 * warmth
        x = (np.tanh(x * 1.14) / math.tanh(1.14)).astype(np.float32)
        return _normalize_and_master(x, sr)

    if preset == "bridge_officer":
        # Dignified command-post / court chamber acoustics (clean HPF + short metallic/stone ER).
        x = vf.butter_filter(x, sr, "highpass", 85.0, order=3)
        clarity = vf.butter_filter(x, sr, "bandpass", (1900.0, 4200.0), order=2)
        x = x + 0.08 * clarity
        x = vf.add_early_reflections(x, sr, [(12.0, 0.070), (24.0, 0.040), (38.0, 0.020)])
        return _normalize_and_master(x, sr)

    if preset == "trooper_helmet":
        # Mandalorian T-visor battle-helmet comm resonance (crisp clarity, subtle visor chamber).
        x = vf.butter_filter(x, sr, "bandpass", (260.0, 4400.0), order=3)
        visor = vf.butter_filter(x, sr, "bandpass", (1300.0, 2600.0), order=2)
        x = x + 0.18 * visor
        x = vf.add_early_reflections(x, sr, [(6.0, 0.090), (12.5, 0.045)])
        x = (np.tanh(x * 1.22) / math.tanh(1.22)).astype(np.float32)
        return _normalize_and_master(x, sr)

    if preset == "tactical_computer":
        # Clean sterile military archive terminal PA filter + subtle dual-tone Republic chirp.
        x = vf.butter_filter(x, sr, "bandpass", (110.0, 6500.0), order=3)
        presence = vf.butter_filter(x, sr, "bandpass", (1800.0, 3800.0), order=2)
        x = x + 0.14 * presence
        x = _normalize_and_master(x, sr)
        x = np.concatenate([republic_terminal_chirp(sr), x])
        return x.astype(np.float32)

    raise ValueError(f"Unknown Pack B DSP preset: {preset!r}")


def _synthesize_single_chunk(
    sess: Any,
    resref: str,
    voice: str,
    directed_chunk: str,
    temp: float,
    base_seed: int,
    model: str,
    ollama_url: str,
    takes: int,
    wps: float = 2.55,
) -> tuple[np.ndarray, int]:
    """Synthesize one natural-length sentence chunk via Orpheus-3B + SNAC ONNX."""
    clean_words = re.sub(r"<[^>]+>", " ", directed_chunk)
    words = max(3, len(re.findall(r"[A-Za-z0-9']+", clean_words)))
    expected_s = max(1.1, words / wps)
    min_s = max(0.70, expected_s * 0.52)
    max_s = max(4.2, expected_s * 1.75 + 1.8)
    num_predict = int(min(3800, max(640, int(expected_s * 145) + 360)))
    prompt = vf.build_orpheus_prompt(voice, directed_chunk)

    best_audio: np.ndarray | None = None
    best_score = 1e9
    best_seed = base_seed
    last_err: Exception | None = None
    good_takes = 0
    max_attempts = max(3, takes * 2)

    for t_idx in range(max_attempts):
        seed = base_seed + t_idx * 43
        try:
            tokens = vf.ollama_generate_tokens(
                prompt, model, ollama_url, temp, 0.92, 1.12, seed, num_predict
            )
            l0, l1, l2 = vf.deinterleave_snac(tokens)
            out = sess.run(
                None,
                {"audio_codes.0": l0, "audio_codes.1": l1, "audio_codes.2": l2},
            )[0]
            raw = np.asarray(out, dtype=np.float32).reshape(-1)
            trimmed = vf.trim_silence(raw, SR_SNAC, thresh_db=-44.0, pad_ms=48.0)
            dur = float(trimmed.size) / float(SR_SNAC)
            rms = float(np.sqrt(np.mean(trimmed * trimmed)) + 1e-9)
            if rms < 0.004 or dur < 0.55:
                raise ValueError(f"attempt {t_idx + 1} too quiet/short ({dur:.2f}s, rms={rms:.4f})")

            penalty = 0.0
            if dur < min_s:
                penalty += (min_s - dur) * 6.0
            if dur > max_s:
                penalty += (dur - max_s) * 6.0
            score = abs(dur - expected_s) + penalty
            if score < best_score:
                best_score = score
                best_audio = trimmed
                best_seed = seed
            if penalty == 0.0:
                good_takes += 1
                if good_takes >= max(1, takes):
                    break
        except Exception as exc:
            last_err = exc
            print(
                f"  [retry] {resref} attempt {t_idx + 1}/{max_attempts} (seed {seed}): {exc}",
                flush=True,
            )

    if best_audio is None:
        raise RuntimeError(f"All {max_attempts} attempts failed for {resref}: {last_err}")

    return best_audio, best_seed


def synthesize_line(
    sess: Any,
    item: dict[str, Any],
    model: str,
    ollama_url: str,
    takes: int,
    seed_offset: int,
) -> tuple[np.ndarray, float, list[int]]:
    """Synthesize all chunks, level-match, stitch naturally, apply character DSP."""
    resref = item["resref"]
    voice = item["voice"]
    temp = float(item["temperature"])
    base_seed = int(item["seed"]) + int(seed_offset)
    chunks = list(item["directed_chunks"])
    gap_s = float(item.get("chunk_gap_s", 0.25))
    wps = 2.45 if item["dsp"] == "bridge_officer" else 2.55

    part_audios: list[np.ndarray] = []
    used_seeds: list[int] = []
    for c_idx, chunk_text in enumerate(chunks):
        chunk_seed = base_seed + c_idx * 101
        raw_24k, seed_used = _synthesize_single_chunk(
            sess,
            f"{resref}[{c_idx}]",
            voice,
            chunk_text,
            temp,
            chunk_seed,
            model,
            ollama_url,
            takes,
            wps=wps,
        )
        c_rms = float(np.sqrt(np.mean(raw_24k * raw_24k)) + 1e-9)
        if c_rms > 1e-5:
            raw_24k = raw_24k * (0.12 / c_rms)
        fade = min(int(SR_SNAC * 0.010), raw_24k.size // 4)
        if fade > 1:
            ramp = 0.5 * (1.0 - np.cos(np.linspace(0.0, math.pi, fade, dtype=np.float32)))
            raw_24k[:fade] *= ramp
            raw_24k[-fade:] *= ramp[::-1]
        part_audios.append(raw_24k.astype(np.float32))
        used_seeds.append(int(seed_used))

    if len(part_audios) == 1:
        stitched_24k = part_audios[0]
    else:
        gap = np.zeros(int(SR_SNAC * gap_s), dtype=np.float32)
        pieces: list[np.ndarray] = []
        for idx, p in enumerate(part_audios):
            if idx > 0:
                pieces.append(gap)
            pieces.append(p)
        stitched_24k = np.concatenate(pieces)

    final_wav = apply_pack_b_character_dsp(stitched_24k, item["dsp"])
    return final_wav, float(final_wav.size) / float(SR_OUT), used_seeds


def verify_wav_and_lip(
    wav_path: Path,
    lip_path: Path,
    resref: str,
    spoken_text: str,
) -> dict[str, Any]:
    """Exact WAV + engine/formats/src/lip.rs (`Lip::parse` + `Lip::curve(0.0)`) binary QC."""
    errors: list[str] = []
    if not vf.VALID_RESREF_RE.match(resref):
        errors.append(f"invalid resref {resref!r}")
    if not wav_path.is_file():
        errors.append(f"missing wav: {wav_path}")
    if not lip_path.is_file():
        errors.append(f"missing lip: {lip_path}")
    if errors:
        raise ValueError("; ".join(errors))

    with wave.open(str(wav_path), "rb") as wf:
        ch = wf.getnchannels()
        sw = wf.getsampwidth()
        sr = wf.getframerate()
        raw_bytes = wf.readframes(wf.getnframes())

    if ch != 1:
        errors.append(f"expected mono WAV, got {ch} channels")
    if sw != 2:
        errors.append(f"expected 16-bit PCM WAV, got {sw * 8}-bit")
    if sr != SR_OUT:
        errors.append(f"expected {SR_OUT} Hz WAV, got {sr} Hz")

    pcm = np.frombuffer(raw_bytes, dtype=np.int16)
    samples = pcm.astype(np.float32) / 32767.0
    duration_s = float(pcm.size) / float(sr) if sr > 0 else 0.0
    peak_lin = float(np.max(np.abs(samples))) if samples.size else 0.0
    peak_db = 20.0 * math.log10(max(peak_lin, 1e-9))
    rms_all = float(np.sqrt(np.mean(samples * samples))) if samples.size else 0.0
    rms_db = 20.0 * math.log10(max(rms_all, 1e-9))
    active_mask = np.abs(samples) > (peak_lin * 0.03 + 1e-6)
    active_rms = (
        float(np.sqrt(np.mean(samples[active_mask] ** 2)))
        if np.any(active_mask)
        else rms_all
    )
    active_rms_db = 20.0 * math.log10(max(active_rms, 1e-9))
    clipped_samples = int(np.sum((pcm >= 32767) | (pcm <= -32768)))

    if peak_db > -1.49:
        errors.append(f"peak {peak_db:.2f} dBFS exceeds -1.5 dBFS ceiling")
    if clipped_samples > 0:
        errors.append(f"detected {clipped_samples} clipped PCM16 samples")
    if not (-20.0 <= active_rms_db <= -15.5):
        errors.append(f"active RMS {active_rms_db:.2f} dBFS out of [-20.0, -15.5] range")

    clean_spoken = re.sub(r"<[^>]+>", " ", spoken_text)
    words = max(3, len(re.findall(r"[A-Za-z0-9']+", clean_spoken)))
    wps_actual = float(words) / max(duration_s, 1e-6)
    if duration_s < 1.0:
        errors.append(f"suspiciously short duration {duration_s:.2f}s for {words} words")
    if wps_actual < 0.95 or wps_actual > 5.2:
        errors.append(
            f"speech rate {wps_actual:.2f} words/s outside sanity bounds [0.95, 5.20] "
            f"({words} words in {duration_s:.2f}s)"
        )

    lip_data = lip_path.read_bytes()
    if len(lip_data) < 16 or lip_data[:8] != b"LIP V1.0":
        errors.append("LIP header is not 'LIP V1.0'")
        lip_length = 0.0
        lip_count = 0
    else:
        lip_length, lip_count = struct.unpack_from("<fI", lip_data, 8)
        expected_size = 16 + lip_count * 5
        if len(lip_data) != expected_size:
            errors.append(f"LIP byte length {len(lip_data)} != expected {expected_size}")
        if not math.isfinite(lip_length) or lip_length <= 0.0:
            errors.append(f"invalid LIP length {lip_length}")
        if abs(lip_length - duration_s) > 0.002:
            errors.append(f"LIP length {lip_length:.4f}s disagrees with WAV {duration_s:.4f}s")
        if lip_count < 4:
            errors.append(f"LIP has too few keyframes ({lip_count} < 4)")

        keys: list[tuple[float, int]] = []
        for idx in range(lip_count):
            off = 16 + idx * 5
            if off + 5 <= len(lip_data):
                kt, ks = struct.unpack_from("<fB", lip_data, off)
                keys.append((kt, ks))
        if keys:
            if keys[0][0] != 0.0 or keys[0][1] != 0:
                errors.append(f"LIP first key must be (0.0, 0), got {keys[0]!r}")
            last_ratio = float(keys[-1][0]) / float(lip_length) if lip_length > 0 else 0.0
            if not (0.99999 < last_ratio < 1.00001):
                errors.append(
                    f"LIP last key ratio {last_ratio:.7f} fails Lip::curve (0.99999, 1.00001)"
                )
            if keys[-1][1] != 0:
                errors.append(f"LIP last key shape must be 0 (neutral), got {keys[-1][1]}")
            for idx in range(1, len(keys)):
                if not (keys[idx][0] > keys[idx - 1][0]):
                    errors.append(
                        f"LIP timestamps non-monotonic at key {idx}: "
                        f"{keys[idx - 1][0]} -> {keys[idx][0]}"
                    )
                    break
            for idx, (_, shape) in enumerate(keys):
                if shape > 15:
                    errors.append(f"LIP key {idx} shape {shape} > 15")
                    break

    if errors:
        raise ValueError(f"QC failed for {resref}: " + "; ".join(errors))

    return {
        "duration_s": round(duration_s, 4),
        "peak_db": round(peak_db, 2),
        "rms_db": round(rms_db, 2),
        "active_rms_db": round(active_rms_db, 2),
        "clipped_samples": clipped_samples,
        "words_per_sec": round(wps_actual, 2),
        "lip_keyframes": lip_count,
    }


def build_audition_reel(
    wav_entries: list[tuple[str, Path]],
    out_mp3: Path,
    gap_s: float = 0.55,
    bitrate: str = "160k",
) -> list[dict[str, Any]]:
    ffmpeg = vf.find_ffmpeg()
    if not ffmpeg:
        raise RuntimeError("ffmpeg not found on PATH")
    gap = np.zeros(int(SR_OUT * gap_s), dtype=np.float32)
    chunks: list[np.ndarray] = []
    cue_sheet: list[dict[str, Any]] = []
    cursor_s = 0.0

    for resref, wav_path in wav_entries:
        with wave.open(str(wav_path), "rb") as wf:
            raw = (
                np.frombuffer(wf.readframes(wf.getnframes()), dtype=np.int16).astype(np.float32)
                / 32767.0
            )
        dur_s = float(raw.size) / float(SR_OUT)
        cue_sheet.append(
            {
                "resref": resref,
                "start_s": round(cursor_s, 2),
                "end_s": round(cursor_s + dur_s, 2),
                "duration_s": round(dur_s, 2),
            }
        )
        chunks.append(raw)
        chunks.append(gap)
        cursor_s += dur_s + gap_s

    out_mp3.parent.mkdir(parents=True, exist_ok=True)
    tmp_wav = out_mp3.with_suffix(".tmp.wav")
    vf.write_wav_pcm16(tmp_wav, np.concatenate(chunks), SR_OUT)
    res = subprocess.run(
        [
            ffmpeg,
            "-y",
            "-i",
            str(tmp_wav),
            "-ac",
            "1",
            "-ar",
            str(SR_OUT),
            "-b:a",
            bitrate,
            str(out_mp3),
        ],
        capture_output=True,
        text=True,
    )
    tmp_wav.unlink(missing_ok=True)
    if res.returncode != 0:
        raise RuntimeError(f"ffmpeg failed: {res.stderr}")
    return cue_sheet


def main() -> int:
    ap = argparse.ArgumentParser(
        description="Project Redemption Wave 7 Track 7 (Rule 10 Bespoke VO Pack B)"
    )
    ap.add_argument("--out-dir", type=Path, default=DEFAULT_OUT_DIR)
    ap.add_argument("--reels-dir", type=Path, default=None)
    ap.add_argument("--model", default=vf.ORPHEUS_MODEL_DEFAULT)
    ap.add_argument("--ollama-url", default=vf.OLLAMA_URL_DEFAULT)
    ap.add_argument("--snac-onnx", default=None)
    ap.add_argument("--takes", type=int, default=1)
    ap.add_argument("--seed-offset", type=int, default=0)
    ap.add_argument("--temp-override", type=float, default=None)
    ap.add_argument("--only", nargs="*")
    ap.add_argument("--skip-existing", action="store_true")
    ap.add_argument("--verify-only", action="store_true")
    ap.add_argument("--dry-run", action="store_true")
    ap.add_argument("--allow-external-out", action="store_true")
    args = ap.parse_args()

    specs = load_pack_b_specs()

    if args.dry_run:
        by_src: dict[str, int] = {}
        for s in specs:
            by_src[s["source_file"]] = by_src.get(s["source_file"], 0) + 1
            joined = " ".join(s["directed_chunks"])
            assert joined.isascii(), f"Non-ASCII directed text in {s['resref']}"
        print(f"wave7_vo_pack_b DRY-RUN OK: {len(specs)} specs validated -> {by_src}")
        return 0

    out_dir = args.out_dir.resolve()
    if not args.allow_external_out:
        try:
            out_dir.relative_to(REPO_ROOT.resolve())
        except ValueError as exc:
            raise SystemExit(
                f"ERROR: refusing to write outside worktree ({out_dir} not under {REPO_ROOT})"
            ) from exc

    only_set = set(args.only) if args.only else None
    sess = None
    if not args.verify_only:
        import onnxruntime as ort

        snac_path = vf.find_snac_onnx(args.snac_onnx)
        sess = ort.InferenceSession(str(snac_path), providers=["CPUExecutionProvider"])
        print(
            f"wave7_vo_pack_b: SNAC={snac_path.name} | Ollama={args.model} | "
            f"out={out_dir} | takes={args.takes}",
            flush=True,
        )

    t0 = time.time()
    verified_count = 0
    groups: dict[str, list[tuple[str, Path]]] = {
        "reel_onderon_dxun.mp3": [],
        "reel_midgame_factions.mp3": [],
        "reel_telos_surface.mp3": [],
    }
    src_to_reel = {
        "engine/sim/src/onderon_politics.rs": "reel_onderon_dxun.mp3",
        "engine/sim/src/midgame_factions.rs": "reel_midgame_factions.mp3",
        "engine/sim/src/telos_surface_politics.rs": "reel_telos_surface.mp3",
    }

    for idx, spec in enumerate(specs, 1):
        resref = spec["resref"]
        wav_path = out_dir / f"{resref}.wav"
        lip_path = out_dir / f"{resref}.lip"
        groups[src_to_reel[spec["source_file"]]].append((resref, wav_path))
        directed_joined = " ".join(spec["directed_chunks"])

        should_synth = (
            (not args.verify_only)
            and (only_set is None or resref in only_set)
            and (not (args.skip_existing and wav_path.is_file() and lip_path.is_file()))
        )

        used_seeds: list[int] = [int(spec["seed"])]
        if should_synth:
            item = dict(spec)
            if args.temp_override is not None:
                item["temperature"] = float(args.temp_override)
            line_t0 = time.time()
            final_wav, _dur, used_seeds = synthesize_line(
                sess,
                item,
                args.model,
                args.ollama_url,
                args.takes,
                args.seed_offset,
            )
            vf.write_wav_pcm16(wav_path, final_wav, SR_OUT)
            vf.generate_lip_v1(final_wav, SR_OUT, lip_path)
            synth_elapsed = time.time() - line_t0
        else:
            synth_elapsed = 0.0

        if wav_path.is_file() and lip_path.is_file():
            qc = verify_wav_and_lip(wav_path, lip_path, resref, directed_joined)
            verified_count += 1
            status = f"synth {synth_elapsed:.1f}s" if should_synth else "verified"
            print(
                f"[{idx:02d}/{len(specs):02d}] {resref:<12} ({spec['voice']:<4}/{spec['dsp']:<17}) "
                f"{qc['duration_s']:5.2f}s | act={qc['active_rms_db']:6.2f}dB "
                f"peak={qc['peak_db']:6.2f}dB lip={qc['lip_keyframes']:3d}k "
                f"wps={qc['words_per_sec']:4.2f} seeds={used_seeds} ({status})",
                flush=True,
            )
        else:
            print(f"[{idx:02d}/{len(specs):02d}] {resref:<12} (not generated yet)", flush=True)

    if args.reels_dir and verified_count == len(specs):
        cue_summary: dict[str, Any] = {}
        for reel_name, wav_list in groups.items():
            reel_path = args.reels_dir / reel_name
            cues = build_audition_reel(wav_list, reel_path, gap_s=0.55, bitrate="160k")
            kb = reel_path.stat().st_size / 1024.0
            total_s = cues[-1]["end_s"] if cues else 0.0
            print(
                f"wave7_vo_pack_b: built 160 kbps MP3 -> {reel_path} "
                f"({len(cues)} lines, {total_s:.2f}s, {kb:.1f} KB)",
                flush=True,
            )
            for c in cues:
                print(
                    f"  {reel_name}: {c['resref']:<12} {c['start_s']:6.2f}s .. {c['end_s']:6.2f}s "
                    f"({c['duration_s']:5.2f}s)",
                    flush=True,
                )
            cue_summary[reel_name] = cues
        cue_json = args.reels_dir / "pack_b_reel_cues.json"
        cue_json.write_bytes((json.dumps(cue_summary, indent=2) + "\n").encode("ascii"))

    print(
        f"wave7_vo_pack_b: finished {verified_count}/{len(specs)} verified in {time.time() - t0:.1f}s",
        flush=True,
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
