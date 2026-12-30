#!/usr/bin/env python3
"""
Project Redemption — HK-47 Assassin-Droid Space Combat & Boarding Voice Synthesizer

Builds cleanly on top of `voice_factory.py` (Orpheus-3B via Ollama + SNAC 24 kHz ONNX + LIP V1.0)
without modifying `voice_factory.py`, adding a dedicated metallic assassin-droid vocabulator DSP
chain (brushed-durasteel head-cavity comb resonance, subtle dual-tone ring modulation, metallic
grille presence EQ, soft transistor drive, -17.5 dBFS active speech RMS, -1.5 dBFS peak ceiling,
8 ms cosine fades).

Usage:
  python tools/voice_factory/generate_hk47_space.py
  python tools/voice_factory/generate_hk47_space.py --takes 2 --only hk47_turret_01
"""

from __future__ import annotations

import argparse
import json
import math
import re
import sys
import time
from pathlib import Path
from typing import Any

import numpy as np

# Import Project Redemption's untouched voice_factory primitives.
FACTORY_DIR = Path(__file__).resolve().parent
if str(FACTORY_DIR) not in sys.path:
    sys.path.insert(0, str(FACTORY_DIR))

import voice_factory as vf  # noqa: E402

REPO_ROOT = FACTORY_DIR.parent.parent
DEFAULT_MANIFEST = FACTORY_DIR / "hk47_space_cast.json"
DEFAULT_OUT_DIR = REPO_ROOT / "assets" / "voices" / "hk47"


def apply_hk47_droid_dsp(audio_24k: np.ndarray, preset: str = "hk47_intercom") -> np.ndarray:
    """
    Resamples 24 kHz SNAC audio to 48 kHz and applies a crisp, 100%-intelligible Star Wars
    assassin-droid vocabulator DSP chain:
      - Band-limiting to internal vocabulator speaker range (intercom vs close-presence boarding)
      - Short-delay metallic chassis cavity comb filter (IIR + 3-tap FIR grille reflections)
      - Subtle 11.5% parallel dual-tone ring modulation (62 Hz + 124 Hz) for electronic edge
      - Vocabulator presence boost (1.4-3.4 kHz) so diction cuts over combat audio
      - Soft transistor saturation, -17.5 dBFS active-speech RMS, -1.5 dBFS ceiling, 8 ms fades
    """
    from scipy import signal

    x = signal.resample_poly(audio_24k.astype(np.float64), 2, 1).astype(np.float32)
    sr = vf.SR_OUT

    if preset == "hk47_intercom":
        x = vf.butter_filter(x, sr, "bandpass", (235.0, 5000.0), order=3)
    else:  # hk47_boarding
        x = vf.butter_filter(x, sr, "bandpass", (185.0, 6600.0), order=3)

    # Metallic vocabulator head-cavity IIR comb (~425 Hz harmonic spacing, 2.35 ms delay)
    d_iir = int(round(sr * 0.00235))
    b_iir = np.array([1.0], dtype=np.float64)
    a_iir = np.zeros(d_iir + 1, dtype=np.float64)
    a_iir[0] = 1.0
    a_iir[d_iir] = -0.28
    comb = signal.lfilter(b_iir, a_iir, x.astype(np.float64)).astype(np.float32)

    # Short metallic speaker-grille FIR reflections
    comb = vf.add_early_reflections(
        comb,
        sr,
        [(1.70, 0.28), (3.00, -0.21), (4.60, 0.15)],
    )
    x = (0.30 * x + 0.70 * comb).astype(np.float32)

    # Subtle electronic vocabulator ring modulation (14.5% wet midband sidebands)
    t = np.arange(x.size, dtype=np.float32) / float(sr)
    carrier = (
        0.65 * np.sin(2.0 * math.pi * 56.0 * t)
        + 0.35 * np.sin(2.0 * math.pi * 112.0 * t)
    ).astype(np.float32)
    mod_band = vf.butter_filter(x, sr, "bandpass", (380.0, 3600.0), order=2)
    x = (x + 0.145 * (mod_band * carrier)).astype(np.float32)

    # Vocabulator presence & acoustic space
    presence = vf.butter_filter(x, sr, "bandpass", (1400.0, 3400.0), order=2)
    if preset == "hk47_intercom":
        x = x + 0.28 * presence
        x = vf.add_early_reflections(x, sr, [(7.2, 0.065), (14.5, 0.032)])
        drive = 1.32
    else:
        x = x + 0.22 * presence
        x = vf.add_early_reflections(x, sr, [(14.0, 0.070), (29.5, 0.042), (48.0, 0.022)])
        drive = 1.22

    # Soft transistor drive
    x = (np.tanh(x * drive) / math.tanh(drive)).astype(np.float32)

    # Active-speech RMS normalization to -17.5 dBFS
    peak_raw = float(np.max(np.abs(x))) if x.size else 0.0
    active = np.abs(x) > (peak_raw * 0.03 + 1e-6)
    rms = (
        float(np.sqrt(np.mean(x[active] ** 2)))
        if np.any(active)
        else float(np.sqrt(np.mean(x ** 2)) + 1e-9)
    )
    target_rms = 10.0 ** (-17.5 / 20.0)
    if rms > 1e-6:
        x = x * (target_rms / rms)

    # True-peak ceiling at -1.5 dBFS (0.84)
    ceiling = 0.84
    peak = float(np.max(np.abs(x))) if x.size else 0.0
    if peak > ceiling:
        x = x * (ceiling / peak)

    # Click-free 8 ms raised-cosine fades
    fade_n = min(int(sr * 0.008), x.size // 4)
    if fade_n > 1:
        ramp = 0.5 * (1.0 - np.cos(np.linspace(0.0, math.pi, fade_n, dtype=np.float32)))
        x[:fade_n] *= ramp
        x[-fade_n:] *= ramp[::-1]

    return x.astype(np.float32)


def synthesize_hk47_line(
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

    voice = item.get("voice", "leo")
    directed = item.get("directed", item["subtitle"])
    temp = float(item.get("temperature", 0.55))
    top_p = float(item.get("top_p", 0.90))
    repeat_penalty = float(item.get("repeat_penalty", 1.12))
    base_seed = int(item.get("seed", 8400)) + seed_offset

    words = max(3, len(re.findall(r"[A-Za-z0-9']+", item["subtitle"])))
    expected_s = max(1.4, words / 2.65)
    min_s = max(0.90, expected_s * 0.50)
    max_s = max(4.2, expected_s * 1.95 + 1.4)
    num_predict = int(min(1800, max(500, words * 52 + 200)))
    prompt = vf.build_orpheus_prompt(voice, directed)

    best_audio: np.ndarray | None = None
    best_score = 1e9
    best_seed = base_seed
    last_err: Exception | None = None

    for t_idx in range(max(1, takes)):
        seed = base_seed + t_idx * 41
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
            trimmed = vf.trim_silence(raw, vf.SR_SNAC, thresh_db=-44.0, pad_ms=50.0)
            dur = float(trimmed.size) / float(vf.SR_SNAC)
            rms = float(np.sqrt(np.mean(trimmed * trimmed)) + 1e-9)
            if rms < 0.005 or dur < 0.65:
                raise ValueError(f"take {t_idx} too quiet/short ({dur:.2f}s, rms={rms:.4f})")

            # Guard against long trailing gibberish or clipped cutoffs
            penalty = 0.0
            if dur < min_s:
                penalty += (min_s - dur) * 5.0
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

    processed = apply_hk47_droid_dsp(best_audio, item.get("dsp", "hk47_intercom"))
    return processed, float(processed.size) / float(vf.SR_OUT), best_seed


def main() -> int:
    ap = argparse.ArgumentParser(description="Project Redemption HK-47 AI Droid Voice Synthesizer")
    ap.add_argument("--manifest", type=Path, default=DEFAULT_MANIFEST)
    ap.add_argument("--out-dir", type=Path, default=DEFAULT_OUT_DIR)
    ap.add_argument("--reel", type=Path, default=None, help="Optional compact MP3 audition reel")
    ap.add_argument("--model", default=vf.ORPHEUS_MODEL_DEFAULT)
    ap.add_argument("--ollama-url", default=vf.OLLAMA_URL_DEFAULT)
    ap.add_argument("--snac-onnx", default=None)
    ap.add_argument("--takes", type=int, default=2, help="Candidate takes per line (default 2)")
    ap.add_argument("--seed-offset", type=int, default=0)
    ap.add_argument("--only", nargs="*", help="Synthesize only these specific ResRefs")
    ap.add_argument("--skip-existing", action="store_true")
    args = ap.parse_args()

    import onnxruntime as ort

    manifest = json.loads(args.manifest.read_text(encoding="utf-8"))
    snac_path = vf.find_snac_onnx(args.snac_onnx)
    sess = ort.InferenceSession(str(snac_path), providers=["CPUExecutionProvider"])
    print(
        f"hk47_voice_synth: SNAC={snac_path.name} | Ollama={args.model} | "
        f"lines={len(manifest['lines'])} | takes={args.takes}"
    )

    only_set = set(args.only) if args.only else None
    all_wavs: list[Path] = []
    t0 = time.time()

    for idx, item in enumerate(manifest["lines"], 1):
        resref = item["resref"]
        wav_path = args.out_dir / f"{resref}.wav"
        lip_path = args.out_dir / f"{resref}.lip"
        all_wavs.append(wav_path)

        if only_set is not None and resref not in only_set:
            continue
        if args.skip_existing and wav_path.is_file() and lip_path.is_file():
            print(f"[{idx:02d}/{len(manifest['lines']):02d}] {resref:<16} (cached)")
            continue

        line_t0 = time.time()
        audio, dur, used_seed = synthesize_hk47_line(
            sess, item, args.model, args.ollama_url, args.takes, args.seed_offset
        )
        vf.write_wav_pcm16(wav_path, audio, vf.SR_OUT)
        n_keys = vf.generate_lip_v1(audio, vf.SR_OUT, lip_path)

        active = np.abs(audio) > (float(np.max(np.abs(audio))) * 0.03 + 1e-6)
        act_rms = float(np.sqrt(np.mean(audio[active] ** 2)) + 1e-9)
        act_rms_db = 20.0 * math.log10(act_rms)
        peak_db = 20.0 * math.log10(float(np.max(np.abs(audio)) + 1e-9))
        elapsed = time.time() - line_t0
        print(
            f"[{idx:02d}/{len(manifest['lines']):02d}] {resref:<16} ({item['cue']:<19}) "
            f"{dur:4.2f}s | active_rms={act_rms_db:5.1f}dB peak={peak_db:5.1f}dB "
            f"lip={n_keys:3d}k seed={used_seed} ({elapsed:.1f}s)"
        )

    if args.reel:
        ok = vf.build_audition_reel(all_wavs, args.reel)
        if ok:
            print(f"hk47_voice_synth: audition reel -> {args.reel} ({args.reel.stat().st_size / 1024:.1f} KB)")

    print(f"hk47_voice_synth: completed in {time.time() - t0:.1f}s -> {args.out_dir}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
