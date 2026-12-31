#!/usr/bin/env python3
"""
Project Redemption -- Postgame True Sith Emperor Bespoke Orpheus-3B Voice Pipeline
(`wave5-emperor-vo`, Rule 10 Compliant -- 100% Original 3951 BBY Non-Canonical Entity)

Synthesizes, DSP-processes, masters, lip-syncs, and QC-verifies ALL 12 spoken lines
of the Postgame Socratic Confrontation (`engine/sim/src/cycles_echoes.rs`, `pr_emp_meet`):
  - `pr_emp_vo_01..10`: Exact 1:1 verbatim match to `cycles_echoes_vo_manifest()` with
    every Entry #42 dramatic-stakes acting direction honored.
  - `pr_emp_vo_11`: `pr_emp_meet::E13` (`revan_ls_text`, Light Side Revan appraisal).
  - `pr_emp_vo_12`: `pr_emp_meet::E8` full unbroken spoken concession
    (`EMP_VO_06_TEXT + " " + EMP_VO_10_TEXT`).

Voice & Abyssal Force-Void Resonance DSP:
  - Base actor: local Ollama Orpheus-3B (`hf.co/unsloth/orpheus-3b-0.1-ft-GGUF:Q8_0`) `dan`
    + SNAC 24 kHz ONNX decoder (zero PyTorch, zero cloud TTS, zero canonical voice cloning).
  - `sith_emperor_abyssal`: Deep cosmic ocean-pressure chest presence + regal clarity +
    faint linear dual-allpass/Haas dark void chorus + 5-tap prime-spaced void echo tail.
  - `sith_emperor_unmasked`: Pulled-back stark concession variant for `pr_emp_vo_06`,
    `pr_emp_vo_10`, and `pr_emp_vo_12` (theatrical grandeur stripped away -- razor-cold awake).
  - Hard bans enforced: ZERO pitch-shift, ZERO ring-mod/AM-tremolo, ZERO hard-clip!
  - Mastering: 48 kHz mono 16-bit PCM WAV, active-speech RMS -17.5 dBFS, true peak <= -1.5 dBFS
    (0.835 linear), click-free 10 ms raised-cosine fades, exact `engine/formats/src/lip.rs`
    binary `LIP V1.0` verification.

Usage:
  C:\\Users\\Jack\\miniconda3\\envs\\mocap-dml\\python.exe -u tools/assets/build_emperor_voices.py --takes 2 --reel <out.mp3>
  C:\\Users\\Jack\\miniconda3\\envs\\mocap-dml\\python.exe -u tools/assets/build_emperor_voices.py --only pr_emp_vo_04 --seed-offset 100
  C:\\Users\\Jack\\miniconda3\\envs\\mocap-dml\\python.exe -u tools/assets/build_emperor_voices.py --verify-only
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
DEFAULT_MANIFEST_OUT = REPO_ROOT / "tools" / "assets" / "emperor_vo_manifest.json"
SR_SNAC = vf.SR_SNAC
SR_OUT = vf.SR_OUT

TARGET_ACTIVE_RMS_DB = -17.5
PEAK_CEILING_LINEAR = 0.835  # <= -1.56 dBFS (strictly below -1.5 dBFS ceiling)


# Canonical 12-line True Sith Emperor spoken catalog pulled verbatim from `cycles_echoes.rs`.
# Prompt-only phonetic respellings (`Malakor`, `Dromund Kahss`, `Natheema`, `Exar Koon`,
# `Rehven`/`Revven`, `Tellos`, `Dantooeen`) live strictly in `directed`; `text` preserves canonical subtitle prose 1:1.
EMPEROR_VO_SPEC: list[dict[str, Any]] = [
    {
        "resref": "pr_emp_vo_01",
        "character": "The True Sith Emperor",
        "speaker": "sith_emperor",
        "module": "904mal/907mal/003ebo",
        "dialogue_resref": "pr_emp_meet",
        "dialogue_node": "pr_emp_meet::E0",
        "live_wired": True,
        "source_file": "engine/sim/src/cycles_echoes.rs",
        "voice": "dan",
        "dsp": "sith_emperor_abyssal",
        "temperature": 0.56,
        "seed": 8101,
        "direction": (
            "Unhurried, abyssal stillness -- ancient sovereign voice like deep ocean pressure "
            "against glass, faint low chorus reverb, condescending yet genuinely curious as "
            "Traya's death finally turns his gaze."
        ),
        "text": (
            "So the quiet wound finally learned to listen. Traya believed she could deafen the "
            "Force by breaking one world. She never understood that a single death is merely a "
            "whisper. Beyond your borders, my empire has listened for a thousand years -- and for "
            "a thousand years, we have shaped every cry from your galaxy into a single chord."
        ),
        "directed": (
            "So the quiet wound finally learned to listen. Traya believed she could deafen the "
            "Force by breaking one world. She never understood that a single death is merely a "
            "whisper. Beyond your borders, my empire has listened for a thousand years... and for "
            "a thousand years, we have shaped every cry from your galaxy into a single chord."
        ),
    },
    {
        "resref": "pr_emp_vo_02",
        "character": "The True Sith Emperor",
        "speaker": "sith_emperor",
        "module": "904mal/907mal/003ebo",
        "dialogue_resref": "pr_emp_meet",
        "dialogue_node": "pr_emp_meet::E4",
        "live_wired": True,
        "source_file": "engine/sim/src/cycles_echoes.rs",
        "voice": "dan",
        "dsp": "sith_emperor_abyssal",
        "temperature": 0.56,
        "seed": 8102,
        "direction": (
            "Grave, commanding Socratic weight -- imperial inquisitor posing a millennium-old "
            "riddle across the void, deliberate pauses letting every clause ring with cosmic "
            "finality."
        ),
        "text": (
            "You have walked every ruin of the Rim, reconciled factions that wished each other "
            "dead, and carried a silence even the Jedi Masters feared to name. Answer me then, "
            "Exile -- standing at the edge of my domain, what breaks an echo that the Force "
            "itself repeats?"
        ),
        "directed": (
            "You have walked every ruin of the Rim, reconciled factions that wished each other "
            "dead, and carried a silence even the Jedi Masters feared to name. Answer me then, "
            "Exile... standing at the edge of my domain, what breaks an echo that the Force "
            "itself repeats?"
        ),
    },
    {
        "resref": "pr_emp_vo_03",
        "character": "The True Sith Emperor",
        "speaker": "sith_emperor",
        "module": "904mal/907mal/003ebo",
        "dialogue_resref": "pr_emp_meet",
        "dialogue_node": "pr_emp_meet::E1",
        "live_wired": True,
        "source_file": "engine/sim/src/cycles_echoes.rs",
        "voice": "dan",
        "dsp": "sith_emperor_abyssal",
        "temperature": 0.55,
        "seed": 8240,
        "direction": (
            "Resonant dark pride edged with a razor-thin chill -- briefly startled that the "
            "Exile named his focused fear, recovering into grand conductor cadence describing "
            "the symphony of dread."
        ),
        "text": (
            "You hear clearly -- clearer than Revan did when he first knelt in my citadel. Yes. "
            "What you call a clangorous rapture of echoes is not chaos; it is resonance. We "
            "nudged the Mandalorians to test your border. We watched your Jedi fracture between "
            "cowardice and zealotry. Every crusade, every refugee pit, every hollow survivor "
            "feeds the same vast symphony of dread. By the time my armadas cross the Rim, the "
            "Republic will already have defeated itself."
        ),
        "directed": (
            "You hear clearly... clearer than Revven did when he first knelt in my citadel. Yes. "
            "What you call a clangorous rapture of echoes is not chaos. It is resonance. We "
            "nudged the Mandalorians to test your border. We watched your Jedi fracture between "
            "cowardice and zealotry. Every crusade, every refugee pit, every hollow survivor "
            "feeds the same vast symphony of dread. By the time my armadas cross the Rim, the "
            "Republic will already have defeated itself."
        ),
    },
    {
        "resref": "pr_emp_vo_04",
        "character": "The True Sith Emperor",
        "speaker": "sith_emperor",
        "module": "904mal/907mal/003ebo",
        "dialogue_resref": "pr_emp_meet",
        "dialogue_node": "pr_emp_meet::E2",
        "live_wired": True,
        "source_file": "engine/sim/src/cycles_echoes.rs",
        "voice": "dan",
        "dsp": "sith_emperor_abyssal",
        "temperature": 0.56,
        "seed": 8104,
        "direction": (
            "Dry, patronizing imperial dismissal -- patient contempt of an immortal weighing "
            "mortal heroics across centuries, sharpening coldly when naming Revan bound in the "
            "dark."
        ),
        "text": (
            "A clever deduction -- worthy of a Republic tactician, and fatally short-sighted. "
            "Yes, pressure tempers an occasional blade. Exar Kun burned bright and vanished. "
            "Mandalore shattered on Malachor. Revan sits bound in the dark. Heroes spend one "
            "brief lifetime defying the Cycle; an empire waits centuries for their children to "
            "forget why they fought. You mistake a single defiant wave for a change in the tide."
        ),
        "directed": (
            "A clever deduction... worthy of a Republic tactician, and fatally short-sighted. "
            "Yes, pressure tempers an occasional blade. Exar Koon burned bright and vanished. "
            "Mandalore shattered on Malakor. Rehven sits bound in the dark. Heroes spend one "
            "brief lifetime defying the Cycle. An empire waits centuries for their children to "
            "forget why they fought. You mistake a single defiant wave for a change in the tide."
        ),
    },
    {
        "resref": "pr_emp_vo_05",
        "character": "The True Sith Emperor",
        "speaker": "sith_emperor",
        "module": "904mal/907mal/003ebo",
        "dialogue_resref": "pr_emp_meet",
        "dialogue_node": "pr_emp_meet::E3",
        "live_wired": True,
        "source_file": "engine/sim/src/cycles_echoes.rs",
        "voice": "dan",
        "dsp": "sith_emperor_abyssal",
        "temperature": 0.56,
        "seed": 8105,
        "direction": (
            "Measured, almost appreciative appraisal of a worthy fallen adversary -- cold "
            "scholar of empire dissecting Revan's arithmetic with quiet inevitability and zero "
            "anger."
        ),
        "text": (
            "Revan understood the arithmetic of empires better than any Jedi who ever lived. "
            "When he returned from Dromund Kaas, he did not mean to destroy the Republic -- he "
            "meant to break its soft spine and reforge it into a fortress hard enough to survive "
            "my return. Even in rebellion, he spoke my grammar. Ambition always kneels to the "
            "older architecture."
        ),
        "directed": (
            "Rehven understood the arithmetic of empires better than any Jedi who ever lived. "
            "When he returned from Dromund Kahss, he did not mean to destroy the Republic... he "
            "meant to break its soft spine and reforge it into a fortress hard enough to survive "
            "my return. Even in rebellion, he spoke my grammar. Ambition always kneels to the "
            "older architecture."
        ),
    },
    {
        "resref": "pr_emp_vo_06",
        "character": "The True Sith Emperor",
        "speaker": "sith_emperor",
        "module": "904mal/907mal/003ebo",
        "dialogue_resref": "pr_emp_meet",
        "dialogue_node": "cycles_echoes_vo_manifest::06",
        "live_wired": False,
        "source_file": "engine/sim/src/cycles_echoes.rs",
        "voice": "dan",
        "dsp": "sith_emperor_unmasked",
        "temperature": 0.54,
        "seed": 8106,
        "direction": (
            "All theatrical grandeur abruptly stripped away -- dead-silent pause, then "
            "razor-cold, completely awake concession spoken to the only mortal since Nathema "
            "to pierce his mechanism."
        ),
        "text": (
            "You have looked farther into the mechanism than anyone since Nathema fell. "
            "Keep that clarity sharp, Exile."
        ),
        "directed": (
            "You have looked farther into the mechanism than anyone since Natheema fell. "
            "Keep that clarity sharp, Exile."
        ),
    },
    {
        "resref": "pr_emp_vo_07",
        "character": "The True Sith Emperor",
        "speaker": "sith_emperor",
        "module": "904mal/907mal/003ebo",
        "dialogue_resref": "pr_emp_meet",
        "dialogue_node": "pr_emp_meet::E5",
        "live_wired": True,
        "source_file": "engine/sim/src/cycles_echoes.rs",
        "voice": "dan",
        "dsp": "sith_emperor_abyssal",
        "temperature": 0.55,
        "seed": 8157,
        "direction": (
            "Unsettled, thoughtful suspension -- neither wrath nor mockery, an ancient "
            "conductor genuinely intrigued and subtly wary of an unowned mortal stillness "
            "stepping outside his pendulum."
        ),
        "text": (
            "Refusal without dogma... defiance without appetite. Neither Jedi servant nor Sith "
            "heir. If a mortal mind can step outside the pendulum and remain whole, then my "
            "symphony has met a note that refuses to harmonize. Remember this threshold, Exile. "
            "When our paths cross beyond the Rim, we shall test whether stillness outlasts "
            "eternity."
        ),
        "directed": (
            "Refusal without dogma... defiance without appetite. Neither Jedi servant nor Sith "
            "heir. If a mortal mind can step outside the pendulum and remain whole, then my "
            "symphony has met a note that refuses to harmonize. Remember this threshold, Exile. "
            "When our paths cross beyond the Rim, we shall test whether stillness outlasts "
            "eternity."
        ),
    },
    {
        "resref": "pr_emp_vo_08",
        "character": "The True Sith Emperor",
        "speaker": "sith_emperor",
        "module": "904mal/907mal/003ebo",
        "dialogue_resref": "pr_emp_meet",
        "dialogue_node": "pr_emp_meet::E6",
        "live_wired": True,
        "source_file": "engine/sim/src/cycles_echoes.rs",
        "voice": "dan",
        "dsp": "sith_emperor_abyssal",
        "temperature": 0.55,
        "seed": 8418,
        "direction": (
            "Bleak, disdainful challenge -- hollow chill evoking dead Nathema as he scorns "
            "fragile mortal loyalty and invites the Exile's starlight into his dark sky."
        ),
        "text": (
            "Still clinging to fragile bonds -- as though loyalty among mortals could weigh "
            "against the silence of Nathema. Come beyond the Rim, then, Exile. Search for your "
            "fallen general in the dark between worlds. Bring every ember of hope you gathered "
            "on Telos and Dantooine, and learn how quickly starlight dies when it enters my sky."
        ),
        "directed": (
            "Still clinging to fragile bonds... as though loyalty among mortals could weigh "
            "against the silence of Nathema. Come beyond the Rim, then, Exile. Search for your "
            "fallen general in the dark between worlds. Bring every ember of hope you gathered "
            "on Tellos and Dantooeen, and learn how quickly starlight dies when it enters my sky."
        ),
    },
    {
        "resref": "pr_emp_vo_09",
        "character": "The True Sith Emperor",
        "speaker": "sith_emperor",
        "module": "904mal/907mal/003ebo",
        "dialogue_resref": "pr_emp_meet",
        "dialogue_node": "pr_emp_meet::E7",
        "live_wired": True,
        "source_file": "engine/sim/src/cycles_echoes.rs",
        "voice": "dan",
        "dsp": "sith_emperor_abyssal",
        "temperature": 0.58,
        "seed": 8109,
        "direction": (
            "Wry, predatory amusement -- dark sovereign welcoming a fellow apex void to "
            "Dromund Kaas, velvet menace sharpening into lethal rivalry."
        ),
        "text": (
            "At last -- honesty unmasked. A wound that survived Malachor without a throne now "
            "covets the storm itself. Follow the rapture to Dromund Kaas, usurper. Bring your "
            "hunger against mine, and let the galaxy learn which abyss swallows the other."
        ),
        "directed": (
            "At last... honesty unmasked. A wound that survived Malakor without a throne now "
            "covets the storm itself. Follow the rapture to Dromund Kahss, usurper. Bring your "
            "hunger against mine, and let the galaxy learn which abyss swallows the other."
        ),
    },
    {
        "resref": "pr_emp_vo_10",
        "character": "The True Sith Emperor",
        "speaker": "sith_emperor",
        "module": "904mal/907mal/003ebo",
        "dialogue_resref": "pr_emp_meet",
        "dialogue_node": "cycles_echoes_vo_manifest::10",
        "live_wired": False,
        "source_file": "engine/sim/src/cycles_echoes.rs",
        "voice": "dan",
        "dsp": "sith_emperor_unmasked",
        "temperature": 0.54,
        "seed": 8110,
        "direction": (
            "Stark, unguarded finality across empty stars -- zero bluster, pure cold strategic "
            "warning that an entire hidden empire now hunts an unpredictable variable."
        ),
        "text": (
            "I will not waste another echo trying to conduct you. Step beyond the Rim when you "
            "are ready -- and know that from this hour, the entire Empire watches for a mind it "
            "cannot predict."
        ),
        "directed": (
            "I will not waste another echo trying to conduct you. Step beyond the Rim when you "
            "are ready... and know that from this hour, the entire Empire watches for a mind it "
            "cannot predict."
        ),
    },
    {
        "resref": "pr_emp_vo_11",
        "character": "The True Sith Emperor",
        "speaker": "sith_emperor",
        "module": "904mal/907mal/003ebo",
        "dialogue_resref": "pr_emp_meet",
        "dialogue_node": "pr_emp_meet::E13",
        "live_wired": True,
        "source_file": "engine/sim/src/cycles_echoes.rs",
        "voice": "dan",
        "dsp": "sith_emperor_abyssal",
        "temperature": 0.55,
        "seed": 8204,
        "direction": (
            "Measured, bleakly dismissive appraisal of a bright champion who still walked alone "
            "into his shadow -- cold inevitability that kindness in known space cannot quiet his "
            "storm."
        ),
        "text": (
            "Revan walked back out of the dark carrying a fragile hope that a healed Republic "
            "could endure what waited past the Rim. Yet when his memories returned, he left his "
            "friends, his fleet, and his peace behind to walk alone into my shadow. Even your "
            "brightest champion knew that kindness in known space cannot quiet the storm I have "
            "built."
        ),
        "directed": (
            "Revven walked back out of the dark carrying a fragile hope that a healed Republic "
            "could endure what waited past the Rim. Yet when his memories returned, he left his "
            "friends, his fleet, and his peace behind to walk alone into my shadow. Even your "
            "brightest champion knew that kindness in known space cannot quiet the storm I have "
            "built."
        ),
    },
    {
        "resref": "pr_emp_vo_12",
        "character": "The True Sith Emperor",
        "speaker": "sith_emperor",
        "module": "904mal/907mal/003ebo",
        "dialogue_resref": "pr_emp_meet",
        "dialogue_node": "pr_emp_meet::E8",
        "live_wired": True,
        "source_file": "engine/sim/src/cycles_echoes.rs",
        "voice": "dan",
        "dsp": "sith_emperor_unmasked",
        "temperature": 0.54,
        "seed": 8112,
        "direction": (
            "Full unbroken E8 concession -- all theatrical grandeur stripped away into dead "
            "stillness, razor-cold and completely awake, delivering both his Nathema recognition "
            "and stark imperial warning as one continuous thought."
        ),
        "text": (
            "You have looked farther into the mechanism than anyone since Nathema fell. "
            "Keep that clarity sharp, Exile. I will not waste another echo trying to conduct "
            "you. Step beyond the Rim when you are ready -- and know that from this hour, the "
            "entire Empire watches for a mind it cannot predict."
        ),
        "directed": (
            "You have looked farther into the mechanism than anyone since Natheema fell. "
            "Keep that clarity sharp, Exile... I will not waste another echo trying to conduct "
            "you. Step beyond the Rim when you are ready... and know that from this hour, the "
            "entire Empire watches for a mind it cannot predict."
        ),
    },
]


def _first_order_allpass(x: np.ndarray, coeff: float) -> np.ndarray:
    from scipy import signal

    b = np.array([coeff, 1.0], dtype=np.float64)
    a = np.array([1.0, coeff], dtype=np.float64)
    return signal.lfilter(b, a, x.astype(np.float64)).astype(np.float32)


def _delay_samples(x: np.ndarray, delay_n: int) -> np.ndarray:
    out = np.zeros_like(x, dtype=np.float32)
    if delay_n <= 0:
        return x.astype(np.float32).copy()
    if delay_n < x.size:
        out[delay_n:] = x[:-delay_n]
    return out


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


def apply_emperor_abyssal_dsp(audio_24k: np.ndarray, preset: str) -> tuple[np.ndarray, np.ndarray]:
    """
    Resample 24 kHz SNAC waveform cleanly to 48 kHz and apply subtle Abyssal Force-Void
    Resonance DSP:
      - `sith_emperor_abyssal`: deep cosmic ocean-pressure presence + faint linear dark-void
        chorus (dual allpass + micro-Haas fold) + 5-tap prime-spaced abyssal echo tail.
      - `sith_emperor_unmasked`: stripped-back stark concession variant (theatrical reverb
        halved so he feels abruptly close, razor-cold, and completely awake).

    Hard constraints enforced:
      - ZERO pitch-shifting
      - ZERO ring-modulation / AM-tremolo
      - ZERO hard-clipping
    Returns `(final_wav, lip_ref)` of identical length so trailing void echo tails never keep
    lips moving after speech finishes.
    """
    from scipy import signal

    x = signal.resample_poly(audio_24k.astype(np.float64), 2, 1).astype(np.float32)
    sr = SR_OUT

    if preset not in ("sith_emperor_abyssal", "sith_emperor_unmasked"):
        raise ValueError(f"Unknown Emperor DSP preset: {preset!r}")

    is_unmasked = preset == "sith_emperor_unmasked"
    tail_pad_s = 0.22 if is_unmasked else 0.34
    tail_pad_n = int(round(sr * tail_pad_s))
    padded = np.concatenate([x, np.zeros(tail_pad_n, dtype=np.float32)])

    # Stage 1: Deep cosmic ocean-pressure chest presence + regal articulation clarity
    dry = vf.butter_filter(padded, sr, "highpass", 58.0, order=3)
    abyss_chest = vf.butter_filter(dry, sr, "bandpass", (78.0, 205.0), order=2)
    regal_clarity = vf.butter_filter(dry, sr, "bandpass", (2000.0, 4800.0), order=2)
    chest_gain = 0.20 if is_unmasked else 0.24
    voice_core = (dry + chest_gain * abyss_chest + 0.13 * regal_clarity).astype(np.float32)

    # Stage 2: Faint linear dark-void chorus (pure allpass + asymmetric micro-Haas fold; ZERO ring-mod)
    chorus_band = vf.butter_filter(voice_core, sr, "bandpass", (160.0, 2800.0), order=2)
    ch_a = _delay_samples(_first_order_allpass(chorus_band, 0.46), int(round(sr * 0.0110)))
    ch_b = _delay_samples(_first_order_allpass(chorus_band, -0.41), int(round(sr * 0.0175)))
    void_chorus = (0.5 * (ch_a + ch_b)).astype(np.float32)
    chorus_mix = 0.055 if is_unmasked else 0.105

    # Stage 3: Ancient dark void echo tail (prime-spaced decaying reflections, warmly band-limited)
    tail_src = vf.butter_filter(voice_core, sr, "bandpass", (140.0, 4200.0), order=2)
    tail_scale = 0.42 if is_unmasked else 1.0
    taps = [
        (34.0, 0.130 * tail_scale),
        (73.0, 0.092 * tail_scale),
        (131.0, 0.060 * tail_scale),
        (209.0, 0.036 * tail_scale),
        (307.0, 0.020 * tail_scale),
    ]
    void_tail = np.zeros_like(voice_core, dtype=np.float32)
    for delay_ms, gain in taps:
        d_n = int(round(sr * (delay_ms / 1000.0)))
        if 0 < d_n < void_tail.size:
            void_tail[d_n:] += tail_src[:-d_n] * gain

    combined = (voice_core + chorus_mix * void_chorus + void_tail).astype(np.float32)
    # Soft analog warmth (strictly below hard-clip)
    combined = (np.tanh(combined * 1.06) / math.tanh(1.06)).astype(np.float32)
    final_wav = _normalize_and_master(combined, sr)

    # Lip-sync reference: keep speech envelope cleanly zeroed across the trailing void reverb tail
    lip_ref = np.concatenate([
        _normalize_and_master(vf.butter_filter(x, sr, "highpass", 65.0, order=3), sr),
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
    if not vf.VALID_RESREF_RE.match(resref):
        raise ValueError(f"Invalid Odyssey ResRef {resref!r}: must match ^[a-z0-9_]{{1,16}}$")

    voice = item["voice"]
    directed = item.get("directed", item["text"])
    temp = float(item.get("temperature", 0.56))
    top_p = float(item.get("top_p", 0.92))
    repeat_penalty = float(item.get("repeat_penalty", 1.12))
    base_seed = int(item.get("seed", 8100)) + seed_offset

    words = max(3, len(re.findall(r"[A-Za-z0-9']+", directed)))
    # Unhurried, regal, abyssal sovereign cadence (~2.15 words/sec)
    expected_s = max(1.6, words / 2.15)
    min_s = max(1.0, expected_s * 0.55)
    max_s = max(5.0, expected_s * 1.75 + 2.0)
    # 1s SNAC = ~82.03 Orpheus tokens; generous headroom up to 4800 tokens for 79-word lines
    num_predict = int(min(4800, max(800, int(expected_s * 135) + 400)))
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
            trimmed = vf.trim_silence(raw, SR_SNAC, thresh_db=-44.0, pad_ms=60.0)
            dur = float(trimmed.size) / float(SR_SNAC)
            rms = float(np.sqrt(np.mean(trimmed * trimmed)) + 1e-9)
            if rms < 0.004 or dur < 0.85:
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

    final_wav, lip_ref = apply_emperor_abyssal_dsp(best_audio, item["dsp"])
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
    if duration_s < 1.5:
        errors.append(f"suspiciously short duration {duration_s:.2f}s for {words} words")
    if wps_actual < 0.90 or wps_actual > 4.6:
        errors.append(
            f"speech rate {wps_actual:.2f} words/s outside sanity bounds [0.90, 4.60] "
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
    gap_s: float = 0.65,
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
            "live_wired": row["live_wired"],
            "dsp_preset": row["dsp_preset"],
            "duration_s": row["duration_s"],
            "peak_db": row["peak_db"],
            "rms_db": row["rms_db"],
            "active_rms_db": row["active_rms_db"],
            "approx_lufs": row["approx_lufs"],
            "lip_keyframes": row["lip_keyframes"],
        }

    payload = {
        "schema_version": 1,
        "pack": "postgame_sith_emperor_cycles_echoes_vo",
        "engine_voice_dir": rel_out,
        "model": model,
        "sample_rate_hz": SR_OUT,
        "bits_per_sample": 16,
        "channels": 1,
        "target_active_rms_db": TARGET_ACTIVE_RMS_DB,
        "peak_ceiling_db": -1.5,
        "dsp_guarantees": {
            "pitch_shift_semitones": 0.0,
            "ring_mod_hz": 0.0,
            "hard_clip_enabled": False,
        },
        "line_count": len(entries),
        "live_wired_count": sum(1 for r in entries if r["live_wired"]),
        "dialogue_node_map": node_map,
        "lines": entries,
    }
    text = json.dumps(payload, indent=2, ensure_ascii=True) + "\n"
    manifest_path.parent.mkdir(parents=True, exist_ok=True)
    manifest_path.write_bytes(text.encode("ascii"))


def main() -> int:
    ap = argparse.ArgumentParser(
        description="Project Redemption Postgame True Sith Emperor Voice Pipeline"
    )
    ap.add_argument("--out-dir", type=Path, default=DEFAULT_OUT_DIR)
    ap.add_argument("--manifest-out", type=Path, default=DEFAULT_MANIFEST_OUT)
    ap.add_argument("--reel", type=Path, default=None)
    ap.add_argument("--model", default=vf.ORPHEUS_MODEL_DEFAULT)
    ap.add_argument("--ollama-url", default=vf.OLLAMA_URL_DEFAULT)
    ap.add_argument("--snac-onnx", default=None)
    ap.add_argument("--takes", type=int, default=1)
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
            f"emperor_vo: SNAC={snac_path.name} | Ollama={args.model} | "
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

    for idx, spec in enumerate(EMPEROR_VO_SPEC, 1):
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
            final_wav, lip_ref, _dur, used_seed = synthesize_line(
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
                f"[{idx:02d}/{len(EMPEROR_VO_SPEC):02d}] {resref:<16} "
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
                    "speaker": spec["speaker"],
                    "module": spec["module"],
                    "dialogue_resref": spec["dialogue_resref"],
                    "dialogue_node": spec["dialogue_node"],
                    "live_wired": bool(spec["live_wired"]),
                    "source_file": spec["source_file"],
                    "voice": spec["voice"],
                    "dsp_preset": spec["dsp"],
                    "temperature": float(spec["temperature"]),
                    "used_seed": int(used_seed),
                    "direction": spec["direction"],
                    "text": spec["text"],
                    "directed": spec["directed"],
                    **qc,
                }
            )
        else:
            print(f"[{idx:02d}/{len(EMPEROR_VO_SPEC):02d}] {resref:<16} (not generated yet)")

    if len(manifest_rows) == len(EMPEROR_VO_SPEC):
        write_manifest(args.manifest_out, out_dir, manifest_rows, args.model)
        print(f"emperor_vo: wrote pure-ASCII manifest -> {args.manifest_out}")

        if args.reel:
            cues = build_audition_reel(wav_entries, args.reel)
            kb = args.reel.stat().st_size / 1024.0
            print(f"emperor_vo: built 192 kbps MP3 audition reel -> {args.reel} ({kb:.1f} KB)")
            for c in cues:
                print(
                    f"  cue {c['resref']:<16} {c['start_s']:6.2f}s .. {c['end_s']:6.2f}s "
                    f"({c['duration_s']:5.2f}s)"
                )

    print(f"emperor_vo: finished in {time.time() - t0:.1f}s")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
