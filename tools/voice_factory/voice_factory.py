#!/usr/bin/env python3
"""
Project Redemption — Local Studio AI Voice Factory (Orpheus-3B + SNAC 24kHz ONNX + LIP V1.0)

Synthesizes genuinely human, emotionally expressive original NPC voice acting locally on
Windows/Linux with zero PyTorch dependency:
  1. Ollama Speech-LLM (`hf.co/unsloth/orpheus-3b-0.1-ft-GGUF:Q8_0`, AMD ROCm/Vulkan or CPU)
  2. SNAC 24 kHz neural audio codec decoder (`onnx-community/snac_24khz-ONNX` via ONNX Runtime)
  3. Clean 48 kHz polyphase resampling + tasteful zero-robotic character DSP + loudness mastering
  4. Acoustic-formant KOTOR II binary `LIP V1.0` lip-sync generator
  5. Compact 64 kbps mono MP3 Audition Reel + `VOICE_ACTING_SCRIPT.md` drop-in table

Enforces:
  - Strict 16-ASCII-byte Odyssey ResRef limit (`len(resref) <= 16`)
  - `-17.5 dBFS` speech RMS normalization, `<= -1.5 dBFS` true-peak ceiling, 8 ms fades
  - `Lip::curve` invariants (`keys[0].time == 0.0`, strictly monotonic, ends at `(duration, 0)`)
"""

from __future__ import annotations

import argparse
import json
import math
import os
import re
import shutil
import struct
import subprocess
import sys
import time
import urllib.error
import urllib.request
import wave
from pathlib import Path
from typing import TYPE_CHECKING, Any

import numpy as np

if TYPE_CHECKING:
    import onnxruntime as ort

ORPHEUS_MODEL_DEFAULT = "hf.co/unsloth/orpheus-3b-0.1-ft-GGUF:Q8_0"
OLLAMA_URL_DEFAULT = "http://127.0.0.1:11434/api/generate"
TOKEN_RE = re.compile(r"<custom_token_(\d+)>")
VALID_RESREF_RE = re.compile(r"^[a-z0-9_]{1,16}$")

SR_SNAC = 24000
SR_OUT = 48000


def find_snac_onnx(explicit: str | None = None) -> Path:
    if explicit:
        p = Path(explicit)
        if p.is_file():
            return p
        raise FileNotFoundError(f"SNAC ONNX model not found at {p}")
    hf_home = Path(os.environ.get("HF_HOME", Path.home() / ".cache" / "huggingface"))
    snac_root = hf_home / "hub" / "models--onnx-community--snac_24khz-ONNX"
    if snac_root.is_dir():
        candidates = sorted(snac_root.rglob("decoder_model.onnx"))
        if candidates:
            return candidates[-1]
    try:
        from huggingface_hub import hf_hub_download  # type: ignore

        downloaded = hf_hub_download(
            repo_id="onnx-community/snac_24khz-ONNX",
            filename="onnx/decoder_model.onnx",
        )
        return Path(downloaded)
    except Exception as exc:
        raise FileNotFoundError(
            "Could not find or download onnx-community/snac_24khz-ONNX (onnx/decoder_model.onnx)"
        ) from exc


def find_ffmpeg() -> str | None:
    hit = shutil.which("ffmpeg")
    if hit:
        return hit
    winget_glob = Path.home() / "AppData" / "Local" / "Microsoft" / "WinGet" / "Packages"
    if winget_glob.is_dir():
        for exe in winget_glob.rglob("ffmpeg.exe"):
            return str(exe)
    return None


def build_orpheus_prompt(voice: str, directed_text: str) -> str:
    return (
        f"<custom_token_3><|begin_of_text|>{voice}: {directed_text}"
        f"<|eot_id|><custom_token_4><custom_token_5><custom_token_1>"
    )


def ollama_generate_tokens(
    prompt: str,
    model: str,
    ollama_url: str,
    temperature: float,
    top_p: float,
    repeat_penalty: float,
    seed: int,
    num_predict: int,
) -> list[int]:
    payload = {
        "model": model,
        "prompt": prompt,
        "raw": True,
        "stream": False,
        "options": {
            "temperature": float(temperature),
            "top_p": float(top_p),
            "repeat_penalty": float(repeat_penalty),
            "seed": int(seed),
            "num_predict": int(num_predict),
            "stop": ["<custom_token_2>", "<|eot_id|>"],
        },
    }
    data = json.dumps(payload).encode("utf-8")
    req = urllib.request.Request(
        ollama_url,
        data=data,
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    try:
        with urllib.request.urlopen(req, timeout=180) as resp:
            body = json.loads(resp.read().decode("utf-8"))
    except urllib.error.URLError as exc:
        raise RuntimeError(f"Ollama request failed ({ollama_url}): {exc}") from exc

    raw_text = body.get("response", "")
    return [int(m.group(1)) for m in TOKEN_RE.finditer(raw_text)]


def deinterleave_snac(tokens: list[int]) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Exact 7-token Orpheus -> 3-level SNAC code de-interleaving."""
    # Filter out Orpheus control tokens (< 10) before 7-token frame grouping so a stray
    # control token cannot misalign every subsequent SNAC frame.
    audio_tokens = [t for t in tokens if t >= 10]
    l0: list[int] = []
    l1: list[int] = []
    l2: list[int] = []
    usable = (len(audio_tokens) // 7) * 7
    for idx in range(0, usable, 7):
        g = audio_tokens[idx : idx + 7]
        c0 = g[0] - 10
        c1a = g[1] - 10 - 4096
        c2a = g[2] - 10 - 2 * 4096
        c2b = g[3] - 10 - 3 * 4096
        c1b = g[4] - 10 - 4 * 4096
        c2c = g[5] - 10 - 5 * 4096
        c2d = g[6] - 10 - 6 * 4096
        vals = (c0, c1a, c1b, c2a, c2b, c2c, c2d)
        if all(0 <= v < 4096 for v in vals):
            l0.append(c0)
            l1.extend((c1a, c1b))
            l2.extend((c2a, c2b, c2c, c2d))
    if not l0:
        raise ValueError(f"No valid 7-token SNAC frames decoded (raw token count={len(tokens)})")
    return (
        np.asarray(l0, dtype=np.int64)[None, :],
        np.asarray(l1, dtype=np.int64)[None, :],
        np.asarray(l2, dtype=np.int64)[None, :],
    )


def trim_silence(audio: np.ndarray, sr: int, thresh_db: float = -44.0, pad_ms: float = 55.0) -> np.ndarray:
    if audio.size == 0:
        return audio
    win = max(1, int(sr * 0.02))
    env = np.sqrt(np.convolve(audio * audio, np.ones(win) / win, mode="same") + 1e-12)
    peak = float(np.max(env))
    if peak < 1e-6:
        return audio
    thresh = peak * (10.0 ** (thresh_db / 20.0))
    active = np.flatnonzero(env >= thresh)
    if active.size == 0:
        return audio
    pad = int(sr * (pad_ms / 1000.0))
    start = max(0, int(active[0]) - pad)
    end = min(audio.size, int(active[-1]) + pad)
    return audio[start:end].copy()


def butter_filter(x: np.ndarray, sr: int, btype: str, cutoff: float | tuple[float, float], order: int = 3) -> np.ndarray:
    from scipy import signal

    nyq = 0.5 * sr
    if isinstance(cutoff, tuple):
        wn = (max(20.0, cutoff[0]) / nyq, min(nyq * 0.96, cutoff[1]) / nyq)
    else:
        wn = max(20.0, min(nyq * 0.96, cutoff)) / nyq
    sos = signal.butter(order, wn, btype=btype, output="sos")
    return signal.sosfiltfilt(sos, x).astype(np.float32)


def add_early_reflections(x: np.ndarray, sr: int, taps: list[tuple[float, float]]) -> np.ndarray:
    y = x.astype(np.float64).copy()
    for delay_ms, gain in taps:
        d = int(round(sr * (delay_ms / 1000.0)))
        if 0 < d < y.size:
            y[d:] += x[:-d] * gain
    return y.astype(np.float32)


def holonet_chime(sr: int) -> np.ndarray:
    """Clean, subtle 3-note HoloNet broadcast signature chime (-21 dBFS)."""
    notes = [(659.25, 0.085), (880.0, 0.085), (1174.66, 0.145)]
    parts: list[np.ndarray] = []
    for freq, dur in notes:
        n = int(sr * dur)
        t = np.arange(n, dtype=np.float64) / sr
        tone = 0.75 * np.sin(2.0 * math.pi * freq * t) + 0.25 * np.sin(2.0 * math.pi * (freq * 2.0) * t)
        env = np.exp(-t * 11.0) * np.minimum(1.0, t / 0.008)
        parts.append((tone * env * 0.085).astype(np.float32))
    gap = np.zeros(int(sr * 0.09), dtype=np.float32)
    return np.concatenate(parts + [gap])


def apply_dsp(audio_24k: np.ndarray, preset: str, add_chime: bool = False, pitch_ratio: float = 1.0) -> np.ndarray:
    """Resamples 24 kHz -> 48 kHz and applies tasteful zero-robotic character acoustics."""
    from scipy import signal

    x = signal.resample_poly(audio_24k.astype(np.float64), 2, 1).astype(np.float32)
    sr = SR_OUT
    # Never naive-resample pitch-shift: preserve 100% natural human vocal formants & cadence.
    _ = pitch_ratio

    if preset == "holonet_anchor":
        x = butter_filter(x, sr, "bandpass", (95.0, 9500.0), order=3)
        # Subtle broadcast clarity shelf around 2.2 kHz
        presence = butter_filter(x, sr, "bandpass", (1700.0, 3400.0), order=2)
        x = x + 0.16 * presence
        x = np.tanh(x * 1.08) / math.tanh(1.08)
    elif preset == "bazaar_merchant":
        x = butter_filter(x, sr, "highpass", 82.0, order=3)
        x = add_early_reflections(x, sr, [(13.5, 0.055), (27.0, 0.032), (44.0, 0.018)])
    elif preset == "street_kid":
        x = butter_filter(x, sr, "highpass", 95.0, order=3)
        presence = butter_filter(x, sr, "bandpass", (1900.0, 4200.0), order=2)
        x = x + 0.10 * presence
    elif preset == "ring_announcer":
        x = butter_filter(x, sr, "bandpass", (95.0, 7200.0), order=3)
        presence = butter_filter(x, sr, "bandpass", (1400.0, 3200.0), order=2)
        x = x + 0.22 * presence
        x = add_early_reflections(x, sr, [(22.0, 0.085), (48.0, 0.055), (86.0, 0.030)])
        x = np.tanh(x * 1.18) / math.tanh(1.18)
    elif preset == "pit_fighter":
        x = butter_filter(x, sr, "highpass", 75.0, order=3)
        warmth = butter_filter(x, sr, "bandpass", (120.0, 260.0), order=2)
        x = x + 0.14 * warmth
        x = np.tanh(x * 1.14) / math.tanh(1.14)
    elif preset == "comlink":
        x = butter_filter(x, sr, "bandpass", (320.0, 3800.0), order=3)
        presence = butter_filter(x, sr, "bandpass", (1800.0, 2800.0), order=2)
        x = x + 0.25 * presence
        x = np.tanh(x * 1.30) / math.tanh(1.30)
    elif preset == "helmet":
        x = butter_filter(x, sr, "bandpass", (240.0, 4800.0), order=3)
        presence = butter_filter(x, sr, "bandpass", (1400.0, 2900.0), order=2)
        x = x + 0.16 * presence
        x = add_early_reflections(x, sr, [(6.5, 0.08), (13.0, 0.04)])
        x = np.tanh(x * 1.15) / math.tanh(1.15)
    elif preset == "force_echo":
        x = butter_filter(x, sr, "highpass", 75.0, order=3)
        air = butter_filter(x, sr, "bandpass", (2400.0, 7200.0), order=2)
        x = x + 0.12 * air
        x = add_early_reflections(
            x,
            sr,
            [(34.0, 0.14), (72.0, 0.10), (128.0, 0.065), (195.0, 0.040)],
        )
    elif preset == "sith_echo":
        x = butter_filter(x, sr, "highpass", 65.0, order=3)
        warmth = butter_filter(x, sr, "bandpass", (90.0, 230.0), order=2)
        x = x + 0.18 * warmth
        x = add_early_reflections(
            x,
            sr,
            [(26.0, 0.13), (58.0, 0.095), (105.0, 0.060), (168.0, 0.035)],
        )
    elif preset == "emperor":
        x = butter_filter(x, sr, "highpass", 60.0, order=3)
        gravitas = butter_filter(x, sr, "bandpass", (85.0, 210.0), order=2)
        clarity = butter_filter(x, sr, "bandpass", (2100.0, 4600.0), order=2)
        x = x + 0.22 * gravitas + 0.10 * clarity
        x = add_early_reflections(
            x,
            sr,
            [(29.0, 0.15), (64.0, 0.115), (118.0, 0.075), (188.0, 0.048), (275.0, 0.028)],
        )
        x = np.tanh(x * 1.06) / math.tanh(1.06)
    elif preset == "holonet":
        x = butter_filter(x, sr, "bandpass", (95.0, 9500.0), order=3)
        presence = butter_filter(x, sr, "bandpass", (1700.0, 3400.0), order=2)
        x = x + 0.16 * presence
        x = np.tanh(x * 1.08) / math.tanh(1.08)
    elif preset == "bridge_deck":
        # Intimate Rendili armored warship bridge deck acoustics (warm, clear, zero radio fuzz).
        x = butter_filter(x, sr, "highpass", 78.0, order=3)
        presence = butter_filter(x, sr, "bandpass", (1900.0, 4200.0), order=2)
        x = x + 0.08 * presence
        x = add_early_reflections(x, sr, [(11.0, 0.065), (23.5, 0.038), (41.0, 0.020)])
    elif preset == "bridge_veteran":
        # Deep, commanding warship bridge veteran (chest warmth + armored deck reflections, zero pitch-shift).
        x = butter_filter(x, sr, "highpass", 68.0, order=3)
        chest = butter_filter(x, sr, "bandpass", (95.0, 235.0), order=2)
        presence = butter_filter(x, sr, "bandpass", (1750.0, 3900.0), order=2)
        x = x + 0.16 * chest + 0.10 * presence
        x = add_early_reflections(x, sr, [(11.0, 0.065), (23.5, 0.038), (41.0, 0.020)])
        x = np.tanh(x * 1.10) / math.tanh(1.10)
    elif preset == "holocomm_relay":
        # Encrypted Star Wars orbital holocomm relay (clean midband clarity + subtle carrier shimmer).
        x = butter_filter(x, sr, "bandpass", (210.0, 5600.0), order=3)
        presence = butter_filter(x, sr, "bandpass", (1500.0, 3100.0), order=2)
        x = x + 0.18 * presence
        x = add_early_reflections(x, sr, [(14.0, 0.06), (29.0, 0.03)])
        x = np.tanh(x * 1.12) / math.tanh(1.12)
        t_hum = np.arange(x.size, dtype=np.float32) / float(sr)
        x = x + 0.0045 * np.sin(2.0 * math.pi * 176.0 * t_hum)
    elif preset == "cockpit_comm":
        # Starfighter cockpit oxygen-mask comm (tight band, urgent close-mic presence & soft clip).
        x = butter_filter(x, sr, "bandpass", (310.0, 3900.0), order=3)
        presence = butter_filter(x, sr, "bandpass", (1650.0, 2900.0), order=2)
        x = x + 0.24 * presence
        x = add_early_reflections(x, sr, [(5.5, 0.075), (11.5, 0.038)])
        x = np.tanh(x * 1.28) / math.tanh(1.28)
    elif preset == "mando_helmet":
        # Beskar Mandalorian T-visor battle-helmet resonance (chest grit + armored chamber + edge).
        x = butter_filter(x, sr, "bandpass", (185.0, 4400.0), order=3)
        grit = butter_filter(x, sr, "bandpass", (180.0, 420.0), order=2)
        edge = butter_filter(x, sr, "bandpass", (1400.0, 2900.0), order=2)
        x = x + 0.20 * grit + 0.22 * edge
        x = add_early_reflections(x, sr, [(6.0, 0.11), (12.5, 0.055), (21.0, 0.025)])
        x = np.tanh(x * 1.26) / math.tanh(1.26)
    elif preset == "fleet_radio":
        # Ship-to-ship fleet emergency radio channel (crisp comms band + gentle broadcast drive).
        x = butter_filter(x, sr, "bandpass", (340.0, 3550.0), order=3)
        presence = butter_filter(x, sr, "bandpass", (1750.0, 2750.0), order=2)
        x = x + 0.22 * presence
        x = np.tanh(x * 1.24) / math.tanh(1.24)
    else:  # clean_studio
        x = butter_filter(x, sr, "highpass", 80.0, order=3)

    # Normalize speech RMS to -17.5 dBFS (computed on active speech samples > -40 dB)
    active = np.abs(x) > (np.max(np.abs(x)) * 0.03 + 1e-6)
    rms = float(np.sqrt(np.mean(x[active] ** 2))) if np.any(active) else float(np.sqrt(np.mean(x ** 2)) + 1e-9)
    target_rms = 10.0 ** (-17.5 / 20.0)
    if rms > 1e-6:
        x = x * (target_rms / rms)

    if add_chime and preset in ("holonet_anchor", "holonet"):
        x = np.concatenate([holonet_chime(sr), x])

    # Soft ceiling limiter at -1.5 dBFS (0.84)
    ceiling = 0.84
    peak = float(np.max(np.abs(x))) if x.size else 0.0
    if peak > ceiling:
        x = x * (ceiling / peak)

    # Click-free 8 ms fades
    fade_n = min(int(sr * 0.008), x.size // 4)
    if fade_n > 1:
        ramp = 0.5 * (1.0 - np.cos(np.linspace(0.0, math.pi, fade_n, dtype=np.float32)))
        x[:fade_n] *= ramp
        x[-fade_n:] *= ramp[::-1]

    return x.astype(np.float32)


def write_wav_pcm16(path: Path, samples: np.ndarray, sr: int = SR_OUT) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    pcm = np.clip(np.round(samples * 32767.0), -32768, 32767).astype(np.int16)
    with wave.open(str(path), "wb") as wf:
        wf.setnchannels(1)
        wf.setsampwidth(2)
        wf.setframerate(sr)
        wf.writeframes(pcm.tobytes())


def generate_lip_v1(samples: np.ndarray, sr: int, out_path: Path) -> int:
    """
    Acoustic-formant KOTOR II binary `LIP V1.0` generator.
    Maps 3-band spectral energy (120-680 Hz, 680-2300 Hz, 2300-6800 Hz) to Odyssey visemes 0..15,
    enforcing `keys[0].time == 0.0`, strictly monotonic timestamps, and `keys[-1] == (duration, 0)`.
    """
    duration = float(samples.size) / float(sr)
    if duration <= 0.02:
        duration = max(duration, 0.05)
        keys = [(0.0, 0), (duration, 0)]
    else:
        hop = int(sr * 0.032)  # ~31.25 Hz keyframes (smooth Odyssey facial blend)
        win = int(sr * 0.048)
        b_lo = butter_filter(samples, sr, "bandpass", (120.0, 680.0), order=2)
        b_mid = butter_filter(samples, sr, "bandpass", (680.0, 2300.0), order=2)
        b_hi = butter_filter(samples, sr, "bandpass", (2300.0, 6800.0), order=2)

        peak_rms = float(np.sqrt(np.mean(samples * samples)) + 1e-6)
        silence_gate = peak_rms * 0.16

        raw_keys: list[tuple[float, int]] = [(0.0, 0)]
        prev_shape = 0
        pos = hop
        while pos + win < samples.size:
            t = float(pos) / float(sr)
            seg = samples[pos : pos + win]
            e_tot = float(np.sqrt(np.mean(seg * seg)))
            if e_tot < silence_gate:
                shape = 0
            else:
                e_lo = float(np.sqrt(np.mean(b_lo[pos : pos + win] ** 2))) + 1e-9
                e_mid = float(np.sqrt(np.mean(b_mid[pos : pos + win] ** 2))) + 1e-9
                e_hi = float(np.sqrt(np.mean(b_hi[pos : pos + win] ** 2))) + 1e-9
                s = e_lo + e_mid + e_hi
                r_lo, r_mid, r_hi = e_lo / s, e_mid / s, e_hi / s
                loud = e_tot / (peak_rms + 1e-9)
                if r_hi > 0.36:
                    shape = 11 if r_hi > 0.48 else 10  # s/z vs f/v
                elif r_mid > 0.44:
                    shape = 1 if loud > 1.05 else 2  # eh / ih wide vowel
                elif r_lo > 0.56:
                    shape = 4 if loud > 1.15 else 5  # oh / oo rounded vowel
                elif r_lo > 0.42 and r_mid > 0.28:
                    shape = 3 if loud > 1.1 else 7  # ah open vs l/n
                elif loud > 0.85:
                    shape = 13  # t/d/n consonant
                else:
                    shape = 8  # m/b/p bilabial
            if shape != prev_shape and t > raw_keys[-1][0] + 1e-4 and t < duration - 0.02:
                raw_keys.append((t, shape))
                prev_shape = shape
            pos += hop

        if raw_keys[-1][0] < duration - 1e-4:
            raw_keys.append((duration, 0))
        else:
            raw_keys[-1] = (duration, 0)
        keys = raw_keys

    # Strict invariant verification before writing binary LIP V1.0 (not stripped by python -O).
    if keys[0][0] != 0.0 or keys[0][1] != 0:
        raise ValueError(f"Invalid initial LIP keyframe: {keys[0]!r}")
    if keys[-1][1] != 0 or abs(keys[-1][0] - duration) > 1e-4:
        raise ValueError(f"Final LIP keyframe {keys[-1]!r} disagrees with duration {duration}")
    for i in range(1, len(keys)):
        if not (keys[i][0] > keys[i - 1][0]):
            raise ValueError(f"Non-monotonic LIP timestamp at {i}: {keys[i - 1][0]} -> {keys[i][0]}")

    out_path.parent.mkdir(parents=True, exist_ok=True)
    with open(out_path, "wb") as f:
        f.write(b"LIP V1.0")
        f.write(struct.pack("<fI", duration, len(keys)))
        for t, shape in keys:
            f.write(struct.pack("<fB", float(t), int(shape) & 0x0F))
    return len(keys)


def build_audition_reel(wav_paths: list[Path], out_mp3: Path) -> bool:
    ffmpeg = find_ffmpeg()
    if not ffmpeg or not wav_paths:
        return False
    gap = np.zeros(int(SR_OUT * 0.55), dtype=np.float32)
    chunks: list[np.ndarray] = []
    for p in wav_paths:
        if not p.is_file():
            continue
        with wave.open(str(p), "rb") as wf:
            raw = np.frombuffer(wf.readframes(wf.getnframes()), dtype=np.int16).astype(np.float32) / 32767.0
        chunks.append(raw)
        chunks.append(gap)
    if not chunks:
        return False
    reel_wav = out_mp3.with_suffix(".tmp.wav")
    write_wav_pcm16(reel_wav, np.concatenate(chunks), SR_OUT)
    out_mp3.parent.mkdir(parents=True, exist_ok=True)
    res = subprocess.run(
        [ffmpeg, "-y", "-i", str(reel_wav), "-ac", "1", "-ar", "24000", "-b:a", "64k", str(out_mp3)],
        capture_output=True,
        text=True,
    )
    reel_wav.unlink(missing_ok=True)
    return res.returncode == 0


def write_voice_script_doc(manifest: dict[str, Any], out_md: Path) -> None:
    lines = [
        "# Project Redemption — Original NPC Voice Acting Script & Drop-In Replacement Table",
        "",
        "All original NPC dialogue lines below can be replaced at any time by dropping a **48 kHz mono 16-bit PCM `.wav`**",
        "(plus optional `.lip`) with the matching 16-character Odyssey ResRef into `pack/override/` — zero engine rebuild required.",
        "",
        "Canonical KOTOR II companions and story characters always retain their authentic read-only retail voice files.",
        "",
        "| ResRef (`<= 16` chars) | Character | Voice / DSP | Subtitle Text |",
        "| :--- | :--- | :--- | :--- |",
    ]
    for item in manifest["lines"]:
        sub = item["subtitle"].replace("|", "\\|")
        lines.append(
            f"| `{item['resref']}` | {item['character']} | `{item['voice']}` / `{item['dsp']}` | {sub} |"
        )
    out_md.parent.mkdir(parents=True, exist_ok=True)
    out_md.write_text("\n".join(lines) + "\n", encoding="utf-8")


def synthesize_line(
    sess: ort.InferenceSession,
    item: dict[str, Any],
    model: str,
    ollama_url: str,
    takes: int,
    seed_offset: int,
) -> tuple[np.ndarray, float, int]:
    resref = item["resref"]
    if not VALID_RESREF_RE.match(resref):
        raise ValueError(f"Invalid Odyssey ResRef {resref!r}: must match ^[a-z0-9_]{{1,16}}$")

    voice = item["voice"]
    directed = item.get("directed", item["subtitle"])
    temp = float(item.get("temperature", 0.62))
    top_p = float(item.get("top_p", 0.92))
    repeat_penalty = float(item.get("repeat_penalty", 1.12))
    base_seed = int(item.get("seed", 1000)) + seed_offset

    words = max(2, len(re.findall(r"[A-Za-z0-9']+", item["subtitle"])))
    expected_s = max(1.0, words / 2.6)
    min_s = max(0.55, expected_s * 0.45)
    max_s = max(3.5, expected_s * 2.15 + 1.8)
    num_predict = int(min(1800, max(420, words * 48 + 180)))
    prompt = build_orpheus_prompt(voice, directed)

    best_audio: np.ndarray | None = None
    best_score = 1e9
    best_seed = base_seed
    last_err: Exception | None = None

    for t_idx in range(max(1, takes)):
        seed = base_seed + t_idx * 37
        try:
            tokens = ollama_generate_tokens(
                prompt, model, ollama_url, temp, top_p, repeat_penalty, seed, num_predict
            )
            l0, l1, l2 = deinterleave_snac(tokens)
            out = sess.run(
                None,
                {"audio_codes.0": l0, "audio_codes.1": l1, "audio_codes.2": l2},
            )[0]
            raw = np.asarray(out, dtype=np.float32).reshape(-1)
            trimmed = trim_silence(raw, SR_SNAC)
            dur = float(trimmed.size) / float(SR_SNAC)
            rms = float(np.sqrt(np.mean(trimmed * trimmed)) + 1e-9)
            if rms < 0.004 or dur < 0.35:
                raise ValueError(f"take {t_idx} too quiet/short ({dur:.2f}s, rms={rms:.4f})")

            # Score prefers clean duration near natural speech cadence & penalizes runaway tails.
            penalty = 0.0
            if dur < min_s:
                penalty += (min_s - dur) * 4.0
            if dur > max_s:
                penalty += (dur - max_s) * 5.0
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

    processed = apply_dsp(
        best_audio,
        item.get("dsp", "clean_studio"),
        bool(item.get("chime", False)),
        float(item.get("pitch_ratio", 1.0)),
    )
    return processed, float(processed.size) / float(SR_OUT), best_seed


def main() -> int:
    ap = argparse.ArgumentParser(description="Project Redemption Local AI Voice Factory")
    ap.add_argument("manifest", type=Path, help="Voice manifest JSON path")
    ap.add_argument("--out-dir", type=Path, required=True, help="Output directory for <resref>.wav and <resref>.lip")
    ap.add_argument("--reel", type=Path, help="Optional compact 64kbps MP3 audition reel path")
    ap.add_argument("--script-doc", type=Path, help="Optional VOICE_ACTING_SCRIPT.md output path")
    ap.add_argument("--model", default=ORPHEUS_MODEL_DEFAULT)
    ap.add_argument("--ollama-url", default=OLLAMA_URL_DEFAULT)
    ap.add_argument("--snac-onnx", default=None)
    ap.add_argument("--takes", type=int, default=1, help="Candidate takes per line (default 1)")
    ap.add_argument("--seed-offset", type=int, default=0, help="Shift seeds when re-rolling lines")
    ap.add_argument("--only", nargs="*", help="Only synthesize these specific ResRefs")
    ap.add_argument("--skip-existing", action="store_true", help="Skip lines whose .wav and .lip already exist")
    args = ap.parse_args()

    import onnxruntime as ort

    manifest = json.loads(args.manifest.read_text(encoding="utf-8"))
    snac_path = find_snac_onnx(args.snac_onnx)
    # SNAC 24kHz decoder runs ultra-fast (~40ms/line) on CPU and avoids DirectML dynamic shape overhead.
    sess = ort.InferenceSession(str(snac_path), providers=["CPUExecutionProvider"])
    print(f"voice_factory: SNAC ONNX loaded from {snac_path.name} | Ollama model={args.model}")

    only_set = set(args.only) if args.only else None
    all_wavs: list[Path] = []
    t0 = time.time()

    for idx, item in enumerate(manifest["lines"], 1):
        resref = item["resref"]
        if not VALID_RESREF_RE.match(resref):
            raise SystemExit(f"ERROR: invalid Odyssey ResRef {resref!r} (>16 chars or bad chars)")
        wav_path = args.out_dir / f"{resref}.wav"
        lip_path = args.out_dir / f"{resref}.lip"
        all_wavs.append(wav_path)

        if only_set is not None and resref not in only_set:
            continue
        if args.skip_existing and wav_path.is_file() and lip_path.is_file():
            print(f"[{idx:02d}/{len(manifest['lines']):02d}] {resref:<16} (cached)")
            continue

        line_t0 = time.time()
        audio, dur, used_seed = synthesize_line(
            sess, item, args.model, args.ollama_url, args.takes, args.seed_offset
        )
        write_wav_pcm16(wav_path, audio, SR_OUT)
        n_keys = generate_lip_v1(audio, SR_OUT, lip_path)
        rms_db = 20.0 * math.log10(float(np.sqrt(np.mean(audio * audio)) + 1e-9))
        peak_db = 20.0 * math.log10(float(np.max(np.abs(audio)) + 1e-9))
        elapsed = time.time() - line_t0
        print(
            f"[{idx:02d}/{len(manifest['lines']):02d}] {resref:<16} {dur:4.2f}s "
            f"(rms={rms_db:5.1f}dB peak={peak_db:5.1f}dB lip={n_keys:3d}k seed={used_seed} {elapsed:.1f}s)"
        )

    if args.script_doc:
        write_voice_script_doc(manifest, args.script_doc)
        print(f"voice_factory: wrote {args.script_doc}")

    if args.reel:
        ok = build_audition_reel(all_wavs, args.reel)
        if ok:
            kb = args.reel.stat().st_size / 1024.0
            print(f"voice_factory: audition reel -> {args.reel} ({kb:.1f} KB)")
        else:
            print("voice_factory: warning: could not build MP3 audition reel (ffmpeg missing or no wavs)")

    print(f"voice_factory: done in {time.time() - t0:.1f}s")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
