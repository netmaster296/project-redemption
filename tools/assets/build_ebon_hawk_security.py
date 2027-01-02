#!/usr/bin/env python3
"""
Clean-Room Lore-Accurate 3951 BBY Ebon Hawk Security System CCTV Surveillance Feed Generator.

Builds TWO 1024x1024 clean-room Star Wars CRT security surveillance textures from 4 real live
`redemption.exe` 003ebo room renders:
  1. `pack/textures/overrides/ebob__leh_scre01.png`
     Room-family scoped override (mounts automatically on 001ebob..007ebob Security Room
     monitors via `texture_upgrade.rs` while leaving `leh_scre01.png` Dynamic-class schematics
     intact in Cockpit `003ebop` and Main Hold `003ebof`!). Exact 1:1 hardware bezel &
     animated LED UV alignment with `leh_scre01.png`.
  2. `pack/textures/pr_ebon_sec_cctv.png`
     Dedicated edge-to-edge 2x2 quad-feed security monitor texture (sleek gunmetal inner
     mullion bezel, zero outer console knobs) for `@env-models`'s bespoke `pr_ebon_sec_comp.glb`
     Security System terminal!

The 4 real Ebon Hawk surveillance cameras:
  - CAM-01 MAIN HOLD  (003EBOf — central holo-table, circular lighted airlocks & lounge)
  - CAM-02 ENGINE BAY (003EBOl — aft hyperdrive reactor conduits, forged trusses & core)
  - CAM-03 CARGO BAY  (003EBOk — port cargo hold, crimson cargo netting & circular bulkhead)
  - CAM-04 ENTRY RAMP (003EBOd — boarding ramp deck, exposed hydraulics & airlock corridor)

Pass `--capture` to invoke `redemption.exe` directly and refresh all 4 live camera renders, or
pass `--cams-dir DIR` to composite from an existing capture directory.
"""
from __future__ import annotations

import argparse
import math
import subprocess
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageEnhance, ImageFilter

_TOOLS_DIR = Path(__file__).resolve().parent
if str(_TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(_TOOLS_DIR))

import build_nar_shaddaa_assets as bns  # noqa: E402
from build_ebon_hawk_computers import (  # noqa: E402
    AMBER_BRIGHT,
    AMBER_MID,
    BEZEL_SHADOW,
    CHASSIS_DARK,
    CHASSIS_MID,
    CRT_CYAN,
    CRT_CYAN_BRIGHT,
    CRT_TEAL,
    GREEN_BRIGHT,
    IVORY,
    RED_BRIGHT,
    _add_noise_grain,
    _draw_beveled_frame,
    _draw_lit_button,
    _draw_rotary_knob,
)

# Complete canon Star Wars Aurebesh / galactic numeral strokes (ensures 0-9, :, / render with 0 gaps!)
_EXTRA_GLYPHS: dict[str, list[tuple[tuple[float, float], tuple[float, float]]]] = {
    "2": [((0.18, 0.84), (0.82, 0.84)), ((0.82, 0.84), (0.82, 0.50)), ((0.18, 0.50), (0.82, 0.50)), ((0.18, 0.50), (0.18, 0.16)), ((0.18, 0.16), (0.82, 0.16))],
    "4": [((0.20, 0.86), (0.20, 0.46)), ((0.20, 0.46), (0.84, 0.46)), ((0.70, 0.86), (0.70, 0.14))],
    "5": [((0.82, 0.84), (0.20, 0.84)), ((0.20, 0.84), (0.20, 0.50)), ((0.20, 0.50), (0.82, 0.50)), ((0.82, 0.50), (0.82, 0.16)), ((0.20, 0.16), (0.82, 0.16))],
    "6": [((0.80, 0.84), (0.20, 0.84)), ((0.20, 0.84), (0.20, 0.16)), ((0.20, 0.16), (0.82, 0.16)), ((0.82, 0.16), (0.82, 0.50)), ((0.20, 0.50), (0.82, 0.50))],
    "7": [((0.18, 0.84), (0.84, 0.84)), ((0.84, 0.84), (0.44, 0.14)), ((0.38, 0.50), (0.74, 0.50))],
    "8": [((0.20, 0.84), (0.80, 0.84)), ((0.20, 0.50), (0.80, 0.50)), ((0.20, 0.16), (0.80, 0.16)), ((0.20, 0.16), (0.20, 0.84)), ((0.80, 0.16), (0.80, 0.84))],
    "9": [((0.20, 0.84), (0.80, 0.84)), ((0.20, 0.84), (0.20, 0.48)), ((0.20, 0.48), (0.80, 0.48)), ((0.80, 0.84), (0.80, 0.16)), ((0.22, 0.16), (0.80, 0.16))],
    ":": [((0.46, 0.68), (0.54, 0.68)), ((0.46, 0.32), (0.54, 0.32))],
    "/": [((0.24, 0.14), (0.76, 0.86))],
}
for _k, _v in _EXTRA_GLYPHS.items():
    bns.CANON_AUREBESH.setdefault(_k, _v)


# Exact verified zero-clipping ceiling-corner CCTV camera vectors inside 003ebo!
CAM_SPECS = [
    {
        "id": "CAM-01",
        "room": "MAIN HOLD",
        "sector": "SEC-01",
        "status": "DECK CLEAR",
        "status_col": GREEN_BRIGHT,
        "file": "cam01_hold_sw.png",
        "look": "43.2,42.5,3.55,51.5,48.0,2.35",
        "crop_x": 0.50,  # horizontal focal center (0..1)
        "tint": (0.88, 1.04, 1.08),   # cool steel-cyan security phosphor
        "band_y": 0.64,
        "seed": 901,
    },
    {
        "id": "CAM-02",
        "room": "ENGINE BAY",
        "sector": "SEC-02",
        "status": "CORE NOMINAL",
        "status_col": CRT_CYAN_BRIGHT,
        "file": "cam02_engine_bay.png",
        "look": "48.0,22.8,3.85,49.8,12.8,2.5",
        "fov": "72",
        "crop_x": 0.50,
        "gain": 1.15,
        "tint": (0.86, 1.05, 1.12),   # crisp reactor-cyan CRT grade
        "band_y": 0.38,
        "seed": 902,
    },
    {
        "id": "CAM-03",
        "room": "CARGO BAY",
        "sector": "SEC-03",
        "status": "HOLD SEALED",
        "status_col": AMBER_BRIGHT,
        "file": "cam05_port_quarters.png",
        "look": "27.2,37.5,3.85,36.5,26.5,2.2",
        "fov": "62",
        "crop_x": 0.52,
        "gain": 1.28,
        "tint": (0.93, 1.07, 0.96),   # slightly emerald-amber low-light hold sensor
        "band_y": 0.72,
        "seed": 903,
    },
    {
        "id": "CAM-04",
        "room": "ENTRY RAMP",
        "sector": "SEC-04",
        "status": "HATCH LOCKED",
        "status_col": GREEN_BRIGHT,
        "file": "cam04_ramp_w.png",
        "look": "65.2,44.5,3.55,78.5,44.5,2.30",
        "crop_x": 0.50,
        "tint": (0.88, 1.03, 1.06),   # cool security corridor phosphor
        "band_y": 0.48,
        "seed": 904,
    },
]


def _stamp_aurebesh(
    img: Image.Image,
    text: str,
    box: tuple[int, int, int, int],
    color: tuple[int, int, int],
    glow: float = 0.28,
    stroke: float = 0.095,
) -> None:
    x0, y0, x1, y1 = box
    bw, bh = max(8, x1 - x0), max(6, y1 - y0)
    mask = bns.render_aurebesh_text(bh, bw, text, 0.02, 0.98, 0.08, 0.92, stroke_frac=stroke)
    if glow > 0.0:
        m_img = Image.fromarray(np.clip(mask * 255.0, 0, 255).astype(np.uint8), mode="L")
        g_arr = np.asarray(m_img.filter(ImageFilter.GaussianBlur(radius=1.2)), dtype=np.float32) / 255.0
        alpha = np.clip(mask + g_arr * glow, 0.0, 1.0)
    else:
        alpha = mask
    crop = np.asarray(img.crop((x0, y0, x1, y1)), dtype=np.float32)
    col = np.array(color, dtype=np.float32)[None, None, :]
    blended = np.clip(crop * (1.0 - alpha[:, :, None] * 0.72) + col * alpha[:, :, None], 0, 218)
    img.paste(Image.fromarray(blended.astype(np.uint8), mode="RGB"), (x0, y0))


def _capture_live_cams(repo_root: Path, cams_dir: Path) -> None:
    exe = repo_root / "redemption.exe"
    if not exe.exists():
        raise FileNotFoundError(f"redemption.exe not found at {exe}")
    cams_dir.mkdir(parents=True, exist_ok=True)
    for spec in CAM_SPECS:
        out_p = cams_dir / spec["file"]
        cmd = [
            str(exe),
            "003ebo",
            "--size", "1280x720",
            "--fov", str(spec.get("fov", "55")),
            "--look", spec["look"],
            "--screenshot", str(out_p),
        ]
        print(f"Capturing {spec['id']} ({spec['room']}) -> {out_p.name}")
        subprocess.run(cmd, cwd=str(repo_root), check=True)


def _process_cctv_feed(
    src_path: Path,
    target_w: int,
    target_h: int,
    spec: dict,
) -> Image.Image:
    """
    Transforms a real live 1280x720 003ebo render into a crisp, unmistakably recognizable
    3951 BBY Star Wars Corellian security CRT surveillance feed with upright Aurebesh HUD.
    """
    raw = Image.open(src_path).convert("RGB")
    rw, rh = raw.size
    target_aspect = target_w / float(target_h)
    src_aspect = rw / float(rh)

    # Smart aspect-preserving focal crop (zero ugly squishing!)
    if src_aspect > target_aspect:
        new_w = int(round(rh * target_aspect))
        cx = int(round(spec["crop_x"] * rw))
        x0 = max(0, min(rw - new_w, cx - new_w // 2))
        cropped = raw.crop((x0, 0, x0 + new_w, rh))
    else:
        new_h = int(round(rw / target_aspect))
        y0 = max(0, (rh - new_h) // 2)
        cropped = raw.crop((0, y0, rw, y0 + new_h))

    # Crisp resize + architectural edge clarity boost (so details pop from across the room!)
    im = cropped.resize((target_w, target_h), Image.Resampling.LANCZOS)
    im = ImageEnhance.Sharpness(im).enhance(1.45)
    im = ImageEnhance.Contrast(im).enhance(1.18)

    arr = np.asarray(im, dtype=np.float32) / 255.0

    # Gentle shadow lift + per-camera exposure gain so dark cargo/engine rooms stay crystal-legible on CRT!
    gain = float(spec.get("gain", 1.12))
    arr = np.clip(arr * gain + 0.038, 0.0, 1.0)
    luma = (0.299 * arr[:, :, 0] + 0.587 * arr[:, :, 1] + 0.114 * arr[:, :, 2])[:, :, None]

    # Authentic 3951 BBY Star Wars CCTV phosphor grading:
    # Retain ~50% real room color (blue reactor glow, crimson cargo stripes, cyan lights, warm copper)
    # blended cleanly with a steel-cyan/emerald vintage surveillance phosphor tone!
    tint = np.array(spec["tint"], dtype=np.float32)[None, None, :]
    phosphor_base = np.concatenate(
        [luma * 0.72, luma * 0.98, luma * 1.04], axis=-1
    )
    graded = (arr * 0.52 + phosphor_base * 0.48) * tint

    # Deep teal-navy CRT black-floor glow in deepest shadows
    shadow_floor = np.array([0.030, 0.075, 0.098], dtype=np.float32)[None, None, :]
    graded = np.maximum(graded, shadow_floor * (0.45 + 0.55 * (1.0 - luma)))

    # Subtle 1px horizontal phosphor chromatic convergence fringe (vintage CRT glass!)
    r_shift = np.roll(graded[:, :, 0], 1, axis=1)
    b_shift = np.roll(graded[:, :, 2], -1, axis=1)
    graded[:, :, 0] = graded[:, :, 0] * 0.78 + r_shift * 0.22
    graded[:, :, 2] = graded[:, :, 2] * 0.78 + b_shift * 0.22

    # Fine crisp CRT horizontal scanlines (every 3px, tasteful 13% modulation)
    yy, xx = np.mgrid[0:target_h, 0:target_w].astype(np.float32)
    scan = 1.0 - 0.13 * (0.5 + 0.5 * np.cos(yy * (math.tau / 3.0)))
    graded *= scan[:, :, None]

    # One subtle faint vidicon horizontal sync-shimmer band per feed
    band_c = spec["band_y"] * target_h
    band = np.exp(-(((yy - band_c) / 14.0) ** 2)) * 0.075
    graded += band[:, :, None] * np.array([0.55, 0.90, 1.00], dtype=np.float32)[None, None, :]

    # Gentle CRT glass optical vignette (corners slightly darkened, center bright & legible)
    nx = (xx / max(1.0, target_w - 1.0)) * 2.0 - 1.0
    ny = (yy / max(1.0, target_h - 1.0)) * 2.0 - 1.0
    r2 = nx * nx * 0.65 + ny * ny * 0.65
    vig = np.clip(1.0 - 0.26 * (r2 ** 1.35), 0.58, 1.0)
    graded *= vig[:, :, None]

    # Subtle vidicon CMOS sensor grain
    rng = np.random.default_rng(spec["seed"])
    grain = rng.normal(0.0, 0.017, size=(target_h, target_w, 1)).astype(np.float32)
    graded = np.clip((graded + grain) * 214.0, 0.0, 214.0)

    out = Image.fromarray(graded.astype(np.uint8), mode="RGB")
    dr = ImageDraw.Draw(out, "RGBA")

    # --- Tactical 3951 BBY Star Wars Surveillance HUD Overlay ---
    # 1. Translucent dark top header bar + bottom status bar
    hdr_h = max(28, int(target_h * 0.088))
    ftr_h = max(24, int(target_h * 0.072))
    dr.rectangle([0, 0, target_w, hdr_h], fill=(6, 16, 26, 182))
    dr.line([(0, hdr_h), (target_w, hdr_h)], fill=(48, 188, 214, 175), width=2)
    dr.rectangle([0, target_h - ftr_h, target_w, target_h], fill=(6, 16, 26, 168))
    dr.line([(0, target_h - ftr_h), (target_w, target_h - ftr_h)], fill=(38, 152, 180, 145), width=1)

    # 2. Glowing crimson REC live-feed indicator pip on top-left
    rec_x, rec_y = 14, hdr_h // 2
    dr.ellipse([rec_x - 8, rec_y - 8, rec_x + 8, rec_y + 8], fill=(208, 38, 28, 72))
    dr.ellipse([rec_x - 5, rec_y - 5, rec_x + 5, rec_y + 5], fill=(214, 52, 34, 245))
    dr.ellipse([rec_x - 2, rec_y - 2, rec_x + 1, rec_y + 1], fill=(220, 174, 156, 220))

    # 3. Signal strength bars on top-right
    sig_x0 = target_w - 38
    for bi in range(4):
        bh = 5 + bi * 3
        bx = sig_x0 + bi * 7
        by1 = hdr_h - 7
        dr.rectangle([bx, by1 - bh, bx + 4, by1], fill=(72, 208, 132, 225))

    # 4. Crisp corner viewfinder reticle brackets + tiny center cross-tick
    m = 12
    blen = 22
    t_top = hdr_h + m
    t_bot = target_h - ftr_h - m
    bcol = (88, 206, 222, 155)
    # Top-left
    dr.line([(m, t_top), (m + blen, t_top)], fill=bcol, width=2)
    dr.line([(m, t_top), (m, t_top + blen)], fill=bcol, width=2)
    # Top-right
    dr.line([(target_w - m - blen, t_top), (target_w - m, t_top)], fill=bcol, width=2)
    dr.line([(target_w - m, t_top), (target_w - m, t_top + blen)], fill=bcol, width=2)
    # Bottom-left
    dr.line([(m, t_bot), (m + blen, t_bot)], fill=bcol, width=2)
    dr.line([(m, t_bot - blen), (m, t_bot)], fill=bcol, width=2)
    # Bottom-right
    dr.line([(target_w - m - blen, t_bot), (target_w - m, t_bot)], fill=bcol, width=2)
    dr.line([(target_w - m, t_bot - blen), (target_w - m, t_bot)], fill=bcol, width=2)
    # Subtle center range crosshair tick
    cx, cy = target_w // 2, (t_top + t_bot) // 2
    ccol = (118, 214, 224, 92)
    dr.line([(cx - 12, cy), (cx - 4, cy)], fill=ccol, width=1)
    dr.line([(cx + 4, cy), (cx + 12, cy)], fill=ccol, width=1)
    dr.line([(cx, cy - 12), (cx, cy - 4)], fill=ccol, width=1)
    dr.line([(cx, cy + 4), (cx, cy + 12)], fill=ccol, width=1)

    # 5. Subtle outer phosphor frame border inside CRT glass
    dr.rectangle([2, 2, target_w - 3, target_h - 3], outline=(42, 164, 192, 170), width=2)

    # 6. Status pip on bottom-right
    scol = spec["status_col"]
    dr.rectangle([target_w - 18, target_h - ftr_h + 7, target_w - 8, target_h - 7], fill=(*scol, 235))

    # 7. Crisp upright Canon Aurebesh headers & telemetry (ZERO missing glyphs, clean spacing!)
    _stamp_aurebesh(
        out,
        f"{spec['id']} • {spec['room']}",
        (28, 5, int(target_w * 0.65), hdr_h - 4),
        AMBER_BRIGHT,
        glow=0.28,
        stroke=0.10,
    )
    _stamp_aurebesh(
        out,
        spec["sector"],
        (int(target_w * 0.72), 6, target_w - 46, hdr_h - 5),
        CRT_CYAN_BRIGHT,
        glow=0.22,
        stroke=0.095,
    )
    _stamp_aurebesh(
        out,
        "LIVE • SYNC OK",
        (10, target_h - ftr_h + 4, int(target_w * 0.44), target_h - 4),
        CRT_CYAN_BRIGHT,
        glow=0.20,
        stroke=0.095,
    )
    _stamp_aurebesh(
        out,
        spec["status"],
        (int(target_w * 0.54), target_h - ftr_h + 4, target_w - 24, target_h - 4),
        scol,
        glow=0.24,
        stroke=0.095,
    )
    return out


def build_ebob_leh_scre01(cams_dir: Path, out_path: Path) -> None:
    """
    1024x1024 Security Room scoped `ebob__leh_scre01.png` with exact 1:1 hardware bezel &
    animated LED alignment matching `leh_scre01.png` (`003EBOb` `nscr2`/`nscr3`/`Mesh114`/`Mesh115`).
    """
    S = 1024
    img = Image.new("RGB", (S, S), CHASSIS_DARK)
    dr = ImageDraw.Draw(img)

    # Exact 2x2 console monitor chassis frames & recessed top/bottom control strips
    for qx in (0, 512):
        for qy in (0, 512):
            _draw_beveled_frame(dr, (qx + 2, qy + 2, qx + 509, qy + 509), fill=CHASSIS_MID, border=3)
            dr.rectangle([qx + 10, qy + 8, qx + 502, qy + 46], fill=(20, 25, 32), outline=(46, 54, 64))
            dr.rectangle([qx + 10, qy + 462, qx + 502, qy + 502], fill=(20, 25, 32), outline=(46, 54, 64))

    # Exact 4 CRT viewport rectangles aligned 1:1 with `leh_scre01.png`
    crt_boxes = [
        ((14, 48, 492, 454), (20, 54, 486, 448)),     # Q0 Top-Left: CAM-01 MAIN HOLD
        ((528, 56, 1004, 454), (534, 62, 998, 448)),  # Q1 Top-Right (HUGE curved screen!): CAM-02 ENGINE BAY
        ((18, 568, 490, 964), (24, 574, 484, 958)),   # Q2 Bottom-Left: CAM-03 CARGO BAY
        ((524, 568, 1002, 968), (530, 574, 996, 962)),# Q3 Bottom-Right (desk screen!): CAM-04 ENTRY RAMP
    ]
    for spec, (bezel_box, crt_box) in zip(CAM_SPECS, crt_boxes):
        _draw_beveled_frame(dr, bezel_box, fill=BEZEL_SHADOW, border=3)
        x0, y0, x1, y1 = crt_box
        feed = _process_cctv_feed(cams_dir / spec["file"], x1 - x0, y1 - y0, spec)
        img.paste(feed, (x0, y0))

    dr = ImageDraw.Draw(img)
    # Exact 1:1 animated status buttons & rotary dials across all 4 quadrants (uv_ebob_scre01.png!)
    # Q0 Hardware
    _draw_lit_button(dr, (46, 14, 76, 40), RED_BRIGHT, True)
    _draw_rotary_knob(dr, 108, 27, 11, -30)
    _draw_lit_button(dr, (140, 14, 170, 40), RED_BRIGHT, True)
    _draw_lit_button(dr, (292, 16, 318, 38), CRT_CYAN, True)
    _draw_lit_button(dr, (334, 16, 360, 38), CRT_CYAN, True)
    _draw_rotary_knob(dr, 392, 27, 11, 25)
    _draw_rotary_knob(dr, 434, 27, 11, -60)
    for kx in (48, 92, 176, 218, 352, 394):
        _draw_rotary_knob(dr, kx, 482, 12, (kx * 3) % 160 - 110)
    _draw_lit_button(dr, (274, 468, 310, 492), AMBER_BRIGHT, True)
    _draw_lit_button(dr, (408, 482, 438, 504), RED_BRIGHT, True)

    # Q1 Hardware
    for ix, col in [
        (542, RED_BRIGHT), (582, RED_BRIGHT), (622, RED_BRIGHT),
        (672, CRT_CYAN), (710, CRT_CYAN), (754, RED_BRIGHT),
        (802, AMBER_BRIGHT), (836, AMBER_BRIGHT), (874, RED_BRIGHT), (912, RED_BRIGHT), (968, RED_BRIGHT),
    ]:
        _draw_lit_button(dr, (ix, 12, ix + 28, 38), col, True)
    for kx in range(554, 744, 36):
        _draw_rotary_knob(dr, kx, 482, 12, (kx * 5) % 150 - 95)
    _draw_lit_button(dr, (766, 464, 792, 498), RED_BRIGHT, True)
    _draw_rotary_knob(dr, 816, 482, 11, 20)
    _draw_rotary_knob(dr, 850, 482, 11, -55)
    for ix in (880, 912, 944, 976):
        _draw_lit_button(dr, (ix, 470, ix + 24, 494), CRT_CYAN, True)

    # Q2 Hardware
    for ix, col in [
        (36, RED_BRIGHT), (74, RED_BRIGHT), (112, RED_BRIGHT),
        (162, CRT_CYAN), (222, CRT_CYAN),
        (294, AMBER_BRIGHT), (328, AMBER_BRIGHT), (388, RED_BRIGHT),
    ]:
        _draw_lit_button(dr, (ix, 524, ix + 28, 550), col, True)
    for kx in range(62, 246, 36):
        _draw_rotary_knob(dr, kx, 992, 12, (kx * 4) % 150 - 90)
    _draw_lit_button(dr, (268, 980, 294, 1004), GREEN_BRIGHT, True)
    _draw_lit_button(dr, (302, 980, 328, 1004), GREEN_BRIGHT, True)
    _draw_rotary_knob(dr, 356, 992, 12, -25)
    _draw_rotary_knob(dr, 392, 992, 12, 45)
    _draw_lit_button(dr, (442, 980, 468, 1004), GREEN_BRIGHT, True)

    # Q3 Hardware
    for ix, col in [
        (552, RED_BRIGHT), (630, RED_BRIGHT), (656, RED_BRIGHT),
        (874, CRT_CYAN), (912, CRT_CYAN),
    ]:
        _draw_lit_button(dr, (ix, 524, ix + 24, 554), col, True)
    _draw_rotary_knob(dr, 642, 994, 12, -40)
    _draw_rotary_knob(dr, 678, 994, 12, 30)
    for ix in (748, 784, 820, 856):
        _draw_lit_button(dr, (ix, 982, ix + 26, 1004), CRT_CYAN, True)

    arr = _add_noise_grain(np.asarray(img), seed=311, strength=2.4)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    Image.fromarray(arr, mode="RGB").save(out_path, compress_level=6)
    print(f"Wrote {out_path} ({out_path.stat().st_size / 1024:.1f} KB)")


def build_pr_ebon_sec_cctv(cams_dir: Path, out_path: Path) -> None:
    """
    1024x1024 edge-to-edge 2x2 quad-feed security screen texture for `pr_ebon_sec_comp.glb`
    (sleek gunmetal security frame + 4 crisp recessed CCTV viewports with zero outer console knobs!).
    """
    S = 1024
    img = Image.new("RGB", (S, S), (14, 18, 24))
    dr = ImageDraw.Draw(img)

    # Top security master banner bar (y=0..44) across the quad monitor array
    dr.rectangle([0, 0, S, 44], fill=(18, 24, 32))
    dr.line([(0, 44), (S, 44)], fill=(54, 178, 206), width=2)
    _stamp_aurebesh(img, "EBON HAWK • INTERNAL SECURITY ARRAY", (22, 9, 680, 35), AMBER_BRIGHT, glow=0.30, stroke=0.095)
    _stamp_aurebesh(img, "QUAD LIVE", (760, 10, 974, 34), GREEN_BRIGHT, glow=0.25, stroke=0.095)
    dr = ImageDraw.Draw(img)
    dr.ellipse([986, 15, 1002, 31], fill=RED_BRIGHT)

    # 4 large edge-to-edge recessed CRT monitor quadrants (2x2 grid below header)
    pad = 12
    mid_x = S // 2
    top_y = 54
    mid_y = top_y + (S - top_y) // 2
    quad_boxes = [
        (pad, top_y, mid_x - 6, mid_y - 6),
        (mid_x + 6, top_y, S - pad, mid_y - 6),
        (pad, mid_y + 6, mid_x - 6, S - pad),
        (mid_x + 6, mid_y + 6, S - pad, S - pad),
    ]
    for spec, (bx0, by0, bx1, by1) in zip(CAM_SPECS, quad_boxes):
        _draw_beveled_frame(dr, (bx0, by0, bx1, by1), fill=BEZEL_SHADOW, border=4)
        x0, y0, x1, y1 = bx0 + 5, by0 + 5, bx1 - 5, by1 - 5
        feed = _process_cctv_feed(cams_dir / spec["file"], x1 - x0, y1 - y0, spec)
        img.paste(feed, (x0, y0))

    arr = np.minimum(_add_noise_grain(np.asarray(img), seed=312, strength=2.0), np.uint8(204))
    out_path.parent.mkdir(parents=True, exist_ok=True)
    Image.fromarray(arr, mode="RGB").save(out_path, compress_level=6)
    print(f"Wrote {out_path} ({out_path.stat().st_size / 1024:.1f} KB)")


def main() -> int:
    repo_root = Path(__file__).resolve().parents[2]
    ap = argparse.ArgumentParser(description="Build 3951 BBY Ebon Hawk Real 4-Room CCTV Security System Textures")
    ap.add_argument(
        "--cams-dir",
        type=Path,
        default=Path(r"C:\Users\Jack\.gemini\antigravity-cli\brain\1ab5576b-7f01-47d2-a78f-c28d3c2cae39\scratch\ebo_r6"),
        help="Directory containing cam01..cam04 live 003ebo screenshots",
    )
    ap.add_argument("--capture", action="store_true", help="Invoke redemption.exe to capture fresh 003ebo CCTV room views first")
    ap.add_argument(
        "--out-override",
        type=Path,
        default=repo_root / "pack" / "textures" / "overrides" / "ebob__leh_scre01.png",
    )
    ap.add_argument(
        "--out-quad",
        type=Path,
        default=repo_root / "pack" / "textures" / "pr_ebon_sec_cctv.png",
    )
    args = ap.parse_args()

    if args.capture:
        _capture_live_cams(repo_root, args.cams_dir)

    missing = [s["file"] for s in CAM_SPECS if not (args.cams_dir / s["file"]).exists()]
    if missing:
        print(f"Missing source camera captures in {args.cams_dir}: {missing}; run with --capture", file=sys.stderr)
        return 1

    build_ebob_leh_scre01(args.cams_dir, args.out_override)
    build_pr_ebon_sec_cctv(args.cams_dir, args.out_quad)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
