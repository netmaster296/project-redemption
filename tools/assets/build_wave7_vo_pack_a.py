#!/usr/bin/env python3
"""
Project Redemption -- Wave 7 Track 6 Bespoke Orpheus-3B Voice Pack A
(`wave7-vo-ufc-and-dantooine`, Rule 10 Compliant -- 59 Original Non-Canonical NPC Lines)

Synthesizes, DSP-processes, masters, lip-syncs, QC-verifies, and builds 160 kbps MP3 review
reels for ALL 59 original non-canonical NPC voice lines:
  - Part A (20 lines): `207tel` Underground Fight Dojo (`pr_ufc_ann_01..12` campy Taris-style
    ring announcer + `pr_ufc_ftr_01..08` off-duty gym fighters Torv, Vexx, Tala, Korr),
    exporting metadata to `tools/assets/wave7_ufc_dojo_vo_manifest.json`.
  - Part B (23 lines): Dantooine Politics (`engine/sim/src/dantooine_politics.rs` -- Elara Venn
    `pr_w5_dan01..10,22`, Dax Korren `pr_w5_dan11..17,23`, Veyn Kell `pr_w5_dan18..21`), pulled
    verbatim from read-only `tools/assets/wave5_laneb_vo_manifest.json`.
  - Part C (16 lines): Korriban Echoes (`engine/sim/src/korriban_echoes.rs` -- Surveyor Bram
    Velor `pr_ke_czk01..08`, Archivist Nera Solis `pr_ke_scv01..08`), pulled verbatim from
    read-only `tools/assets/wave5_laneb_vo_manifest.json`.

Studio Pipeline & Hard Bans:
  - Local Ollama `hf.co/unsloth/orpheus-3b-0.1-ft-GGUF:Q8_0` + SNAC 24 kHz ONNX (CPU).
  - ZERO canonical voice cloning, ZERO pitch-shift, ZERO ring-mod/AM-tremolo, ZERO hard-clip.
  - UNHYPHENATED prompt-only phonetic respellings (`Dantooeen`, `Koonda`, `Zurka`, `Revven`,
    `Exar Koon`, `Corusant`, `Nar Shaddah`, `Eechahnee`, `Vane`) to prevent syllable splits.
  - Mastering: 48 kHz mono 16-bit PCM WAV, active-speech RMS -17.5 dBFS, true peak <= -1.5 dBFS
    (0.835 linear), click-free 10 ms raised-cosine fades, exact binary `LIP V1.0` matching WAV
    duration with speech-only envelope so reverb tails never flap lips.

Usage:
  C:\\Users\\Jack\\miniconda3\\envs\\mocap-dml\\python.exe -u tools/assets/build_wave7_vo_pack_a.py --reels-dir <dir>
  C:\\Users\\Jack\\miniconda3\\envs\\mocap-dml\\python.exe -u tools/assets/build_wave7_vo_pack_a.py --only pr_ufc_ann_05 --seed-offset 100 --reels-dir <dir>
  C:\\Users\\Jack\\miniconda3\\envs\\mocap-dml\\python.exe -u tools/assets/build_wave7_vo_pack_a.py --verify-only --reels-dir <dir>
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
DEFAULT_UFC_MANIFEST = REPO_ROOT / "tools" / "assets" / "wave7_ufc_dojo_vo_manifest.json"
LANEB_MANIFEST_PATH = REPO_ROOT / "tools" / "assets" / "wave5_laneb_vo_manifest.json"

SR_SNAC = vf.SR_SNAC
SR_OUT = vf.SR_OUT

TARGET_ACTIVE_RMS_DB = -17.5
PEAK_CEILING_LINEAR = 0.835  # <= -1.56 dBFS (strictly below -1.5 dBFS ceiling)


# Part A: 207tel Underground Fight Dojo (20 original non-canonical NPC lines).
# Prompt-only `directed` avoids ALL-CAPS shout glitches and hyphenated syllable splits while
# `text` preserves canonical subtitle prose 1:1.
UFC_DOJO_SPEC: list[dict[str, Any]] = [
    # --- Campy Taris-Style Underground Ring Announcer (12 lines, zac + ufc_cantina_pa) ---
    {
        "group": "ufc_dojo",
        "resref": "pr_ufc_ann_01",
        "module": "207tel",
        "dlg_resref": "pr_tel_ring",
        "node_id": "ann_01_lobby_welcome",
        "speaker_name": "Citadel Ring Announcer",
        "canonical_no_clone": False,
        "dramatic_stakes": "routine",
        "voice": "zac",
        "dsp": "ufc_cantina_pa",
        "temperature": 0.64,
        "seed": 9101,
        "acting_direction": (
            "Campy, booming Taris-dueling-ring showman welcoming spacers behind the bookcase "
            "into the secret fight dojo -- theatrical grin in the voice, lively cantina PA punch."
        ),
        "text": "Welcome to Citadel's best-kept secret, folks -- behind the shelves and beneath the law!",
        "directed": "Welcome to Citadel's best kept secret, folks! Behind the shelves and beneath the law!",
    },
    {
        "group": "ufc_dojo",
        "resref": "pr_ufc_ann_02",
        "module": "207tel",
        "dlg_resref": "pr_tel_ring",
        "node_id": "ann_02_crowd_warmup",
        "speaker_name": "Citadel Ring Announcer",
        "canonical_no_clone": False,
        "dramatic_stakes": "tense",
        "voice": "zac",
        "dsp": "ufc_cantina_pa",
        "temperature": 0.64,
        "seed": 9102,
        "acting_direction": (
            "Swaggering crowd warm-up bark over the cage PA -- crisp rhythmic hype building "
            "excitement for the next bout."
        ),
        "text": "Step up to the steel! Credits on the rail and blood on the canvas!",
        "directed": "Step up to the steel! Credits on the rail, and blood on the canvas!",
    },
    {
        "group": "ufc_dojo",
        "resref": "pr_ufc_ann_03",
        "module": "207tel",
        "dlg_resref": "pr_tel_ring",
        "node_id": "ann_03_bout_opening",
        "speaker_name": "Citadel Ring Announcer",
        "canonical_no_clone": False,
        "dramatic_stakes": "high_stakes",
        "voice": "zac",
        "dsp": "ufc_cantina_pa",
        "temperature": 0.64,
        "seed": 9103,
        "acting_direction": (
            "Commanding bout-opening call -- big Taris-style projection, playful swagger on "
            "'give these spacers a show!'."
        ),
        "text": "Fighters to your corners! No blasters, no excuses -- give these spacers a show!",
        "directed": "Fighters to your corners! No blasters, no excuses... give these spacers a show!",
    },
    {
        "group": "ufc_dojo",
        "resref": "pr_ufc_ann_04",
        "module": "207tel",
        "dlg_resref": "pr_tel_ring",
        "node_id": "ann_04_relay_rules",
        "speaker_name": "Citadel Ring Announcer",
        "canonical_no_clone": False,
        "dramatic_stakes": "routine",
        "voice": "zac",
        "dsp": "ufc_cantina_pa",
        "temperature": 0.63,
        "seed": 9104,
        "acting_direction": (
            "Winking showman pitch teasing the party relay slate -- sly, upbeat invitation "
            "addressing the whole room."
        ),
        "text": "Think one brawler isn't enough? Sign the relay slate and bring your whole crew!",
        "directed": "Think one brawler isn't enough? Sign the relay slate and bring your whole crew!",
    },
    {
        "group": "ufc_dojo",
        "resref": "pr_ufc_ann_05",
        "module": "207tel",
        "dlg_resref": "pr_tel_ring",
        "node_id": "ann_05_relay_next_contestant",
        "speaker_name": "Citadel Ring Announcer",
        "canonical_no_clone": False,
        "dramatic_stakes": "climactic",
        "voice": "zac",
        "dsp": "ufc_cantina_pa",
        "temperature": 0.68,
        "seed": 9505,
        "acting_direction": (
            "Mandatory party relay cage-match signature call -- big, booming, theatrical "
            "Taris-announcer drumroll pause before belting out 'the next contestant!'."
        ),
        "text": "AND NOW -- THE NEXT CONTESTANT!!",
        "directed": "And now! The next contestant!",
    },
    {
        "group": "ufc_dojo",
        "resref": "pr_ufc_ann_06",
        "module": "207tel",
        "dlg_resref": "pr_tel_ring",
        "node_id": "ann_06_intro_torv",
        "speaker_name": "Citadel Ring Announcer",
        "canonical_no_clone": False,
        "dramatic_stakes": "high_stakes",
        "voice": "zac",
        "dsp": "ufc_cantina_pa",
        "temperature": 0.66,
        "seed": 9556,
        "acting_direction": (
            "Prizefight ring introduction for heavy brawler Iron-Jaw Torv -- rolling showman "
            "build-up punching the fighter's nickname."
        ),
        "text": "In the near corner -- heavy iron and bad intentions -- 'Iron-Jaw' Torv!",
        "directed": "In the near corner, heavy iron and bad intentions! Iron Jaw Torve!",
    },
    {
        "group": "ufc_dojo",
        "resref": "pr_ufc_ann_07",
        "module": "207tel",
        "dlg_resref": "pr_tel_ring",
        "node_id": "ann_07_intro_vexx",
        "speaker_name": "Citadel Ring Announcer",
        "canonical_no_clone": False,
        "dramatic_stakes": "high_stakes",
        "voice": "zac",
        "dsp": "ufc_cantina_pa",
        "temperature": 0.64,
        "seed": 9107,
        "acting_direction": (
            "Snappy, fast-talking ring intro for quick brawler Switchblade Vexx -- agile tempo "
            "matching a street-smart striker."
        ),
        "text": "Fast hands, faster footwork, straight off the docks -- 'Switchblade' Vexx!",
        "directed": "Fast hands, faster footwork, straight off the docks... Switchblade Vexx!",
    },
    {
        "group": "ufc_dojo",
        "resref": "pr_ufc_ann_08",
        "module": "207tel",
        "dlg_resref": "pr_tel_ring",
        "node_id": "ann_08_intro_tala",
        "speaker_name": "Citadel Ring Announcer",
        "canonical_no_clone": False,
        "dramatic_stakes": "high_stakes",
        "voice": "zac",
        "dsp": "ufc_cantina_pa",
        "temperature": 0.64,
        "seed": 9558,
        "acting_direction": (
            "Sharp, electric ring intro for Echani-trained Tala the Viper -- crisp reverence "
            "for her martial pedigree turning into cage-fight hype."
        ),
        "text": "Trained on Echani mats and spoiling for a brawl -- Tala the Viper!",
        "directed": "Trained on Ee'tchahnee mats and spoiling for a brawl! Tala the Viper!",
    },
    {
        "group": "ufc_dojo",
        "resref": "pr_ufc_ann_09",
        "module": "207tel",
        "dlg_resref": "pr_tel_ring",
        "node_id": "ann_09_intro_korr",
        "speaker_name": "Citadel Ring Announcer",
        "canonical_no_clone": False,
        "dramatic_stakes": "climactic",
        "voice": "zac",
        "dsp": "ufc_cantina_pa",
        "temperature": 0.64,
        "seed": 9109,
        "acting_direction": (
            "Main-event champion introduction for Crusher Korr -- theatrical spotlight gravity "
            "exploding onto the title 'Crusher Korr!'."
        ),
        "text": "Undefeated under the lights, the Citadel Cage King -- 'Crusher' Korr!",
        "directed": "Undefeated under the lights, the Citadel Cage King... Crusher Korr!",
    },
    {
        "group": "ufc_dojo",
        "resref": "pr_ufc_ann_10",
        "module": "207tel",
        "dlg_resref": "pr_tel_ring",
        "node_id": "ann_10_midfight_knockdown",
        "speaker_name": "Citadel Ring Announcer",
        "canonical_no_clone": False,
        "dramatic_stakes": "high_stakes",
        "voice": "zac",
        "dsp": "ufc_cantina_pa",
        "temperature": 0.65,
        "seed": 9110,
        "acting_direction": (
            "Ringside color-commentary reaction to a heavy knockdown -- big wincing exclamation "
            "followed by breathless showman anticipation."
        ),
        "text": "OOOH! That rattled the deckplates! Let's see if they get back up!",
        "directed": "Ooh! That rattled the deckplates! Let's see if they get back up!",
    },
    {
        "group": "ufc_dojo",
        "resref": "pr_ufc_ann_11",
        "module": "207tel",
        "dlg_resref": "pr_tel_ring",
        "node_id": "ann_11_upset_victory",
        "speaker_name": "Citadel Ring Announcer",
        "canonical_no_clone": False,
        "dramatic_stakes": "climactic",
        "voice": "zac",
        "dsp": "ufc_cantina_pa",
        "temperature": 0.64,
        "seed": 9111,
        "acting_direction": (
            "Thrilled ringside upset call -- astonished jubilation selling a brand-new "
            "contender tearing through the underground circuit."
        ),
        "text": "UNBELIEVABLE! We have a brand-new sensation tearing up the underground!",
        "directed": "Unbelievable! We have a brand new sensation tearing up the underground!",
    },
    {
        "group": "ufc_dojo",
        "resref": "pr_ufc_ann_12",
        "module": "207tel",
        "dlg_resref": "pr_tel_ring",
        "node_id": "ann_12_champion_crown",
        "speaker_name": "Citadel Ring Announcer",
        "canonical_no_clone": False,
        "dramatic_stakes": "climactic",
        "voice": "zac",
        "dsp": "ufc_cantina_pa",
        "temperature": 0.64,
        "seed": 9112,
        "acting_direction": (
            "Grand championship coronation over the cantina PA -- soaring triumph crowning the "
            "new sovereign of the Citadel Octagon."
        ),
        "text": "Hands in the air! Bow to the new sovereign of the Citadel Octagon!",
        "directed": "Hands in the air! Bow to the new sovereign of the Citadel Octagon!",
    },
    # --- Off-Duty Gym Fighter Banter (8 lines, ufc_gym_backroom dry grit) ---
    {
        "group": "ufc_dojo",
        "resref": "pr_ufc_ftr_01",
        "module": "207tel",
        "dlg_resref": "pr_tel_ring",
        "node_id": "ftr_01_torv_warmup",
        "speaker_name": "Iron-Jaw Torv",
        "canonical_no_clone": False,
        "dramatic_stakes": "tense",
        "voice": "dan",
        "dsp": "ufc_gym_backroom",
        "temperature": 0.58,
        "seed": 9201,
        "acting_direction": (
            "Gruff heavyweight brawler wrapping his hands in the gym -- low, gravel-steady "
            "confidence, plainspoken backroom grit."
        ),
        "text": "Wrap your knuckles tight, rookie. Once that cage door locks, my left hook does all the talking.",
        "directed": "Wrap your knuckles tight, rookie. Once that cage door locks, my left hook does all the talking.",
    },
    {
        "group": "ufc_dojo",
        "resref": "pr_ufc_ftr_02",
        "module": "207tel",
        "dlg_resref": "pr_tel_ring",
        "node_id": "ftr_02_torv_postbout",
        "speaker_name": "Iron-Jaw Torv",
        "canonical_no_clone": False,
        "dramatic_stakes": "routine",
        "voice": "dan",
        "dsp": "ufc_gym_backroom",
        "temperature": 0.58,
        "seed": 9202,
        "acting_direction": (
            "Bruised but grinning heavyweight offering honest post-bout respect -- short dry "
            "chuckle, relaxed cantina-brawler camaraderie."
        ),
        "text": "Hah... alright, you hit harder than you look. Next round's on me at the cantina bar.",
        "directed": "<chuckle> Alright, you hit harder than you look. Next round's on me at the cantina bar.",
    },
    {
        "group": "ufc_dojo",
        "resref": "pr_ufc_ftr_03",
        "module": "207tel",
        "dlg_resref": "pr_tel_ring",
        "node_id": "ftr_03_vexx_trashtalk",
        "speaker_name": "Switchblade Vexx",
        "canonical_no_clone": False,
        "dramatic_stakes": "tense",
        "voice": "zac",
        "dsp": "ufc_gym_backroom",
        "temperature": 0.60,
        "seed": 9203,
        "acting_direction": (
            "Cocky dock-rat striker shadowboxing in the backroom -- quick, sharp street "
            "trash-talk with wiry energy."
        ),
        "text": "Don't blink when the bell rings, spacer. I've dropped bigger heavies than you before they cleared their guard.",
        "directed": "Don't blink when the bell rings, spacer. I've dropped bigger heavies than you before they cleared their guard.",
    },
    {
        "group": "ufc_dojo",
        "resref": "pr_ufc_ftr_04",
        "module": "207tel",
        "dlg_resref": "pr_tel_ring",
        "node_id": "ftr_04_vexx_respect",
        "speaker_name": "Switchblade Vexx",
        "canonical_no_clone": False,
        "dramatic_stakes": "routine",
        "voice": "zac",
        "dsp": "ufc_gym_backroom",
        "temperature": 0.59,
        "seed": 9204,
        "acting_direction": (
            "Grudging post-bout respect from a cocky dock-rat -- shaking out his sore hand "
            "with a wry smirk about the bookies."
        ),
        "text": "Okay, okay, you've got fast hands. Keep fighting like that and the bookies are gonna lose their shirts.",
        "directed": "Okay, okay, you've got fast hands. Keep fighting like that and the bookies are gonna lose their shirts.",
    },
    {
        "group": "ufc_dojo",
        "resref": "pr_ufc_ftr_05",
        "module": "207tel",
        "dlg_resref": "pr_tel_ring",
        "node_id": "ftr_05_tala_assess",
        "speaker_name": "Tala the Viper",
        "canonical_no_clone": False,
        "dramatic_stakes": "routine",
        "voice": "tara",
        "dsp": "ufc_gym_backroom",
        "temperature": 0.57,
        "seed": 9205,
        "acting_direction": (
            "Sharp, disciplined Echani-trained martial artist sizing up a contender -- calm, "
            "analytical focus with zero wasted syllables."
        ),
        "text": "Your stance is balanced, I'll give you that. Most cantina brawlers telegraph every swing from three paces out.",
        "directed": "Your stance is balanced, I'll give you that. Most cantina brawlers telegraph every swing from three paces out.",
    },
    {
        "group": "ufc_dojo",
        "resref": "pr_ufc_ftr_06",
        "module": "207tel",
        "dlg_resref": "pr_tel_ring",
        "node_id": "ftr_06_tala_challenge",
        "speaker_name": "Tala the Viper",
        "canonical_no_clone": False,
        "dramatic_stakes": "tense",
        "voice": "tara",
        "dsp": "ufc_gym_backroom",
        "temperature": 0.58,
        "seed": 9516,
        "acting_direction": (
            "Cool, razor-edged martial challenge -- steady pride in her Echani training, "
            "quiet confidence inviting a real sparring test."
        ),
        "text": "Step onto the mat whenever you're ready. I want to see how your footwork holds up under real Echani pressure.",
        "directed": "Step onto the mat whenever you're ready. I want to see how your footwork holds up under real E'chahnee pressure.",
    },
    {
        "group": "ufc_dojo",
        "resref": "pr_ufc_ftr_07",
        "module": "207tel",
        "dlg_resref": "pr_tel_ring",
        "node_id": "ftr_07_korr_intimidate",
        "speaker_name": "Crusher Korr",
        "canonical_no_clone": False,
        "dramatic_stakes": "high_stakes",
        "voice": "leo",
        "dsp": "ufc_gym_backroom",
        "temperature": 0.57,
        "seed": 9207,
        "acting_direction": (
            "Veteran cage champion delivering calm, grounded intimidation -- zero bluster, "
            "unhurried certainty of a fighter who has defended the belt a hundred times."
        ),
        "text": "Everyone talks loud in the gym. Step inside the octagon and let's see if you still stand tall under the lights.",
        "directed": "Everyone talks loud in the gym. Step inside the octagon and let's see if you still stand tall under the lights.",
    },
    {
        "group": "ufc_dojo",
        "resref": "pr_ufc_ftr_08",
        "module": "207tel",
        "dlg_resref": "pr_tel_ring",
        "node_id": "ftr_08_korr_salute",
        "speaker_name": "Crusher Korr",
        "canonical_no_clone": False,
        "dramatic_stakes": "routine",
        "voice": "leo",
        "dsp": "ufc_gym_backroom",
        "temperature": 0.56,
        "seed": 9208,
        "acting_direction": (
            "Veteran champion's clean post-bout salute -- dignified, grounded warrior respect "
            "handing over the belt without bitterness."
        ),
        "text": "Clean fight, no cheap tricks. You earned that belt -- wear it like a champion.",
        "directed": "Clean fight, no cheap tricks. You earned that belt... wear it like a champion.",
    },
]

# Strictly UNHYPHENATED prompt-only phonetic replacements for Star Wars proper nouns so Orpheus-3B
# never pauses mid-word on syllable hyphens. Subtitles in Rust/manifests stay 100% canonical.
UNHYPHENATED_PHONETICS: list[tuple[str, str]] = [
    (r"\bDantooine's\b", "Dantooeen's"),
    (r"\bDantooine\b", "Dantooeen"),
    (r"\bKhoonda's\b", "Koon'dda's"),
    (r"\bKhoonda\b", "Koon'dda"),
    (r"\bCzerka's\b", "Zurka's"),
    (r"\bCzerka\b", "Zurka"),
    (r"\bRevan's\b", "Revven's"),
    (r"\bRevan\b", "Revven"),
    (r"\bExar Kun's\b", "Exar Koon's"),
    (r"\bExar Kun\b", "Exar Koon"),
    (r"\bCoruscant\b", "Corusant"),
    (r"\bNar Shaddaa's\b", "Nar Shaddah's"),
    (r"\bNar Shaddaa\b", "Nar Shaddah"),
    (r"\bVeyn Kell\b", "Vane Kell"),
    (r"\bEchani\b", "Ee'tchahnee"),
]

STAKES_TEMPERATURE: dict[str, float] = {
    "routine": 0.56,
    "tense": 0.58,
    "high_stakes": 0.60,
    "climactic": 0.61,
}

# Per-resref overrides for surgical ear-check re-rolls (seed, temperature, directed).
LINE_OVERRIDES: dict[str, dict[str, Any]] = {
    "pr_w5_dan01": {"seed": 9651},
    "pr_w5_dan02": {"seed": 9602},
    "pr_w5_dan04": {"seed": 9604},
    "pr_w5_dan06": {"seed": 9656},
    "pr_w5_dan07": {"seed": 9607},
    "pr_w5_dan08": {"seed": 9608},
    "pr_w5_dan22": {"seed": 9622},
    "pr_w5_dan11": {"seed": 9661},
    "pr_w5_dan14": {"seed": 9664},
    "pr_w5_dan15": {"seed": 9665},
    "pr_w5_dan18": {"seed": 9618},
    "pr_w5_dan20": {"seed": 9670},
    "pr_w5_dan21": {"seed": 9671},
    "pr_ke_czk06": {"seed": 9849, "temperature": 0.55},
    "pr_ke_czk07": {"seed": 9807, "temperature": 0.55},
}


def make_unhyphenated_directed(spoken_text: str) -> str:
    """Convert canonical subtitle prose into Orpheus-friendly unhyphenated prompt text."""
    s = spoken_text
    # Convert em-dash pairs to natural breath ellipses for Orpheus-3B cadence
    s = re.sub(r"\s+--\s+", "... ", s)
    # Remove intra-word hyphens that cause detached pauses in Orpheus (`non-volatile` -> `nonvolatile`,
    # `Land-Trust` -> `Land Trust`, `pre-war` -> `prewar`, `off-world` -> `offworld`, etc.)
    s = s.replace("Land-Trust", "Land Trust")
    s = s.replace("land-registry", "land registry")
    s = s.replace("off-worlders", "offworlders")
    s = s.replace("off-world", "offworld")
    s = s.replace("pre-war", "prewar")
    s = s.replace("non-volatile", "nonvolatile")
    s = s.replace("dirt-farmer", "dirt farmer")
    s = s.replace("thirty-year-old", "thirty year old")
    s = s.replace("half-mad", "half mad")
    s = s.replace("ghost-chasing", "ghost chasing")
    s = s.replace("outer-rim", "outer rim")
    s = s.replace("double-hand", "double hand")
    for pattern, repl in UNHYPHENATED_PHONETICS:
        s = re.sub(pattern, repl, s)
    return s


def load_laneb_entries() -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    """Read exact verbatim Dantooine (23) and Korriban (16) rows from wave5_laneb_vo_manifest.json."""
    raw = json.loads(LANEB_MANIFEST_PATH.read_text(encoding="utf-8"))
    rows = raw if isinstance(raw, list) else raw.get("entries", raw.get("lines", []))

    dantooine: list[dict[str, Any]] = []
    korriban: list[dict[str, Any]] = []

    dan_seed = 9301
    kor_seed = 9401
    for r in rows:
        src = r.get("source_file", "")
        if src == "engine/sim/src/dantooine_politics.rs":
            stakes = r.get("dramatic_stakes", "routine")
            item = {
                "group": "dantooine",
                "resref": r["proposed_vo_resref"],
                "module": r["module"],
                "dlg_resref": r["dlg_resref"],
                "node_id": r["node_id"],
                "speaker_name": r["speaker_name"],
                "canonical_no_clone": bool(r.get("canonical_no_clone", False)),
                "dramatic_stakes": stakes,
                "voice": r["orpheus_voice"],
                "dsp": r["dsp_preset"],
                "temperature": STAKES_TEMPERATURE.get(stakes, 0.58),
                "seed": dan_seed,
                "acting_direction": r["acting_direction"],
                "text": r["spoken_text"],
                "directed": make_unhyphenated_directed(r["spoken_text"]),
            }
            dan_seed += 1
            dantooine.append(item)
        elif src == "engine/sim/src/korriban_echoes.rs":
            stakes = r.get("dramatic_stakes", "routine")
            item = {
                "group": "korriban",
                "resref": r["proposed_vo_resref"],
                "module": r["module"],
                "dlg_resref": r["dlg_resref"],
                "node_id": r["node_id"],
                "speaker_name": r["speaker_name"],
                "canonical_no_clone": bool(r.get("canonical_no_clone", False)),
                "dramatic_stakes": stakes,
                "voice": r["orpheus_voice"],
                "dsp": r["dsp_preset"],
                "temperature": STAKES_TEMPERATURE.get(stakes, 0.58),
                "seed": kor_seed,
                "acting_direction": r["acting_direction"],
                "text": r["spoken_text"],
                "directed": make_unhyphenated_directed(r["spoken_text"]),
            }
            kor_seed += 1
            korriban.append(item)

    if len(dantooine) != 23:
        raise ValueError(f"Expected 23 dantooine_politics.rs entries, got {len(dantooine)}")
    if len(korriban) != 16:
        raise ValueError(f"Expected 16 korriban_echoes.rs entries, got {len(korriban)}")
    return dantooine, korriban


def build_full_catalog() -> list[dict[str, Any]]:
    dantooine, korriban = load_laneb_entries()
    all_items = [dict(x) for x in UFC_DOJO_SPEC] + dantooine + korriban
    for item in all_items:
        ov = LINE_OVERRIDES.get(item["resref"])
        if ov:
            item.update(ov)
        if item["canonical_no_clone"]:
            raise ValueError(f"FORBIDDEN canonical clone detected: {item['resref']}")
        if not vf.VALID_RESREF_RE.match(item["resref"]):
            raise ValueError(f"Invalid Odyssey ResRef: {item['resref']!r}")
    if len(all_items) != 59:
        raise ValueError(f"Expected 59 total Pack A lines, got {len(all_items)}")
    return all_items


def _normalize_and_master(x: np.ndarray, sr: int = SR_OUT) -> np.ndarray:
    """Master active speech to -17.5 dBFS RMS, peak <= -1.56 dBFS, 10 ms cosine fades."""
    peak_raw = float(np.max(np.abs(x))) if x.size else 0.0
    active = np.abs(x) > (peak_raw * 0.032 + 1e-6)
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

    fade_n = min(int(sr * 0.010), x.size // 4)
    if fade_n > 1:
        ramp = 0.5 * (1.0 - np.cos(np.linspace(0.0, math.pi, fade_n, dtype=np.float32)))
        x[:fade_n] *= ramp
        x[-fade_n:] *= ramp[::-1]

    return x.astype(np.float32)


def apply_pack_a_dsp(audio_24k: np.ndarray, preset: str) -> tuple[np.ndarray, np.ndarray]:
    """
    Resample 24 kHz SNAC waveform cleanly to 48 kHz and apply subtle character acoustics:
      - `ufc_cantina_pa`: Cantina PA loudspeaker mic (160 Hz HPF, 7.2 kHz LPF, 2-4 kHz
        presence boost, warm tiny cantina PA slapback tail).
      - `ufc_gym_backroom`: Grounded cantina-backroom dry grit + subtle tight locker-room
        early reflections.
      - `bazaar_merchant`: Natural outdoor frontier/valley open-air acoustics (82 Hz HPF +
        subtle open-air early reflections).
      - `bridge_officer`: Clean grounded field-auditor acoustics (85 Hz HPF + tight metallic
        / courtyard stone early reflections).

    Hard constraints enforced:
      - ZERO pitch-shifting
      - ZERO ring-modulation / AM-tremolo
      - ZERO hard-clipping
    Returns `(final_wav, lip_ref)` of identical length so trailing reflections never flap lips.
    """
    from scipy import signal

    x = signal.resample_poly(audio_24k.astype(np.float64), 2, 1).astype(np.float32)
    sr = SR_OUT

    if preset == "ufc_cantina_pa":
        tail_pad_n = int(round(sr * 0.14))
        padded = np.concatenate([x, np.zeros(tail_pad_n, dtype=np.float32)])
        core = vf.butter_filter(padded, sr, "bandpass", (160.0, 7200.0), order=3)
        chest = vf.butter_filter(core, sr, "bandpass", (220.0, 480.0), order=2)
        presence = vf.butter_filter(core, sr, "bandpass", (2000.0, 4000.0), order=2)
        voiced = (core + 0.10 * chest + 0.26 * presence).astype(np.float32)
        slap_src = vf.butter_filter(voiced, sr, "bandpass", (220.0, 4600.0), order=2)
        slap = vf.add_early_reflections(
            np.zeros_like(voiced),
            sr,
            [],
        )
        for d_ms, gain in [(18.0, 0.105), (42.0, 0.068), (76.0, 0.036)]:
            d_n = int(round(sr * (d_ms / 1000.0)))
            if 0 < d_n < slap.size:
                slap[d_n:] += slap_src[:-d_n] * gain
        combined = (voiced + slap).astype(np.float32)
        combined = (np.tanh(combined * 1.16) / math.tanh(1.16)).astype(np.float32)
    elif preset == "ufc_gym_backroom":
        tail_pad_n = int(round(sr * 0.06))
        padded = np.concatenate([x, np.zeros(tail_pad_n, dtype=np.float32)])
        core = vf.butter_filter(padded, sr, "highpass", 78.0, order=3)
        warmth = vf.butter_filter(core, sr, "bandpass", (125.0, 280.0), order=2)
        voiced = (core + 0.13 * warmth).astype(np.float32)
        combined = vf.add_early_reflections(
            voiced, sr, [(9.0, 0.060), (19.0, 0.036), (33.0, 0.018)]
        )
        combined = (np.tanh(combined * 1.10) / math.tanh(1.10)).astype(np.float32)
    elif preset == "bazaar_merchant":
        tail_pad_n = int(round(sr * 0.06))
        padded = np.concatenate([x, np.zeros(tail_pad_n, dtype=np.float32)])
        core = vf.butter_filter(padded, sr, "highpass", 82.0, order=3)
        combined = vf.add_early_reflections(
            core, sr, [(13.5, 0.055), (27.0, 0.032), (44.0, 0.018)]
        )
        combined = (np.tanh(combined * 1.05) / math.tanh(1.05)).astype(np.float32)
    elif preset == "bridge_officer":
        tail_pad_n = int(round(sr * 0.06))
        padded = np.concatenate([x, np.zeros(tail_pad_n, dtype=np.float32)])
        core = vf.butter_filter(padded, sr, "highpass", 85.0, order=3)
        presence = vf.butter_filter(core, sr, "bandpass", (1800.0, 4000.0), order=2)
        voiced = (core + 0.08 * presence).astype(np.float32)
        combined = vf.add_early_reflections(
            voiced, sr, [(12.0, 0.070), (24.0, 0.040), (38.0, 0.020)]
        )
        combined = (np.tanh(combined * 1.06) / math.tanh(1.06)).astype(np.float32)
    else:
        raise ValueError(f"Unknown Pack A DSP preset: {preset!r}")

    final_wav = _normalize_and_master(combined, sr)
    lip_ref = np.concatenate([
        _normalize_and_master(vf.butter_filter(x, sr, "highpass", 75.0, order=3), sr),
        np.zeros(tail_pad_n, dtype=np.float32),
    ]).astype(np.float32)
    return final_wav, lip_ref


def estimate_k_weighted_lufs(samples: np.ndarray, sr: int = SR_OUT) -> float:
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
) -> tuple[np.ndarray, np.ndarray, float, int]:
    resref = item["resref"]
    voice = item["voice"]
    directed = item.get("directed", item["text"])
    temp = float(item.get("temperature", 0.58))
    top_p = float(item.get("top_p", 0.92))
    repeat_penalty = float(item.get("repeat_penalty", 1.12))
    base_seed = int(item.get("seed", 9100)) + seed_offset

    words = max(3, len(re.findall(r"[A-Za-z0-9']+", item["text"])))
    wps_target = 2.45 if item["group"] == "ufc_dojo" else 2.55
    expected_s = max(1.4, words / wps_target)
    min_s = max(0.85, expected_s * 0.52)
    max_s = max(4.2, expected_s * 1.72 + 1.8)
    # 1s SNAC ~ 82.03 tokens; generous headroom prevents any mid-sentence cutoff on 70+ word lines.
    num_predict = int(min(4600, max(650, int(expected_s * 145) + 380)))
    prompt = vf.build_orpheus_prompt(voice, directed)

    best_audio: np.ndarray | None = None
    best_score = 1e9
    best_seed = base_seed
    last_err: Exception | None = None

    # Allow automatic retry up to max(takes, 3) if a take falls out of bounds or fails decode,
    # while stopping immediately after `takes` clean in-bounds takes for fast GPU handoff.
    max_attempts = max(takes, 4)
    clean_takes = 0
    for attempt in range(max_attempts):
        seed = base_seed + attempt * 43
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
                raise ValueError(f"attempt {attempt + 1} too quiet/short ({dur:.2f}s, rms={rms:.4f})")

            in_bounds = min_s <= dur <= max_s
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
            if in_bounds:
                clean_takes += 1
                if clean_takes >= takes:
                    break
            else:
                print(
                    f"  [re-roll] {resref} attempt {attempt + 1} dur={dur:.2f}s "
                    f"outside [{min_s:.2f}, {max_s:.2f}]s (seed {seed})"
                )
        except Exception as exc:
            last_err = exc
            print(f"  [retry] {resref} attempt {attempt + 1}/{max_attempts} (seed {seed}): {exc}")

    if best_audio is None:
        raise RuntimeError(f"All attempts failed for {resref}: {last_err}")

    final_wav, lip_ref = apply_pack_a_dsp(best_audio, item["dsp"])
    return final_wav, lip_ref, float(final_wav.size) / float(SR_OUT), best_seed


def verify_wav_and_lip(
    wav_path: Path,
    lip_path: Path,
    resref: str,
    text: str,
) -> dict[str, Any]:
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
    active_mask = np.abs(samples) > (peak_lin * 0.032 + 1e-6)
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
    if duration_s < 0.9:
        errors.append(f"suspiciously short duration {duration_s:.2f}s for {words} words")
    if wps_actual < 0.85 or wps_actual > 4.8:
        errors.append(
            f"speech rate {wps_actual:.2f} words/s outside sanity bounds [0.85, 4.80] "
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


def _cue_beep(sr: int = SR_OUT, freq: float = 880.0, dur_s: float = 0.055) -> np.ndarray:
    """Subtle clean sine separator pip (-26 dBFS) between lines in review reels."""
    n = int(round(sr * dur_s))
    t = np.arange(n, dtype=np.float64) / float(sr)
    env = np.sin(math.pi * t / dur_s) ** 2
    return (0.045 * np.sin(2.0 * math.pi * freq * t) * env).astype(np.float32)


def build_audition_reel(
    wav_entries: list[tuple[str, Path]],
    out_mp3: Path,
    gap_s: float = 0.55,
    bitrate: str = "160k",
) -> list[dict[str, Any]]:
    ffmpeg = vf.find_ffmpeg()
    if not ffmpeg:
        raise RuntimeError("ffmpeg not found on PATH or WinGet packages")

    pre_gap = np.zeros(int(round(SR_OUT * 0.20)), dtype=np.float32)
    pip = _cue_beep(SR_OUT)
    post_gap = np.zeros(int(round(SR_OUT * (gap_s - 0.255))), dtype=np.float32)
    sep = np.concatenate([pre_gap, pip, post_gap])

    chunks: list[np.ndarray] = []
    cues: list[dict[str, Any]] = []
    cursor_samples = 0
    for idx, (resref, p) in enumerate(wav_entries):
        with wave.open(str(p), "rb") as wf:
            raw = np.frombuffer(wf.readframes(wf.getnframes()), dtype=np.int16).astype(np.float32) / 32767.0
        start_s = cursor_samples / float(SR_OUT)
        dur_s = raw.size / float(SR_OUT)
        cues.append({
            "index": idx + 1,
            "resref": resref,
            "start_s": round(start_s, 3),
            "end_s": round(start_s + dur_s, 3),
            "duration_s": round(dur_s, 3),
        })
        chunks.append(raw)
        cursor_samples += raw.size
        if idx + 1 < len(wav_entries):
            chunks.append(sep)
            cursor_samples += sep.size

    tmp_wav = out_mp3.with_suffix(".tmp.wav")
    out_mp3.parent.mkdir(parents=True, exist_ok=True)
    vf.write_wav_pcm16(tmp_wav, np.concatenate(chunks), SR_OUT)
    proc = subprocess.run(
        [
            ffmpeg,
            "-y",
            "-i",
            str(tmp_wav),
            "-ac",
            "1",
            "-ar",
            "48000",
            "-codec:a",
            "libmp3lame",
            "-b:a",
            bitrate,
            str(out_mp3),
        ],
        capture_output=True,
        text=True,
    )
    tmp_wav.unlink(missing_ok=True)
    if proc.returncode != 0:
        raise RuntimeError(f"ffmpeg reel encode failed ({out_mp3}): {proc.stderr.strip()}")
    return cues


def write_ufc_manifest(
    ufc_records: list[dict[str, Any]],
    out_path: Path,
) -> None:
    payload = {
        "schema": "project_redemption_wave7_ufc_dojo_vo_v1",
        "module": "207tel",
        "rule10_compliant": True,
        "canonical_voice_cloning": False,
        "model": vf.ORPHEUS_MODEL_DEFAULT,
        "decoder": "onnx-community/snac_24khz-ONNX",
        "sample_rate_hz": SR_OUT,
        "channels": 1,
        "bits_per_sample": 16,
        "target_active_rms_db": TARGET_ACTIVE_RMS_DB,
        "peak_ceiling_db": -1.5,
        "total_lines": len(ufc_records),
        "announcer_lines": sum(1 for r in ufc_records if r["resref"].startswith("pr_ufc_ann_")),
        "fighter_lines": sum(1 for r in ufc_records if r["resref"].startswith("pr_ufc_ftr_")),
        "entries": ufc_records,
    }
    text = json.dumps(payload, indent=2, ensure_ascii=True) + "\n"
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(text, encoding="ascii")


def main() -> int:
    ap = argparse.ArgumentParser(description="Wave 7 Track 6 Bespoke Orpheus-3B Voice Pack A (59 lines)")
    ap.add_argument("--out-dir", type=Path, default=DEFAULT_OUT_DIR)
    ap.add_argument("--ufc-manifest", type=Path, default=DEFAULT_UFC_MANIFEST)
    ap.add_argument("--reels-dir", type=Path, default=None, help="Directory for 3 labeled 160 kbps MP3 reels")
    ap.add_argument("--model", default=vf.ORPHEUS_MODEL_DEFAULT)
    ap.add_argument("--ollama-url", default=vf.OLLAMA_URL_DEFAULT)
    ap.add_argument("--snac-onnx", default=None)
    ap.add_argument("--takes", type=int, default=1, help="Clean candidate takes per line (default 1)")
    ap.add_argument("--seed-offset", type=int, default=0)
    ap.add_argument("--only", nargs="*", help="Synthesize only these specific ResRefs")
    ap.add_argument("--group", choices=["ufc_dojo", "dantooine", "korriban"], default=None)
    ap.add_argument("--skip-existing", action="store_true")
    ap.add_argument("--verify-only", action="store_true")
    args = ap.parse_args()

    catalog = build_full_catalog()
    only_set = set(args.only) if args.only else None

    sess = None
    if not args.verify_only:
        import onnxruntime as ort

        snac_path = vf.find_snac_onnx(args.snac_onnx)
        sess = ort.InferenceSession(str(snac_path), providers=["CPUExecutionProvider"])
        print(
            f"w7_vo_pack_a: SNAC={snac_path.name} | Ollama={args.model} | "
            f"out={args.out_dir} | lines={len(catalog)} | takes={args.takes}"
        )

    t0 = time.time()
    ufc_records: list[dict[str, Any]] = []
    group_wavs: dict[str, list[tuple[str, Path]]] = {
        "ufc_dojo": [],
        "dantooine": [],
        "korriban": [],
    }

    for idx, item in enumerate(catalog, 1):
        resref = item["resref"]
        group = item["group"]
        wav_path = args.out_dir / f"{resref}.wav"
        lip_path = args.out_dir / f"{resref}.lip"
        group_wavs[group].append((resref, wav_path))

        should_synth = not args.verify_only
        if only_set is not None and resref not in only_set:
            should_synth = False
        if args.group is not None and group != args.group:
            should_synth = False
        if args.skip_existing and wav_path.is_file() and lip_path.is_file():
            should_synth = False

        used_seed = int(item["seed"]) + args.seed_offset
        if should_synth:
            line_t0 = time.time()
            final_wav, lip_ref, _, used_seed = synthesize_line(
                sess, item, args.model, args.ollama_url, args.takes, args.seed_offset
            )
            vf.write_wav_pcm16(wav_path, final_wav, SR_OUT)
            vf.generate_lip_v1(lip_ref, SR_OUT, lip_path)
            elapsed = time.time() - line_t0
            status = f"synth {elapsed:.1f}s"
        else:
            status = "verified"

        qc = verify_wav_and_lip(wav_path, lip_path, resref, item["text"])
        print(
            f"[{idx:02d}/{len(catalog):02d}] {resref:<15} ({group:<9}) "
            f"{qc['duration_s']:5.2f}s | act={qc['active_rms_db']:6.2f}dB "
            f"peak={qc['peak_db']:6.2f}dB lip={qc['lip_keyframes']:3d}k "
            f"wps={qc['words_per_sec']:4.2f} seed={used_seed} ({status})"
        )

        if group == "ufc_dojo":
            ufc_records.append({
                "resref": resref,
                "module": item["module"],
                "dlg_resref": item["dlg_resref"],
                "node_id": item["node_id"],
                "speaker_name": item["speaker_name"],
                "canonical_no_clone": False,
                "dramatic_stakes": item["dramatic_stakes"],
                "orpheus_voice": item["voice"],
                "dsp_preset": item["dsp"],
                "used_seed": used_seed,
                "acting_direction": item["acting_direction"],
                "text": item["text"],
                "wav_path": f"pack/override/{resref}.wav",
                "lip_path": f"pack/override/{resref}.lip",
                "qc": qc,
            })

    write_ufc_manifest(ufc_records, args.ufc_manifest)
    print(f"w7_vo_pack_a: wrote pure-ASCII UFC manifest -> {args.ufc_manifest} ({len(ufc_records)} entries)")

    if args.reels_dir:
        reel_map = {
            "ufc_dojo": args.reels_dir / "reel_ufc_dojo.mp3",
            "dantooine": args.reels_dir / "reel_dantooine.mp3",
            "korriban": args.reels_dir / "reel_korriban.mp3",
        }
        cue_summary: dict[str, Any] = {}
        for grp, out_mp3 in reel_map.items():
            entries = group_wavs[grp]
            if all(p.is_file() for _, p in entries):
                cues = build_audition_reel(entries, out_mp3, gap_s=0.55, bitrate="160k")
                kb = out_mp3.stat().st_size / 1024.0
                total_s = cues[-1]["end_s"] if cues else 0.0
                print(
                    f"w7_vo_pack_a: built 160 kbps MP3 -> {out_mp3} "
                    f"({kb:.1f} KB, {total_s:.2f}s, {len(cues)} cues)"
                )
                for c in cues:
                    print(
                        f"  [{c['index']:02d}] {c['resref']:<15} "
                        f"{c['start_s']:6.2f}s .. {c['end_s']:6.2f}s ({c['duration_s']:5.2f}s)"
                    )
                cue_summary[grp] = {"mp3": str(out_mp3), "total_s": total_s, "cues": cues}
        cues_json = args.reels_dir / "reels_cues.json"
        cues_json.write_text(json.dumps(cue_summary, indent=2, ensure_ascii=True) + "\n", encoding="ascii")

    print(f"w7_vo_pack_a: finished all {len(catalog)} lines in {time.time() - t0:.1f}s")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
