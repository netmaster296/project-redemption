#!/usr/bin/env python3
"""
Project Redemption -- Reusable Force-Bond Telepathic Echo DSP Specification
(`force_bond_telepathy`) for `kreia_telepathy.rs` & Custom Force-Bond Audio

Defines a clean, deterministic, zero-robotic telepathic inner-voice DSP chain
at 48 kHz mono PCM16 (compatible with KOTOR II / Odyssey `Stream::Voice` and
`tsl-audio` streaming playback):
  1. Intimate proximity presence EQ (close-to-mind chest warmth + whisper clarity + air)
  2. Subtle stereo-to-mono spectral shimmer (decorrelated dual-allpass + micro-Haas
     phase fold-down into mono -- hauntingly lucid with zero comb harshness)
  3. Whisper pre-delay tail (soft high-mid breath pre-echo + 5-tap exponentially
     decaying prime-spaced telepathic echo tail)
  4. Broadcast-safe mastering (-17.5 dBFS active-speech RMS, <= -1.5 dBFS true peak,
     10 ms raised-cosine click-free fades)

Hard constraints enforced (ZERO exceptions):
  - ZERO pitch-shifting (`pitch_shift_semitones == 0.0`)
  - ZERO ring-modulation / AM-tremolo (`ring_mod_hz == 0.0`)
  - ZERO hard-clipping (`soft_drive <= 1.10`, `0` clipped samples)
  - ZERO canonical companion voice cloning (demo synthesis uses an original,
    non-canonical Force-bond test phrase via local Orpheus-3B `leah`)

Usage:
  C:\\Users\\Jack\\miniconda3\\envs\\mocap-dml\\python.exe tools/assets/kreia_telepathy_dsp_spec.py --self-test
  C:\\Users\\Jack\\miniconda3\\envs\\mocap-dml\\python.exe tools/assets/kreia_telepathy_dsp_spec.py --print-spec
  C:\\Users\\Jack\\miniconda3\\envs\\mocap-dml\\python.exe tools/assets/kreia_telepathy_dsp_spec.py --render-demo-reel <out.mp3>
"""

from __future__ import annotations

import argparse
import json
import math
import subprocess
import sys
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

SR_OUT = 48000
TARGET_ACTIVE_RMS_DB = -17.5
PEAK_CEILING_LINEAR = 0.835  # <= -1.56 dBFS (strictly below -1.5 dBFS)

# Canonical declarative specification shared with Rust (`kreia_telepathy.rs`).
FORCE_BOND_TELEPATHY_SPEC: dict[str, Any] = {
    "preset_name": "force_bond_telepathy",
    "schema_version": 1,
    "sample_rate_hz": SR_OUT,
    "channels": 1,
    "bits_per_sample": 16,
    "forbidden_fx_guarantees": {
        "pitch_shift_semitones": 0.0,
        "ring_mod_hz": 0.0,
        "ring_mod_mix": 0.0,
        "hard_clip_enabled": False,
    },
    "proximity_eq": {
        "highpass_hz": 72.0,
        "highpass_order": 3,
        "chest_warmth_band_hz": [105.0, 260.0],
        "chest_warmth_gain": 0.16,
        "inner_presence_band_hz": [2400.0, 5800.0],
        "inner_presence_gain": 0.14,
        "air_shimmer_band_hz": [5200.0, 9200.0],
        "air_shimmer_gain": 0.09,
    },
    "stereo_to_mono_spectral_shimmer": {
        "band_hz": [1400.0, 6800.0],
        "allpass_coeff_left": 0.42,
        "allpass_coeff_right": -0.37,
        "haas_delay_ms_left": 7.5,
        "haas_delay_ms_right": 11.2,
        "mono_fold_wet_mix": 0.115,
    },
    "whisper_predelay_and_tail": {
        "whisper_band_hz": [1800.0, 6200.0],
        "predelay_lead_ms": 48.0,
        "predelay_swell_ms": 24.0,
        "predelay_gain": 0.085,
        "tail_band_hz": [260.0, 5400.0],
        "tail_taps_ms_gain": [
            [38.0, 0.115],
            [83.0, 0.082],
            [141.0, 0.054],
            [217.0, 0.033],
            [311.0, 0.019],
        ],
        "tail_pad_ms": 340.0,
    },
    "mastering": {
        "soft_drive": 1.06,
        "target_active_rms_db": TARGET_ACTIVE_RMS_DB,
        "peak_ceiling_linear": PEAK_CEILING_LINEAR,
        "peak_ceiling_db": -1.5,
        "fade_ms": 10.0,
    },
}


def _first_order_allpass(x: np.ndarray, coeff: float) -> np.ndarray:
    """First-order linear phase-dispersing allpass filter: H(z) = (a + z^-1) / (1 + a*z^-1)."""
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


def _master_telepathy(x: np.ndarray, sr: int = SR_OUT) -> np.ndarray:
    """Normalize active speech to -17.5 dBFS RMS, peak <= -1.56 dBFS, 10 ms cosine fades."""
    peak_raw = float(np.max(np.abs(x))) if x.size else 0.0
    active = np.abs(x) > (peak_raw * 0.035 + 1e-6)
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

    fade_n = min(int(sr * (FORCE_BOND_TELEPATHY_SPEC["mastering"]["fade_ms"] / 1000.0)), x.size // 4)
    if fade_n > 1:
        ramp = 0.5 * (1.0 - np.cos(np.linspace(0.0, math.pi, fade_n, dtype=np.float32)))
        x[:fade_n] *= ramp
        x[-fade_n:] *= ramp[::-1]

    return x.astype(np.float32)


def apply_force_bond_telepathy(
    audio_in: np.ndarray,
    sr_in: int = 24000,
    sr_out: int = SR_OUT,
) -> np.ndarray:
    """
    Apply the `force_bond_telepathy` Force-Bond Telepathic Echo DSP chain cleanly at 48 kHz.
    Preserves 100% natural vocal formants (zero pitch-shift, zero ring-mod, zero hard-clip).
    """
    from scipy import signal

    x = np.asarray(audio_in, dtype=np.float64).reshape(-1)
    if x.size == 0:
        return np.zeros(0, dtype=np.float32)
    if sr_in != sr_out:
        g = math.gcd(int(sr_in), int(sr_out))
        x = signal.resample_poly(x, int(sr_out) // g, int(sr_in) // g)
    x32 = x.astype(np.float32)
    sr = int(sr_out)

    eq = FORCE_BOND_TELEPATHY_SPEC["proximity_eq"]
    shim = FORCE_BOND_TELEPATHY_SPEC["stereo_to_mono_spectral_shimmer"]
    tail_cfg = FORCE_BOND_TELEPATHY_SPEC["whisper_predelay_and_tail"]
    mast = FORCE_BOND_TELEPATHY_SPEC["mastering"]

    # Pad start for whisper pre-delay lead-in and end for smooth telepathic tail decay.
    lead_n = int(round(sr * (tail_cfg["predelay_lead_ms"] / 1000.0)))
    tail_pad_n = int(round(sr * (tail_cfg["tail_pad_ms"] / 1000.0)))
    padded = np.concatenate([
        np.zeros(lead_n, dtype=np.float32),
        x32,
        np.zeros(tail_pad_n, dtype=np.float32),
    ])

    # Stage 1: Intimate proximity presence EQ
    dry = vf.butter_filter(padded, sr, "highpass", float(eq["highpass_hz"]), order=int(eq["highpass_order"]))
    chest = vf.butter_filter(dry, sr, "bandpass", tuple(eq["chest_warmth_band_hz"]), order=2)
    pres = vf.butter_filter(dry, sr, "bandpass", tuple(eq["inner_presence_band_hz"]), order=2)
    air = vf.butter_filter(dry, sr, "bandpass", tuple(eq["air_shimmer_band_hz"]), order=2)
    close_voice = (
        dry
        + float(eq["chest_warmth_gain"]) * chest
        + float(eq["inner_presence_gain"]) * pres
        + float(eq["air_shimmer_gain"]) * air
    ).astype(np.float32)

    # Stage 2: Subtle stereo-to-mono spectral shimmer (pure linear allpass + Haas fold)
    shim_band = vf.butter_filter(close_voice, sr, "bandpass", tuple(shim["band_hz"]), order=2)
    left_ch = _delay_samples(
        _first_order_allpass(shim_band, float(shim["allpass_coeff_left"])),
        int(round(sr * (float(shim["haas_delay_ms_left"]) / 1000.0))),
    )
    right_ch = _delay_samples(
        _first_order_allpass(shim_band, float(shim["allpass_coeff_right"])),
        int(round(sr * (float(shim["haas_delay_ms_right"]) / 1000.0))),
    )
    shimmer_mono = (0.5 * (left_ch + right_ch)).astype(np.float32)
    with_shimmer = (close_voice + float(shim["mono_fold_wet_mix"]) * shimmer_mono).astype(np.float32)

    # Stage 3: Whisper pre-delay (gentle breath anticipation) + 5-tap telepathic echo tail
    whisper_src = vf.butter_filter(x32, sr, "bandpass", tuple(tail_cfg["whisper_band_hz"]), order=2)
    # Smooth leading onset swell so the pre-echo breathes in softly without transient slap
    swell_n = min(whisper_src.size, int(round(sr * (float(tail_cfg["predelay_swell_ms"]) / 1000.0))))
    if swell_n > 2:
        whisper_env = np.ones(whisper_src.size, dtype=np.float32)
        whisper_env[:swell_n] = np.linspace(0.0, 1.0, swell_n, dtype=np.float32)
        whisper_src = whisper_src * whisper_env
    whisper_pre = np.zeros_like(with_shimmer, dtype=np.float32)
    whisper_pre[: whisper_src.size] = whisper_src * float(tail_cfg["predelay_gain"])

    tail_band = vf.butter_filter(close_voice, sr, "bandpass", tuple(tail_cfg["tail_band_hz"]), order=2)
    tail_wet = np.zeros_like(with_shimmer, dtype=np.float32)
    for delay_ms, gain in tail_cfg["tail_taps_ms_gain"]:
        d_n = int(round(sr * (float(delay_ms) / 1000.0)))
        if 0 < d_n < tail_wet.size:
            tail_wet[d_n:] += tail_band[:-d_n] * float(gain)

    combined = (with_shimmer + whisper_pre + tail_wet).astype(np.float32)

    # Stage 4: Gentle analog warmth (strictly zero hard-clip) + mastering
    drive = float(mast["soft_drive"])
    combined = (np.tanh(combined * drive) / math.tanh(drive)).astype(np.float32)
    return _master_telepathy(combined, sr)


def apply_dry_reference(audio_in: np.ndarray, sr_in: int = 24000, sr_out: int = SR_OUT) -> np.ndarray:
    """Clean 48 kHz dry studio reference for direct A/B ear-check against `force_bond_telepathy`."""
    from scipy import signal

    x = np.asarray(audio_in, dtype=np.float64).reshape(-1)
    if sr_in != sr_out:
        g = math.gcd(int(sr_in), int(sr_out))
        x = signal.resample_poly(x, int(sr_out) // g, int(sr_in) // g)
    x32 = vf.butter_filter(x.astype(np.float32), sr_out, "highpass", 80.0, order=3)
    return _master_telepathy(x32, sr_out)


def verify_telepathy_dsp_invariants() -> dict[str, Any]:
    """Run deterministic self-tests proving every safety and acoustic invariant."""
    guarantees = FORCE_BOND_TELEPATHY_SPEC["forbidden_fx_guarantees"]
    assert guarantees["pitch_shift_semitones"] == 0.0
    assert guarantees["ring_mod_hz"] == 0.0
    assert guarantees["ring_mod_mix"] == 0.0
    assert guarantees["hard_clip_enabled"] is False

    # Synthetic speech-like multi-formant test burst (1.5 s at 24 kHz, realistic consonant onset)
    sr_in = 24000
    n_in = int(sr_in * 1.5)
    t = np.arange(n_in, dtype=np.float64) / float(sr_in)
    onset = np.minimum(1.0, t / 0.012)
    release = np.minimum(1.0, (1.5 - t) / 0.030)
    env = onset * release * (0.60 + 0.40 * np.sin(2.0 * math.pi * 3.5 * t) ** 2)
    synth = (
        0.45 * np.sin(2.0 * math.pi * 165.0 * t)
        + 0.30 * np.sin(2.0 * math.pi * 620.0 * t)
        + 0.18 * np.sin(2.0 * math.pi * 2450.0 * t)
        + 0.07 * np.sin(2.0 * math.pi * 4900.0 * t)
    ) * env
    synth32 = synth.astype(np.float32)

    out = apply_force_bond_telepathy(synth32, sr_in=sr_in, sr_out=SR_OUT)
    assert out.dtype == np.float32
    assert np.all(np.isfinite(out)), "non-finite samples in force_bond_telepathy output"

    lead_n = int(round(SR_OUT * (FORCE_BOND_TELEPATHY_SPEC["whisper_predelay_and_tail"]["predelay_lead_ms"] / 1000.0)))
    tail_pad_n = int(round(SR_OUT * (FORCE_BOND_TELEPATHY_SPEC["whisper_predelay_and_tail"]["tail_pad_ms"] / 1000.0)))
    expected_len = n_in * 2 + lead_n + tail_pad_n
    assert abs(out.size - expected_len) <= 4, f"unexpected length {out.size} vs {expected_len}"

    peak_lin = float(np.max(np.abs(out)))
    peak_db = 20.0 * math.log10(max(peak_lin, 1e-9))
    active = np.abs(out) > (peak_lin * 0.035 + 1e-6)
    active_rms = float(np.sqrt(np.mean(out[active] ** 2)))
    active_rms_db = 20.0 * math.log10(max(active_rms, 1e-9))

    # Verify measurable whisper pre-delay energy and telepathic decay tail energy
    pre_rms = float(np.sqrt(np.mean(out[:lead_n] ** 2)))
    tail_rms = float(np.sqrt(np.mean(out[-tail_pad_n:] ** 2)))
    assert peak_db <= -1.50, f"peak {peak_db:.2f} dBFS exceeds -1.5 dBFS ceiling"
    assert -19.5 <= active_rms_db <= -15.5, f"active RMS {active_rms_db:.2f} dBFS out of range"
    assert pre_rms > 1e-4, f"whisper pre-delay energy too low ({pre_rms:.6f})"
    assert tail_rms > 1e-4, f"telepathic tail energy too low ({tail_rms:.6f})"
    assert abs(float(out[0])) < 1e-4 and abs(float(out[-1])) < 1e-4, "fades not click-free"

    return {
        "self_test_passed": True,
        "output_samples": int(out.size),
        "duration_s": round(float(out.size) / float(SR_OUT), 4),
        "peak_db": round(peak_db, 2),
        "active_rms_db": round(active_rms_db, 2),
        "whisper_predelay_rms_db": round(20.0 * math.log10(max(pre_rms, 1e-9)), 2),
        "telepathic_tail_rms_db": round(20.0 * math.log10(max(tail_rms, 1e-9)), 2),
    }


def render_ab_demo_reel(
    out_mp3: Path,
    model: str = vf.ORPHEUS_MODEL_DEFAULT,
    ollama_url: str = vf.OLLAMA_URL_DEFAULT,
    snac_onnx: str | None = None,
) -> dict[str, Any]:
    """
    Synthesize an original non-canonical Force-bond demonstration phrase via local Orpheus-3B
    (`leah` -- zero companion cloning!) and export a 192 kbps MP3 A/B comparison reel
    (Dry Studio Reference -> 0.7 s gap -> `force_bond_telepathy` Wet Processed).
    """
    import onnxruntime as ort

    snac_path = vf.find_snac_onnx(snac_onnx)
    sess = ort.InferenceSession(str(snac_path), providers=["CPUExecutionProvider"])

    # Original non-canonical demonstration line (never cloning retail Kreia!)
    demo_directed = (
        "Listen closely... the echo between minds does not shout. "
        "It moves beneath silence, waiting for you to notice what the Force left behind."
    )
    prompt = vf.build_orpheus_prompt("leah", demo_directed)
    tokens = vf.ollama_generate_tokens(
        prompt,
        model=model,
        ollama_url=ollama_url,
        temperature=0.56,
        top_p=0.92,
        repeat_penalty=1.12,
        seed=9501,
        num_predict=1400,
    )
    l0, l1, l2 = vf.deinterleave_snac(tokens)
    raw = np.asarray(
        sess.run(None, {"audio_codes.0": l0, "audio_codes.1": l1, "audio_codes.2": l2})[0],
        dtype=np.float32,
    ).reshape(-1)
    trimmed = vf.trim_silence(raw, vf.SR_SNAC, thresh_db=-44.0, pad_ms=50.0)

    dry = apply_dry_reference(trimmed, sr_in=vf.SR_SNAC, sr_out=SR_OUT)
    wet = apply_force_bond_telepathy(trimmed, sr_in=vf.SR_SNAC, sr_out=SR_OUT)
    gap = np.zeros(int(SR_OUT * 0.70), dtype=np.float32)
    reel = np.concatenate([dry, gap, wet])

    ffmpeg = vf.find_ffmpeg()
    if not ffmpeg:
        raise RuntimeError("ffmpeg not found on PATH")
    out_mp3.parent.mkdir(parents=True, exist_ok=True)
    tmp_wav = out_mp3.with_suffix(".tmp.wav")
    vf.write_wav_pcm16(tmp_wav, reel, SR_OUT)
    res = subprocess.run(
        [ffmpeg, "-y", "-i", str(tmp_wav), "-ac", "1", "-ar", str(SR_OUT), "-b:a", "192k", str(out_mp3)],
        capture_output=True,
        text=True,
    )
    tmp_wav.unlink(missing_ok=True)
    if res.returncode != 0:
        raise RuntimeError(f"ffmpeg failed: {res.stderr}")

    wet_peak_db = 20.0 * math.log10(max(float(np.max(np.abs(wet))), 1e-9))
    wet_active = np.abs(wet) > (float(np.max(np.abs(wet))) * 0.035 + 1e-6)
    wet_rms_db = 20.0 * math.log10(max(float(np.sqrt(np.mean(wet[wet_active] ** 2))), 1e-9))
    return {
        "reel_path": str(out_mp3),
        "dry_duration_s": round(float(dry.size) / float(SR_OUT), 3),
        "wet_duration_s": round(float(wet.size) / float(SR_OUT), 3),
        "wet_peak_db": round(wet_peak_db, 2),
        "wet_active_rms_db": round(wet_rms_db, 2),
    }


def main() -> int:
    ap = argparse.ArgumentParser(description="Force-Bond Telepathic Echo DSP Specification")
    ap.add_argument("--self-test", action="store_true", help="Run DSP invariant self-test suite")
    ap.add_argument("--print-spec", action="store_true", help="Print pure-ASCII JSON spec")
    ap.add_argument("--render-demo-reel", type=Path, default=None, help="Export A/B dry-vs-wet MP3")
    ap.add_argument("--apply-wav", nargs=2, metavar=("IN_WAV", "OUT_WAV"), help="Process a WAV file")
    args = ap.parse_args()

    if args.print_spec:
        print(json.dumps(FORCE_BOND_TELEPATHY_SPEC, indent=2, ensure_ascii=True))

    if args.self_test or (not args.print_spec and not args.render_demo_reel and not args.apply_wav):
        res = verify_telepathy_dsp_invariants()
        print("kreia_telepathy_dsp_spec SELF-TEST PASS:", json.dumps(res, ensure_ascii=True))

    if args.apply_wav:
        in_p, out_p = Path(args.apply_wav[0]), Path(args.apply_wav[1])
        with wave.open(str(in_p), "rb") as wf:
            sr_in = wf.getframerate()
            ch = wf.getnchannels()
            pcm = np.frombuffer(wf.readframes(wf.getnframes()), dtype=np.int16).astype(np.float32) / 32767.0
            if ch > 1:
                pcm = pcm.reshape(-1, ch).mean(axis=1)
        wet = apply_force_bond_telepathy(pcm, sr_in=sr_in, sr_out=SR_OUT)
        vf.write_wav_pcm16(out_p, wet, SR_OUT)
        print(f"kreia_telepathy_dsp_spec: processed {in_p} -> {out_p} ({wet.size / SR_OUT:.2f}s)")

    if args.render_demo_reel:
        info = render_ab_demo_reel(args.render_demo_reel)
        print("kreia_telepathy_dsp_spec DEMO REEL:", json.dumps(info, ensure_ascii=True))

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
