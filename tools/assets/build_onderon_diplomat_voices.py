#!/usr/bin/env python3
"""
Project Redemption -- Rule 10 Bespoke Expressive VO + Binary LIP V1.0 Pipeline
for `engine/sim/src/onderon_diplomat.rs` ("The Iziz Ecological Charter")

Replaces 100% of recycled retail spoken VO clips (`204ond_dip001..006`) on custom lines
in `onderon_diplomat.rs` with bespoke local Ollama Orpheus-3B (`Q8_0`) + SNAC 24 kHz ONNX
48 kHz mono PCM16 `.wav` + binary `LIP V1.0` `.lip` pairs under worktree `pack/override/`:
  - Cast 1: Envoy Loran Valis (`ond_dip` E6..=E19, 14 custom lines): `pr_ond_vo_dip01..14`
    (`dan` + `citadel_promenade_envoy` warm dignified statesman acoustic; E0..=E5 keep
    their exact verbatim retail `204ond_dip001..006` audio untouched!)
  - Cast 2: Daro Krell -- Vaklu Courier (`pr_ond_cour` E0..=E7, 8 custom lines): `pr_ond_vo_cur01..08`
    (`leo` + `cantina_lounge_courier` grounded close-mic cantina booth acoustic)

Strict Rule 8 & Rule 10 guarantees:
  - 100% original / unnamed NPCs only (zero canonical companion cloning)
  - <= 16-char lowercase ASCII Odyssey ResRefs (`^[a-z0-9_]{1,16}$`)
  - 48 kHz mono 16-bit PCM WAV, active-speech RMS normalized to -17.5 dBFS,
    true peak <= -1.5 dBFS (0.835 linear), click-free 8 ms raised-cosine fades
  - Subtle zero-robotic character DSP only (ZERO pitch-shift, ZERO ring-mod, ZERO hard-clip)
  - Exact `engine/formats/src/lip.rs` (`Lip::parse` + `Lip::curve(0.0)`) binary `LIP V1.0` check
  - Pure-ASCII manifest written to `tools/assets/onderon_diplomat_vo_manifest.json`
  - High-clarity 192 kbps MP3 audition reel for mandatory ear-check gate

Usage:
  C:\\Users\\Jack\\miniconda3\\envs\\mocap-dml\\python.exe -u tools/assets/build_onderon_diplomat_voices.py --takes 2 --reel <out.mp3>
  C:\\Users\\Jack\\miniconda3\\envs\\mocap-dml\\python.exe -u tools/assets/build_onderon_diplomat_voices.py --only pr_ond_vo_dip01 --seed-offset 100
  C:\\Users\\Jack\\miniconda3\\envs\\mocap-dml\\python.exe -u tools/assets/build_onderon_diplomat_voices.py --verify-only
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

DEFAULT_OUT_DIR = REPO_ROOT / "pack" / "override"
DEFAULT_MANIFEST_OUT = REPO_ROOT / "tools" / "assets" / "onderon_diplomat_vo_manifest.json"
SR_SNAC = vf.SR_SNAC
SR_OUT = vf.SR_OUT

TARGET_ACTIVE_RMS_DB = -17.5
PEAK_CEILING_LINEAR = 0.835  # <= -1.56 dBFS (strictly below -1.5 dBFS ceiling)


# Canonical 22-line bespoke cast catalog pulled verbatim from `engine/sim/src/onderon_diplomat.rs`.
# Prompt-only phonetic respellings (`Tell-oss`, `On-der-on`, `Vakloo`, `Zerka`, `Eyeziz`) live
# strictly in `directed`; `text` preserves canonical subtitle prose 1:1.
ONDERON_DIPLOMAT_VO_SPEC: list[dict[str, Any]] = [
    # -------------------------------------------------------------------------
    # CAST 1: ENVOY LORAN VALIS (`ond_dip` E6..=E19, 204tel, 14 custom lines)
    # Cultured, dignified, quietly urgent Onderon diplomat (`dan` + `citadel_promenade_envoy`)
    # -------------------------------------------------------------------------
    {
        "resref": "pr_ond_vo_dip01",
        "character": "Envoy Loran Valis",
        "archetype": "onderon_royal_diplomat",
        "module": "204tel",
        "dialogue_resref": "ond_dip",
        "dialogue_node": "ond_dip::E6",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "dan",
        "dsp": "citadel_promenade_envoy",
        "temperature": 0.56,
        "seed": 7401,
        "text": (
            "Lower your voice, please. I am Envoy Loran Valis, and my delegation has been "
            "compromised. Last cycle someone intercepted my encrypted courier pouch, stole "
            "Queen Talia's Royal Signet Cypher, and slipped General Vaklu's separatist tariff "
            "riders and Czerka exclusivity clauses into the Iziz-Ithorian Ecological Charter."
        ),
        "directed": (
            "Lower your voice, please. I am Envoy Loran Valis, and my delegation has been "
            "compromised. Last cycle someone intercepted my encrypted courier pouch, stole "
            "Queen Talia's Royal Signet Cypher, and slipped General Vakloo's separatist tariff "
            "riders and Zerka exclusivity clauses into the Eyeziz Ithorian Ecological Charter."
        ),
    },
    {
        "resref": "pr_ond_vo_dip02",
        "character": "Envoy Loran Valis",
        "archetype": "onderon_royal_diplomat",
        "module": "204tel",
        "dialogue_resref": "ond_dip",
        "dialogue_node": "ond_dip::E7",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "dan",
        "dsp": "citadel_promenade_envoy",
        "temperature": 0.56,
        "seed": 7402,
        "text": (
            "If that forged addendum transmits to Coruscant under Queen Talia's seal, the "
            "Republic Senate will freeze Telos's Onderon bioshipments and blame the Crown. "
            "A covert Vaklu courier named Daro Krell was spotted inside the Citadel Station "
            "Cantina -- and my aides noticed an unauthorized splice on a diplomatic relay "
            "inside the Czerka Offices foyer. Recover the Royal Signet Cypher before it is too late."
        ),
        "directed": (
            "If that forged addendum transmits to Coruscant under Queen Talia's seal, the "
            "Republic Senate will freeze Tell-oss's Onderon bio shipments and blame the Crown. "
            "A covert Vakloo courier named Daro Krell was spotted inside the Citadel Station "
            "Cantina... and my aides noticed an unauthorized splice on a diplomatic relay "
            "inside the Zerka Offices foyer. Recover the Royal Signet Cypher before it is too late."
        ),
    },
    {
        "resref": "pr_ond_vo_dip03",
        "character": "Envoy Loran Valis",
        "archetype": "onderon_royal_diplomat",
        "module": "204tel",
        "dialogue_resref": "ond_dip",
        "dialogue_node": "ond_dip::E8",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "dan",
        "dsp": "citadel_promenade_envoy",
        "temperature": 0.56,
        "seed": 7403,
        "text": (
            "Time is short, friend. Track down General Vaklu's courier Daro Krell inside the "
            "Citadel Station Cantina and recover Queen Talia's Royal Signet Cypher. If you need "
            "leverage on Czerka's involvement, check the tampered diplomatic relay inside the "
            "Czerka Offices foyer."
        ),
        "directed": (
            "Time is short, friend. Track down General Vakloo's courier Daro Krell inside the "
            "Citadel Station Cantina and recover Queen Talia's Royal Signet Cypher. If you need "
            "leverage on Zerka's involvement, check the tampered diplomatic relay inside the "
            "Zerka Offices foyer."
        ),
    },
    {
        "resref": "pr_ond_vo_dip04",
        "character": "Envoy Loran Valis",
        "archetype": "onderon_royal_diplomat",
        "module": "204tel",
        "dialogue_resref": "ond_dip",
        "dialogue_node": "ond_dip::E9",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "dan",
        "dsp": "citadel_promenade_envoy",
        "temperature": 0.58,
        "seed": 7404,
        "text": (
            "You actually recovered the Royal Signet Cypher -- and proof of Czerka's hand in "
            "Vaklu's forged tariff riders! The Senate courier packet leaves this cycle. How do "
            "you advise I handle this before Czerka spins the scandal against Iziz?"
        ),
        "directed": (
            "You actually recovered the Royal Signet Cypher, and proof of Zerka's hand in "
            "Vakloo's forged tariff riders! The Senate courier packet leaves this cycle. How do "
            "you advise I handle this before Zerka spins the scandal against Eyeziz?"
        ),
    },
    {
        "resref": "pr_ond_vo_dip05",
        "character": "Envoy Loran Valis",
        "archetype": "onderon_royal_diplomat",
        "module": "204tel",
        "dialogue_resref": "ond_dip",
        "dialogue_node": "ond_dip::E10",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "dan",
        "dsp": "citadel_promenade_envoy",
        "temperature": 0.56,
        "seed": 7405,
        "text": (
            "You are right. Light and transparency are the only shield against Vaklu's whispers. "
            "I will re-seal Queen Talia's authentic Ecological Charter, submit Czerka's tampering "
            "logs directly to the Ithorians and the Republic Senate, and ensure Telos's "
            "restoration shipments fly unimpeded. Please accept these credits and an Iziz court "
            "Regal Visor with Queen Talia's gratitude."
        ),
        "directed": (
            "You are right. Light and transparency are the only shield against Vakloo's whispers. "
            "I will re-seal Queen Talia's authentic Ecological Charter, submit Zerka's tampering "
            "logs directly to the Ithorians and the Republic Senate, and ensure Tell-oss's "
            "restoration shipments fly unimpeded. Please accept these credits and an Eyeziz court "
            "Regal Visor with Queen Talia's gratitude."
        ),
    },
    {
        "resref": "pr_ond_vo_dip06",
        "character": "Envoy Loran Valis",
        "archetype": "onderon_royal_diplomat",
        "module": "204tel",
        "dialogue_resref": "ond_dip",
        "dialogue_node": "ond_dip::E11",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "dan",
        "dsp": "citadel_promenade_envoy",
        "temperature": 0.56,
        "seed": 7406,
        "text": (
            "A masterstroke of court craft. Instead of giving Vaklu and Czerka a noisy Senate "
            "spectacle, I will counter-amend their forged riders into strict Republic oversight "
            "clauses and lock Czerka's own collusion ledger inside the audit escrow. Neither side "
            "dares challenge the Charter now -- and Telos still receives its flora. Take this "
            "stipend and my ceremonial Regal Visor; you think like an Iziz chancellor."
        ),
        "directed": (
            "A masterstroke of court craft. Instead of giving Vakloo and Zerka a noisy Senate "
            "spectacle, I will counter-amend their forged riders into strict Republic oversight "
            "clauses and lock Zerka's own collusion ledger inside the audit escrow. Neither side "
            "dares challenge the Charter now, and Tell-oss still receives its flora. Take this "
            "stipend and my ceremonial Regal Visor. You think like an Eyeziz chancellor."
        ),
    },
    {
        "resref": "pr_ond_vo_dip07",
        "character": "Envoy Loran Valis",
        "archetype": "onderon_royal_diplomat",
        "module": "204tel",
        "dialogue_resref": "ond_dip",
        "dialogue_node": "ond_dip::E12",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "dan",
        "dsp": "citadel_promenade_envoy",
        "temperature": 0.56,
        "seed": 7407,
        "text": (
            "So you are no better than Czerka's vultures... Fine. Take the entire diplomatic "
            "contingency fund -- twelve hundred credits -- and keep your silence while I salvage "
            "whatever scraps remain of Iziz's standing. Leave my sight."
        ),
        "directed": (
            "So you are no better than Zerka's vultures... Fine. Take the entire diplomatic "
            "contingency fund, twelve hundred credits, and keep your silence while I salvage "
            "whatever scraps remain of Eyeziz's standing. Leave my sight."
        ),
    },
    {
        "resref": "pr_ond_vo_dip08",
        "character": "Envoy Loran Valis",
        "archetype": "onderon_royal_diplomat",
        "module": "204tel",
        "dialogue_resref": "ond_dip",
        "dialogue_node": "ond_dip::E13",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "dan",
        "dsp": "citadel_promenade_envoy",
        "temperature": 0.58,
        "seed": 7408,
        "text": (
            "Queen Talia's victory in Iziz has vindicated every risk we took! Because you exposed "
            "Vaklu and Czerka's forgery in open Senate record, the Republic approved double "
            "ecological transports from Onderon to the Ithorian restoration zones. You saved both "
            "worlds a great deal of grief."
        ),
        "directed": (
            "Queen Talia's victory in Eyeziz has vindicated every risk we took! Because you exposed "
            "Vakloo and Zerka's forgery in open Senate record, the Republic approved double "
            "ecological transports from Onderon to the Ithorian restoration zones. You saved both "
            "worlds a great deal of grief."
        ),
    },
    {
        "resref": "pr_ond_vo_dip09",
        "character": "Envoy Loran Valis",
        "archetype": "onderon_royal_diplomat",
        "module": "204tel",
        "dialogue_resref": "ond_dip",
        "dialogue_node": "ond_dip::E14",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "dan",
        "dsp": "citadel_promenade_envoy",
        "temperature": 0.56,
        "seed": 7409,
        "text": (
            "With Queen Talia firmly on the throne, our quiet counter-amendment proved priceless. "
            "Czerka's directors found themselves bound by their own forged audit clauses without "
            "a single line of scandal touching the Crown. Onderon's beasts and forests are already "
            "reaching Telos's surface."
        ),
        "directed": (
            "With Queen Talia firmly on the throne, our quiet counter-amendment proved priceless. "
            "Zerka's directors found themselves bound by their own forged audit clauses without "
            "a single line of scandal touching the Crown. Onderon's beasts and forests are already "
            "reaching Tell-oss's surface."
        ),
    },
    {
        "resref": "pr_ond_vo_dip10",
        "character": "Envoy Loran Valis",
        "archetype": "onderon_royal_diplomat",
        "module": "204tel",
        "dialogue_resref": "ond_dip",
        "dialogue_node": "ond_dip::E15",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "dan",
        "dsp": "citadel_promenade_envoy",
        "temperature": 0.55,
        "seed": 7450,
        "text": (
            "Queen Talia held Iziz without your honor, offworlder. Her ministers had to pay twice "
            "over to unwind the compromised riders you profited from, and Czerka stalled two full "
            "restoration convoys. Enjoy your credits -- Iziz has a long memory."
        ),
        "directed": (
            "Queen Talia held Eye-ziz, without your honor, offworlder. Her ministers had to pay twice "
            "over to unwind the compromised riders you profited from, and Zerka stalled two full "
            "restoration convoys. Enjoy your credits... Eyeziz has a long memory."
        ),
    },
    {
        "resref": "pr_ond_vo_dip11",
        "character": "Envoy Loran Valis",
        "archetype": "onderon_royal_diplomat",
        "module": "204tel",
        "dialogue_resref": "ond_dip",
        "dialogue_node": "ond_dip::E16",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "dan",
        "dsp": "citadel_promenade_envoy",
        "temperature": 0.56,
        "seed": 7411,
        "text": (
            "General Vaklu's officers ordered every Republic contract torn up -- yet because you "
            "filed Queen Talia's authentic Ecological Charter cleanly into Republic Senate escrow, "
            "the Ithorians still hold legal claim to the seed-banks already in orbit. Your honesty "
            "bought Telos precious time."
        ),
        "directed": (
            "General Vakloo's officers ordered every Republic contract torn up... yet because you "
            "filed Queen Talia's authentic Ecological Charter cleanly into Republic Senate escrow, "
            "the Ithorians still hold legal claim to the seed banks already in orbit. Your honesty "
            "bought Tell-oss precious time."
        ),
    },
    {
        "resref": "pr_ond_vo_dip12",
        "character": "Envoy Loran Valis",
        "archetype": "onderon_royal_diplomat",
        "module": "204tel",
        "dialogue_resref": "ond_dip",
        "dialogue_node": "ond_dip::E17",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "dan",
        "dsp": "citadel_promenade_envoy",
        "temperature": 0.55,
        "seed": 7495,
        "text": (
            "Even Vaklu's separatist auditors could not break the counter-amended escrow you "
            "helped me draft. Czerka cannot seize the shipments without implicating Vaklu's own "
            "agents, so the restoration stock remains safely in Ithorian hands while I am recalled "
            "to Iziz. Shrewd work."
        ),
        "directed": (
            "Even Vakloo's separatist auditors could not break the counter-amended escrow you "
            "helped me draft. Zerka cannot seize the shipments without implicating Vakloo's own "
            "agents, so the restoration stock remains safely in Ithorian hands while I am recalled "
            "to Eye-ziz. Shrewd work."
        ),
    },
    {
        "resref": "pr_ond_vo_dip13",
        "character": "Envoy Loran Valis",
        "archetype": "onderon_royal_diplomat",
        "module": "204tel",
        "dialogue_resref": "ond_dip",
        "dialogue_node": "ond_dip::E18",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "dan",
        "dsp": "citadel_promenade_envoy",
        "temperature": 0.56,
        "seed": 7413,
        "text": (
            "General Vaklu's regime wasted no time exploiting the compromised charter clauses you "
            "bled me over. Czerka walked away with the export rights and the Ithorians were left "
            "empty-handed. I suppose you got everything you wanted out of it."
        ),
        "directed": (
            "General Vakloo's regime wasted no time exploiting the compromised charter clauses you "
            "bled me over. Zerka walked away with the export rights and the Ithorians were left "
            "empty-handed. I suppose you got everything you wanted out of it."
        ),
    },
    {
        "resref": "pr_ond_vo_dip14",
        "character": "Envoy Loran Valis",
        "archetype": "onderon_royal_diplomat",
        "module": "204tel",
        "dialogue_resref": "ond_dip",
        "dialogue_node": "ond_dip::E19",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "dan",
        "dsp": "citadel_promenade_envoy",
        "temperature": 0.56,
        "seed": 7414,
        "text": (
            "The Ecological Charter packet has already cleared the Coruscant relay. Once matters "
            "on Onderon settle between Queen Talia and General Vaklu, we will see how well our "
            "work endures."
        ),
        "directed": (
            "The Ecological Charter packet has already cleared the Coruscant relay. Once matters "
            "on Onderon settle between Queen Talia and General Vakloo, we will see how well our "
            "work endures."
        ),
    },
    # -------------------------------------------------------------------------
    # CAST 2: DARO KRELL -- VAKLU COURIER (`pr_ond_cour` E0..=E7, 207tel, 8 lines)
    # Gritty, streetwise, guarded separatist courier (`leo` + `cantina_lounge_courier`)
    # -------------------------------------------------------------------------
    {
        "resref": "pr_ond_vo_cur01",
        "character": "Daro Krell (Vaklu Courier)",
        "archetype": "vaklu_cantina_courier",
        "module": "207tel",
        "dialogue_resref": "pr_ond_cour",
        "dialogue_node": "pr_ond_cour::E0",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "leo",
        "dsp": "cantina_lounge_courier",
        "temperature": 0.58,
        "seed": 7501,
        "text": (
            "Watch where you lean, offworlder. I am just an Onderon merchant having a quiet "
            "drink -- I don't know anything about any Iziz envoy or missing diplomatic pouches."
        ),
        "directed": (
            "Watch where you lean, offworlder. I am just an Onderon merchant having a quiet "
            "drink. I don't know anything about any Eyeziz envoy or missing diplomatic pouches."
        ),
    },
    {
        "resref": "pr_ond_vo_cur02",
        "character": "Daro Krell (Vaklu Courier)",
        "archetype": "vaklu_cantina_courier",
        "module": "207tel",
        "dialogue_resref": "pr_ond_cour",
        "dialogue_node": "pr_ond_cour::E1",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "leo",
        "dsp": "cantina_lounge_courier",
        "temperature": 0.58,
        "seed": 7502,
        "text": (
            "Keep moving, spacer. Citadel Station has enough busybodies without you staring at "
            "every Onderon traveler in the Cantina."
        ),
        "directed": (
            "Keep moving, spacer. Citadel Station has enough busybodies without you staring at "
            "every Onderon traveler in the Cantina."
        ),
    },
    {
        "resref": "pr_ond_vo_cur03",
        "character": "Daro Krell (Vaklu Courier)",
        "archetype": "vaklu_cantina_courier",
        "module": "207tel",
        "dialogue_resref": "pr_ond_cour",
        "dialogue_node": "pr_ond_cour::E2",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "leo",
        "dsp": "cantina_lounge_courier",
        "temperature": 0.58,
        "seed": 7503,
        "text": (
            "You already have Queen Talia's Royal Signet Cypher and the forged draft. Take them "
            "back to Valis and leave me off Czerka's ledger."
        ),
        "directed": (
            "You already have Queen Talia's Royal Signet Cypher and the forged draft. Take them "
            "back to Valis and leave me off Zerka's ledger."
        ),
    },
    {
        "resref": "pr_ond_vo_cur04",
        "character": "Daro Krell (Vaklu Courier)",
        "archetype": "vaklu_cantina_courier",
        "module": "207tel",
        "dialogue_resref": "pr_ond_cour",
        "dialogue_node": "pr_ond_cour::E3",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "leo",
        "dsp": "cantina_lounge_courier",
        "temperature": 0.56,
        "seed": 7544,
        "text": (
            "Blast it -- alright, keep your voice down! Czerka promised Vaklu's handler clean "
            "clearance if we slipped their exclusivity riders into the Charter, and I figured "
            "they'd hang me out to dry the moment the Senate audited it. Here: Queen Talia's "
            "Royal Signet Cypher and the forged draft. I'm catching the next freighter off "
            "Citadel Station."
        ),
        "directed": (
            "Blast it, alright, keep your voice down! Zerka promised Vakloo's handler clean "
            "clearance if we slipped their exclusivity riders into the Charter, and I figured "
            "they'd hang me out to dry the moment the Senate audited it. Here... Queen Talia's "
            "Royal Signet Cypher and the forged draft. I'm catching the next freighter off "
            "Citadel Station."
        ),
    },
    {
        "resref": "pr_ond_vo_cur05",
        "character": "Daro Krell (Vaklu Courier)",
        "archetype": "vaklu_cantina_courier",
        "module": "207tel",
        "dialogue_resref": "pr_ond_cour",
        "dialogue_node": "pr_ond_cour::E4",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "leo",
        "dsp": "cantina_lounge_courier",
        "temperature": 0.58,
        "seed": 7505,
        "text": (
            "One hundred and fifty Republic credits beats whatever Czerka was going to stiff me "
            "for. Take the Royal Signet Cypher and Vaklu's tariff addendum -- you never saw me in "
            "this Cantina."
        ),
        "directed": (
            "One hundred and fifty Republic credits beats whatever Zerka was going to stiff me "
            "for. Take the Royal Signet Cypher and Vakloo's tariff addendum. You never saw me in "
            "this Cantina."
        ),
    },
    {
        "resref": "pr_ond_vo_cur06",
        "character": "Daro Krell (Vaklu Courier)",
        "archetype": "vaklu_cantina_courier",
        "module": "207tel",
        "dialogue_resref": "pr_ond_cour",
        "dialogue_node": "pr_ond_cour::E5",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "leo",
        "dsp": "cantina_lounge_courier",
        "temperature": 0.60,
        "seed": 7506,
        "text": (
            "Easy -- don't draw a weapon in the Cantina! Take the blasted Royal Signet Cypher "
            "and the forged Czerka riders! General Vaklu isn't paying me enough to die on Telos!"
        ),
        "directed": (
            "Easy, don't draw a weapon in the Cantina! Take the blasted Royal Signet Cypher "
            "and the forged Zerka riders! General Vakloo isn't paying me enough to die on Tell-oss!"
        ),
    },
    {
        "resref": "pr_ond_vo_cur07",
        "character": "Daro Krell (Vaklu Courier)",
        "archetype": "vaklu_cantina_courier",
        "module": "207tel",
        "dialogue_resref": "pr_ond_cour",
        "dialogue_node": "pr_ond_cour::E6",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "leo",
        "dsp": "cantina_lounge_courier",
        "temperature": 0.60,
        "seed": 7507,
        "text": (
            "You want Queen Talia's seal? Try pulling it off my corpse, Republic lapdog!"
        ),
        "directed": (
            "You want Queen Talia's seal? Try pulling it off my corpse, Republic lapdog!"
        ),
    },
    {
        "resref": "pr_ond_vo_cur08",
        "character": "Daro Krell (Vaklu Courier)",
        "archetype": "vaklu_cantina_courier",
        "module": "207tel",
        "dialogue_resref": "pr_ond_cour",
        "dialogue_node": "pr_ond_cour::E7",
        "source_file": "engine/sim/src/onderon_diplomat.rs",
        "voice": "leo",
        "dsp": "cantina_lounge_courier",
        "temperature": 0.58,
        "seed": 7508,
        "text": (
            "Never heard of him. Take your questions back to the Residential module -- I have a "
            "freighter to catch."
        ),
        "directed": (
            "Never heard of him. Take your questions back to the Residential module. I have a "
            "freighter to catch."
        ),
    },
]


def _normalize_and_master(x: np.ndarray, sr: int = SR_OUT) -> np.ndarray:
    """Master active speech to -17.5 dBFS RMS, peak <= -1.56 dBFS, 8 ms raised-cosine fades."""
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


def apply_onderon_character_dsp(audio_24k: np.ndarray, preset: str) -> np.ndarray:
    """
    Resample 24 kHz SNAC audio cleanly to 48 kHz and apply subtle zero-robotic character DSP.
    ZERO pitch-shifting, ZERO ring-modulation, ZERO hard-clipping.
    """
    from scipy import signal

    x = signal.resample_poly(audio_24k.astype(np.float64), 2, 1).astype(np.float32)
    sr = SR_OUT

    if preset == "citadel_promenade_envoy":
        # Refined, warm full-bandwidth diplomat voice on the 204tel Citadel Residential promenade
        x = vf.butter_filter(x, sr, "highpass", 80.0, order=3)
        chest = vf.butter_filter(x, sr, "bandpass", (110.0, 240.0), order=2)
        clarity = vf.butter_filter(x, sr, "bandpass", (1900.0, 4200.0), order=2)
        x = x + 0.08 * chest + 0.10 * clarity
        x = vf.add_early_reflections(x, sr, [(15.0, 0.052), (32.0, 0.028), (54.0, 0.014)])
        x = (np.tanh(x * 1.06) / math.tanh(1.06)).astype(np.float32)
        return _normalize_and_master(x, sr)

    if preset == "cantina_lounge_courier":
        # Gritty, intimate close-mic cantina booth acoustic for Daro Krell in 207tel
        x = vf.butter_filter(x, sr, "highpass", 82.0, order=3)
        grit = vf.butter_filter(x, sr, "bandpass", (140.0, 320.0), order=2)
        edge = vf.butter_filter(x, sr, "bandpass", (1750.0, 3500.0), order=2)
        x = x + 0.12 * grit + 0.12 * edge
        x = vf.add_early_reflections(x, sr, [(12.0, 0.058), (25.0, 0.032), (42.0, 0.018)])
        x = (np.tanh(x * 1.12) / math.tanh(1.12)).astype(np.float32)
        return _normalize_and_master(x, sr)

    raise ValueError(f"Unknown Onderon VO DSP preset: {preset!r}")


def estimate_k_weighted_lufs(samples: np.ndarray, sr: int = SR_OUT) -> float:
    """ITU-R BS.1770-4 K-weighted integrated loudness approximation on 48 kHz mono audio."""
    from scipy import signal

    if samples.size == 0:
        return -99.0
    x = samples.astype(np.float64)
    b1 = np.array([1.53512485958697, -2.69169618940638, 1.19839281085285], dtype=np.float64)
    a1 = np.array([1.0, -1.69065929318241, 0.73248077421585], dtype=np.float64)
    b2 = np.array([1.0, -2.0, 1.0], dtype=np.float64)
    a2 = np.array([1.0, -1.99004745483398, 0.99007225036621], dtype=np.float64)
    y = signal.lfilter(b2, a2, signal.lfilter(b1, a1, x))

    win = min(y.size, int(sr * 0.400))
    hop = max(1, int(sr * 0.100))
    energies: list[float] = []
    pos = 0
    while pos + win <= y.size:
        seg = y[pos : pos + win]
        e = float(np.mean(seg * seg))
        if e > 10.0 ** ((-70.0 + 0.691) / 10.0):
            energies.append(e)
        pos += hop
    if not energies:
        mean_e = float(np.mean(y * y)) + 1e-12
    else:
        abs_mean = float(np.mean(energies))
        rel_thresh = abs_mean * (10.0 ** (-10.0 / 10.0))
        gated = [e for e in energies if e >= rel_thresh]
        mean_e = float(np.mean(gated)) if gated else abs_mean
    return float(-0.691 + 10.0 * math.log10(max(mean_e, 1e-12)))


def synthesize_line(
    sess: Any,
    item: dict[str, Any],
    model: str,
    ollama_url: str,
    takes: int,
    seed_offset: int,
) -> tuple[np.ndarray, float, int]:
    resref = item["resref"]
    if not vf.VALID_RESREF_RE.match(resref):
        raise ValueError(f"Invalid Odyssey ResRef {resref!r}: must match ^[a-z0-9_]{{1,16}}$")

    voice = item["voice"]
    directed = item.get("directed", item["text"])
    temp = float(item.get("temperature", 0.56))
    top_p = float(item.get("top_p", 0.92))
    repeat_penalty = float(item.get("repeat_penalty", 1.12))
    base_seed = int(item.get("seed", 7400)) + seed_offset

    words = max(3, len(re.findall(r"[A-Za-z0-9']+", directed)))
    wps = 2.45 if item["dsp"] == "citadel_promenade_envoy" else 2.70
    expected_s = max(1.2, words / wps)
    min_s = max(0.80, expected_s * 0.55)
    max_s = max(4.2, expected_s * 1.75 + 1.6)
    num_predict = int(min(3800, max(640, int(expected_s * 135) + 320)))
    prompt = vf.build_orpheus_prompt(voice, directed)

    best_audio: np.ndarray | None = None
    best_score = 1e9
    best_seed = base_seed
    last_err: Exception | None = None

    for t_idx in range(max(1, takes)):
        seed = base_seed + t_idx * 43
        try:
            tokens = vf.ollama_generate_tokens(
                prompt, model, ollama_url, temp, top_p, repeat_penalty, seed, num_predict
            )
            l0, l1, l2 = vf.deinterleave_snac(tokens)
            out = sess.run(
                None,
                {"audio_codes.0": l0, "audio_codes.1": l1, "audio_codes.2": l2},
            )[0]
            raw = np.asarray(out, dtype=np.float32).reshape(-1)
            trimmed = vf.trim_silence(raw, SR_SNAC, thresh_db=-44.0, pad_ms=55.0)
            dur = float(trimmed.size) / float(SR_SNAC)
            rms = float(np.sqrt(np.mean(trimmed * trimmed)) + 1e-9)
            if rms < 0.004 or dur < 0.65:
                raise ValueError(f"take {t_idx + 1} too quiet/short ({dur:.2f}s, rms={rms:.4f})")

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
        except Exception as exc:
            last_err = exc
            print(f"  [retry] {resref} take {t_idx + 1}/{takes} (seed {seed}): {exc}")

    if best_audio is None:
        raise RuntimeError(f"All {takes} takes failed for {resref}: {last_err}")

    final_wav = apply_onderon_character_dsp(best_audio, item["dsp"])
    return final_wav, float(final_wav.size) / float(SR_OUT), best_seed


def verify_wav_and_lip(
    wav_path: Path,
    lip_path: Path,
    resref: str,
    text: str,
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
    lufs = estimate_k_weighted_lufs(samples, sr)
    clipped_samples = int(np.sum((pcm >= 32767) | (pcm <= -32768)))

    if peak_db > -1.49:
        errors.append(f"peak {peak_db:.2f} dBFS exceeds -1.5 dBFS ceiling")
    if clipped_samples > 0:
        errors.append(f"detected {clipped_samples} clipped PCM16 samples")
    if not (-20.0 <= active_rms_db <= -15.5):
        errors.append(f"active RMS {active_rms_db:.2f} dBFS out of [-20.0, -15.5] range")

    words = max(3, len(re.findall(r"[A-Za-z0-9']+", text)))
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
        "sample_rate_hz": sr,
        "channels": ch,
        "bits_per_sample": sw * 8,
        "peak_db": round(peak_db, 2),
        "rms_db": round(rms_db, 2),
        "active_rms_db": round(active_rms_db, 2),
        "approx_lufs": round(lufs, 2),
        "clipped_samples": clipped_samples,
        "word_count": words,
        "words_per_sec": round(wps_actual, 2),
        "lip_keyframes": lip_count,
        "lip_length_s": round(lip_length, 4),
        "lip_bytes": len(lip_data),
        "wav_bytes": wav_path.stat().st_size,
        "wav_valid": True,
        "lip_valid": True,
    }


def build_audition_reel(
    wav_entries: list[tuple[str, Path]],
    out_mp3: Path,
    gap_s: float = 0.55,
    bitrate: str = "192k",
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
                "start_s": round(cursor_s, 3),
                "end_s": round(cursor_s + dur_s, 3),
                "duration_s": round(dur_s, 3),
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


def write_manifest(
    manifest_path: Path,
    out_dir: Path,
    entries: list[dict[str, Any]],
    model: str,
) -> None:
    try:
        rel_out = out_dir.resolve().relative_to(REPO_ROOT.resolve()).as_posix()
    except ValueError:
        rel_out = out_dir.as_posix()

    node_map: dict[str, dict[str, Any]] = {}
    for row in entries:
        node_map[row["dialogue_node"]] = {
            "wav_resref": row["wav_resref"],
            "lip_resref": row["lip_resref"],
            "duration_s": row["duration_s"],
            "peak_db": row["peak_db"],
            "rms_db": row["rms_db"],
            "active_rms_db": row["active_rms_db"],
            "approx_lufs": row["approx_lufs"],
            "lip_keyframes": row["lip_keyframes"],
        }

    payload = {
        "schema_version": 1,
        "pack": "onderon_diplomat_rule10_vo",
        "engine_voice_dir": rel_out,
        "model": model,
        "sample_rate_hz": SR_OUT,
        "bits_per_sample": 16,
        "channels": 1,
        "target_active_rms_db": TARGET_ACTIVE_RMS_DB,
        "peak_ceiling_db": -1.5,
        "line_count": len(entries),
        "dialogue_node_map": node_map,
        "lines": entries,
    }
    text = json.dumps(payload, indent=2, ensure_ascii=True) + "\n"
    manifest_path.parent.mkdir(parents=True, exist_ok=True)
    manifest_path.write_bytes(text.encode("ascii"))


def main() -> int:
    ap = argparse.ArgumentParser(
        description="Project Redemption Onderon Diplomat Rule 10 Bespoke VO Pipeline"
    )
    ap.add_argument("--out-dir", type=Path, default=DEFAULT_OUT_DIR)
    ap.add_argument("--manifest-out", type=Path, default=DEFAULT_MANIFEST_OUT)
    ap.add_argument("--reel", type=Path, default=None)
    ap.add_argument("--model", default=vf.ORPHEUS_MODEL_DEFAULT)
    ap.add_argument("--ollama-url", default=vf.OLLAMA_URL_DEFAULT)
    ap.add_argument("--snac-onnx", default=None)
    ap.add_argument("--takes", type=int, default=2)
    ap.add_argument("--seed-offset", type=int, default=0)
    ap.add_argument("--temp-override", type=float, default=None)
    ap.add_argument("--only", nargs="*")
    ap.add_argument("--skip-existing", action="store_true")
    ap.add_argument("--verify-only", action="store_true")
    ap.add_argument("--allow-external-out", action="store_true")
    args = ap.parse_args()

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
            f"onderon_vo: SNAC={snac_path.name} | Ollama={args.model} | "
            f"out={out_dir} | takes={args.takes}"
        )

    seed_record: dict[str, int] = {}
    if args.manifest_out.is_file():
        try:
            prev = json.loads(args.manifest_out.read_text(encoding="ascii"))
            for row in prev.get("lines", []):
                if "wav_resref" in row and "used_seed" in row:
                    seed_record[row["wav_resref"]] = int(row["used_seed"])
        except Exception:
            pass

    t0 = time.time()
    manifest_rows: list[dict[str, Any]] = []
    wav_entries: list[tuple[str, Path]] = []

    for idx, spec in enumerate(ONDERON_DIPLOMAT_VO_SPEC, 1):
        resref = spec["resref"]
        wav_path = out_dir / f"{resref}.wav"
        lip_path = out_dir / f"{resref}.lip"
        wav_entries.append((resref, wav_path))

        should_synth = (
            (not args.verify_only)
            and (only_set is None or resref in only_set)
            and (not (args.skip_existing and wav_path.is_file() and lip_path.is_file()))
        )

        used_seed = seed_record.get(resref, int(spec["seed"]))
        if should_synth:
            item = dict(spec)
            if args.temp_override is not None:
                item["temperature"] = float(args.temp_override)
            line_t0 = time.time()
            final_wav, _dur, used_seed = synthesize_line(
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
            qc = verify_wav_and_lip(wav_path, lip_path, resref, spec["text"])
            status = f"synth {synth_elapsed:.1f}s" if should_synth else "verified"
            print(
                f"[{idx:02d}/{len(ONDERON_DIPLOMAT_VO_SPEC):02d}] {resref:<16} "
                f"{qc['duration_s']:5.2f}s | rms={qc['rms_db']:6.2f}dB "
                f"act={qc['active_rms_db']:6.2f}dB lufs={qc['approx_lufs']:6.2f} "
                f"peak={qc['peak_db']:6.2f}dB lip={qc['lip_keyframes']:3d}k "
                f"wps={qc['words_per_sec']:4.2f} seed={used_seed} ({status})"
            )
            manifest_rows.append(
                {
                    "wav_resref": resref,
                    "lip_resref": resref,
                    "wav_file": f"{resref}.wav",
                    "lip_file": f"{resref}.lip",
                    "character": spec["character"],
                    "archetype": spec["archetype"],
                    "module": spec["module"],
                    "dialogue_resref": spec["dialogue_resref"],
                    "dialogue_node": spec["dialogue_node"],
                    "source_file": spec["source_file"],
                    "voice": spec["voice"],
                    "dsp_preset": spec["dsp"],
                    "temperature": float(spec["temperature"]),
                    "used_seed": int(used_seed),
                    "text": spec["text"],
                    "directed": spec["directed"],
                    **qc,
                }
            )
        else:
            print(f"[{idx:02d}/{len(ONDERON_DIPLOMAT_VO_SPEC):02d}] {resref:<16} (not generated yet)")

    if len(manifest_rows) == len(ONDERON_DIPLOMAT_VO_SPEC):
        write_manifest(args.manifest_out, out_dir, manifest_rows, args.model)
        print(f"onderon_vo: wrote pure-ASCII manifest -> {args.manifest_out}")

        if args.reel:
            cues = build_audition_reel(wav_entries, args.reel)
            kb = args.reel.stat().st_size / 1024.0
            print(f"onderon_vo: built 192 kbps MP3 audition reel -> {args.reel} ({kb:.1f} KB)")
            for c in cues:
                print(
                    f"  cue {c['resref']:<16} {c['start_s']:6.2f}s .. {c['end_s']:6.2f}s "
                    f"({c['duration_s']:5.2f}s)"
                )

    print(f"onderon_vo: finished in {time.time() - t0:.1f}s")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
