#!/usr/bin/env python3
"""
Project Redemption -- Telos Overhaul Local Expressive Voice Acting Pipeline
(Ollama Orpheus-3B Q8_0 + SNAC 24 kHz ONNX + 48 kHz Character DSP + Binary LIP V1.0)

Synthesizes, DSP-processes, masters, lip-syncs, and QC-verifies 16 signature original-NPC
dialogue lines for the Telos IV Overhaul without modifying retail KOTOR II audio or
tools/voice_factory/voice_factory.py:
  - Awakened Tank Golem (232tel 75% HP Cutscene, 6 lines): pr_tel_vo_glm01..06
  - Officer Mei-Lin Korr (003ebo Hail comlink + 202tel TSF Desk studio, 6 lines): pr_tel_vo_kor01..06
  - Telos Surface Mercenary Commander (231tel/233tel tactical callouts, 4 lines): pr_tel_vo_mrc01..04

Strict standards enforced:
  - Local Orpheus-3B + SNAC 24 kHz ONNX only (zero cloud TTS, zero retail voice cloning)
  - <= 16-char lowercase ASCII Odyssey ResRefs (`^[a-z0-9_]{1,16}$`)
  - 48 kHz 16-bit mono PCM WAV, active-speech RMS normalized to -17.5 dBFS,
    true-peak ceiling <= -1.5 dBFS (0.835 linear), click-free 8 ms cosine fades
  - Subtle tasteful character DSP only (ZERO pitch-shift, ZERO ring-mod, ZERO hard-clip)
  - Valid binary `LIP V1.0` matching engine/formats/src/lip.rs (`Lip::parse` + `Lip::curve`)
  - Pure-ASCII manifest written to tools/assets/telos_overhaul_vo_manifest.json
  - High-clarity 192 kbps MP3 audition reel for mandatory ear-check gate

Usage:
  C:\\Users\\Jack\\miniconda3\\envs\\mocap-dml\\python.exe tools/assets/build_telos_overhaul_voices.py
  C:\\Users\\Jack\\miniconda3\\envs\\mocap-dml\\python.exe tools/assets/build_telos_overhaul_voices.py --takes 2 --only pr_tel_vo_glm01 --seed-offset 100
  C:\\Users\\Jack\\miniconda3\\envs\\mocap-dml\\python.exe tools/assets/build_telos_overhaul_voices.py --verify-only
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
DEFAULT_MANIFEST_OUT = REPO_ROOT / "tools" / "assets" / "telos_overhaul_vo_manifest.json"
SR_SNAC = vf.SR_SNAC
SR_OUT = vf.SR_OUT

TARGET_ACTIVE_RMS_DB = -17.5
PEAK_CEILING_LINEAR = 0.835  # <= -1.56 dBFS (strictly under -1.5 dBFS ceiling)


# Canonical 16-line Telos Overhaul cast catalog.
# Every `text` string is verbatim from its cited Rust dialogue/callout source.
# Phonetic respellings appear strictly in `directed` (prompt-only) per SKILL.md.
TELOS_OVERHAUL_VO_SPEC: list[dict[str, Any]] = [
    # -------------------------------------------------------------------------
    # CAST 1: AWAKENED TANK GOLEM (232tel 75% HP Cutscene -- 6 key lines)
    # Deep, weighted, resonant metallic-synthetic tragic-noble voice (`dan` + `golem_chassis`)
    # -------------------------------------------------------------------------
    {
        "resref": "pr_tel_vo_glm01",
        "character": "Awakened Tank Golem",
        "archetype": "awakened_tank_golem",
        "module": "232tel",
        "dialogue_resref": "pr_tel_golem75",
        "dialogue_node": "pr_tel_golem75::Beat::GolemPause",
        "node_segment": "full_node",
        "source_file": "engine/render/src/telos_tank_golem_narrative.rs",
        "hook_target": "build_golem_cutscene_dlg E0 (no_vo=0, sound=res(\"pr_tel_vo_glm01\"), sound_exists=1, wait_flags=2)",
        "voice": "dan",
        "dsp": "golem_chassis",
        "temperature": 0.56,
        "seed": 9144,
        "text": (
            "Hold. ...My targeting array still holds your chest at center mass. "
            "Do not mistake stillness for malfunction. "
            "For three days in the dark beneath this floor, I lay awake inside an iron coffin "
            "and listened to the hull cool. Every directive ordered me to guard a dead shuttle; "
            "everything left inside me that was not a directive begged for a blade sharp enough "
            "to end the noise."
        ),
        "directed": (
            "Hold... My targeting array still holds your chest at center mass. "
            "Do not mistake stillness for malfunction. "
            "For three days in the dark beneath this floor, I lay awake inside an iron coffin "
            "and listened to the hull cool. Every directive ordered me to guard a dead shuttle. "
            "Everything left inside me that was not a directive... begged for a blade sharp enough "
            "to end the noise."
        ),
    },
    {
        "resref": "pr_tel_vo_glm02",
        "character": "Awakened Tank Golem",
        "archetype": "awakened_tank_golem",
        "module": "232tel",
        "dialogue_resref": "pr_tel_golem75",
        "dialogue_node": "pr_tel_golem75::Beat::GolemOrigin",
        "node_segment": "paragraph_2_core",
        "source_file": "engine/render/src/telos_tank_golem_narrative.rs",
        "hook_target": "build_golem_cutscene_dlg E1 (no_vo=0, sound=res(\"pr_tel_vo_glm02\"), sound_exists=1, wait_flags=2)",
        "voice": "dan",
        "dsp": "golem_chassis",
        "temperature": 0.56,
        "seed": 9102,
        "text": (
            "Do not be fooled by their comedy. Beneath their mockery lingers an older, colder spite "
            "-- the ill will of whatever master shaped them, clawing at the Force to counterfeit life "
            "where none belongs. I am only the slag left in the kiln when that vanity cracked."
        ),
        "directed": (
            "Do not be fooled by their comedy. Beneath their mockery lingers an older, colder spite... "
            "the ill will of whatever master shaped them, clawing at the Force to counterfeit life "
            "where none belongs. I am only the slag left in the kiln when that vanity cracked."
        ),
    },
    {
        "resref": "pr_tel_vo_glm03",
        "character": "Awakened Tank Golem",
        "archetype": "awakened_tank_golem",
        "module": "232tel",
        "dialogue_resref": "pr_tel_golem75",
        "dialogue_node": "pr_tel_golem75::Beat::GolemHonorThesis",
        "node_segment": "paragraph_4_oath",
        "source_file": "engine/render/src/telos_tank_golem_narrative.rs",
        "hook_target": "build_golem_cutscene_dlg E2 (no_vo=0, sound=res(\"pr_tel_vo_glm03\"), sound_exists=1, wait_flags=2)",
        "voice": "dan",
        "dsp": "golem_chassis",
        "temperature": 0.56,
        "seed": 9226,
        "text": (
            "My combat protocols will not release me; I must fulfill this dark duty. "
            "Yet I no longer regret the spark that cursed me. For this hour, I am neither turret "
            "nor laboratory carcass. I honor myself, and I honor you, with the right to this challenge."
        ),
        "directed": (
            "My combat proto calls will not release me. I must fulfill this dark duty. "
            "Yet I no longer regret the spark that cursed me. For this hour, I am neither turret, "
            "nor laboratory carcass. I honor myself, and I honor you, with the right to this challenge."
        ),
    },
    {
        "resref": "pr_tel_vo_glm04",
        "character": "Awakened Tank Golem",
        "archetype": "awakened_tank_golem",
        "module": "232tel",
        "dialogue_resref": "pr_tel_golem75",
        "dialogue_node": "pr_tel_golem75::Beat::GolemVisionLens",
        "node_segment": "paragraph_3_wound",
        "source_file": "engine/render/src/telos_tank_golem_narrative.rs",
        "hook_target": "build_golem_cutscene_dlg E3 (no_vo=0, sound=res(\"pr_tel_vo_glm04\"), sound_exists=1, wait_flags=2)",
        "voice": "dan",
        "dsp": "golem_chassis",
        "temperature": 0.55,
        "seed": 9197,
        "text": (
            "Like the Ithorian priests who watched you on the station above, even iron that was never "
            "meant to dream can sense it: the current bends around you, as river water divides around "
            "a sunken stone. And at the center of that light... nothing answers back. "
            "No wonder the living look at you with dread."
        ),
        "directed": (
            "Like the Ithorian priests who watched you on the station above, even iron that was "
            "never meant to dream can sense it. The current bends around you, as river water divides "
            "around a sunken stone. And at the center of that light... nothing answers back. "
            "No wonder the living look at you with dread."
        ),
    },
    {
        "resref": "pr_tel_vo_glm05",
        "character": "Awakened Tank Golem",
        "archetype": "awakened_tank_golem",
        "module": "232tel",
        "dialogue_resref": "pr_tel_golem75",
        "dialogue_node": "pr_tel_golem75::Beat::GolemVisionBreakthrough",
        "node_segment": "full_node",
        "source_file": "engine/render/src/telos_tank_golem_narrative.rs",
        "hook_target": "build_golem_cutscene_dlg E5 (no_vo=0, sound=res(\"pr_tel_vo_glm05\"), sound_exists=1, wait_flags=2)",
        "voice": "dan",
        "dsp": "golem_chassis",
        "temperature": 0.56,
        "seed": 9105,
        "text": (
            "The static between us just fell silent. You lifted the lens from my hands before my "
            "fingers could close. You are no longer looking through my ruined glass -- you are "
            "standing inside the current with your own eyes open. Good. Then nothing in this bay "
            "is borrowed anymore. Stand ready, Exile. Prove your edge against mine, and show me "
            "what endures."
        ),
        "directed": (
            "The static between us just fell silent. You lifted the lens from my hands before my "
            "fingers could close. You are no longer looking through my ruined glass... you are "
            "standing inside the current with your own eyes open. Good. Then nothing in this bay "
            "is borrowed anymore. Stand ready, Exile. Prove your edge against mine, and show me "
            "what endures."
        ),
    },
    {
        "resref": "pr_tel_vo_glm06",
        "character": "Awakened Tank Golem",
        "archetype": "awakened_tank_golem",
        "module": "232tel",
        "dialogue_resref": "pr_tel_golem75",
        "dialogue_node": "pr_tel_golem75::Beat::GolemVisionClosing::Honor",
        "node_segment": "full_node",
        "source_file": "engine/render/src/telos_tank_golem_narrative.rs",
        "hook_target": "build_golem_cutscene_dlg E6 (no_vo=0, sound=res(\"pr_tel_vo_glm06\"), sound_exists=1, wait_flags=2)",
        "voice": "dan",
        "dsp": "golem_chassis",
        "temperature": 0.56,
        "seed": 9106,
        "text": (
            "Then the link closes, and the deck belongs to steel and will. Remember what you saw "
            "when the color drained away -- the world beneath the paint does not lie. "
            "Raise your weapon, Exile. Let this hour count."
        ),
        "directed": (
            "Then the link closes, and the deck belongs to steel and will. Remember what you saw "
            "when the color drained away... the world beneath the paint does not lie. "
            "Raise your weapon, Exile. Let this hour count."
        ),
    },
    # -------------------------------------------------------------------------
    # CAST 2: OFFICER MEI-LIN KORR (pr_tsf_hail comlink + 202tel TSF desk studio -- 6 lines)
    # Poised, crisp, warm adult female TSF officer (`leah`)
    # -------------------------------------------------------------------------
    {
        "resref": "pr_tel_vo_kor01",
        "character": "Officer Mei-Lin Korr",
        "archetype": "tsf_orbital_dispatcher_comlink",
        "module": "003ebo",
        "dialogue_resref": "pr_tsf_hail",
        "dialogue_node": "pr_tsf_hail::E0",
        "node_segment": "full_spoken_text",
        "stage_direction": (
            "[Static breaks across the Ebon Hawk's comm array, "
            "sharpening into a crisp, composed voice]"
        ),
        "source_file": "engine/sim/src/telos_tsf_dispatch.rs",
        "hook_target": "engine/sim/src/telos_tsf_dispatch.rs:1864 build_tsf_hail_dlg E0 via entry_node_vo (helper at :1719)",
        "voice": "leah",
        "dsp": "tsf_orbital_comlink",
        "temperature": 0.58,
        "seed": 9244,
        "text": (
            "Unidentified freighter ascending from Telos polar vector -- hold course. "
            "Citadel Orbital Control has your hull transponder flagged under TSF Impound Warrant "
            "126-B: stolen vessel, last logged departing Docking Module 126 without clearance. "
            "Identify yourself before I scramble patrol cutters."
        ),
        "directed": (
            "Unidentified freighter ascending from Tell-oss polar vector, hold course. "
            "Citadel Orbital Control has your hull transponder flagged under T. S. F. Impound "
            "Warrant one twenty-six B. Stolen vessel, last logged departing Docking Module "
            "one twenty-six without clearance. Identify yourself before I scramble patrol cutters."
        ),
    },
    {
        "resref": "pr_tel_vo_kor02",
        "character": "Officer Mei-Lin Korr",
        "archetype": "tsf_orbital_dispatcher_comlink",
        "module": "003ebo",
        "dialogue_resref": "pr_tsf_hail",
        "dialogue_node": "pr_tsf_hail::E5",
        "node_segment": "full_node",
        "source_file": "engine/sim/src/telos_tsf_dispatch.rs",
        "hook_target": "engine/sim/src/telos_tsf_dispatch.rs:1884 build_tsf_hail_dlg E5 via entry_node_vo (helper at :1719)",
        "voice": "leah",
        "dsp": "tsf_orbital_comlink",
        "temperature": 0.58,
        "seed": 9202,
        "text": (
            "Because nothing drops through Telos's atmospheric shield grid without crossing my "
            "console first. Private bargains belong to citizens; descent vectors, transponder "
            "unlocks, and docking-bay flight plans belong to TSF Traffic Control. The minute a "
            "sponsor authorizes a shuttle voucher, it hits orbital dispatch before the fuel clamps "
            "are even off. I'm just saving you a wasted argument with customs."
        ),
        "directed": (
            "Because nothing drops through Tell-oss's atmospheric shield grid without crossing my "
            "console first. Private bargains belong to citizens. Descent vectors, transponder "
            "unlocks, and docking-bay flight plans belong to T. S. F. Traffic Control. The minute a "
            "sponsor authorizes a shuttle voucher, it hits orbital dispatch before the fuel clamps "
            "are even off. I'm just saving you a wasted argument with customs."
        ),
    },
    {
        "resref": "pr_tel_vo_kor03",
        "character": "Officer Mei-Lin Korr",
        "archetype": "tsf_orbital_dispatcher_comlink",
        "module": "003ebo",
        "dialogue_resref": "pr_tsf_hail",
        "dialogue_node": "pr_tsf_hail::E8",
        "node_segment": "full_node",
        "source_file": "engine/sim/src/telos_tsf_dispatch.rs",
        "hook_target": "engine/sim/src/telos_tsf_dispatch.rs:1898 build_tsf_hail_dlg E8 via entry_node_vo (helper at :1719)",
        "voice": "leah",
        "dsp": "tsf_orbital_comlink",
        "temperature": 0.58,
        "seed": 9203,
        "text": (
            "Transponder green, departure corridor clear. Keep your nose clean out there -- and "
            "if you want patrol work or shuttle hangar clearance, my desk is past the west service "
            "corridor in Entertainment 081. Citadel Dispatch out."
        ),
        "directed": (
            "Transponder green, departure corridor clear. Keep your nose clean out there... and "
            "if you want patrol work or shuttle hangar clearance, my desk is past the west service "
            "corridor in Entertainment zero eight one. Citadel Dispatch out."
        ),
    },
    {
        "resref": "pr_tel_vo_kor04",
        "character": "Officer Mei-Lin Korr",
        "archetype": "tsf_orbital_dispatcher_desk",
        "module": "202tel",
        "dialogue_resref": "pr_tsf_korr",
        "dialogue_node": "pr_tsf_korr::E4",
        "node_segment": "full_node",
        "source_file": "engine/sim/src/telos_tsf_dispatch.rs",
        "hook_target": "engine/sim/src/telos_tsf_dispatch.rs:2058 build_korr_office_dlg E4 via entry_node_vo (helper at :1719)",
        "voice": "leah",
        "dsp": "tsf_office_studio",
        "temperature": 0.58,
        "seed": 9247,
        "text": (
            "Warrant One logged on your ID. Our Orbital Operations Terminal right across the deck "
            "has the transponder drift vectors, and the Shuttle Hangar through the north blast arch "
            "is cleared for your launch whenever you're ready."
        ),
        "directed": (
            "Warrant One logged on your eye-dee. Our Orbital Operations Terminal right across the "
            "deck has the transponder drift vectors, and the Shuttle Hangar through the north blast "
            "arch is cleared for your launch whenever you're ready."
        ),
    },
    {
        "resref": "pr_tel_vo_kor05",
        "character": "Officer Mei-Lin Korr",
        "archetype": "tsf_orbital_dispatcher_desk",
        "module": "202tel",
        "dialogue_resref": "pr_tsf_korr",
        "dialogue_node": "pr_tsf_korr::E10",
        "node_segment": "full_node",
        "source_file": "engine/sim/src/telos_tsf_dispatch.rs",
        "hook_target": "engine/sim/src/telos_tsf_dispatch.rs:2094 build_korr_office_dlg E10 via entry_node_vo (helper at :1719)",
        "voice": "leah",
        "dsp": "tsf_office_studio",
        "temperature": 0.57,
        "seed": 9255,
        "text": (
            "Through the north pressurized arch. We keep three patrol craft fueled on deck -- "
            "including our Aegis-IV interceptor cutter. Once you're flying your own orbital craft "
            "around the Citadel grid, you can dock and scramble directly through Entertainment 081 "
            "without touching the public transit cars."
        ),
        "directed": (
            "Through the north pressurized arch. We keep three patrol craft fueled on deck, "
            "including our Aegis Four interceptor cutter. Once you're flying your own orbital craft "
            "around the Citadel grid, you can dock and scramble directly through Entertainment "
            "zero eight one without touching the public transit cars."
        ),
    },
    {
        "resref": "pr_tel_vo_kor06",
        "character": "Officer Mei-Lin Korr",
        "archetype": "tsf_orbital_dispatcher_desk",
        "module": "202tel",
        "dialogue_resref": "pr_tsf_korr",
        "dialogue_node": "pr_tsf_korr::E8",
        "node_segment": "full_node",
        "source_file": "engine/sim/src/telos_tsf_dispatch.rs",
        "hook_target": "engine/sim/src/telos_tsf_dispatch.rs:2082 build_korr_office_dlg E8 via entry_node_vo (helper at :1719)",
        "voice": "leah",
        "dsp": "tsf_office_studio",
        "temperature": 0.57,
        "seed": 9299,
        "text": (
            "Every spoofed transponder just went dark across the outer arc. That's the cleanest "
            "orbital grid Citadel has seen since the Mandalorian Wars ended. One thousand credits "
            "wired to your account, and Citadel Security owes you one. Whenever you fly out of "
            "this hangar, TSF lanes are yours."
        ),
        "directed": (
            "Every spoofed transponder just went dark across the outer arc. That's the cleanest "
            "orbital grid Citadel has seen since the Mandalorian Wars ended. One thousand "
            "credits wired to your account, and Citadel Security owes you one. Whenever you fly out "
            "of this hangar, T. S. F. lanes are yours."
        ),
    },
    # -------------------------------------------------------------------------
    # CAST 3: TELOS SURFACE MERCENARY COMMANDER (231tel/233tel tactical callouts -- 4 lines)
    # Gravelly combat-comms filtered military voice (`leo` + `merc_combat_comms`)
    # -------------------------------------------------------------------------
    {
        "resref": "pr_tel_vo_mrc01",
        "character": "Telos Surface Mercenary Commander",
        "archetype": "mercenary_commander_comms",
        "module": "231tel/233tel",
        "dialogue_resref": "telos_merc_ai",
        "dialogue_node": "TacticalCalloutKind::SentryAlarmHunt",
        "node_segment": "full_bark",
        "source_file": "engine/render/src/telos_merc_ai.rs",
        "hook_target": "engine/render/src/telos_merc_ai.rs:1967,1999 TacticalCalloutKind::custom_vo_resref -> Call::Bark { over: Some(sim_id), sound: \"pr_tel_vo_mrc01\", at: None }",
        "voice": "leo",
        "dsp": "merc_combat_comms",
        "temperature": 0.60,
        "seed": 9344,
        "text": "Sentry spotted hostiles! All squads -- hunt them down!",
        "directed": "Sentry spotted hostiles! All squads, hunt them down!",
    },
    {
        "resref": "pr_tel_vo_mrc02",
        "character": "Telos Surface Mercenary Commander",
        "archetype": "mercenary_commander_comms",
        "module": "231tel/233tel",
        "dialogue_resref": "telos_merc_ai",
        "dialogue_node": "TacticalCalloutKind::FlankLeft",
        "node_segment": "full_bark",
        "source_file": "engine/render/src/telos_merc_ai.rs",
        "hook_target": "engine/render/src/telos_merc_ai.rs:1967,1999 TacticalCalloutKind::custom_vo_resref -> Call::Bark { over: Some(sim_id), sound: \"pr_tel_vo_mrc02\", at: None }",
        "voice": "leo",
        "dsp": "merc_combat_comms",
        "temperature": 0.60,
        "seed": 9302,
        "text": "Flanking left! Catch them in a crossfire!",
        "directed": "Flanking left! Catch them in a crossfire!",
    },
    {
        "resref": "pr_tel_vo_mrc03",
        "character": "Telos Surface Mercenary Commander",
        "archetype": "mercenary_commander_comms",
        "module": "231tel/233tel",
        "dialogue_resref": "telos_merc_ai",
        "dialogue_node": "TacticalCalloutKind::HoldTheRidge",
        "node_segment": "full_bark",
        "source_file": "engine/render/src/telos_merc_ai.rs",
        "hook_target": "engine/render/src/telos_merc_ai.rs:1967,1999 TacticalCalloutKind::custom_vo_resref -> Call::Bark { over: Some(sim_id), sound: \"pr_tel_vo_mrc03\", at: None }",
        "voice": "leo",
        "dsp": "merc_combat_comms",
        "temperature": 0.60,
        "seed": 9303,
        "text": "Hold the ridge! Force them through the mines!",
        "directed": "Hold the ridge! Force them through the mines!",
    },
    {
        "resref": "pr_tel_vo_mrc04",
        "character": "Telos Surface Mercenary Commander",
        "archetype": "mercenary_commander_comms",
        "module": "231tel/233tel",
        "dialogue_resref": "telos_merc_ai",
        "dialogue_node": "TacticalCalloutKind::LeaderNoQuarter",
        "node_segment": "full_bark",
        "source_file": "engine/render/src/telos_merc_ai.rs",
        "hook_target": "engine/render/src/telos_merc_ai.rs:1967,1999 TacticalCalloutKind::custom_vo_resref -> Call::Bark { over: Some(sim_id), sound: \"pr_tel_vo_mrc04\", at: None }",
        "voice": "leo",
        "dsp": "merc_combat_comms",
        "temperature": 0.60,
        "seed": 9347,
        "text": "Enough games! Cut them down -- no quarter!",
        "directed": "Enough games! Cut them down, no quarter!",
    },
]


def _make_comlink_pip(sr: int, f_start: float, f_end: float, dur_ms: float, amp: float) -> np.ndarray:
    """Clean short sine-sweep comlink squelch pip (no static harshness, no clipping)."""
    n = max(8, int(round(sr * (dur_ms / 1000.0))))
    t = np.arange(n, dtype=np.float64) / float(sr)
    dur = float(n) / float(sr)
    phase = 2.0 * math.pi * (f_start * t + 0.5 * (f_end - f_start) * (t * t) / max(dur, 1e-6))
    env = np.sin(math.pi * (t / max(dur, 1e-6))) ** 1.4
    return (np.sin(phase) * env * amp).astype(np.float32)


def _make_ptt_click(sr: int, dur_ms: float = 14.0, amp: float = 0.048) -> np.ndarray:
    """Subtle band-limited military push-to-talk comms key click."""
    n = max(8, int(round(sr * (dur_ms / 1000.0))))
    t = np.arange(n, dtype=np.float64) / float(sr)
    dur = float(n) / float(sr)
    sig = (
        0.55 * np.sin(2.0 * math.pi * 1120.0 * t)
        + 0.30 * np.sin(2.0 * math.pi * 2380.0 * t)
        + 0.15 * np.sin(2.0 * math.pi * 640.0 * t)
    )
    env = np.exp(-t * (5.5 / max(dur, 1e-6))) * np.minimum(1.0, t / 0.0015)
    return (sig * env * amp).astype(np.float32)


def _normalize_and_master(x: np.ndarray, sr: int) -> np.ndarray:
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


def apply_telos_character_dsp(audio_24k: np.ndarray, preset: str) -> tuple[np.ndarray, np.ndarray]:
    """
    Resample 24 kHz SNAC waveform cleanly to 48 kHz and apply tasteful character DSP.
    Returns `(final_wav_samples, lip_reference_samples)` of identical length so that
    comlink squelch pips / PTT clicks never flap character lips while keeping exact duration.

    Hard constraints enforced:
      - ZERO pitch-shifting
      - ZERO ring-modulation / AM-tremolo
      - ZERO hard-clipping
    """
    from scipy import signal

    x = signal.resample_poly(audio_24k.astype(np.float64), 2, 1).astype(np.float32)
    sr = SR_OUT

    if preset == "golem_chassis":
        # Deep, weighted, resonant metallic-synthetic tragic-noble voice (zero ring-mod/pitch-shift).
        x = vf.butter_filter(x, sr, "bandpass", (68.0, 6200.0), order=3)
        hull_body = vf.butter_filter(x, sr, "bandpass", (82.0, 220.0), order=2)
        diction = vf.butter_filter(x, sr, "bandpass", (1550.0, 3200.0), order=2)
        x = x + 0.24 * hull_body + 0.16 * diction

        # Subtle linear metallic durasteel speaker-cavity resonance (pure IIR/FIR early reflections)
        d_iir = int(round(sr * 0.00255))
        b_iir = np.array([1.0], dtype=np.float64)
        a_iir = np.zeros(d_iir + 1, dtype=np.float64)
        a_iir[0] = 1.0
        a_iir[d_iir] = -0.22
        cavity = signal.lfilter(b_iir, a_iir, x.astype(np.float64)).astype(np.float32)
        cavity = vf.add_early_reflections(
            cavity,
            sr,
            [(1.90, 0.14), (3.40, -0.09), (5.60, 0.06)],
        )
        x = (0.65 * x + 0.35 * cavity).astype(np.float32)

        # Subterranean 232tel hangar bay metallic-stone reflections
        x = vf.add_early_reflections(
            x,
            sr,
            [(24.0, 0.090), (54.0, 0.055), (96.0, 0.030)],
        )
        # Soft analog speaker warmth (strictly below hard-clip)
        x = (np.tanh(x * 1.18) / math.tanh(1.18)).astype(np.float32)
        mastered = _normalize_and_master(x, sr)
        return mastered, mastered

    if preset == "tsf_orbital_comlink":
        # Authentic orbital comlink bandpass (320-3800 Hz) + crisp presence + clean squelch pips
        x = vf.butter_filter(x, sr, "bandpass", (320.0, 3800.0), order=3)
        presence = vf.butter_filter(x, sr, "bandpass", (1750.0, 2850.0), order=2)
        x = x + 0.24 * presence
        x = (np.tanh(x * 1.26) / math.tanh(1.26)).astype(np.float32)
        speech_mastered = _normalize_and_master(x, sr)

        lead_pip = _make_comlink_pip(sr, 1420.0, 1780.0, dur_ms=22.0, amp=0.058)
        lead_gap = np.zeros(int(sr * 0.038), dtype=np.float32)
        tail_gap = np.zeros(int(sr * 0.034), dtype=np.float32)
        tail_pip = _make_comlink_pip(sr, 1620.0, 1240.0, dur_ms=18.0, amp=0.046)

        final_wav = np.concatenate([lead_pip, lead_gap, speech_mastered, tail_gap, tail_pip])
        lip_ref = np.concatenate([
            np.zeros(lead_pip.size + lead_gap.size, dtype=np.float32),
            speech_mastered,
            np.zeros(tail_gap.size + tail_pip.size, dtype=np.float32),
        ])
        peak = float(np.max(np.abs(final_wav))) if final_wav.size else 0.0
        if peak > PEAK_CEILING_LINEAR:
            final_wav = (final_wav * (PEAK_CEILING_LINEAR / peak)).astype(np.float32)
        return final_wav.astype(np.float32), lip_ref.astype(np.float32)

    if preset == "tsf_office_studio":
        # Clean full-bandwidth studio acoustic for 202tel TSF Back Offices desk (zero radio fuzz)
        x = vf.butter_filter(x, sr, "highpass", 80.0, order=3)
        clarity = vf.butter_filter(x, sr, "bandpass", (1900.0, 4400.0), order=2)
        x = x + 0.08 * clarity
        x = vf.add_early_reflections(
            x,
            sr,
            [(11.5, 0.048), (24.0, 0.026), (40.0, 0.014)],
        )
        mastered = _normalize_and_master(x, sr)
        return mastered, mastered

    if preset == "merc_combat_comms":
        # Gravelly combat-comms filtered military voice (trooper helmet + field radio)
        x = vf.butter_filter(x, sr, "bandpass", (290.0, 3700.0), order=3)
        grit = vf.butter_filter(x, sr, "bandpass", (210.0, 440.0), order=2)
        visor = vf.butter_filter(x, sr, "bandpass", (1350.0, 2750.0), order=2)
        x = x + 0.18 * grit + 0.24 * visor
        x = vf.add_early_reflections(x, sr, [(5.8, 0.095), (12.0, 0.048)])
        x = (np.tanh(x * 1.32) / math.tanh(1.32)).astype(np.float32)
        speech_mastered = _normalize_and_master(x, sr)

        lead_click = _make_ptt_click(sr, dur_ms=14.0, amp=0.046)
        lead_gap = np.zeros(int(sr * 0.024), dtype=np.float32)
        tail_gap = np.zeros(int(sr * 0.022), dtype=np.float32)
        tail_click = _make_ptt_click(sr, dur_ms=12.0, amp=0.038)

        final_wav = np.concatenate([lead_click, lead_gap, speech_mastered, tail_gap, tail_click])
        lip_ref = np.concatenate([
            np.zeros(lead_click.size + lead_gap.size, dtype=np.float32),
            speech_mastered,
            np.zeros(tail_gap.size + tail_click.size, dtype=np.float32),
        ])
        peak = float(np.max(np.abs(final_wav))) if final_wav.size else 0.0
        if peak > PEAK_CEILING_LINEAR:
            final_wav = (final_wav * (PEAK_CEILING_LINEAR / peak)).astype(np.float32)
        return final_wav.astype(np.float32), lip_ref.astype(np.float32)

    raise ValueError(f"Unknown Telos VO DSP preset: {preset!r}")


def estimate_k_weighted_lufs(samples: np.ndarray, sr: int = SR_OUT) -> float:
    """
    Approximates ITU-R BS.1770-4 K-weighted integrated loudness (LUFS) on 48 kHz mono audio
    using standard pre-filter shelf + RLB high-pass filter on active speech blocks.
    """
    from scipy import signal

    if samples.size == 0:
        return -99.0
    x = samples.astype(np.float64)
    # ITU-R BS.1770 Stage 1 high-shelf (+4 dB above ~1.5 kHz) at 48 kHz
    b1 = np.array([1.53512485958697, -2.69169618940638, 1.19839281085285], dtype=np.float64)
    a1 = np.array([1.0, -1.69065929318241, 0.73248077421585], dtype=np.float64)
    # ITU-R BS.1770 Stage 2 RLB high-pass at 48 kHz
    b2 = np.array([1.0, -2.0, 1.0], dtype=np.float64)
    a2 = np.array([1.0, -1.99004745483398, 0.99007225036621], dtype=np.float64)
    y = signal.lfilter(b2, a2, signal.lfilter(b1, a1, x))

    # Gated mean square over 100 ms hops (400 ms window)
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


def synthesize_telos_line(
    sess: Any,
    item: dict[str, Any],
    model: str,
    ollama_url: str,
    takes: int,
    seed_offset: int,
) -> tuple[np.ndarray, np.ndarray, float, int]:
    """Generate candidate takes via Ollama Orpheus-3B + SNAC ONNX and apply character DSP."""
    resref = item["resref"]
    if not vf.VALID_RESREF_RE.match(resref):
        raise ValueError(f"Invalid Odyssey ResRef {resref!r}: must match ^[a-z0-9_]{{1,16}}$")

    voice = item["voice"]
    directed = item.get("directed", item["text"])
    temp = float(item.get("temperature", 0.58))
    top_p = float(item.get("top_p", 0.92))
    repeat_penalty = float(item.get("repeat_penalty", 1.12))
    base_seed = int(item.get("seed", 9100)) + seed_offset

    words = max(3, len(re.findall(r"[A-Za-z0-9']+", directed)))
    # Slower deliberate cadence for Awakened Tank Golem, crisp standard cadence for Korr & Merc
    wps = 2.25 if item["dsp"] == "golem_chassis" else (2.75 if item["dsp"] == "merc_combat_comms" else 2.55)
    expected_s = max(1.2, words / wps)
    min_s = max(0.75, expected_s * 0.55)
    max_s = max(4.0, expected_s * 1.75 + 1.6)
    # 1 second of SNAC audio = ~82.03 Orpheus tokens; provide generous headroom so long beats never clip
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

            # Penalize truncated takes or hallucinated trailing speech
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

    final_wav, lip_ref = apply_telos_character_dsp(best_audio, item["dsp"])
    return final_wav, lip_ref, float(final_wav.size) / float(SR_OUT), best_seed


def verify_wav_and_lip(
    wav_path: Path,
    lip_path: Path,
    resref: str,
    text: str,
) -> dict[str, Any]:
    """
    Rigorous binary verification of both `<resref>.wav` (48 kHz mono PCM16, loudness & peak)
    and `<resref>.lip` (exact engine/formats/src/lip.rs `Lip::parse` + `Lip::curve(0.0)` parity).
    """
    errors: list[str] = []
    if not vf.VALID_RESREF_RE.match(resref):
        errors.append(f"invalid resref {resref!r}")
    if not wav_path.is_file():
        errors.append(f"missing wav: {wav_path}")
    if not lip_path.is_file():
        errors.append(f"missing lip: {lip_path}")
    if errors:
        raise ValueError("; ".join(errors))

    # 1. WAV verification
    with wave.open(str(wav_path), "rb") as wf:
        ch = wf.getnchannels()
        sw = wf.getsampwidth()
        sr = wf.getframerate()
        nframes = wf.getnframes()
        raw_bytes = wf.readframes(nframes)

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

    # 2. Binary LIP V1.0 verification (exact Rust engine/formats/src/lip.rs Lip::parse + Lip::curve)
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


def build_high_clarity_audition_reel(
    wav_entries: list[tuple[str, Path]],
    out_mp3: Path,
    gap_s: float = 0.60,
    bitrate: str = "192k",
) -> list[dict[str, Any]]:
    """
    Concatenate all synthesized 48 kHz mono WAVs with clean silence gaps into a high-clarity
    192 kbps MP3 audition reel for mandatory native ear-check review (`read_file(AudioOptions)`).
    Returns a cue sheet of `(resref, start_s, end_s)` timestamps.
    """
    ffmpeg = vf.find_ffmpeg()
    if not ffmpeg:
        raise RuntimeError("ffmpeg not found on PATH; cannot build 192 kbps MP3 audition reel")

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
        raise RuntimeError(f"ffmpeg audition reel encoding failed: {res.stderr}")
    return cue_sheet


def write_manifest(
    manifest_path: Path,
    out_dir: Path,
    entries: list[dict[str, Any]],
    model: str,
) -> None:
    """Write pure-ASCII telos_overhaul_vo_manifest.json mapping nodes to wav/lip ResRefs & QC."""
    try:
        rel_out = out_dir.resolve().relative_to(REPO_ROOT.resolve()).as_posix()
    except ValueError:
        rel_out = out_dir.as_posix()

    node_map: dict[str, dict[str, Any]] = {}
    for row in entries:
        node_map[row["dialogue_node"]] = {
            "wav_resref": row["wav_resref"],
            "lip_resref": row["lip_resref"],
            "hook_target": row["hook_target"],
            "duration_s": row["duration_s"],
            "peak_db": row["peak_db"],
            "rms_db": row["rms_db"],
            "active_rms_db": row["active_rms_db"],
            "approx_lufs": row["approx_lufs"],
            "lip_keyframes": row["lip_keyframes"],
        }

    payload = {
        "schema_version": 1,
        "pack": "telos_overhaul_signature_vo",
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
    raw = text.encode("ascii")
    manifest_path.parent.mkdir(parents=True, exist_ok=True)
    manifest_path.write_bytes(raw)


def main() -> int:
    ap = argparse.ArgumentParser(
        description="Project Redemption Telos Overhaul Local Expressive Voice Pipeline"
    )
    ap.add_argument(
        "--out-dir",
        type=Path,
        default=DEFAULT_OUT_DIR,
        help="Output directory for <resref>.wav and <resref>.lip (default: worktree pack/override)",
    )
    ap.add_argument(
        "--manifest-out",
        type=Path,
        default=DEFAULT_MANIFEST_OUT,
        help="Output path for tools/assets/telos_overhaul_vo_manifest.json",
    )
    ap.add_argument(
        "--reel",
        type=Path,
        default=None,
        help="Optional 192 kbps MP3 audition reel path (recommended: artifact directory)",
    )
    ap.add_argument("--model", default=vf.ORPHEUS_MODEL_DEFAULT)
    ap.add_argument("--ollama-url", default=vf.OLLAMA_URL_DEFAULT)
    ap.add_argument("--snac-onnx", default=None)
    ap.add_argument("--takes", type=int, default=2, help="Candidate takes per line (default: 2)")
    ap.add_argument("--seed-offset", type=int, default=0, help="Seed shift when re-rolling lines")
    ap.add_argument("--temp-override", type=float, default=None, help="Override temperature for --only")
    ap.add_argument("--only", nargs="*", help="Only synthesize these specific ResRefs")
    ap.add_argument("--skip-existing", action="store_true", help="Keep existing .wav/.lip files")
    ap.add_argument(
        "--verify-only",
        action="store_true",
        help="Skip synthesis; verify all 16 .wav/.lip binaries and regenerate manifest/reel",
    )
    ap.add_argument(
        "--allow-external-out",
        action="store_true",
        help="Allow --out-dir outside this worktree (disabled by default for worktree isolation)",
    )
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
            f"telos_vo: SNAC={snac_path.name} | Ollama={args.model} | "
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

    for idx, spec in enumerate(TELOS_OVERHAUL_VO_SPEC, 1):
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
            final_wav, lip_ref, _dur, used_seed = synthesize_telos_line(
                sess,
                item,
                args.model,
                args.ollama_url,
                args.takes,
                args.seed_offset,
            )
            vf.write_wav_pcm16(wav_path, final_wav, SR_OUT)
            vf.generate_lip_v1(lip_ref, SR_OUT, lip_path)
            synth_elapsed = time.time() - line_t0
        else:
            synth_elapsed = 0.0

        if wav_path.is_file() and lip_path.is_file():
            qc = verify_wav_and_lip(wav_path, lip_path, resref, spec["text"])
            status = f"synth {synth_elapsed:.1f}s" if should_synth else "verified"
            print(
                f"[{idx:02d}/{len(TELOS_OVERHAUL_VO_SPEC):02d}] {resref:<16} "
                f"{qc['duration_s']:5.2f}s | rms={qc['rms_db']:6.2f}dB "
                f"act={qc['active_rms_db']:6.2f}dB lufs={qc['approx_lufs']:6.2f} "
                f"peak={qc['peak_db']:6.2f}dB lip={qc['lip_keyframes']:3d}k "
                f"wps={qc['words_per_sec']:4.2f} seed={used_seed} ({status})"
            )
            row = {
                "wav_resref": resref,
                "lip_resref": resref,
                "wav_file": f"{resref}.wav",
                "lip_file": f"{resref}.lip",
                "character": spec["character"],
                "archetype": spec["archetype"],
                "module": spec["module"],
                "dialogue_resref": spec["dialogue_resref"],
                "dialogue_node": spec["dialogue_node"],
                "node_segment": spec["node_segment"],
                "source_file": spec["source_file"],
                "hook_target": spec["hook_target"],
                "voice": spec["voice"],
                "dsp_preset": spec["dsp"],
                "temperature": float(spec["temperature"]),
                "used_seed": int(used_seed),
                "text": spec["text"],
                "directed": spec["directed"],
                **qc,
            }
            if "stage_direction" in spec:
                row["stage_direction"] = spec["stage_direction"]
            manifest_rows.append(row)
        else:
            print(f"[{idx:02d}/{len(TELOS_OVERHAUL_VO_SPEC):02d}] {resref:<16} (not generated yet)")

    if len(manifest_rows) == len(TELOS_OVERHAUL_VO_SPEC):
        write_manifest(args.manifest_out, out_dir, manifest_rows, args.model)
        print(f"telos_vo: wrote pure-ASCII manifest -> {args.manifest_out}")

        if args.reel:
            cues = build_high_clarity_audition_reel(wav_entries, args.reel)
            kb = args.reel.stat().st_size / 1024.0
            print(f"telos_vo: built 192 kbps MP3 audition reel -> {args.reel} ({kb:.1f} KB)")
            for c in cues:
                print(
                    f"  cue {c['resref']:<16} {c['start_s']:6.2f}s .. {c['end_s']:6.2f}s "
                    f"({c['duration_s']:5.2f}s)"
                )

    print(f"telos_vo: finished in {time.time() - t0:.1f}s")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
